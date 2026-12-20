use std::path::{Path, PathBuf};

use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest, DeploymentManifestState};
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::AssetPack;
use serde::Serialize;

use crate::deployment::{BackupStore, invalidate_fingerprint};
use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::packs::{FLUXMOTION_PACK_ID, PackLocator, is_newer_pack};
use crate::paths::{AppPaths, TargetPath};
use crate::process::GameProcessProbe;

use super::smooth_motion_components::SmoothMotionComponents;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FluxMotionSyncItem {
    pub target_directory: String,
    pub status: String,
    pub old_version: String,
    pub new_version: String,
    pub updated_files: usize,
    pub preserved_config: bool,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FluxMotionSyncReport {
    pub pack_version: String,
    pub items: Vec<FluxMotionSyncItem>,
}

/// Incrementally updates deployed FluxMotion game directories to the latest
/// cached engine version while strictly preserving existing `fluxmotion.ini`.
pub struct FluxMotionSync;

impl FluxMotionSync {
    pub fn sync(
        paths: &AppPaths,
        target_filter: Option<&Path>,
    ) -> Result<FluxMotionSyncReport, AppError> {
        let pack_dir = PackLocator::find(FLUXMOTION_PACK_ID).ok_or_else(|| {
            AppError::new(ErrorCode::PackNotFound).with("packId", FLUXMOTION_PACK_ID)
        })?;
        let pack = PackJson::load(&pack_dir.join("pack.json"))?;
        Self::sync_from(&pack_dir, &pack, paths, target_filter)
    }

    pub fn sync_from(
        pack_dir: &Path,
        pack: &AssetPack,
        paths: &AppPaths,
        target_filter: Option<&Path>,
    ) -> Result<FluxMotionSyncReport, AppError> {
        let mut report = FluxMotionSyncReport {
            pack_version: pack.version.clone(),
            items: Vec::new(),
        };
        let family_dir = paths.backups().join(SmoothMotionComponents::FAMILY);
        let Ok(entries) = std::fs::read_dir(&family_dir) else {
            return Ok(report);
        };
        let store = BackupStore::new(paths.backups());
        let filter_key = target_filter.map(normalize_path_key);
        let mut any_updated = false;

        for entry in entries.flatten() {
            let manifest_path = entry.path().join("manifest.json");
            let Ok(bytes) = std::fs::read(&manifest_path) else {
                continue;
            };
            let Ok(mut manifest) = serde_json::from_slice::<DeploymentManifest>(&bytes) else {
                continue;
            };
            if !manifest.pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID) {
                continue;
            }
            if !matches!(
                manifest.state,
                DeploymentManifestState::Installed | DeploymentManifestState::Partial
            ) {
                continue;
            }
            let Ok(target) = std::path::absolute(Path::new(&manifest.target_directory)) else {
                continue;
            };
            if let Some(ref key) = filter_key
                && normalize_path_key(&target) != *key
            {
                continue;
            }
            let old_version = manifest.pack_version.clone();
            if !old_version.is_empty() && !is_newer_pack(&pack.version, &old_version) {
                if filter_key.is_some() {
                    report.items.push(FluxMotionSyncItem {
                        target_directory: target.display().to_string(),
                        status: "upToDate".to_string(),
                        old_version,
                        new_version: pack.version.clone(),
                        updated_files: 0,
                        preserved_config: true,
                        reason: String::new(),
                    });
                }
                continue;
            }

            let item = sync_one(&target, &mut manifest, pack_dir, pack, &store, paths);
            if item.status == "updated" {
                any_updated = true;
            }
            report.items.push(item);
        }

        if any_updated {
            invalidate_fingerprint(paths);
        }
        Ok(report)
    }
}

fn sync_one(
    target: &Path,
    manifest: &mut DeploymentManifest,
    pack_dir: &Path,
    pack: &AssetPack,
    store: &BackupStore,
    paths: &AppPaths,
) -> FluxMotionSyncItem {
    let old_version = manifest.pack_version.clone();
    let new_version = pack.version.clone();
    if !target.is_dir() {
        return FluxMotionSyncItem {
            target_directory: target.display().to_string(),
            status: "skipped".to_string(),
            old_version,
            new_version,
            updated_files: 0,
            preserved_config: true,
            reason: "target directory is unreachable".to_string(),
        };
    }
    if GameProcessProbe::is_directory_running(target) {
        return FluxMotionSyncItem {
            target_directory: target.display().to_string(),
            status: "skipped".to_string(),
            old_version,
            new_version,
            updated_files: 0,
            preserved_config: true,
            reason: "the game is still running".to_string(),
        };
    }

    let proxy_slot = manifest
        .options
        .get("proxySlot")
        .cloned()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "version.dll".to_string());

    let mut updated_files = 0_usize;
    for file in pack.files.iter().flatten() {
        if file.proxy_slot && !file.target.eq_ignore_ascii_case(&proxy_slot) {
            continue;
        }
        let Some(expected_hash) = file.sha256.as_deref() else {
            continue;
        };
        let Ok(source) = TargetPath::combine(pack_dir, &file.source) else {
            continue;
        };
        let Ok(dest) = TargetPath::combine(target, &file.target) else {
            continue;
        };
        let already_matches = dest.is_file()
            && FileHasher::sha256_file(&dest)
                .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected_hash));
        if !already_matches {
            let bytes = match std::fs::read(&source) {
                Ok(bytes) => bytes,
                Err(error) => {
                    return failed_item(target, old_version, new_version, error.to_string());
                }
            };
            if let Err(error) = AtomicFile::write(&dest, &bytes) {
                return failed_item(
                    target,
                    old_version,
                    new_version,
                    format!("{:?}", error.code),
                );
            }
            updated_files += 1;
        }
        let size = file.size.unwrap_or(0);
        update_manifest_record(manifest, &file.target, expected_hash, size, &file.role);
    }

    // Strictly preserve existing user fluxmotion.ini; only create when missing.
    let ini_path = target.join("fluxmotion.ini");
    let preserved_config = if ini_path.is_file() {
        true
    } else if let Some(ini) = &pack.ini
        && let Ok(template) = TargetPath::combine(pack_dir, &ini.template)
        && let Ok(bytes) = std::fs::read(&template)
    {
        if AtomicFile::write(&ini_path, &bytes).is_ok() {
            updated_files += 1;
            let hash = crate::hashing::sha256_hex(&bytes);
            update_manifest_record(manifest, &ini.target, &hash, bytes.len() as i64, "config");
        }
        false
    } else {
        true
    };

    manifest.pack_version = new_version.clone();
    manifest.state = DeploymentManifestState::Installed;
    if let Err(error) = store.save_manifest(manifest) {
        return failed_item(
            target,
            old_version,
            new_version,
            format!("{:?}", error.code),
        );
    }

    // Clear any pre-2.6.13 NVIDIA DRS Smooth Motion override for this FluxMotion game.
    let sm_store = super::SmProfileStore::new(paths.backups().join("sm-profiles"));
    if let Ok(Some(record)) = sm_store.load(target) {
        let exe = Path::new(&record.exe_path);
        let _ = super::SmoothMotionService::restore(&record.game, exe, paths.root());
    }

    FluxMotionSyncItem {
        target_directory: target.display().to_string(),
        status: "updated".to_string(),
        old_version,
        new_version,
        updated_files,
        preserved_config,
        reason: String::new(),
    }
}

fn update_manifest_record(
    manifest: &mut DeploymentManifest,
    relative_path: &str,
    sha256: &str,
    size: i64,
    role: &str,
) {
    let normalized = relative_path.replace('\\', "/");
    if let Some(existing) = manifest.files.iter_mut().find(|item| {
        item.relative_path
            .replace('\\', "/")
            .eq_ignore_ascii_case(&normalized)
    }) {
        existing.sha256 = sha256.to_ascii_lowercase();
        existing.size = size;
    } else {
        manifest.files.push(DeployedFileRecord {
            relative_path: normalized,
            sha256: sha256.to_ascii_lowercase(),
            size,
            existed_before: false,
            backup_relative_path: None,
            role: role.to_string(),
            last_write_time_utc_ticks: None,
        });
    }
}

fn failed_item(
    target: &Path,
    old_version: String,
    new_version: String,
    reason: String,
) -> FluxMotionSyncItem {
    FluxMotionSyncItem {
        target_directory: target.display().to_string(),
        status: "failed".to_string(),
        old_version,
        new_version,
        updated_files: 0,
        preserved_config: true,
        reason,
    }
}

fn normalize_path_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| PathBuf::from(path))
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}
