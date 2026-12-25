use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::deployment::DeployedFileRecord;
use fgm_domain::error::{AppError, ErrorCode};

use crate::fs::AtomicFile;

use super::backup_store::BackupStore;
use super::deployment_file::DeploymentFile;
use super::deployment_progress::DeploymentProgress;
use super::deployment_support::{
    backup_relative_path, clear_readonly, hash_file, io_error, transient_backup_relative,
};

pub(super) enum StaleOutcome {
    Removed,
    Restored,
    Missing,
    Conflict,
}

pub(super) fn plan_files(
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

pub(super) fn prepare_record(
    store: &BackupStore,
    backup_directory: &Path,
    previous: &HashMap<String, DeployedFileRecord>,
    file: &DeploymentFile,
    target: &Path,
    files_backed_up: &mut usize,
) -> Result<(DeployedFileRecord, bool), AppError> {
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
        return Ok((record, false));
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
                record.existed_before = true;
                let relative = backup_relative_path(&file.relative_path);
                store.store_file(backup_directory, &relative, target)?;
                *files_backed_up += 1;
                record.backup_relative_path = Some(relative);
            }
        }
        return Ok((record, true));
    }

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
        return Ok((record, false));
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
    Ok((record, false))
}

pub(super) fn write_files(
    planned: &[(DeploymentFile, PathBuf)],
    already_matches: &[bool],
    cancelled: &AtomicBool,
    progress: Option<&dyn DeploymentProgress>,
    family: &str,
    applied: &mut Vec<usize>,
) -> Result<(), AppError> {
    for (index, (file, target)) in planned.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(cancelled_error(family));
        }

        if already_matches.get(index).copied().unwrap_or(false) {
            if let Some(progress) = progress {
                progress.advance();
            }
            continue;
        }

        if target.is_file() {
            clear_readonly(target)?;
        }
        let actual = if let Some(source) = &file.source {
            let digest = AtomicFile::copy_and_hash(source, target)?;
            applied.push(index);
            digest
        } else if let Some(content) = &file.content {
            AtomicFile::write(target, content)?;
            applied.push(index);
            crate::hashing::sha256_hex(content)
        } else {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("path", file.relative_path.clone())
                .with("reason", "deployment file has no source or content"));
        };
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

pub(super) fn remove_stale(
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

pub(super) fn first_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("operation failed", |(_, value)| value.as_str())
}

pub(super) fn cancelled_error(family: &str) -> AppError {
    AppError::new(ErrorCode::OperationCancelled).with("family", family)
}
