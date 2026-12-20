use std::path::Path;

use crate::deployment::{BackupStore, RestoreReport};
use crate::packs::FLUXMOTION_PACK_ID;
use crate::paths::AppPaths;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;

use super::sm_profile_store::SmProfileStore;
use super::smooth_motion_change::SmoothMotionChange;
use super::smooth_motion_components::{
    SmoothMotionComponents, SmoothMotionDeployOptions, SmoothMotionEngine, cleanup_runtime_dirs,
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

        // FluxMotion activates purely in-process and must NOT write NVIDIA DRS
        // `Smooth Motion = 1` (which causes the driver to pre-load NvPresent64
        // before FluxMotion patches the RTX 30 SM 8.6 gate, breaking games like RDR2).
        if options.engine == SmoothMotionEngine::FluxMotion {
            clear_driver_profile_if_needed(game, executable, target_directory, paths);
            return Ok(SmoothMotionChange {
                ok: true,
                enabled: true,
                profile_names: Vec::new(),
                detail: String::new(),
            });
        }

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
        if is_fluxmotion_deployed(target_directory, paths) {
            let _ = remove_components(target_directory, paths)?;
            clear_driver_profile_if_needed(game, executable, target_directory, paths);
            return Ok(SmoothMotionChange {
                ok: true,
                enabled: false,
                profile_names: Vec::new(),
                detail: String::new(),
            });
        }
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
        if is_fluxmotion_deployed(target_directory, paths) {
            let report = remove_components(target_directory, paths)?;
            clear_driver_profile_if_needed(game, executable, target_directory, paths);
            return Ok((
                SmoothMotionChange {
                    ok: true,
                    enabled: false,
                    profile_names: Vec::new(),
                    detail: format!("restored {game}"),
                },
                report,
            ));
        }
        let change = SmoothMotionService::restore(game, executable, paths.root())?;
        let report = remove_components(target_directory, paths)?;
        Ok((change, report))
    }
}

fn is_fluxmotion_deployed(target_directory: &Path, paths: &AppPaths) -> bool {
    let store = BackupStore::new(paths.backups());
    store
        .load_manifest(SmoothMotionComponents::FAMILY, target_directory)
        .ok()
        .flatten()
        .is_some_and(|manifest| manifest.pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID))
}

/// Restores or clears any leftover NVIDIA DRS Smooth Motion override (from
/// Legacy SM or pre-2.6.13 FluxMotion builds) so the driver does not pre-load
/// `NvPresent64.dll` ahead of FluxMotion's in-process SM 8.6 patch.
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
    fn fluxmotion_enable_and_disable_do_not_create_nvidia_drs_profile_records() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-flux-no-drs-{nanos}"));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();

        // Stage a minimal valid FluxMotion pack inside paths.packs() so deploy uses it.
        let pack_dir = paths.packs().join(FLUXMOTION_PACK_ID).join("0.1.5-preview");
        std::fs::create_dir_all(pack_dir.join("fluxmotion")).unwrap();
        let proxy_bytes = b"flux-proxy-v015";
        let core_bytes = b"flux-core-v015";
        std::fs::write(pack_dir.join("version.dll"), proxy_bytes).unwrap();
        std::fs::write(pack_dir.join("fluxmotion/fluxmotion_core.dll"), core_bytes).unwrap();
        let proxy_hash = crate::hashing::sha256_hex(proxy_bytes);
        let core_hash = crate::hashing::sha256_hex(core_bytes);
        let pack_json = format!(
            r#"{{
  "schemaVersion": 1,
  "id": "{FLUXMOTION_PACK_ID}",
  "version": "0.1.5-preview",
  "displayName": "Smooth Motion (FluxMotion 0.1.5-preview)",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86", "Sm75"],
  "ownedDirectories": ["fluxmotion"],
  "files": [
    {{
      "source": "version.dll",
      "target": "version.dll",
      "role": "proxy",
      "required": true,
      "proxySlot": true,
      "sha256": "{proxy_hash}",
      "size": {}
    }},
    {{
      "source": "fluxmotion/fluxmotion_core.dll",
      "target": "fluxmotion/fluxmotion_core.dll",
      "role": "runtime",
      "required": true,
      "proxySlot": false,
      "sha256": "{core_hash}",
      "size": {}
    }}
  ],
  "steps": [{{ "type": "copyFiles" }}],
  "trust": "bundled"
}}"#,
            proxy_bytes.len(),
            core_bytes.len()
        );
        std::fs::write(pack_dir.join("pack.json"), pack_json).unwrap();

        // Create a dummy 64-bit PE header EXE for RDR2.exe.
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

        let opts = SmoothMotionDeployOptions {
            engine: SmoothMotionEngine::FluxMotion,
            ..Default::default()
        };
        let enabled = SmoothMotionFacade::enable_with_options(
            GpuRoute::Sm86,
            "Red Dead Redemption 2",
            &exe_path,
            &game_dir,
            &opts,
            "2.6.13",
            &paths,
        )
        .unwrap();
        assert!(enabled.ok);
        assert!(enabled.enabled);
        assert!(game_dir.join("version.dll").is_file());
        assert!(game_dir.join("fluxmotion/fluxmotion_core.dll").is_file());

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
        assert!(!game_dir.join("fluxmotion/fluxmotion_core.dll").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
