use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use fgm_domain::deployment::DeploymentManifest;
use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::{
    BackupStore, DeploymentEngine, RestoreOptions, RestoreReport, acquire_target_lock,
    clear_readonly,
};
use crate::hashing::FileHasher;
use crate::library::{LibraryService, path_key};
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::{AppPaths, TargetPath};
use crate::reframework::ReframeworkService;

use super::dlss5_config::Dlss5Config;
use super::dlss5_hotkey_queue::HotkeyQueue;
use super::dlss5_legacy_cleanup::{cleanup_csharp_reshade, is_csharp_manifest};
use super::dlss5_service::Dlss5Service;

impl Dlss5Service {
    /// Removes the DLSS5 pack while keeping the ReShade proxy and INI, so a
    /// user-installed ReShade stays usable.
    pub fn restore_keeping_reshade(
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<RestoreReport, AppError> {
        if crate::process::GameProcessProbe::is_directory_running(target_directory) {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", target_directory.display().to_string())
                .with("reason", "the game is still running"));
        }
        DeploymentEngine::restore_keeping(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
            &["proxy", "config"],
        )
    }

    /// Restores everything the install wrote, including the ReShade proxy and
    /// the default `ReShade.ini`. Files that were present before the install
    /// are restored from backup; files changed by the user are reported as
    /// conflicts and left untouched, so a third-party module that reused the
    /// proxy slot is never deleted.
    pub fn uninstall(target_directory: &Path, paths: &AppPaths) -> Result<RestoreReport, AppError> {
        Self::uninstall_with_options(target_directory, paths, true)
    }

    pub fn uninstall_with_options(
        target_directory: &Path,
        paths: &AppPaths,
        uninstall_reframework: bool,
    ) -> Result<RestoreReport, AppError> {
        if crate::process::GameProcessProbe::is_directory_running(target_directory) {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", target_directory.display().to_string())
                .with("reason", "the game is still running"));
        }
        let store = BackupStore::new(paths.backups());
        let previous = store.load_manifest(Self::FAMILY, target_directory)?;
        if previous.is_none() {
            return Self::uninstall_unmanaged(target_directory, paths, uninstall_reframework);
        }
        let vulkan = previous.as_ref().is_some_and(|manifest| {
            manifest
                .options
                .get("api")
                .is_some_and(|api| api == "vulkan")
        });
        let vulkan_ini_existed = previous.as_ref().is_some_and(|manifest| {
            manifest
                .options
                .get("vulkanIniExisted")
                .is_some_and(|flag| flag == "true")
        });
        let pack_directory = previous
            .as_ref()
            .and_then(|manifest| manifest.options.get("packDir"))
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_dir())
            .or_else(|| crate::packs::PackLocator::find(Self::PACK_ID));
        let game_exe = previous
            .as_ref()
            .and_then(|manifest| manifest.options.get("gameExe"))
            .map(std::path::PathBuf::from)
            .or_else(|| {
                // C# 2.x did not store the game executable in the manifest.
                // Recover it from the library by the deployed target directory.
                let target = path_key(target_directory);
                LibraryService::list(paths)
                    .into_iter()
                    .find(|game| path_key(&game.target_directory) == target)
                    .and_then(|game| game.render_exe)
            });
        let owned_ini = previous.as_ref().is_some_and(|manifest| {
            manifest.files.iter().any(|file| {
                file.relative_path.eq_ignore_ascii_case("ReShade.ini") && !file.existed_before
            })
        });
        let mut report = DeploymentEngine::restore_with_options(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
            RestoreOptions::tolerate_modified_created_configs(),
        )?;
        // C# 2.x manifests only track pack files. Its ReShade proxy and INI are
        // untracked, so a plain manifest restore leaves them behind; verify by
        // hash and remove them like the asset-update path does.
        if previous.as_ref().is_some_and(is_csharp_manifest)
            && let Some(manifest) = previous.as_ref()
        {
            cleanup_csharp_reshade(target_directory, manifest, paths, &mut report);
        }
        if owned_ini && report.conflicts.is_empty() {
            for name in ["ReShade.log", "ReShadePreset.ini"] {
                let p = target_directory.join(name);
                if p.is_file() {
                    let _ = clear_readonly(&p);
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        if vulkan {
            match (pack_directory, game_exe) {
                (Some(pack_directory), Some(game_exe)) => {
                    if let Err(error) = super::dlss5_vulkan::uninstall_vulkan_layer(
                        &pack_directory,
                        &game_exe,
                        paths,
                    ) {
                        report.warnings.push(format!(
                            "vulkan layer: {}",
                            super::dlss5_service::first_reason(&error)
                        ));
                    }
                }
                _ => report.warnings.push(
                    "vulkan layer: the original pack or game executable is unknown".to_string(),
                ),
            }
            if report.conflicts.is_empty() {
                let names: &[&str] = if vulkan_ini_existed {
                    &["ReShade.log", "ReShadePreset.ini"]
                } else {
                    &["ReShade.ini", "ReShade.log", "ReShadePreset.ini"]
                };
                for name in names {
                    let p = target_directory.join(name);
                    if p.is_file() {
                        let _ = clear_readonly(&p);
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
        if uninstall_reframework
            && let Some(ref_report) = ReframeworkService::uninstall_report(target_directory, paths)?
        {
            report.restored_files += ref_report.restored_files;
            report.removed_files += ref_report.removed_files;
            report.conflicts.extend(ref_report.conflicts);
            report.warnings.extend(ref_report.warnings);
        }
        Ok(report)
    }

    /// Removes a recognizable DLSS5 payload that has no manifest (for example
    /// files restored by hand or left by an older build). Only files matching
    /// the bundled pack hash are deleted; modified files are reported.
    fn uninstall_unmanaged(
        target_directory: &Path,
        paths: &AppPaths,
        uninstall_reframework: bool,
    ) -> Result<RestoreReport, AppError> {
        let pack_directory = PackLocator::find(Self::PACK_ID)
            .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("pack", Self::PACK_ID))?;
        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        let mut report = RestoreReport::default();
        let mut touched_directories: BTreeSet<PathBuf> = BTreeSet::new();
        for file in pack.files.iter().flatten() {
            let Ok(target) = TargetPath::combine(target_directory, &file.target) else {
                continue;
            };
            if !target.is_file() {
                continue;
            }
            let ours = super::dlss5_inspect::is_gitc_exclusive_target(&file.target)
                || file.sha256.as_deref().is_some_and(|expected| {
                    FileHasher::sha256_file(&target)
                        .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
                });
            if ours {
                if std::fs::remove_file(&target).is_ok() {
                    report.removed_files += 1;
                    if let Some(parent) = target.parent() {
                        touched_directories.insert(parent.to_path_buf());
                    }
                } else {
                    report.conflicts.push(file.target.clone());
                }
            } else {
                report.conflicts.push(file.target.clone());
            }
        }
        // A no-manifest deployment may contain a user-supplied model that no
        // longer matches the bundled pack hash. It lives at the fixed DLSS5
        // path, so an explicit uninstall must remove it too.
        let model = target_directory
            .join("GITC-Uplift")
            .join("nvngx_dlssnr.dll");
        if model.is_file() {
            report
                .conflicts
                .retain(|path| path != "GITC-Uplift/nvngx_dlssnr.dll");
            match std::fs::remove_file(&model) {
                Ok(()) => {
                    report.removed_files += 1;
                    if let Some(parent) = model.parent() {
                        touched_directories.insert(parent.to_path_buf());
                    }
                }
                Err(_) => report
                    .conflicts
                    .push("GITC-Uplift/nvngx_dlssnr.dll".to_string()),
            }
        }
        let mut directories: Vec<PathBuf> = touched_directories.into_iter().collect();
        directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        for directory in directories {
            if directory != target_directory && directory.starts_with(target_directory) {
                let _ = std::fs::remove_dir(directory);
            }
        }

        let mut manifest = DeploymentManifest {
            target_directory: target_directory.display().to_string(),
            ..Default::default()
        };
        let target = path_key(target_directory);
        if let Some(game_exe) = LibraryService::list(paths)
            .into_iter()
            .find(|game| path_key(&game.target_directory) == target)
            .and_then(|game| game.render_exe)
        {
            manifest
                .options
                .insert("gameExe".to_string(), game_exe.display().to_string());
        }
        cleanup_csharp_reshade(target_directory, &manifest, paths, &mut report);
        if uninstall_reframework
            && let Some(ref_report) = ReframeworkService::uninstall_report(target_directory, paths)?
        {
            report.restored_files += ref_report.restored_files;
            report.removed_files += ref_report.removed_files;
            report.conflicts.extend(ref_report.conflicts);
            report.warnings.extend(ref_report.warnings);
        }
        Ok(report)
    }

    /// Retries queued hotkey writes; returns how many were applied.
    pub fn process_hotkey_queue(paths: &AppPaths) -> Result<usize, AppError> {
        let entries = HotkeyQueue::load(paths)?;
        let mut remaining = Vec::new();
        let mut applied = 0;
        for entry in entries {
            let exe = entry.exe_path.as_deref().map(Path::new);
            if exe.is_some_and(crate::process::GameProcessProbe::is_running) {
                remaining.push(entry);
                continue;
            }
            match Self::apply_hotkey_now(Path::new(&entry.target_dir), entry.virtual_key, paths) {
                Ok(()) => applied += 1,
                Err(error) if is_locked(&error) => remaining.push(entry),
                Err(_) => {}
            }
        }
        HotkeyQueue::save(paths, &remaining)?;
        Ok(applied)
    }

    pub(super) fn apply_hotkey_now(
        target_directory: &Path,
        virtual_key: u32,
        paths: &AppPaths,
    ) -> Result<(), AppError> {
        let _lock =
            acquire_target_lock(&paths.state().join("locks"), Self::FAMILY, target_directory)?;
        let store = BackupStore::new(paths.backups());
        let Some(mut manifest) = store.load_manifest(Self::FAMILY, target_directory)? else {
            return Err(AppError::new(ErrorCode::ManifestMissing)
                .with("path", target_directory.display().to_string())
                .with("family", Self::FAMILY));
        };
        let ini_path = TargetPath::combine(target_directory, "ReShade.ini")?;
        Dlss5Config::set_hotkey(&ini_path, virtual_key)?;

        let size = std::fs::metadata(&ini_path)
            .map_err(|error| {
                AppError::new(ErrorCode::FileNotFound)
                    .with("path", ini_path.display().to_string())
                    .with("reason", error.to_string())
            })?
            .len() as i64;
        let hash = FileHasher::sha256_file(&ini_path)?;
        for record in &mut manifest.files {
            if record.relative_path.eq_ignore_ascii_case("ReShade.ini") {
                record.sha256 = hash.clone();
                record.size = size;
            }
        }
        store.save_manifest(&manifest)
    }
}

pub(super) fn is_locked(error: &AppError) -> bool {
    matches!(error.code, ErrorCode::FileLocked | ErrorCode::AccessDenied)
}
