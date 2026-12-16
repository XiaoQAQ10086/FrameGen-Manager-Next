use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::fs::AtomicFile;
use crate::paths::AppPaths;

use super::pack_download::{io_error, prune_old_versions, single_segment};
use super::pack_index::{PackInstallReport, PackUpdateCandidate};
use super::pack_inventory::AssetFileEntry;
use super::pack_locator::PackLocator;
use super::pack_version::is_newer_pack;
use super::reframework_github::{
    STABLE_GAME_KEYS, matched_stable_games, normalize_stable_game_key, resolve_latest_nightly,
    resolve_latest_stable, stable_asset_url, stable_game_key_for_exe,
};
use super::reframework_stage::{make_staging_dir, stage_nightly_zip, stage_single_dll_zip};

pub const REFRAMEWORK_PACK_ID: &str = "reframework";
pub const REFRAMEWORK_STABLE_DIR: &str = "reframework-stable";
pub const BUNDLED_NIGHTLY_BUILD: u64 = 1466;
pub(super) const NIGHTLY_META_FILE: &str = "release-meta.json";
const STABLE_INDEX_FILE: &str = "current.json";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReframeworkNightlyMeta {
    pub tag: String,
    pub label: String,
    pub build: u64,
    pub pack_version: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReframeworkStableIndex {
    pub tag: String,
    pub version: String,
    pub games: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReframeworkStableInventory {
    pub version: Option<String>,
    pub tag: Option<String>,
    pub directory: String,
    pub installed_games: Vec<String>,
    pub matched_games: Vec<String>,
    pub supported_games: Vec<String>,
    pub file_count: usize,
    pub total_bytes: u64,
    pub files: Vec<AssetFileEntry>,
}

pub struct ReframeworkReleaseService;

impl ReframeworkReleaseService {
    pub fn normalize_channel(channel: &str) -> &'static str {
        if channel.trim().eq_ignore_ascii_case("stable") {
            "stable"
        } else {
            "nightly"
        }
    }

    pub fn local_nightly_label(pack_dir: &Path, fallback_version: &str) -> String {
        if let Some(meta) = load_nightly_meta(pack_dir)
            && !meta.label.trim().is_empty()
        {
            return meta.label;
        }
        if fallback_version == "1.3.0" {
            return format!("nightly-{BUNDLED_NIGHTLY_BUILD:05}");
        }
        fallback_version.to_string()
    }

    pub fn inspect_stable(paths: &AppPaths) -> ReframeworkStableInventory {
        let root = paths.packs().join(REFRAMEWORK_STABLE_DIR);
        let matched = matched_stable_games(paths);
        let supported = STABLE_GAME_KEYS.iter().map(|s| (*s).to_string()).collect();
        let Some(index) = load_stable_index(paths) else {
            return ReframeworkStableInventory {
                version: None,
                tag: None,
                directory: root.display().to_string(),
                installed_games: Vec::new(),
                matched_games: matched,
                supported_games: supported,
                file_count: 0,
                total_bytes: 0,
                files: Vec::new(),
            };
        };

        let ver_dir = root.join(&index.version);
        let mut installed_games = Vec::new();
        let mut files = Vec::new();
        let mut total_bytes = 0u64;
        for game in &index.games {
            let dll = ver_dir.join(game).join("dinput8.dll");
            if let Ok(meta) = std::fs::metadata(&dll)
                && meta.is_file()
            {
                installed_games.push(game.clone());
                total_bytes = total_bytes.saturating_add(meta.len());
                files.push(AssetFileEntry {
                    relative_path: format!("{game}/dinput8.dll"),
                    size: meta.len(),
                    role: "runtime".to_string(),
                    exists: true,
                });
            }
        }
        let file_count = files.len();
        ReframeworkStableInventory {
            version: Some(index.version),
            tag: Some(index.tag),
            directory: if ver_dir.is_dir() {
                ver_dir.display().to_string()
            } else {
                root.display().to_string()
            },
            installed_games,
            matched_games: matched,
            supported_games: supported,
            file_count,
            total_bytes,
            files,
        }
    }

    /// Returns the local Stable REFramework pack directory matching `game_exe`,
    /// if the user has downloaded the Stable package for that game.
    pub fn find_stable_pack_for_exe(paths: &AppPaths, game_exe: &Path) -> Option<PathBuf> {
        let key = stable_game_key_for_exe(game_exe)?;
        let index = load_stable_index(paths)?;
        let dir = paths
            .packs()
            .join(REFRAMEWORK_STABLE_DIR)
            .join(&index.version)
            .join(key);
        if dir.join("pack.json").is_file() && dir.join("dinput8.dll").is_file() {
            Some(dir)
        } else {
            None
        }
    }

    pub fn check(
        channel: &str,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
    ) -> Result<Option<PackUpdateCandidate>, AppError> {
        if Self::normalize_channel(channel) == "stable" {
            return Self::check_stable(paths, cancelled);
        }
        Self::check_nightly(app_version, paths, cancelled)
    }

    fn check_nightly(
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
    ) -> Result<Option<PackUpdateCandidate>, AppError> {
        let Some(resolved) = resolve_latest_nightly(paths, cancelled)? else {
            return Ok(None);
        };
        let local_dir = PackLocator::find_for_app(REFRAMEWORK_PACK_ID, app_version);
        let local_build = local_dir
            .as_deref()
            .and_then(load_nightly_meta)
            .map(|meta| meta.build)
            .unwrap_or(BUNDLED_NIGHTLY_BUILD);
        if resolved.build <= local_build {
            return Ok(None);
        }
        let current_label = local_dir
            .as_deref()
            .map(|dir| Self::local_nightly_label(dir, "1.3.0"))
            .unwrap_or_else(|| format!("nightly-{BUNDLED_NIGHTLY_BUILD:05}"));
        Ok(Some(PackUpdateCandidate {
            id: REFRAMEWORK_PACK_ID.to_string(),
            display_name: format!("REFramework {}", resolved.label),
            current_version: current_label,
            new_version: resolved.label,
            min_app_version: "2.0.0".to_string(),
            notes: resolved.notes,
            download_bytes: resolved.archive_size,
            reused_bytes: 0,
            total_bytes: resolved.archive_size,
            reused_files: 0,
            download_files: 1,
        }))
    }

    fn check_stable(
        paths: &AppPaths,
        cancelled: &AtomicBool,
    ) -> Result<Option<PackUpdateCandidate>, AppError> {
        let Some(resolved) = resolve_latest_stable(paths, cancelled)? else {
            return Ok(None);
        };
        let inv = Self::inspect_stable(paths);
        let same_version = inv
            .version
            .as_deref()
            .is_some_and(|cur| cur == resolved.version);
        let needs_newer = inv
            .version
            .as_deref()
            .is_none_or(|cur| is_newer_pack(&resolved.version, cur));
        let targets: Vec<String> = STABLE_GAME_KEYS
            .iter()
            .filter(|key| {
                !same_version
                    || !inv
                        .installed_games
                        .iter()
                        .any(|have| have.eq_ignore_ascii_case(key))
            })
            .map(|key| (*key).to_string())
            .collect();
        if !needs_newer && targets.is_empty() {
            return Ok(None);
        }
        let download_bytes: u64 = targets
            .iter()
            .map(|key| stable_asset_url(&resolved, key).1)
            .sum();
        let total_bytes: u64 = STABLE_GAME_KEYS
            .iter()
            .map(|key| stable_asset_url(&resolved, key).1)
            .sum();
        let reused_files = STABLE_GAME_KEYS.len().saturating_sub(targets.len());
        let reused_bytes = total_bytes.saturating_sub(download_bytes);
        Ok(Some(PackUpdateCandidate {
            id: REFRAMEWORK_PACK_ID.to_string(),
            display_name: format!("REFramework {} (Stable)", resolved.tag),
            current_version: inv.tag.unwrap_or_else(|| "—".to_string()),
            new_version: resolved.tag,
            min_app_version: "2.0.0".to_string(),
            notes: resolved.notes,
            download_bytes,
            reused_bytes,
            total_bytes,
            reused_files,
            download_files: targets.len(),
        }))
    }

    pub fn install(
        channel: &str,
        stable_games: Option<&[String]>,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        if Self::normalize_channel(channel) == "stable" {
            return Self::install_stable(stable_games, paths, cancelled, &mut progress);
        }
        Self::install_nightly(app_version, paths, cancelled, &mut progress)
    }

    pub fn install_nightly(
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let resolved = resolve_latest_nightly(paths, cancelled)?.ok_or_else(|| {
            AppError::new(ErrorCode::PackNotFound)
                .with("packId", REFRAMEWORK_PACK_ID)
                .with("reason", "no REFramework nightly release found")
        })?;
        let safe_version = single_segment(&resolved.pack_version)?;
        let staging = make_staging_dir(paths, "reframework-nightly", &safe_version)?;

        let outcome = stage_nightly_zip(&resolved, app_version, &staging, cancelled, progress);
        let (reused_files, reused_bytes, downloaded_files, downloaded_bytes) = match outcome {
            Ok(stats) => stats,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(error);
            }
        };

        let pack_root = paths.packs().join(REFRAMEWORK_PACK_ID);
        std::fs::create_dir_all(&pack_root).map_err(|error| io_error(&pack_root, error))?;
        let final_dir = pack_root.join(&safe_version);
        if final_dir.exists() {
            let _ = std::fs::remove_dir_all(&final_dir);
        }
        if let Err(error) = std::fs::rename(&staging, &final_dir) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(io_error(&final_dir, error));
        }
        prune_old_versions(&pack_root, &safe_version);
        invalidate_fingerprint(paths);

        Ok(PackInstallReport {
            id: REFRAMEWORK_PACK_ID.to_string(),
            version: resolved.label,
            directory: final_dir.display().to_string(),
            reused_files,
            reused_bytes,
            downloaded_files,
            downloaded_bytes,
        })
    }

    pub fn install_stable(
        requested_games: Option<&[String]>,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let resolved = resolve_latest_stable(paths, cancelled)?.ok_or_else(|| {
            AppError::new(ErrorCode::PackNotFound)
                .with("packId", REFRAMEWORK_PACK_ID)
                .with("reason", "no REFramework stable release found")
        })?;
        let inv = Self::inspect_stable(paths);
        let mut target_set = BTreeSet::new();
        if let Some(list) = requested_games {
            for item in list {
                if let Some(norm) = normalize_stable_game_key(item) {
                    target_set.insert(norm.to_string());
                }
            }
        }
        if target_set.is_empty() {
            for item in STABLE_GAME_KEYS {
                target_set.insert(item.to_string());
            }
        }
        let targets: Vec<String> = target_set.into_iter().collect();
        let safe_version = single_segment(&resolved.version)?;
        let stable_root = paths.packs().join(REFRAMEWORK_STABLE_DIR);
        let ver_dir = stable_root.join(&safe_version);
        std::fs::create_dir_all(&ver_dir).map_err(|error| io_error(&ver_dir, error))?;

        let total_est: u64 = targets
            .iter()
            .map(|key| stable_asset_url(&resolved, key).1)
            .sum();
        let mut reused_files = 0usize;
        let mut reused_bytes = 0u64;
        let mut downloaded_files = 0usize;
        let mut downloaded_bytes = 0u64;
        let mut completed = 0u64;

        for game_key in &targets {
            let dest = ver_dir.join(game_key);
            if dest.join("pack.json").is_file()
                && let Ok(meta) = std::fs::metadata(dest.join("dinput8.dll"))
                && meta.is_file()
            {
                reused_files += 1;
                reused_bytes = reused_bytes.saturating_add(meta.len());
                completed = completed.saturating_add(meta.len());
                progress(completed, total_est.max(completed));
                continue;
            }
            let (url, size, sha) = stable_asset_url(&resolved, game_key);
            let staging = make_staging_dir(
                paths,
                &format!("reframework-stable-{game_key}"),
                &safe_version,
            )?;
            let staged = stage_single_dll_zip(
                &url,
                size,
                sha.as_deref(),
                &resolved.version,
                &format!("REFramework {} ({game_key})", resolved.tag),
                &staging,
                cancelled,
                &mut |done| progress(completed.saturating_add(done), total_est.max(size)),
            );
            let dll_size = match staged {
                Ok(bytes) => bytes,
                Err(error) => {
                    let _ = std::fs::remove_dir_all(&staging);
                    return Err(error);
                }
            };
            if dest.exists() {
                let _ = std::fs::remove_dir_all(&dest);
            }
            if let Err(error) = std::fs::rename(&staging, &dest) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(io_error(&dest, error));
            }
            downloaded_files += 1;
            downloaded_bytes = downloaded_bytes.saturating_add(dll_size);
            completed = completed.saturating_add(size.max(dll_size));
        }

        let mut all_games: BTreeSet<String> = inv.installed_games.into_iter().collect();
        for key in &targets {
            all_games.insert(key.clone());
        }
        // Only record games whose payload exists inside `ver_dir`.
        let final_games: Vec<String> = all_games
            .into_iter()
            .filter(|key| ver_dir.join(key).join("dinput8.dll").is_file())
            .collect();
        let index = ReframeworkStableIndex {
            tag: resolved.tag.clone(),
            version: resolved.version.clone(),
            games: final_games,
        };
        let bytes = serde_json::to_vec_pretty(&index).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&stable_root.join(STABLE_INDEX_FILE), &bytes)?;
        prune_old_versions(&stable_root, &safe_version);
        invalidate_fingerprint(paths);

        Ok(PackInstallReport {
            id: REFRAMEWORK_PACK_ID.to_string(),
            version: resolved.tag,
            directory: ver_dir.display().to_string(),
            reused_files,
            reused_bytes,
            downloaded_files,
            downloaded_bytes,
        })
    }
}

fn load_nightly_meta(pack_dir: &Path) -> Option<ReframeworkNightlyMeta> {
    let bytes = std::fs::read(pack_dir.join(NIGHTLY_META_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn load_stable_index(paths: &AppPaths) -> Option<ReframeworkStableIndex> {
    let bytes = std::fs::read(
        paths
            .packs()
            .join(REFRAMEWORK_STABLE_DIR)
            .join(STABLE_INDEX_FILE),
    )
    .ok()?;
    serde_json::from_slice(&bytes).ok()
}
