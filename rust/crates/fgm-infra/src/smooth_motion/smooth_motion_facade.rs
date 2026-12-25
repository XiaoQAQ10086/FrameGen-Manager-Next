use std::path::Path;

use crate::deployment::{BackupStore, RestoreReport};
use crate::paths::AppPaths;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;

use super::sm_profile_store::SmProfileStore;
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

        // SmoothMotion 3.0.0 Fix 40 (unified RTX 20/30) activates purely
        // in-process with zero NVIDIA DRS writes. Clear any leftover pre-3.0.0
        // DRS Smooth Motion override so the driver does not pre-load
        // NvPresent64 ahead of in-process patching.
        clear_driver_profile_if_needed(game, executable, target_directory, paths);
        Ok(SmoothMotionChange {
            ok: true,
            enabled: true,
            profile_names: Vec::new(),
            detail: String::new(),
        })
    }

    pub fn disable(
        game: &str,
        executable: &Path,
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<SmoothMotionChange, AppError> {
        let (change, _) = Self::disable_with_report(game, executable, target_directory, paths)?;
        Ok(change)
    }

    pub fn disable_with_report(
        game: &str,
        executable: &Path,
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<(SmoothMotionChange, RestoreReport), AppError> {
        if crate::process::GameProcessProbe::is_running(executable) {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", executable.display().to_string())
                .with("reason", "the game is still running"));
        }
        let report = remove_components(target_directory, paths)?;
        clear_driver_profile_if_needed(game, executable, target_directory, paths);
        Ok((
            SmoothMotionChange {
                ok: true,
                enabled: false,
                profile_names: Vec::new(),
                detail: String::new(),
            },
            report,
        ))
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

    /// Restores any leftover NVAPI profile and returns the component
    /// `RestoreReport` so callers such as Batch Restore can surface file
    /// conflicts instead of silently reporting success.
    pub fn restore_with_report(
        game: &str,
        executable: &Path,
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<(SmoothMotionChange, RestoreReport), AppError> {
        if crate::process::GameProcessProbe::is_running(executable) {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", executable.display().to_string())
                .with("reason", "the game is still running"));
        }
        let report = remove_components(target_directory, paths)?;
        clear_driver_profile_if_needed(game, executable, target_directory, paths);
        Ok((
            SmoothMotionChange {
                ok: true,
                enabled: false,
                profile_names: Vec::new(),
                detail: format!("restored {game}"),
            },
            report,
        ))
    }
}

/// Restores or clears any leftover NVIDIA DRS Smooth Motion override (from
/// pre-3.0.0 Smooth Motion builds) so the driver does not pre-load
/// `NvPresent64.dll` ahead of in-process patching.
fn clear_driver_profile_if_needed(
    game: &str,
    executable: &Path,
    target_directory: &Path,
    paths: &AppPaths,
) {
    let store = SmProfileStore::new(paths.backups().join("sm-profiles"));
    let had_record = store.load(target_directory).ok().flatten().is_some();
    if had_record {
        let _ = SmoothMotionService::restore(game, executable, paths.root());
    }
    if SmoothMotionService::inspect(executable).enabled == Some(true) {
        let _ = SmoothMotionService::set(game, executable, false, paths.root());
        if !had_record {
            let _ = store.delete(target_directory);
        }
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
        // Never delete backups for an offline external-drive game that is still
        // tracked in the library (AGENTS.md §6.3).
        let target_key = crate::library::path_key(target_directory);
        let in_library = crate::library::LibraryService::list(paths)
            .into_iter()
            .any(|game| crate::library::path_key(&game.target_directory) == target_key);
        if in_library {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("path", target_directory.display().to_string())
                .with("reason", "target directory is offline or unreachable"));
        }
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

    #[test]
    fn offline_library_game_preserves_manifest_when_directory_is_unreachable() {
        let root = std::env::temp_dir().join(format!("fgm-sm-offline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();

        let offline_game_dir = root.join("ExternalDrive").join("OfflineGame");
        let store = BackupStore::new(paths.backups());
        let backup_dir = store
            .directory(SmoothMotionComponents::FAMILY, &offline_game_dir)
            .unwrap();
        std::fs::create_dir_all(&backup_dir).unwrap();
        let manifest_path = store
            .manifest_path(SmoothMotionComponents::FAMILY, &offline_game_dir)
            .unwrap();
        std::fs::write(&manifest_path, b"{}").unwrap();

        let lib_store = crate::library::LibraryStore::new(paths.library().join("library.json"));
        let mut cache = crate::library::LibraryCache::default();
        cache.games.push(fgm_domain::library::GameEntry {
            id: "manual-offline".to_string(),
            name: "OfflineGame".to_string(),
            source: fgm_domain::library::LibrarySource::Manual,
            install_directory: offline_game_dir.clone(),
            render_exe: Some(offline_game_dir.join("game.exe")),
            target_directory: offline_game_dir.clone(),
            graphics_api: fgm_domain::library::GraphicsApi::Dx12,
            app_id: None,
            is_manual: true,
        });
        lib_store.save(&cache).unwrap();

        let err = remove_components(&offline_game_dir, &paths).unwrap_err();
        assert_eq!(err.code, ErrorCode::FileNotFound);
        assert!(
            manifest_path.is_file(),
            "offline external drive backup manifest must be preserved"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn smooth_motion_enable_and_disable_do_not_create_nvidia_drs_profile_records() {
        use super::super::smooth_motion_components::LEGACY_SM_RTX30_PACK_ID;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-sm-no-drs-{nanos}"));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();

        let pack_dir = paths
            .packs()
            .join(LEGACY_SM_RTX30_PACK_ID)
            .join("3.0.0-fix40");
        std::fs::create_dir_all(pack_dir.join("rtx30")).unwrap();
        let proxy_bytes = b"sm-proxy-v300-fix40";
        std::fs::write(pack_dir.join("rtx30/version.dll"), proxy_bytes).unwrap();
        let proxy_hash = crate::hashing::sha256_hex(proxy_bytes);
        let pack_json = format!(
            r#"{{
  "schemaVersion": 1,
  "id": "{LEGACY_SM_RTX30_PACK_ID}",
  "version": "3.0.0-fix40",
  "displayName": "SmoothMotion 3.0.0 Fix 40 (RTX 30+)",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "ownedDirectories": ["RTXMFG"],
  "files": [
    {{
      "source": "rtx30/version.dll",
      "target": "version.dll",
      "role": "proxy",
      "required": true,
      "proxySlot": false,
      "sha256": "{proxy_hash}",
      "size": {}
    }}
  ],
  "steps": [{{ "type": "copyFiles" }}],
  "trust": "bundled"
}}"#,
            proxy_bytes.len()
        );
        std::fs::write(pack_dir.join("pack.json"), pack_json).unwrap();

        let game_dir = root.join("RedDeadRedemption2");
        std::fs::create_dir_all(&game_dir).unwrap();
        let exe_path = game_dir.join("RDR2.exe");
        let mut pe = vec![0u8; 0x100];
        pe[0] = b'M';
        pe[1] = b'Z';
        pe[0x3C] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        std::fs::write(&exe_path, &pe).unwrap();

        let enabled = SmoothMotionFacade::enable(
            GpuRoute::Sm86,
            "Red Dead Redemption 2",
            &exe_path,
            &game_dir,
            "2.6.15",
            &paths,
        )
        .unwrap();
        assert!(enabled.ok);
        assert!(enabled.enabled);
        assert!(game_dir.join("version.dll").is_file());

        // Must NOT create any NVIDIA DRS profile backup record.
        let sm_profiles = paths.backups().join("sm-profiles");
        let has_drs_records = std::fs::read_dir(&sm_profiles)
            .ok()
            .is_some_and(|mut iter| iter.next().is_some());
        assert!(!has_drs_records);

        let disabled =
            SmoothMotionFacade::disable("Red Dead Redemption 2", &exe_path, &game_dir, &paths)
                .unwrap();
        assert!(disabled.ok);
        assert!(!disabled.enabled);
        assert!(!game_dir.join("version.dll").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
