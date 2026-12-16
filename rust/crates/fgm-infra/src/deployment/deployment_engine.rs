use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest, DeploymentManifestState};
use fgm_domain::error::{AppError, ErrorCode};

use crate::fs::AtomicFile;

use super::backup_store::BackupStore;
use super::deployment_file::DeploymentFile;
use super::deployment_progress::DeploymentProgress;
use super::deployment_report::DeploymentReport;
use super::deployment_support::{
    acquire_target_lock, backup_relative_path, clear_readonly, ensure_sources_match, hash_file,
    io_error, now_unix_ms, transient_backup_relative, validate_target_directory,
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
        let mut files_backed_up = 0;

        for (file, target) in &planned {
            let record = prepare_record(
                &store,
                &backup_directory,
                &previous_by_path,
                file,
                target,
                &mut files_backed_up,
            )?;
            records.push(record);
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

        let mut warnings = Vec::new();
        let mut stale_proxy_removed = false;
        for record in &previous_files {
            if !record.role.eq_ignore_ascii_case("proxy")
                || planned_keys.contains(&record.relative_path.to_ascii_lowercase())
            {
                continue;
            }
            match remove_stale(&store, &backup_directory, target_directory, record)? {
                StaleOutcome::Removed | StaleOutcome::Restored => stale_proxy_removed = true,
                StaleOutcome::Conflict => warnings.push(format!(
                    "{}: stale proxy was modified and was left in place",
                    record.relative_path
                )),
                StaleOutcome::Missing => {}
            }
        }

        manifest.state = DeploymentManifestState::Writing;
        store.save_manifest(&manifest)?;

        if let Some(progress) = progress {
            progress.start(planned.len());
        }
        let mut applied = Vec::new();
        let write_result = write_files(&planned, cancelled, progress, family, &mut applied);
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
            if complete
                && !stale_proxy_removed
                && let Some(previous) = previous_snapshot.as_ref()
            {
                // A complete rollback put the old files back; keep the old
                // manifest so the next attempt compares against what is
                // actually deployed instead of the version that failed.
                let _ = store.save_manifest(previous);
            } else {
                manifest.state = if complete && !stale_proxy_removed {
                    DeploymentManifestState::RolledBack
                } else {
                    DeploymentManifestState::Partial
                };
                let _ = store.save_manifest(&manifest);
            }
            return Err(error.with("rollback", if complete { "complete" } else { "partial" }));
        }

        for record in &previous_files {
            let key = record.relative_path.to_ascii_lowercase();
            if planned_keys.contains(&key) || record.role.eq_ignore_ascii_case("proxy") {
                continue;
            }
            match remove_stale(&store, &backup_directory, target_directory, record) {
                Ok(StaleOutcome::Conflict) => warnings.push(format!(
                    "{}: stale file was modified and was left in place",
                    record.relative_path
                )),
                Ok(_) => {}
                Err(error) => warnings.push(format!(
                    "{}: stale file cleanup failed ({})",
                    record.relative_path,
                    first_reason(&error)
                )),
            }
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
            if complete
                && !stale_proxy_removed
                && let Some(previous) = previous_snapshot.as_ref()
            {
                let _ = store.save_manifest(previous);
            } else {
                manifest.state = if complete && !stale_proxy_removed {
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

fn plan_files(
    files: &[DeploymentFile],
    target_directory: &Path,
) -> Result<Vec<(DeploymentFile, PathBuf)>, AppError> {
    let mut planned = Vec::with_capacity(files.len());
    let mut seen = HashSet::new();

    for file in files {
        let key = file.relative_path.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("path", file.relative_path.clone())
                .with("reason", "duplicate deployment target"));
        }

        let target = crate::paths::TargetPath::combine(target_directory, &file.relative_path)?;
        planned.push((file.clone(), target));
    }

    Ok(planned)
}

fn prepare_record(
    store: &BackupStore,
    backup_directory: &Path,
    previous: &HashMap<String, DeployedFileRecord>,
    file: &DeploymentFile,
    target: &Path,
    files_backed_up: &mut usize,
) -> Result<DeployedFileRecord, AppError> {
    if target.exists() && !target.is_file() {
        return Err(AppError::new(ErrorCode::Conflict)
            .with("path", target.display().to_string())
            .with("reason", "deployment target is a directory"));
    }

    let mut record = DeployedFileRecord {
        relative_path: file.relative_path.clone(),
        sha256: file.sha256.clone(),
        size: file.size,
        existed_before: false,
        backup_relative_path: None,
        role: file.role.clone(),
        last_write_time_utc_ticks: None,
    };

    if !target.is_file() {
        return Ok(record);
    }

    let current = hash_file(target)?;
    let previous_record = previous.get(&file.relative_path.to_ascii_lowercase());
    let reusable = previous_record
        .and_then(|old| old.backup_relative_path.clone())
        .filter(|relative| {
            store
                .backup_file_path(backup_directory, relative)
                .is_ok_and(|path| path.is_file())
        });

    if current.eq_ignore_ascii_case(&file.sha256) {
        match previous_record {
            Some(old) if old.existed_before => {
                if let Some(relative) = reusable {
                    record.existed_before = true;
                    record.backup_relative_path = Some(relative);
                }
            }
            Some(_) => {}
            None => {
                // The file was already on disk with the exact payload but no
                // deployment owns it yet. Keep a copy so uninstall restores it
                // instead of deleting a file the user already had.
                record.existed_before = true;
                let relative = backup_relative_path(&file.relative_path);
                store.store_file(backup_directory, &relative, target)?;
                *files_backed_up += 1;
                record.backup_relative_path = Some(relative);
            }
        }
        return Ok(record);
    }

    // The file on disk is the previous pack version, or an app-created config
    // (such as ReShade.ini) that the game mutated at runtime. Keep a rollback
    // copy outside the manifest and inherit any original backup instead of
    // turning an app-created config into a permanent user backup.
    let owned_runtime_config = previous_record.is_some_and(|old| {
        !old.existed_before
            && old.role.eq_ignore_ascii_case("config")
            && file.role.eq_ignore_ascii_case("config")
    });
    if owned_runtime_config
        || previous_record.is_some_and(|old| current.eq_ignore_ascii_case(&old.sha256))
    {
        if let Some(old) = previous_record
            && old.existed_before
            && let Some(relative) = reusable
        {
            record.existed_before = true;
            record.backup_relative_path = Some(relative);
        }
        let transient = transient_backup_relative(&file.relative_path);
        store.store_file(backup_directory, &transient, target)?;
        return Ok(record);
    }

    record.existed_before = true;
    record.backup_relative_path = Some(if let Some(relative) = reusable {
        relative
    } else {
        let relative = backup_relative_path(&file.relative_path);
        store.store_file(backup_directory, &relative, target)?;
        *files_backed_up += 1;
        relative
    });
    Ok(record)
}

fn write_files(
    planned: &[(DeploymentFile, PathBuf)],
    cancelled: &AtomicBool,
    progress: Option<&dyn DeploymentProgress>,
    family: &str,
    applied: &mut Vec<usize>,
) -> Result<(), AppError> {
    for (index, (file, target)) in planned.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(cancelled_error(family));
        }

        if target.is_file()
            && hash_file(target).is_ok_and(|hash| hash.eq_ignore_ascii_case(&file.sha256))
        {
            if let Some(progress) = progress {
                progress.advance();
            }
            continue;
        }

        if target.is_file() {
            clear_readonly(target)?;
        }
        if let Some(source) = &file.source {
            AtomicFile::copy(source, target)?;
        } else if let Some(content) = &file.content {
            AtomicFile::write(target, content)?;
        } else {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("path", file.relative_path.clone())
                .with("reason", "deployment file has no source or content"));
        }
        applied.push(index);
        let actual = hash_file(target)?;
        if !actual.eq_ignore_ascii_case(&file.sha256) {
            return Err(AppError::new(ErrorCode::PackHashMismatch)
                .with("path", target.display().to_string())
                .with("reason", "deployed file hash does not match the plan"));
        }
        if let Some(progress) = progress {
            progress.advance();
        }
    }
    Ok(())
}

enum StaleOutcome {
    Removed,
    Restored,
    Missing,
    Conflict,
}

fn remove_stale(
    store: &BackupStore,
    backup_directory: &Path,
    target_directory: &Path,
    record: &DeployedFileRecord,
) -> Result<StaleOutcome, AppError> {
    let target = crate::paths::TargetPath::combine(target_directory, &record.relative_path)?;
    if !target.is_file() {
        return Ok(if target.exists() {
            StaleOutcome::Conflict
        } else {
            StaleOutcome::Missing
        });
    }

    let current = hash_file(&target)?;
    if !current.eq_ignore_ascii_case(&record.sha256) {
        return Ok(StaleOutcome::Conflict);
    }

    if record.existed_before {
        let Some(relative) = record.backup_relative_path.as_deref() else {
            return Ok(StaleOutcome::Conflict);
        };
        if !store
            .backup_file_path(backup_directory, relative)?
            .is_file()
        {
            return Ok(StaleOutcome::Conflict);
        }
        clear_readonly(&target)?;
        store.restore_file(backup_directory, relative, &target)?;
        return Ok(StaleOutcome::Restored);
    }

    clear_readonly(&target)?;
    std::fs::remove_file(&target).map_err(|error| io_error(&target, error))?;
    Ok(StaleOutcome::Removed)
}

fn first_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("operation failed", |(_, value)| value.as_str())
}

fn cancelled_error(family: &str) -> AppError {
    AppError::new(ErrorCode::OperationCancelled).with("family", family)
}
