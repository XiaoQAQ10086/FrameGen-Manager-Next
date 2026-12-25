use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::fs::AtomicFile;
use crate::paths::AppPaths;

use super::pack_download::{io_error, prune_old_versions, single_segment};
use super::pack_index::{PackInstallReport, PackUpdateCandidate};
use super::pack_inventory::AssetFileEntry;
use super::pack_version::is_newer_pack;
use super::reframework_github::{
    STABLE_GAME_KEYS, matched_stable_games, normalize_stable_game_key, resolve_latest_stable,
    stable_asset_url, stable_game_key_for_exe,
};
use super::reframework_release::{
    REFRAMEWORK_PACK_ID, REFRAMEWORK_STABLE_DIR, ReframeworkReleaseService, ReframeworkStableIndex,
    ReframeworkStableInventory,
};
use super::reframework_stage::{make_staging_dir, stage_single_dll_zip};

const STABLE_INDEX_FILE: &str = "current.json";

impl ReframeworkReleaseService {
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

    pub(super) fn check_stable(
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
        if !needs_newer && !same_version {
            return Ok(None);
        }
        let targets: Vec<String> = if needs_newer {
            STABLE_GAME_KEYS
                .iter()
                .map(|key| (*key).to_string())
                .collect()
        } else {
            let desired: Vec<&str> = if inv.installed_games.is_empty() {
                STABLE_GAME_KEYS.to_vec()
            } else {
                inv.matched_games.iter().map(String::as_str).collect()
            };
            desired
                .into_iter()
                .filter(|key| {
                    !inv.installed_games
                        .iter()
                        .any(|have| have.eq_ignore_ascii_case(key))
                })
                .map(str::to_string)
                .collect()
        };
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
