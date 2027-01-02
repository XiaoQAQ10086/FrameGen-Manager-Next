use std::collections::BTreeMap;
use std::path::Path;

use crate::deployment::{
    BackupStore, DeploymentEngine, DeploymentInspector, DeploymentReport, PackDeploymentPlanner,
    RestoreOptions, RestoreReport, acquire_target_lock,
};
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::AppPaths;
use crate::process::GameProcessProbe;
use fgm_domain::deployment::DeploymentFamily;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;
use fgm_domain::pack::IniSetting;

use super::pe_arch::ensure_x64_executable;
pub(crate) use super::smooth_motion_orphan::cleanup_runtime_dirs;
use super::smooth_motion_orphan::{
    has_legacy_orphan_files, maybe_chain_existing_proxy, remove_legacy_orphan_files,
    restore_orphaned, restore_orphaned_from,
};
use super::smooth_motion_plan::{
    SmoothMotionConfig, finalize_sm_plan, recommend_sm_proxy_for, update_sm_config,
};

pub const LEGACY_SM_RTX30_PACK_ID: &str = "smooth-motion.rtx30";
pub const LEGACY_SM_RTX20_PACK_ID: &str = "smooth-motion.rtx20";

#[derive(Clone, Debug, Default)]
pub struct SmoothMotionDeployOptions {
    pub proxy_slot: Option<String>,
    pub chain_existing: bool,
    pub ini: Vec<IniSetting>,
    pub config: Option<SmoothMotionConfig>,
}

/// Deploys and restores bundled Smooth Motion component files (unified
/// RTX 30 / RTX 20 packs) through the shared deployment engine.
pub struct SmoothMotionComponents;

impl SmoothMotionComponents {
    pub const FAMILY: &'static str = "smooth-motion";

    pub fn pack_id(route: GpuRoute) -> &'static str {
        match route {
            GpuRoute::Sm75 => LEGACY_SM_RTX20_PACK_ID,
            _ => LEGACY_SM_RTX30_PACK_ID,
        }
    }

    pub fn deploy(
        route: GpuRoute,
        target_directory: &Path,
        game_exe: Option<&Path>,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<DeploymentReport, AppError> {
        Self::deploy_with_options(
            route,
            target_directory,
            game_exe,
            &SmoothMotionDeployOptions::default(),
            app_version,
            paths,
        )
    }

    pub fn deploy_with_options(
        route: GpuRoute,
        target_directory: &Path,
        game_exe: Option<&Path>,
        options: &SmoothMotionDeployOptions,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<DeploymentReport, AppError> {
        let pack_id = Self::pack_id(route);
        let mut roots = PackLocator::roots();
        let data_packs = paths.packs();
        if !roots.iter().any(|root| {
            root.to_string_lossy()
                .eq_ignore_ascii_case(&data_packs.to_string_lossy())
        }) {
            roots.push(data_packs);
        }
        let pack_directory = PackLocator::find_in_for_app(&roots, pack_id, app_version)
            .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("packId", pack_id))?;
        Self::deploy_from_with_options(
            &pack_directory,
            target_directory,
            game_exe,
            options,
            app_version,
            paths,
        )
    }

    pub fn deploy_from(
        pack_directory: &Path,
        target_directory: &Path,
        game_exe: Option<&Path>,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<DeploymentReport, AppError> {
        Self::deploy_from_with_options(
            pack_directory,
            target_directory,
            game_exe,
            &SmoothMotionDeployOptions::default(),
            app_version,
            paths,
        )
    }

    pub fn deploy_from_with_options(
        pack_directory: &Path,
        target_directory: &Path,
        game_exe: Option<&Path>,
        deploy_options: &SmoothMotionDeployOptions,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<DeploymentReport, AppError> {
        if let Some(exe) = game_exe {
            ensure_x64_executable(exe)?;
            if GameProcessProbe::is_running(exe) {
                return Err(AppError::new(ErrorCode::GameRunning)
                    .with("path", exe.display().to_string())
                    .with("reason", "the game is still running"));
            }
        } else if GameProcessProbe::is_directory_running(target_directory) {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", target_directory.display().to_string())
                .with("reason", "the game is still running"));
        }

        DeploymentInspector::ensure_no_conflicting_family(
            DeploymentFamily::SmoothMotion,
            target_directory,
            &paths.backups(),
        )?;

        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        let supports_proxy_slot = pack.files.iter().flatten().any(|file| file.proxy_slot);
        let mut options = BTreeMap::new();
        if supports_proxy_slot {
            let chosen_slot = deploy_options
                .proxy_slot
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let recommended =
                        recommend_sm_proxy_for(target_directory, game_exe, &paths.backups(), false)
                            .unwrap_or_else(|| "version.dll".to_string());
                    let declared = pack.files.iter().flatten().any(|file| {
                        file.proxy_slot && file.target.eq_ignore_ascii_case(&recommended)
                    });
                    if declared {
                        recommended
                    } else {
                        pack.files
                            .iter()
                            .flatten()
                            .find(|file| file.proxy_slot)
                            .map(|file| file.target.clone())
                            .unwrap_or_else(|| "version.dll".to_string())
                    }
                });
            options.insert("proxySlot".to_string(), chosen_slot);
        }

        let normalized_config = match deploy_options.config.as_ref() {
            Some(config) => Some(config.normalized()?),
            None if pack.ini.is_some() => Some(SmoothMotionConfig::default()),
            None => None,
        };
        let mut ini_overrides: Vec<IniSetting> = if pack.ini.is_some() {
            normalized_config
                .as_ref()
                .map(SmoothMotionConfig::to_ini_settings)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if pack.ini.is_some() {
            ini_overrides.extend(deploy_options.ini.iter().cloned());
        }
        let mut plan = PackDeploymentPlanner::plan(
            &pack,
            pack_directory,
            target_directory,
            &options,
            &ini_overrides,
            Some(app_version),
        )?;

        let active_proxy = plan
            .proxy_slot
            .as_deref()
            .unwrap_or("version.dll")
            .to_string();
        if supports_proxy_slot {
            options.insert("proxySlot".to_string(), active_proxy.clone());
        }
        if let Some(config) = normalized_config.as_ref() {
            config.write_to_options(&mut options);
        }
        finalize_sm_plan(&pack, &mut plan, &active_proxy);

        let lock_dir = paths.state().join("locks");
        let previous_chained = BackupStore::new(paths.backups())
            .load_manifest(Self::FAMILY, target_directory)
            .ok()
            .flatten()
            .and_then(|manifest| {
                let original = manifest.options.get("chainedOriginal")?.clone();
                let target = manifest.options.get("chainedTarget")?.clone();
                Some((original, target))
            });

        let chained = {
            let _lock = acquire_target_lock(&lock_dir, Self::FAMILY, target_directory)?;
            maybe_chain_existing_proxy(
                target_directory,
                &active_proxy,
                supports_proxy_slot && deploy_options.chain_existing,
                &paths.backups(),
            )?
        };
        if let Some((ref original_name, ref target_name)) = chained {
            options.insert("chainedOriginal".to_string(), original_name.clone());
            options.insert("chainedTarget".to_string(), target_name.clone());
        } else if let Some((ref prev_original, ref prev_target)) = previous_chained
            && prev_target.eq_ignore_ascii_case(&active_proxy)
            && target_directory.join(prev_original).is_file()
        {
            // Preserve existing proxy-chaining metadata across redeploys on the same slot.
            options.insert("chainedOriginal".to_string(), prev_original.clone());
            options.insert("chainedTarget".to_string(), prev_target.clone());
        }

        let result = DeploymentEngine::apply(
            &plan.files,
            target_directory,
            Self::FAMILY,
            &pack.id,
            &pack.version,
            &options,
            &pack.owned_directories,
            game_exe,
            &paths.backups(),
            &lock_dir,
            &std::sync::atomic::AtomicBool::new(false),
            None,
        );
        if result.is_err()
            && let Some((original_name, target_name)) = chained
        {
            let _ = std::fs::rename(
                target_directory.join(&original_name),
                target_directory.join(&target_name),
            );
        } else if result.is_ok()
            && let Some((prev_original, prev_target)) = previous_chained
            && !prev_target.eq_ignore_ascii_case(&active_proxy)
        {
            // Switched away from a previously chained slot: restore the old
            // third-party proxy now that our stale proxy on that slot was removed.
            let original_path = target_directory.join(&prev_original);
            let target_path = target_directory.join(&prev_target);
            if original_path.is_file() && !target_path.exists() {
                let _ = std::fs::rename(&original_path, &target_path);
            }
        }
        result
    }

    pub fn update_config(
        route: GpuRoute,
        target_directory: &Path,
        game_exe: Option<&Path>,
        config: &SmoothMotionConfig,
        paths: &AppPaths,
    ) -> Result<SmoothMotionConfig, AppError> {
        update_sm_config(route, target_directory, game_exe, config, paths)
    }

    pub fn restore(target_directory: &Path, paths: &AppPaths) -> Result<RestoreReport, AppError> {
        let store = BackupStore::new(paths.backups());
        let chained = store
            .load_manifest(Self::FAMILY, target_directory)
            .ok()
            .flatten()
            .and_then(|manifest| {
                let original = manifest.options.get("chainedOriginal")?.clone();
                let target = manifest.options.get("chainedTarget")?.clone();
                Some((original, target))
            });

        let report = DeploymentEngine::restore_with_options(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
            RestoreOptions::tolerate_modified_created_configs(),
        )?;

        if report.conflicts.is_empty() {
            if let Some((original_name, target_name)) = chained {
                let original_path = target_directory.join(&original_name);
                let target_path = target_directory.join(&target_name);
                if original_path.is_file() && !target_path.exists() {
                    let _ = std::fs::rename(&original_path, &target_path);
                }
            }
            cleanup_runtime_dirs(target_directory);
        }
        Ok(report)
    }

    /// Checks whether `target_directory` contains any byte-identical legacy
    /// `smooth-motion.rtx30` or `rtx20` file.
    pub fn has_legacy_orphan_files(target_directory: &Path) -> bool {
        has_legacy_orphan_files(target_directory)
    }

    /// Removes byte-identical legacy `smooth-motion.rtx30` / `rtx20` files.
    pub fn remove_legacy_orphan_files(target_directory: &Path) -> usize {
        remove_legacy_orphan_files(target_directory)
    }

    /// Removes component files that are byte-identical to the current or older
    /// RTX 20/30 Smooth Motion packs.
    pub fn restore_orphaned(target_directory: &Path) -> Result<usize, AppError> {
        restore_orphaned(target_directory)
    }

    pub fn restore_orphaned_from(
        pack_directory: &Path,
        target_directory: &Path,
    ) -> Result<usize, AppError> {
        restore_orphaned_from(pack_directory, target_directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_routes_to_bundled_smooth_motion_packs() {
        assert_eq!(
            SmoothMotionComponents::pack_id(GpuRoute::Sm75),
            LEGACY_SM_RTX20_PACK_ID
        );
        for route in [
            GpuRoute::Sm86,
            GpuRoute::Gtx16,
            GpuRoute::Pascal,
            GpuRoute::NotNeeded,
            GpuRoute::Unsupported,
        ] {
            assert_eq!(
                SmoothMotionComponents::pack_id(route),
                LEGACY_SM_RTX30_PACK_ID
            );
        }
    }
}
