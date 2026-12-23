use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::DeploymentEngine;
use crate::library::{LibraryService, path_key, render_exe_for_target};
use crate::paths::AppPaths;
use crate::process::GameProcessProbe;
use crate::smooth_motion::{SmProfileStore, SmoothMotionComponents, SmoothMotionService};

/// Cleanly uninstalls a bundled (`smooth-motion.rtx30` / `smooth-motion.rtx20`)
/// manifested deployment when a newer bundled pack version ships: verifies the
/// game is not running, restores component files via `DeploymentEngine`, turns
/// off and restores the NVIDIA driver profile, and deletes `RTXMFG/`.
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
    let flux_dir = target.join("fluxmotion");
    let _ = std::fs::remove_dir_all(flux_dir.join("logs"));
    let _ = std::fs::remove_dir(&flux_dir);
    Ok(())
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
