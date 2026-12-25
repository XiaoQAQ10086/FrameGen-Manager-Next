use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::AssetPack;

use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::pack_json::PackJson;
use crate::paths::{AppPaths, TargetPath};

use super::pack_download::{fetch_index, io_error, prune_old_versions, single_segment};
use super::pack_index::{
    PackAppUpgradeRequired, PackCheckReport, PackIndex, PackIndexEntry, PackInstallReport,
    PackUpdateCandidate,
};
use super::pack_locator::PackLocator;
use super::pack_update_stage::stage_and_validate;
use super::pack_version::{app_satisfies_min, is_newer_pack};

/// Checks and applies online incremental asset-pack updates with strict
/// `minAppVersion`, `schemaVersion`, SHA-256 and trust-boundary enforcement.
pub struct PackUpdateService;

impl PackUpdateService {
    pub fn check(
        urls: &[String],
        app_version: &str,
        cancelled: &AtomicBool,
    ) -> Result<PackCheckReport, AppError> {
        let index = fetch_index(urls, cancelled)?;
        Ok(Self::evaluate_index(&index, app_version, None))
    }

    pub fn evaluate_index(
        index: &PackIndex,
        app_version: &str,
        roots_override: Option<&[PathBuf]>,
    ) -> PackCheckReport {
        let mut report = PackCheckReport::default();
        if index.schema_version != 1 {
            return report;
        }
        let roots = roots_override
            .map(<[PathBuf]>::to_vec)
            .unwrap_or_else(PackLocator::roots);

        for entry in &index.packs {
            let local_dir = PackLocator::find_in_for_app(&roots, &entry.id, app_version);
            let local_pack = local_dir
                .as_deref()
                .and_then(|dir| PackJson::load(&dir.join("pack.json")).ok());
            let current_version = local_pack
                .as_ref()
                .map(|pack| pack.version.clone())
                .unwrap_or_default();

            if !current_version.is_empty() && !is_newer_pack(&entry.version, &current_version) {
                continue;
            }
            let display_name = if entry.display_name.is_empty() {
                entry.id.clone()
            } else {
                entry.display_name.clone()
            };

            if let Some(reason) = compatibility_block_reason(entry, app_version) {
                report.requires_app_update.push(PackAppUpgradeRequired {
                    id: entry.id.clone(),
                    display_name,
                    current_version,
                    new_version: entry.version.clone(),
                    min_app_version: entry.min_app_version.clone(),
                    notes: entry.notes.clone(),
                    reason,
                });
                continue;
            }

            if entry.files.is_empty() && entry.archive.is_none() {
                continue;
            }
            let (reused_files, reused_bytes, download_files, download_bytes, total_bytes) =
                estimate_delta(entry, local_pack.as_ref());
            report.updates.push(PackUpdateCandidate {
                id: entry.id.clone(),
                display_name,
                current_version,
                new_version: entry.version.clone(),
                min_app_version: entry.min_app_version.clone(),
                notes: entry.notes.clone(),
                download_bytes,
                reused_bytes,
                total_bytes,
                reused_files,
                download_files,
            });
        }
        report
    }

    pub fn install(
        urls: &[String],
        pack_id: &str,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let index = fetch_index(urls, cancelled)?;
        let entry = index
            .packs
            .iter()
            .find(|item| item.id.eq_ignore_ascii_case(pack_id))
            .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("packId", pack_id))?;

        Self::install_entry(entry, app_version, paths, None, cancelled, &mut progress)
    }

    pub fn install_entry(
        entry: &PackIndexEntry,
        app_version: &str,
        paths: &AppPaths,
        roots_override: Option<&[PathBuf]>,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        if let Some(reason) = compatibility_block_reason(entry, app_version) {
            return Err(AppError::new(ErrorCode::PackInvalid)
                .with("packId", entry.id.clone())
                .with("minAppVersion", entry.min_app_version.clone())
                .with("reason", reason));
        }
        let safe_id = single_segment(&entry.id)?;
        let safe_version = single_segment(&entry.version)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let staging = paths
            .cache()
            .join("pack-staging")
            .join(format!("{safe_id}-{safe_version}-{stamp}"));
        std::fs::create_dir_all(&staging).map_err(|error| io_error(&staging, error))?;

        let result = stage_and_validate(
            entry,
            app_version,
            &staging,
            roots_override,
            cancelled,
            progress,
        );
        let (reused_files, reused_bytes, downloaded_files, downloaded_bytes) = match result {
            Ok(stats) => stats,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(error);
            }
        };

        let pack_root = paths.packs().join(&safe_id);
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
            id: entry.id.clone(),
            version: entry.version.clone(),
            directory: final_dir.display().to_string(),
            reused_files,
            reused_bytes,
            downloaded_files,
            downloaded_bytes,
        })
    }
}

fn compatibility_block_reason(entry: &PackIndexEntry, app_version: &str) -> Option<String> {
    if entry.schema_version != 1 {
        return Some(format!(
            "unsupported pack schema version {} (app requires schema 1)",
            entry.schema_version
        ));
    }
    if !app_satisfies_min(&entry.min_app_version, app_version) {
        return Some(format!(
            "requires app version {} or newer (current {})",
            entry.min_app_version, app_version
        ));
    }
    if entry.requires_installer {
        return Some("remote packs cannot execute installers; update the app instead".to_string());
    }
    None
}

fn estimate_delta(
    entry: &PackIndexEntry,
    local: Option<&AssetPack>,
) -> (usize, u64, usize, u64, u64) {
    if !entry.files.is_empty() {
        let local_hashes = local_hash_set(local);
        let mut reused_files = 0usize;
        let mut reused_bytes = 0u64;
        let mut download_files = 0usize;
        let mut download_bytes = 0u64;
        for file in &entry.files {
            if local_hashes.contains(&file.sha256.to_ascii_lowercase()) {
                reused_files += 1;
                reused_bytes = reused_bytes.saturating_add(file.size);
            } else {
                download_files += 1;
                download_bytes = download_bytes.saturating_add(file.size);
            }
        }
        return (
            reused_files,
            reused_bytes,
            download_files,
            download_bytes,
            reused_bytes.saturating_add(download_bytes),
        );
    }
    let size = entry.archive.as_ref().map_or(0, |archive| archive.size);
    (0, 0, usize::from(size > 0), size, size)
}

fn local_hash_set(local: Option<&AssetPack>) -> HashSet<String> {
    let mut set = HashSet::new();
    let Some(pack) = local else {
        return set;
    };
    for file in pack.files.iter().flatten() {
        if let Some(hash) = &file.sha256 {
            set.insert(hash.to_ascii_lowercase());
        }
    }
    if let Some(ini) = &pack.ini
        && let Some(hash) = &ini.template_sha256
    {
        set.insert(hash.to_ascii_lowercase());
    }
    set
}

pub(super) fn local_file_map(
    pack_id: &str,
    app_version: &str,
    roots_override: Option<&[PathBuf]>,
) -> HashMap<String, PathBuf> {
    let roots = roots_override
        .map(<[PathBuf]>::to_vec)
        .unwrap_or_else(PackLocator::roots);
    let mut map = HashMap::new();
    let Some(dir) = PackLocator::find_in_for_app(&roots, pack_id, app_version) else {
        return map;
    };
    let Ok(pack) = PackJson::load(&dir.join("pack.json")) else {
        return map;
    };
    for file in pack.files.iter().flatten() {
        if let Some(hash) = &file.sha256
            && let Ok(path) = TargetPath::combine(&dir, &file.source)
            && path.is_file()
        {
            map.insert(hash.to_ascii_lowercase(), path);
        }
    }
    if let Some(ini) = &pack.ini
        && let Some(hash) = &ini.template_sha256
        && let Ok(path) = TargetPath::combine(&dir, &ini.template)
        && path.is_file()
    {
        map.insert(hash.to_ascii_lowercase(), path);
    }
    map
}
