use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::{BackupStore, DeploymentEngine};
use crate::library::{LibraryService, path_key, render_exe_for_target};
use crate::packs::FLUXMOTION_PACK_ID;
use crate::paths::AppPaths;
use crate::process::GameProcessProbe;
use crate::smooth_motion::{SmProfileStore, SmoothMotionComponents, SmoothMotionService};

use super::{AssetFailure, AssetUpdateReport, ClearedAsset, first_reason};

/// Cleanly uninstalls a legacy (`smooth-motion.rtx30` / `smooth-motion.rtx20`)
/// manifested deployment: verifies the game is not running, restores and turns
/// off the NVIDIA driver profile using the real executable, removes legacy
/// component files via `DeploymentEngine`, and deletes `RTXMFG/`.
pub(super) fn clear_manifested_legacy(target: &Path, paths: &AppPaths) -> Result<(), AppError> {
    let executable = resolve_executable(target, paths);
    ensure_not_running(target, executable.as_deref())?;

    let report = DeploymentEngine::restore(
        SmoothMotionComponents::FAMILY,
        target,
        &paths.backups(),
        &paths.state().join("locks"),
    )?;
    if !report.conflicts.is_empty() {
        return Err(AppError::new(ErrorCode::Conflict).with("reason", report.conflicts.join(", ")));
    }

    disable_and_restore_driver(target, executable.as_deref(), paths);
    let _ = std::fs::remove_dir_all(target.join("RTXMFG"));
    Ok(())
}

/// Sweeps library games that have no `smooth-motion.fluxmotion` manifest but
/// still carry orphaned legacy `rtx30` / `rtx20` DLLs (matched strictly by
/// SHA-256) or an orphaned `sm-profiles` driver record from older app versions.
///
/// Returns `true` if any reachable cleanup was deferred (e.g. offline drive) so
/// the caller skips persisting the reconciliation fingerprint.
pub(super) fn sweep_orphaned_legacy(
    paths: &AppPaths,
    new_version: &str,
    already_seen: &mut HashSet<(String, PathBuf)>,
    report: &mut AssetUpdateReport,
) -> bool {
    let mut deferred = false;
    let backup_store = BackupStore::new(paths.backups());
    let profile_store = SmProfileStore::new(paths.backups().join("sm-profiles"));

    for game in LibraryService::list(paths) {
        let Ok(target) = std::path::absolute(&game.target_directory) else {
            continue;
        };
        if !already_seen.insert(("smooth-motion".to_string(), target.clone())) {
            continue;
        }
        // Never touch games already migrated to FluxMotion.
        if let Ok(Some(manifest)) =
            backup_store.load_manifest(SmoothMotionComponents::FAMILY, &target)
            && manifest.pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID)
        {
            continue;
        }
        let has_profile = profile_store.load(&target).ok().flatten().is_some();
        if !target.is_dir() {
            if has_profile {
                deferred = true;
            }
            continue;
        }

        let has_legacy_files = SmoothMotionComponents::has_legacy_orphan_files(&target);
        if !has_legacy_files && !has_profile {
            continue;
        }

        if let Err(error) = ensure_not_running(&target, game.render_exe.as_deref()) {
            report.failed.push(AssetFailure {
                family: "smooth-motion".to_string(),
                target_directory: target.display().to_string(),
                code: format!("{:?}", error.code),
                reason: first_reason(&error),
            });
            continue;
        }

        let removed = SmoothMotionComponents::remove_legacy_orphan_files(&target);
        disable_and_restore_driver(&target, game.render_exe.as_deref(), paths);
        if removed > 0 || target.join("RTXMFG").is_dir() {
            let _ = std::fs::remove_dir_all(target.join("RTXMFG"));
        }
        if removed > 0 || has_profile {
            report.cleared.push(ClearedAsset {
                family: "smooth-motion".to_string(),
                target_directory: target.display().to_string(),
                old_version: "legacy".to_string(),
                new_version: new_version.to_string(),
            });
        }
    }

    // Also sweep any leftover sm-profiles records for removed/unlisted games
    // that do not have a FluxMotion manifest.
    let profiles_dir = paths.backups().join("sm-profiles");
    if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(record) =
                serde_json::from_slice::<crate::smooth_motion::SmProfileRecord>(&bytes)
            else {
                continue;
            };
            let exe = PathBuf::from(&record.exe_path);
            let Some(parent) = exe.parent() else {
                continue;
            };
            let Ok(target) = std::path::absolute(parent) else {
                continue;
            };
            if !already_seen.insert(("smooth-motion".to_string(), target.clone())) {
                continue;
            }
            if let Ok(Some(manifest)) =
                backup_store.load_manifest(SmoothMotionComponents::FAMILY, &target)
                && manifest.pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID)
            {
                continue;
            }
            if target.is_dir() && ensure_not_running(&target, Some(&exe)).is_err() {
                deferred = true;
                continue;
            }
            let removed = if target.is_dir() {
                SmoothMotionComponents::remove_legacy_orphan_files(&target)
            } else {
                0
            };
            disable_and_restore_driver(&target, Some(&exe), paths);
            if target.is_dir() && (removed > 0 || target.join("RTXMFG").is_dir()) {
                let _ = std::fs::remove_dir_all(target.join("RTXMFG"));
            }
            report.cleared.push(ClearedAsset {
                family: "smooth-motion".to_string(),
                target_directory: target.display().to_string(),
                old_version: "legacy".to_string(),
                new_version: new_version.to_string(),
            });
        }
    }
    deferred
}

fn resolve_executable(target: &Path, paths: &AppPaths) -> Option<PathBuf> {
    let profile_store = SmProfileStore::new(paths.backups().join("sm-profiles"));
    if let Ok(Some(record)) = profile_store.load(target)
        && !record.exe_path.trim().is_empty()
        && let Ok(abs) = std::path::absolute(Path::new(&record.exe_path))
    {
        return Some(abs);
    }
    render_exe_for_target(paths, target).or_else(|| {
        let key = path_key(target);
        LibraryService::removed(paths)
            .into_iter()
            .find(|game| path_key(&game.target_directory) == key)
            .and_then(|game| game.render_exe)
    })
}

fn ensure_not_running(target: &Path, executable: Option<&Path>) -> Result<(), AppError> {
    let running = match executable {
        Some(exe) => GameProcessProbe::is_running(exe),
        None => GameProcessProbe::is_directory_running(target),
    };
    if running {
        let path = executable.unwrap_or(target).display().to_string();
        return Err(AppError::new(ErrorCode::GameRunning)
            .with("path", path)
            .with("reason", "the game is still running"));
    }
    Ok(())
}

fn disable_and_restore_driver(target: &Path, executable: Option<&Path>, paths: &AppPaths) {
    let fallback = target.join("game.exe");
    let exe = executable.unwrap_or(&fallback);
    let game_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("game");
    let _ = SmoothMotionService::restore(game_name, exe, paths.root());
    // If no sm-profiles record existed (e.g. wiped cache) yet the driver toggle
    // is still switched on, turn it off explicitly so no stale NVAPI state remains.
    if executable.is_some() && SmoothMotionService::inspect(exe).enabled == Some(true) {
        let _ = SmoothMotionService::set(game_name, exe, false, paths.root());
    }
}
