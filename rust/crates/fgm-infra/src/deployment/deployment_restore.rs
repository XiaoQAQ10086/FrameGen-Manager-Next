use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use fgm_domain::deployment::DeploymentManifestState;
use fgm_domain::error::{AppError, ErrorCode};

use super::backup_store::BackupStore;
use super::deployment_support::{
    acquire_target_lock, clear_readonly, clear_readonly_tree, hash_file, io_error,
    prune_empty_directories, validate_target_directory,
};
use super::restore_report::RestoreReport;

/// Controls restore conflict tolerance and selective retention.
#[derive(Clone, Copy, Debug, Default)]
pub struct RestoreOptions<'a> {
    /// File roles to leave in place (for example `["proxy", "config"]` when
    /// clearing DLSS5 while preserving ReShade).
    pub keep_roles: &'a [&'a str],
    /// Allows removing app-created config/INI files (`existed_before == false`
    /// with no user backup) even when modified at runtime by the game/overlay,
    /// while strictly enforcing SHA-256 verification on every binary file and
    /// every pre-existing file.
    pub tolerate_modified_created_configs: bool,
    /// Also allows restoring pre-existing config/INI files from their verified
    /// backup even when the overlay rewrote the INI at runtime (e.g. OptiScaler
    /// in ANR addon mode). Binary files and unbacked files are always strictly checked.
    pub tolerate_modified_backed_up_configs: bool,
}

impl<'a> RestoreOptions<'a> {
    pub const fn tolerate_modified_created_configs() -> Self {
        Self {
            keep_roles: &[],
            tolerate_modified_created_configs: true,
            tolerate_modified_backed_up_configs: false,
        }
    }

    pub const fn tolerate_modified_configs() -> Self {
        Self {
            keep_roles: &[],
            tolerate_modified_created_configs: true,
            tolerate_modified_backed_up_configs: true,
        }
    }
}

fn is_tolerated_config(
    record: &fgm_domain::deployment::DeployedFileRecord,
    options: RestoreOptions<'_>,
    has_backup: bool,
) -> bool {
    let is_config = record.role.eq_ignore_ascii_case("config")
        || record.relative_path.to_ascii_lowercase().ends_with(".ini");
    if !is_config {
        return false;
    }
    if !record.existed_before && record.backup_relative_path.is_none() {
        return options.tolerate_modified_created_configs;
    }
    options.tolerate_modified_backed_up_configs && record.existed_before && has_backup
}

impl super::deployment_engine::DeploymentEngine {
    pub fn restore(
        family: &str,
        target_directory: &Path,
        backups_root: &Path,
        lock_directory: &Path,
    ) -> Result<RestoreReport, AppError> {
        Self::restore_with_options(
            family,
            target_directory,
            backups_root,
            lock_directory,
            RestoreOptions::default(),
        )
    }

    /// Restores the deployment while leaving records whose role is listed in
    /// `keep_roles` in place (for example the ReShade proxy and its INI).
    pub fn restore_keeping(
        family: &str,
        target_directory: &Path,
        backups_root: &Path,
        lock_directory: &Path,
        keep_roles: &[&str],
    ) -> Result<RestoreReport, AppError> {
        Self::restore_with_options(
            family,
            target_directory,
            backups_root,
            lock_directory,
            RestoreOptions {
                keep_roles,
                tolerate_modified_created_configs: false,
                tolerate_modified_backed_up_configs: false,
            },
        )
    }

    /// Restores a deployment with explicit retention and config-tolerance options.
    pub fn restore_with_options(
        family: &str,
        target_directory: &Path,
        backups_root: &Path,
        lock_directory: &Path,
        options: RestoreOptions<'_>,
    ) -> Result<RestoreReport, AppError> {
        let keep_roles = options.keep_roles;
        validate_target_directory(target_directory)?;
        let _lock = acquire_target_lock(lock_directory, family, target_directory)?;

        let store = BackupStore::new(backups_root.to_path_buf());
        let Some(mut manifest) = store.load_manifest(family, target_directory)? else {
            return Err(AppError::new(ErrorCode::ManifestMissing)
                .with("path", target_directory.display().to_string())
                .with("family", family));
        };

        let backup_directory = store.directory(family, target_directory)?;
        let mut report = RestoreReport::default();
        let mut touched_directories: BTreeSet<PathBuf> = BTreeSet::new();
        let mut remaining_files = Vec::new();
        let mut processed_any = false;
        let kept: Vec<_> = manifest
            .files
            .iter()
            .filter(|record| {
                keep_roles
                    .iter()
                    .any(|role| record.role.eq_ignore_ascii_case(role))
            })
            .cloned()
            .collect();

        let to_process: Vec<_> = manifest
            .files
            .iter()
            .filter(|record| {
                !keep_roles
                    .iter()
                    .any(|role| record.role.eq_ignore_ascii_case(role))
            })
            .cloned()
            .collect();

        let persist_progress =
            |manifest: &mut fgm_domain::deployment::DeploymentManifest,
             remaining: &[fgm_domain::deployment::DeployedFileRecord],
             unvisited: &[fgm_domain::deployment::DeployedFileRecord]| {
                let mut next_files = kept.clone();
                next_files.extend_from_slice(remaining);
                next_files.extend_from_slice(unvisited);
                manifest.files = next_files;
                manifest.state = DeploymentManifestState::Partial;
                let _ = store.save_manifest(manifest);
            };

        for (index, record) in to_process.iter().enumerate() {
            let target =
                match crate::paths::TargetPath::combine(target_directory, &record.relative_path) {
                    Ok(target) => target,
                    Err(error) => {
                        report.warnings.push(format!(
                            "{}: {}",
                            record.relative_path,
                            first_reason(&error)
                        ));
                        remaining_files.push(record.clone());
                        continue;
                    }
                };

            let backup = if record.existed_before {
                record.backup_relative_path.as_deref().filter(|relative| {
                    store
                        .backup_file_path(&backup_directory, relative)
                        .is_ok_and(|path| path.is_file())
                })
            } else {
                None
            };

            if target.is_file() {
                let skip_hash_check = is_tolerated_config(record, options, backup.is_some());
                if !skip_hash_check {
                    let current = match hash_file(&target) {
                        Ok(hash) => hash,
                        Err(error) => {
                            if processed_any {
                                persist_progress(
                                    &mut manifest,
                                    &remaining_files,
                                    &to_process[index..],
                                );
                            }
                            return Err(error);
                        }
                    };
                    if !current.eq_ignore_ascii_case(&record.sha256) {
                        report.conflicts.push(record.relative_path.clone());
                        remaining_files.push(record.clone());
                        continue;
                    }
                }
                if record.existed_before && backup.is_none() {
                    report.conflicts.push(record.relative_path.clone());
                    report.warnings.push(format!(
                        "{}: deployed file backup is missing; original file was kept",
                        record.relative_path
                    ));
                    remaining_files.push(record.clone());
                    continue;
                }

                // Deployed files can inherit the read-only attribute from
                // pack payloads or be marked read-only by the user. Clear it
                // before replace/delete, otherwise Windows returns error 5.
                let step = clear_readonly(&target).and_then(|()| {
                    if let Some(relative) = backup {
                        store.restore_file(&backup_directory, relative, &target)?;
                        report.restored_files += 1;
                    } else {
                        std::fs::remove_file(&target).map_err(|error| io_error(&target, error))?;
                        report.removed_files += 1;
                    }
                    Ok(())
                });
                if let Err(error) = step {
                    if processed_any {
                        persist_progress(&mut manifest, &remaining_files, &to_process[index..]);
                    }
                    return Err(error);
                }
                processed_any = true;
                if let Some(parent) = target.parent() {
                    touched_directories.insert(parent.to_path_buf());
                }
                continue;
            }

            if target.exists() {
                report.conflicts.push(record.relative_path.clone());
                remaining_files.push(record.clone());
                continue;
            }

            if let Some(relative) = backup {
                if let Err(error) = store.restore_file(&backup_directory, relative, &target) {
                    if processed_any {
                        persist_progress(&mut manifest, &remaining_files, &to_process[index..]);
                    }
                    return Err(error);
                }
                report.restored_files += 1;
                processed_any = true;
            } else {
                report.warnings.push(format!(
                    "{}: deployed file and backup are missing",
                    record.relative_path
                ));
            }
        }

        if !report.conflicts.is_empty() || !remaining_files.is_empty() {
            let mut next_files = kept;
            next_files.extend(remaining_files);
            manifest.files = next_files;
            manifest.state = DeploymentManifestState::Partial;
            store.save_manifest(&manifest)?;
        } else {
            for relative in &manifest.owned_directories {
                match crate::paths::TargetPath::combine(target_directory, relative) {
                    Ok(path) if path.is_dir() => {
                        let _ = clear_readonly_tree(&path);
                        if let Err(error) = std::fs::remove_dir_all(&path) {
                            report.warnings.push(format!(
                                "{relative}: could not remove owned directory ({error})"
                            ));
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        report
                            .warnings
                            .push(format!("{relative}: {}", first_reason(&error)));
                    }
                }
            }

            if kept.is_empty() {
                let manifest_path = store.manifest_path(family, target_directory)?;
                let _ = std::fs::remove_file(manifest_path);
                if let Ok(directory) = store.directory(family, target_directory) {
                    let files_dir = directory.join("files");
                    if files_dir.is_dir() {
                        let _ = clear_readonly_tree(&files_dir);
                        let _ = std::fs::remove_dir_all(&files_dir);
                    }
                    let _ = std::fs::remove_dir(&directory);
                }
            } else {
                manifest.files = kept;
                manifest.state = DeploymentManifestState::Restored;
                store.save_manifest(&manifest)?;
            }
        }

        // Empty directories are safe to prune even when a file was modified:
        // the conflicting file stays, while DLSS5/GITC folders no longer linger.
        prune_empty_directories(target_directory, &touched_directories);

        Ok(report)
    }
}

fn first_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("invalid path", |(_, value)| value.as_str())
}
