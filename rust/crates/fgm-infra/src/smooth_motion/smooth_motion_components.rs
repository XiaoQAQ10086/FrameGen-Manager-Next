use std::collections::BTreeMap;
use std::path::Path;

use crate::deployment::{
    BackupStore, DeploymentEngine, DeploymentInspector, DeploymentReport, PackDeploymentPlanner,
    ProxyOwner, ProxyStatus, RestoreReport,
};
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::{AppPaths, TargetPath};
use crate::process::GameProcessProbe;
use fgm_domain::deployment::DeploymentState;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;
use fgm_domain::pack::IniSetting;

use super::pe_arch::ensure_x64_executable;
use super::smooth_motion_plan::{
    SM_INI_FILENAME, SmoothMotionConfig, finalize_sm_plan, recommend_sm_proxy,
    sync_created_ini_before_restore, update_sm_config,
};

/// Deployment families mutually exclusive with Smooth Motion.
const CONFLICTING_FAMILIES: [&str; 3] = ["framegen.sm86", "anr", "frayxel"];

/// Known SHA-256 digests of older `smooth-motion.rtx30` / `rtx20` files so
/// manifest-less orphan cleanup remains backward-compatible across upgrades.
const LEGACY_ORPHAN_FILES: [(&str, &str); 4] = [
    (
        "version.dll",
        "0a9684288be14cdfa44a042c6e2f4c490f0114dca1729aef925be95490b74a50",
    ),
    (
        "version.dll",
        "7b6fd97e626c2d55ad0597a68e4f6fb84a76eeee3ee42405b032acbb588dce0f",
    ),
    (
        "normal.asi",
        "e6fe728f7a97caea87d594aa4bf18b239c1aadb9b245ee92f0390ecaba915016",
    ),
    (
        "runtime-manifest.json",
        "92e16f20b372d2897fa7d64c85aef572cdf4b6038db70e1a9c19b13d42be630d",
    ),
];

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

        for family in CONFLICTING_FAMILIES {
            let Ok(inspection) =
                DeploymentInspector::inspect(family, target_directory, &paths.backups(), None)
            else {
                continue;
            };
            if inspection.has_manifest && inspection.state != DeploymentState::NotDeployed {
                return Err(AppError::new(ErrorCode::Conflict)
                    .with("owner", family)
                    .with(
                        "reason",
                        "another frame generation mode is already deployed to this directory",
                    ));
            }
        }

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
                    let recommended = recommend_sm_proxy(target_directory, &paths.backups(), false);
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

        let chained = maybe_chain_existing_proxy(
            target_directory,
            &active_proxy,
            supports_proxy_slot && deploy_options.chain_existing,
            &paths.backups(),
        )?;
        if let Some((ref original_name, ref target_name)) = chained {
            options.insert("chainedOriginal".to_string(), original_name.clone());
            options.insert("chainedTarget".to_string(), target_name.clone());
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
            &paths.state().join("locks"),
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
        sync_created_ini_before_restore(target_directory, paths);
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

        let report = DeploymentEngine::restore(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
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
        LEGACY_ORPHAN_FILES.iter().any(|(rel, expected)| {
            TargetPath::combine(target_directory, rel).is_ok_and(|target| {
                target.is_file()
                    && FileHasher::sha256_file(&target)
                        .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
            })
        })
    }

    /// Removes byte-identical legacy `smooth-motion.rtx30` / `rtx20` files.
    pub fn remove_legacy_orphan_files(target_directory: &Path) -> usize {
        let mut removed = 0;
        for (rel, expected) in LEGACY_ORPHAN_FILES {
            let Ok(target) = TargetPath::combine(target_directory, rel) else {
                continue;
            };
            if target.is_file()
                && FileHasher::sha256_file(&target)
                    .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
                && std::fs::remove_file(&target).is_ok()
            {
                removed += 1;
            }
        }
        removed
    }

    /// Removes component files that are byte-identical to the current or older
    /// RTX 20/30 Smooth Motion packs.
    pub fn restore_orphaned(target_directory: &Path) -> Result<usize, AppError> {
        let mut removed = 0;
        for pack_id in [LEGACY_SM_RTX30_PACK_ID, LEGACY_SM_RTX20_PACK_ID] {
            if let Some(pack_directory) = PackLocator::find(pack_id) {
                removed += Self::restore_orphaned_from(&pack_directory, target_directory)?;
            }
        }
        removed += Self::remove_legacy_orphan_files(target_directory);
        if removed > 0 {
            cleanup_runtime_dirs(target_directory);
        }
        Ok(removed)
    }

    pub fn restore_orphaned_from(
        pack_directory: &Path,
        target_directory: &Path,
    ) -> Result<usize, AppError> {
        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        let has_matching_asi = pack
            .files
            .iter()
            .flatten()
            .find(|file| file.target.eq_ignore_ascii_case("SmoothMotion30.asi"))
            .and_then(|file| {
                let expected = file.sha256.as_deref()?;
                let path = TargetPath::combine(target_directory, &file.target).ok()?;
                let actual = FileHasher::sha256_file(&path).ok()?;
                Some(actual.eq_ignore_ascii_case(expected))
            })
            .unwrap_or(false);
        let mut removed = 0;
        for file in pack.files.iter().flatten() {
            let Some(expected) = file.sha256.as_deref() else {
                continue;
            };
            // Never remove an unrelated game/mod UAL proxy unless SmoothMotion30.asi
            // from our pack is also present in the same directory.
            if file.proxy_slot
                && !file.target.eq_ignore_ascii_case("version.dll")
                && !has_matching_asi
            {
                continue;
            }
            let Ok(target) = TargetPath::combine(target_directory, &file.target) else {
                continue;
            };
            if !target.is_file() {
                continue;
            }
            let Ok(actual) = FileHasher::sha256_file(&target) else {
                continue;
            };
            if !actual.eq_ignore_ascii_case(expected) {
                continue;
            }
            if std::fs::remove_file(&target).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

pub(crate) fn cleanup_runtime_dirs(target_directory: &Path) {
    let flux_dir = target_directory.join("fluxmotion");
    let _ = std::fs::remove_dir_all(flux_dir.join("logs"));
    let _ = std::fs::remove_dir(&flux_dir);
    let _ = std::fs::remove_dir_all(target_directory.join("RTXMFG"));
    let _ = std::fs::remove_file(target_directory.join("nvsmooth30.log"));
    let _ = SM_INI_FILENAME;
}

fn maybe_chain_existing_proxy(
    target_directory: &Path,
    proxy_slot: &str,
    chain_existing: bool,
    backups_root: &Path,
) -> Result<Option<(String, String)>, AppError> {
    let target_path = TargetPath::combine(target_directory, proxy_slot)?;
    if !target_path.is_file() {
        return Ok(None);
    }
    let entries = ProxyStatus::inspect(target_directory, backups_root)?;
    let existing = entries
        .iter()
        .find(|entry| entry.module.eq_ignore_ascii_case(proxy_slot));
    if let Some(entry) = existing {
        if entry.owner == ProxyOwner::SmoothMotion {
            return Ok(None);
        }
        let can_chain = entry.owner == ProxyOwner::Other && chain_name_for(proxy_slot).is_some();
        if !chain_existing || !can_chain {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", entry.module.clone())
                .with("owner", entry.owner.key().to_string())
                .with("canChain", if can_chain { "true" } else { "false" })
                .with("reason", "the selected proxy slot is already in use"));
        }
        let Some(chained_name) = chain_name_for(proxy_slot) else {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", proxy_slot.to_string())
                .with("reason", "cannot chain-load this proxy slot"));
        };
        let chained_path = TargetPath::combine(target_directory, &chained_name)?;
        if chained_path.exists() {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", chained_name)
                .with("reason", "chained original proxy already exists"));
        }
        std::fs::rename(&target_path, &chained_path).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", target_path.display().to_string())
                .with("reason", error.to_string())
        })?;
        return Ok(Some((chained_name, proxy_slot.to_string())));
    }
    Ok(None)
}

fn chain_name_for(proxy_slot: &str) -> Option<String> {
    if proxy_slot.contains('/') || proxy_slot.contains('\\') {
        return None;
    }
    let stem = proxy_slot
        .strip_suffix(".dll")
        .or_else(|| proxy_slot.strip_suffix(".DLL"))?;
    Some(format!("{stem}-original.dll"))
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

    #[test]
    fn computes_chain_original_dll_name() {
        assert_eq!(
            chain_name_for("version.dll").as_deref(),
            Some("version-original.dll")
        );
        assert_eq!(chain_name_for("plugins/proxy.dll"), None);
    }
}
