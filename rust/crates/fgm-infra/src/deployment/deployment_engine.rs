use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest, DeploymentManifestState};
use fgm_domain::error::{AppError, ErrorCode};

use super::backup_store::BackupStore;
use super::deployment_file::DeploymentFile;
use super::deployment_progress::DeploymentProgress;
use super::deployment_report::DeploymentReport;
use super::deployment_support::{
    acquire_target_lock, ensure_sources_match, io_error, now_unix_ms, validate_target_directory,
};
use super::deployment_write::{
    StaleOutcome, cancelled_error, first_reason, plan_files, prepare_record, remove_stale,
    write_files,
};

/// Copies planned files into a target directory with backups, manifest state
/// transitions and rollback on failure.
pub struct DeploymentEngine;

impl DeploymentEngine {
    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        files: &[DeploymentFile],
        target_directory: &Path,
        family: &str,
        pack_id: &str,
        pack_version: &str,
        options: &BTreeMap<String, String>,
        owned_directories: &[String],
        game_exe: Option<&Path>,
        backups_root: &Path,
        lock_directory: &Path,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
    ) -> Result<DeploymentReport, AppError> {
        validate_target_directory(target_directory)?;
        if let Some(executable) = game_exe
            && crate::process::GameProcessProbe::is_running(executable)
        {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", executable.display().to_string())
                .with("reason", "the game is still running"));
        }
        let _lock = acquire_target_lock(lock_directory, family, target_directory)?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(cancelled_error(family));
        }

        let store = BackupStore::new(backups_root.to_path_buf());
        let previous = store.load_manifest(family, target_directory)?;
        let previous_snapshot = previous.clone();
        let previous_by_path: HashMap<String, DeployedFileRecord> = previous
            .as_ref()
            .map(|manifest| {
                manifest
                    .files
                    .iter()
                    .map(|record| (record.relative_path.to_ascii_lowercase(), record.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let previous_files = previous
            .as_ref()
            .map(|manifest| manifest.files.clone())
            .unwrap_or_default();

        let planned = plan_files(files, target_directory)?;
        ensure_sources_match(&planned)?;
        let planned_keys: HashSet<String> = planned
            .iter()
            .map(|(file, _)| file.relative_path.to_ascii_lowercase())
            .collect();

        let backup_directory = store.directory(family, target_directory)?;
        std::fs::create_dir_all(&backup_directory)
            .map_err(|error| io_error(&backup_directory, error))?;
        // A previous run may have crashed while holding rollback copies.
        let _ = std::fs::remove_dir_all(backup_directory.join("previous"));

        let mut records = Vec::with_capacity(planned.len());
        let mut already_matches = Vec::with_capacity(planned.len());
        let mut files_backed_up = 0;

        for (file, target) in &planned {
            let (record, matched) = prepare_record(
                &store,
                &backup_directory,
                &previous_by_path,
                file,
                target,
                &mut files_backed_up,
            )?;
            records.push(record);
            already_matches.push(matched);
        }

        let mut manifest = previous.unwrap_or_else(DeploymentManifest::default);
        manifest.schema_version = 1;
        manifest.family_id = family.to_string();
        manifest.pack_id = pack_id.to_string();
        manifest.pack_version = pack_version.to_string();
        manifest.target_directory = target_directory.display().to_string();
        manifest.created_unix_ms = if manifest.created_unix_ms == 0 {
            now_unix_ms()
        } else {
            manifest.created_unix_ms
        };
        manifest.state = DeploymentManifestState::BackingUp;
        manifest.files = records.clone();
        manifest.owned_directories = owned_directories.to_vec();
        manifest.options = options.clone();
        store.save_manifest(&manifest)?;

        manifest.state = DeploymentManifestState::Writing;
        store.save_manifest(&manifest)?;

        if let Some(progress) = progress {
            progress.start(planned.len());
        }
        let mut applied = Vec::new();
        let write_result = write_files(
            &planned,
            &already_matches,
            cancelled,
            progress,
            family,
            &mut applied,
        );
        if let Err(error) = write_result {
            let complete = super::deployment_rollback::rollback(
                &planned,
                &records,
                &applied,
                &store,
                &backup_directory,
                target_directory,
            );
            let _ = std::fs::remove_dir_all(backup_directory.join("previous"));
            if complete && let Some(previous) = previous_snapshot.as_ref() {
                // A complete rollback put the old files back; keep the old
                // manifest so the next attempt compares against what is
                // actually deployed instead of the version that failed.
                let _ = store.save_manifest(previous);
            } else {
                manifest.state = if complete {
                    DeploymentManifestState::RolledBack
                } else {
                    DeploymentManifestState::Partial
                };
                let _ = store.save_manifest(&manifest);
            }
            return Err(error.with("rollback", if complete { "complete" } else { "partial" }));
        }

        // Remove stale files (both previous proxies and non-proxy files) ONLY
        // after `write_files` succeeds, so a write failure or cancel rolls back
        // cleanly without stranding removed proxies. Keep any conflicting or
        // failed stale record in `manifest.files` so backup metadata is never lost.
        let mut warnings = Vec::new();
        let mut retained_stale = Vec::new();
        for record in &previous_files {
            let key = record.relative_path.to_ascii_lowercase();
            if planned_keys.contains(&key) {
                continue;
            }
            let is_proxy = record.role.eq_ignore_ascii_case("proxy");
            match remove_stale(&store, &backup_directory, target_directory, record) {
                Ok(StaleOutcome::Conflict) => {
                    let kind = if is_proxy {
                        "stale proxy"
                    } else {
                        "stale file"
                    };
                    warnings.push(format!(
                        "{}: {kind} was modified and was left in place",
                        record.relative_path
                    ));
                    retained_stale.push(record.clone());
                }
                Ok(_) => {}
                Err(error) => {
                    let kind = if is_proxy {
                        "stale proxy"
                    } else {
                        "stale file"
                    };
                    warnings.push(format!(
                        "{}: {kind} cleanup failed ({})",
                        record.relative_path,
                        first_reason(&error)
                    ));
                    retained_stale.push(record.clone());
                }
            }
        }
        if !retained_stale.is_empty() {
            manifest.files.extend(retained_stale);
        }

        let state = if warnings.is_empty() {
            DeploymentManifestState::Installed
        } else {
            DeploymentManifestState::Partial
        };
        manifest.state = state;
        if let Err(error) = store.save_manifest(&manifest) {
            let complete = super::deployment_rollback::rollback(
                &planned,
                &records,
                &applied,
                &store,
                &backup_directory,
                target_directory,
            );
            let _ = std::fs::remove_dir_all(backup_directory.join("previous"));
            if complete && let Some(previous) = previous_snapshot.as_ref() {
                let _ = store.save_manifest(previous);
            } else {
                manifest.state = if complete {
                    DeploymentManifestState::RolledBack
                } else {
                    DeploymentManifestState::Partial
                };
                let _ = store.save_manifest(&manifest);
            }
            return Err(error.with("rollback", if complete { "complete" } else { "partial" }));
        }

        let _ = std::fs::remove_dir_all(backup_directory.join("previous"));

        Ok(DeploymentReport {
            state,
            files_written: planned.len(),
            files_backed_up,
            warnings,
        })
    }
}
