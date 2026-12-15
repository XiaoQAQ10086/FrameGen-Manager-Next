use std::path::Path;

use crate::deployment::{BackupStore, RestoreReport};
use crate::paths::AppPaths;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;

use super::smooth_motion_change::SmoothMotionChange;
use super::smooth_motion_components::{
    SmoothMotionComponents, SmoothMotionDeployOptions, cleanup_runtime_dirs,
};
use super::smooth_motion_service::SmoothMotionService;

/// Combines component deployment with the NVAPI driver toggle.
pub struct SmoothMotionFacade;

impl SmoothMotionFacade {
    #[allow(clippy::too_many_arguments)]
    pub fn enable(
        route: GpuRoute,
        game: &str,
        executable: &Path,
        target_directory: &Path,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<SmoothMotionChange, AppError> {
        Self::enable_with_options(
            route,
            game,
            executable,
            target_directory,
            &SmoothMotionDeployOptions::default(),
            app_version,
            paths,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enable_with_options(
        route: GpuRoute,
        game: &str,
        executable: &Path,
        target_directory: &Path,
        options: &SmoothMotionDeployOptions,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<SmoothMotionChange, AppError> {
        SmoothMotionComponents::deploy_with_options(
            route,
            target_directory,
            Some(executable),
            options,
            app_version,
            paths,
        )?;

        match SmoothMotionService::set(game, executable, true, paths.root()) {
            Ok(change) => Ok(change),
            Err(error) => {
                let _ = SmoothMotionComponents::restore(target_directory, paths);
                Err(error.with("rollback", "components"))
            }
        }
    }

    pub fn disable(
        game: &str,
        executable: &Path,
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<SmoothMotionChange, AppError> {
        let change = SmoothMotionService::set(game, executable, false, paths.root())?;
        let _ = remove_components(target_directory, paths)?;
        Ok(change)
    }

    pub fn restore(
        game: &str,
        executable: &Path,
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<SmoothMotionChange, AppError> {
        let (change, _) = Self::restore_with_report(game, executable, target_directory, paths)?;
        Ok(change)
    }

    /// Restores the NVAPI profile and returns the component `RestoreReport` so
    /// callers such as Batch Restore can surface file conflicts instead of
    /// silently reporting success.
    pub fn restore_with_report(
        game: &str,
        executable: &Path,
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<(SmoothMotionChange, RestoreReport), AppError> {
        let change = SmoothMotionService::restore(game, executable, paths.root())?;
        let report = remove_components(target_directory, paths)?;
        Ok((change, report))
    }
}

/// Removes the deployed components, falling back to pack-hash matching.
///
/// Component files can have been deployed from a different data directory (a
/// portable build next to an installed one, or a wiped cache). The manifest
/// then lives elsewhere, so the files are matched against the pack instead. The
/// driver setting is global; refusing the whole toggle here would leave Smooth
/// Motion switched on with no way to switch it off.
fn remove_components(target_directory: &Path, paths: &AppPaths) -> Result<RestoreReport, AppError> {
    if !target_directory.is_dir() {
        let store = BackupStore::new(paths.backups());
        if let Ok(manifest_path) =
            store.manifest_path(SmoothMotionComponents::FAMILY, target_directory)
        {
            let _ = std::fs::remove_file(&manifest_path);
        }
        if let Ok(backup_dir) = store.directory(SmoothMotionComponents::FAMILY, target_directory) {
            let _ = std::fs::remove_dir(&backup_dir);
        }
        return Ok(RestoreReport::default());
    }
    let report = match tolerate_missing_manifest(SmoothMotionComponents::restore(
        target_directory,
        paths,
    ))? {
        Some(report) => report,
        None => {
            let removed = SmoothMotionComponents::restore_orphaned(target_directory).unwrap_or(0);
            RestoreReport {
                removed_files: removed,
                ..Default::default()
            }
        }
    };
    // Only remove runtime folders when no component file had conflicts.
    if report.conflicts.is_empty() {
        cleanup_runtime_dirs(target_directory);
    }
    Ok(report)
}

/// Turns "this data directory has no component manifest" into "nothing to
/// remove".
///
/// Component files can have been deployed from a different data directory (a
/// portable build next to an installed one, or a wiped cache). The driver
/// setting is global, so a hard failure here would leave Smooth Motion switched
/// on with no way to switch it off.
fn tolerate_missing_manifest<T>(result: Result<T, AppError>) -> Result<Option<T>, AppError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code == ErrorCode::ManifestMissing => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_manifest_counts_as_nothing_to_restore() {
        let error = AppError::new(ErrorCode::ManifestMissing);
        assert!(
            tolerate_missing_manifest::<()>(Err(error))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn other_failures_still_fail_the_toggle() {
        let error = AppError::new(ErrorCode::AccessDenied);
        assert_eq!(
            tolerate_missing_manifest::<()>(Err(error))
                .unwrap_err()
                .code,
            ErrorCode::AccessDenied
        );
    }

    #[test]
    fn missing_target_directory_succeeds_and_clears_stale_manifest() {
        let root = std::env::temp_dir().join(format!("fgm-sm-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();

        let missing_game_dir = root.join("RemovedGame");
        let store = BackupStore::new(paths.backups());
        let backup_dir = store
            .directory(SmoothMotionComponents::FAMILY, &missing_game_dir)
            .unwrap();
        std::fs::create_dir_all(&backup_dir).unwrap();
        let manifest_path = store
            .manifest_path(SmoothMotionComponents::FAMILY, &missing_game_dir)
            .unwrap();
        std::fs::write(&manifest_path, b"{}").unwrap();

        remove_components(&missing_game_dir, &paths).unwrap();
        assert!(!manifest_path.exists());
        assert!(!backup_dir.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
