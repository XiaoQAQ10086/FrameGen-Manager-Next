use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::AppError;

use crate::deployment::{BackupStore, DeploymentEngine, PackDeploymentPlanner};
use crate::library::{EngineDetector, GameEngine, LibraryService, path_key};
use crate::pack_json::PackJson;
use crate::packs::{PackLocator, is_newer_pack};
use crate::paths::AppPaths;
use crate::settings::SettingsStore;

/// Optional REFramework deployment for RE Engine games.
pub struct ReframeworkService;

impl ReframeworkService {
    pub const FAMILY: &'static str = "reframework";
    pub const PACK_ID: &'static str = "reframework";

    /// Installs the bundled REFramework when the setting is on, the game is RE
    /// Engine and no `dinput8.dll` is already present. Returns whether files
    /// were written.
    pub fn install_before_deploy(
        game_exe: &Path,
        target_directory: &Path,
        app_version: &str,
        paths: &AppPaths,
        proxy_slot: Option<&str>,
    ) -> Result<bool, AppError> {
        let settings = SettingsStore::new(paths.config().join("app.json")).load()?;
        if !settings.auto_install_reframework {
            return Ok(false);
        }
        let install_directory = LibraryService::list(paths)
            .into_iter()
            .find(|game| path_key(&game.target_directory) == path_key(target_directory))
            .map(|game| game.install_directory);
        let roots = [
            target_directory,
            install_directory.as_deref().unwrap_or(target_directory),
        ];
        if EngineDetector::detect_with_roots(game_exe, &roots) != GameEngine::ReEngine {
            return Ok(false);
        }
        if proxy_slot.is_some_and(|slot| slot.eq_ignore_ascii_case("dinput8.dll")) {
            return Err(AppError::new(fgm_domain::error::ErrorCode::Conflict)
                .with("module", "dinput8.dll")
                .with(
                    "reason",
                    "REFramework will use dinput8.dll; choose another proxy",
                ));
        }
        // Only treat REFramework as already present when `dinput8.dll` actually
        // exists on disk. A leftover `reframework_revision.txt` or an older
        // backup manifest (e.g. after manually deleting `dinput8.dll` or
        // reinstalling the game) must not block re-adding `dinput8.dll`.
        if target_directory.join("dinput8.dll").is_file() {
            return Ok(false);
        }
        let pack_directory = if settings.reframework_channel.eq_ignore_ascii_case("stable") {
            crate::packs::ReframeworkReleaseService::find_stable_pack_for_exe(paths, game_exe)
                .or_else(|| PackLocator::find(Self::PACK_ID))
        } else {
            PackLocator::find(Self::PACK_ID)
        };
        let Some(pack_directory) = pack_directory else {
            return Ok(false);
        };
        Self::install_before_deploy_from(
            &pack_directory,
            game_exe,
            target_directory,
            app_version,
            paths,
        )
    }

    pub(crate) fn install_before_deploy_from(
        pack_directory: &Path,
        game_exe: &Path,
        target_directory: &Path,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<bool, AppError> {
        if target_directory.join("dinput8.dll").is_file() {
            return Ok(false);
        }
        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        let options = BTreeMap::new();
        let plan = PackDeploymentPlanner::plan(
            &pack,
            pack_directory,
            target_directory,
            &options,
            &[],
            Some(app_version),
        )?;
        DeploymentEngine::apply(
            &plan.files,
            target_directory,
            Self::FAMILY,
            &pack.id,
            &pack.version,
            &options,
            &pack.owned_directories,
            Some(game_exe),
            &paths.backups(),
            &paths.state().join("locks"),
            &AtomicBool::new(false),
            None,
        )?;
        Ok(true)
    }

    /// Replaces a REFramework deployment recorded by this app with the
    /// currently bundled nightly, preserving the original backup.
    pub fn upgrade(
        target_directory: &Path,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<bool, AppError> {
        let Some(pack_directory) = PackLocator::find(Self::PACK_ID) else {
            return Err(AppError::new(fgm_domain::error::ErrorCode::PackNotFound)
                .with("pack", Self::PACK_ID));
        };
        Self::upgrade_from(&pack_directory, target_directory, app_version, paths)
    }

    pub(crate) fn upgrade_from(
        pack_directory: &Path,
        target_directory: &Path,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<bool, AppError> {
        let store = BackupStore::new(paths.backups());
        let previous = store
            .load_manifest(Self::FAMILY, target_directory)?
            .ok_or_else(|| {
                AppError::new(fgm_domain::error::ErrorCode::ManifestMissing)
                    .with("family", Self::FAMILY)
            })?;
        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        if previous.pack_version.is_empty() || !is_newer_pack(&pack.version, &previous.pack_version)
        {
            return Ok(false);
        }
        let options = BTreeMap::new();
        let plan = PackDeploymentPlanner::plan(
            &pack,
            pack_directory,
            target_directory,
            &options,
            &[],
            Some(app_version),
        )?;
        let game_exe = LibraryService::list(paths)
            .into_iter()
            .find(|game| path_key(&game.target_directory) == path_key(target_directory))
            .and_then(|game| game.render_exe);
        let applied = DeploymentEngine::apply(
            &plan.files,
            target_directory,
            Self::FAMILY,
            &pack.id,
            &pack.version,
            &options,
            &pack.owned_directories,
            game_exe.as_deref(),
            &paths.backups(),
            &paths.state().join("locks"),
            &AtomicBool::new(false),
            None,
        );
        if let Err(ref error) = applied {
            // Only revert manifest to `previous` if rollback completely restored
            // the previous files on disk; on a partial rollback, keep the Partial
            // manifest so mixed files on disk are accurately tracked.
            let rollback_complete = error
                .context
                .iter()
                .any(|(key, value)| key == "rollback" && value == "complete");
            if rollback_complete {
                let _ = store.save_manifest(&previous);
            }
        }
        applied?;
        Ok(true)
    }

    /// Removes only a REFramework deployment recorded by this app.
    pub fn uninstall(target_directory: &Path, paths: &AppPaths) -> Result<bool, AppError> {
        Ok(Self::uninstall_report(target_directory, paths)?.is_some())
    }

    /// Removes a recorded REFramework deployment and returns its `RestoreReport`.
    pub fn uninstall_report(
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<Option<crate::deployment::RestoreReport>, AppError> {
        let store = BackupStore::new(paths.backups());
        if store
            .load_manifest(Self::FAMILY, target_directory)?
            .is_none()
        {
            return Ok(None);
        }
        let report = DeploymentEngine::restore(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
        )?;
        Ok(Some(report))
    }
}

#[cfg(test)]
#[path = "reframework_tests.rs"]
mod tests;
