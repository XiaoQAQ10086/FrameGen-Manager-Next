use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::paths::AppPaths;

use super::pack_download::{activate_staged_pack, single_segment};
use super::pack_index::{PackInstallReport, PackUpdateCandidate};
use super::pack_inventory::AssetFileEntry;
use super::pack_locator::PackLocator;
use super::reframework_github::resolve_latest_nightly;
use super::reframework_stage::{make_staging_dir, stage_nightly_zip};

pub const REFRAMEWORK_PACK_ID: &str = "reframework";
pub const REFRAMEWORK_STABLE_DIR: &str = "reframework-stable";
pub const BUNDLED_NIGHTLY_BUILD: u64 = 1481;
pub(super) const NIGHTLY_META_FILE: &str = "release-meta.json";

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
        if let Some(build) = fallback_version
            .strip_prefix("1.4.")
            .and_then(|rest| rest.parse::<u64>().ok())
        {
            return format!("nightly-{build:05}");
        }
        if fallback_version == "1.3.0" {
            return format!("nightly-{BUNDLED_NIGHTLY_BUILD:05}");
        }
        fallback_version.to_string()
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
        let fallback_ver = format!("1.4.{BUNDLED_NIGHTLY_BUILD}");
        let current_label = local_dir
            .as_deref()
            .map(|dir| Self::local_nightly_label(dir, &fallback_ver))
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

        let final_dir =
            activate_staged_pack(paths, REFRAMEWORK_PACK_ID, &staging, &safe_version, 1)?;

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
}

fn load_nightly_meta(pack_dir: &Path) -> Option<ReframeworkNightlyMeta> {
    let bytes = std::fs::read(pack_dir.join(NIGHTLY_META_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}
