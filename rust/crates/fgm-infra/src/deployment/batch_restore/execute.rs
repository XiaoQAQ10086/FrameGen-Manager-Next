use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::error::{AppError, ErrorCode};

use crate::anr::AnrDeploymentService;
use crate::deployment::{
    BackupStore, DeploymentEngine, DeploymentProgress, RestoreReport, invalidate_fingerprint,
};
use crate::dlss5::Dlss5Service;
use crate::gpu_spoof::{GpuRestoreMode, GpuSpoofService};
use crate::library::{LibraryService, path_key, render_exe_for_target};
use crate::paths::AppPaths;
use crate::process::GameProcessProbe;
use crate::reframework::ReframeworkService;
use crate::smooth_motion::{SmProfileStore, SmoothMotionComponents, SmoothMotionFacade};

use super::{BatchRestoreItemResult, BatchRestoreReport, BatchRestoreService, BatchRestoreTarget};

impl BatchRestoreService {
    /// Serially restores every requested target, never aborting the whole batch
    /// when an individual item fails or reports file conflicts.
    pub fn execute(
        targets: &[BatchRestoreTarget],
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
    ) -> BatchRestoreReport {
        if let Some(progress) = progress {
            progress.start(targets.len());
        }

        let mut report = BatchRestoreReport::default();
        let mut mutated_files = false;

        for (index, target) in targets.iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                report.cancelled = true;
                for remaining in &targets[index..] {
                    report.results.push(cancelled_result(remaining));
                }
                break;
            }

            let item_result = execute_one(target, paths);
            if item_result.category == "gpu-spoof" && item_result.status == "restored" {
                report.reboot_required = true;
            } else if matches!(item_result.status.as_str(), "restored" | "conflict") {
                mutated_files = true;
            }
            report.results.push(item_result);

            if let Some(progress) = progress {
                progress.advance();
            }
        }

        if mutated_files {
            invalidate_fingerprint(paths);
        }
        report
    }
}

fn execute_one(target: &BatchRestoreTarget, paths: &AppPaths) -> BatchRestoreItemResult {
    if target.category == "gpu-spoof" {
        return restore_gpu_spoof(target, paths);
    }

    let Some(raw_dir) = target
        .target_dir
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    else {
        return failed_result(
            target,
            AppError::new(ErrorCode::InvalidArgument).with("reason", "targetDir is required"),
        );
    };

    let raw_path = Path::new(raw_dir);
    if !raw_path.is_absolute() {
        return failed_result(
            target,
            AppError::new(ErrorCode::InvalidArgument)
                .with("path", raw_dir.to_string())
                .with("reason", "targetDir must be absolute"),
        );
    }
    let target_dir = match std::path::absolute(raw_path) {
        Ok(path) => path,
        Err(_) => {
            return failed_result(
                target,
                AppError::new(ErrorCode::InvalidArgument)
                    .with("path", raw_dir.to_string())
                    .with("reason", "targetDir must be absolute"),
            );
        }
    };

    // Never touch or remove backup manifests for offline external drives.
    if !target_dir.is_dir() {
        return BatchRestoreItemResult {
            category: target.category.clone(),
            game_name: display_name(target),
            target_dir: Some(target_dir.to_string_lossy().into_owned()),
            status: "skipped".to_string(),
            restored_files: 0,
            removed_files: 0,
            conflicts: Vec::new(),
            warnings: Vec::new(),
            error_code: Some("TargetUnreachable".to_string()),
            error_context: vec![("path".to_string(), target_dir.display().to_string())],
        };
    }

    let executable = resolve_executable(target, &target_dir, paths);
    let running = match executable.as_deref() {
        Some(exe) => GameProcessProbe::is_running(exe),
        None => GameProcessProbe::is_directory_running(&target_dir),
    };
    if running {
        let running_path = executable
            .as_deref()
            .unwrap_or(&target_dir)
            .display()
            .to_string();
        return failed_result(
            target,
            AppError::new(ErrorCode::GameRunning)
                .with("path", running_path)
                .with("reason", "the game is still running"),
        );
    }

    match target.category.as_str() {
        "framegen" => restore_framegen(target, &target_dir, paths),
        "smooth-motion" => restore_smooth_motion(target, &target_dir, executable.as_deref(), paths),
        "dlss5" => wrap_report(
            target,
            Dlss5Service::uninstall_with_options(&target_dir, paths, false),
        ),
        "anr" => wrap_report(
            target,
            AnrDeploymentService::restore_with_exe(&target_dir, executable.as_deref(), paths),
        ),
        "frayxel" => wrap_report(
            target,
            crate::frayxel::FrayxelService::restore(&target_dir, executable.as_deref(), paths),
        ),
        "reframework" => restore_reframework(target, &target_dir, paths),
        other => failed_result(
            target,
            AppError::new(ErrorCode::InvalidArgument).with("category", other.to_string()),
        ),
    }
}

fn restore_framegen(
    target: &BatchRestoreTarget,
    target_dir: &Path,
    paths: &AppPaths,
) -> BatchRestoreItemResult {
    let outcome = DeploymentEngine::restore(
        "framegen.sm86",
        target_dir,
        &paths.backups(),
        &paths.state().join("locks"),
    );
    if let Ok(report) = &outcome
        && report.conflicts.is_empty()
    {
        let runtime = target_dir.join("dlssg_sm86");
        let _ = std::fs::remove_dir_all(runtime.join("logs"));
        let _ = std::fs::remove_dir_all(runtime.join("jit"));
        let _ = std::fs::remove_dir(&runtime);
    }
    wrap_report(target, outcome)
}

fn restore_smooth_motion(
    target: &BatchRestoreTarget,
    target_dir: &Path,
    executable: Option<&Path>,
    paths: &AppPaths,
) -> BatchRestoreItemResult {
    let game_name = display_name(target);
    if let Some(exe) = executable {
        match SmoothMotionFacade::restore_with_report(&game_name, exe, target_dir, paths) {
            Ok((_, report)) => wrap_report(target, Ok(report)),
            Err(error) => failed_result(target, error),
        }
    } else {
        let outcome = SmoothMotionComponents::restore(target_dir, paths);
        if let Ok(report) = &outcome
            && report.conflicts.is_empty()
        {
            let _ = std::fs::remove_dir_all(target_dir.join("RTXMFG"));
            let flux = target_dir.join("fluxmotion");
            let _ = std::fs::remove_dir_all(flux.join("logs"));
            let _ = std::fs::remove_dir(&flux);
        }
        wrap_report(target, outcome)
    }
}

fn restore_reframework(
    target: &BatchRestoreTarget,
    target_dir: &Path,
    paths: &AppPaths,
) -> BatchRestoreItemResult {
    let store = BackupStore::new(paths.backups());
    match store.load_manifest(ReframeworkService::FAMILY, target_dir) {
        Ok(Some(_)) => wrap_report(
            target,
            DeploymentEngine::restore(
                ReframeworkService::FAMILY,
                target_dir,
                &paths.backups(),
                &paths.state().join("locks"),
            ),
        ),
        // Already removed earlier in the same batch (e.g. by DLSS5 full uninstall).
        Ok(None) => wrap_report(target, Ok(RestoreReport::default())),
        Err(error) => failed_result(target, error),
    }
}

fn restore_gpu_spoof(target: &BatchRestoreTarget, paths: &AppPaths) -> BatchRestoreItemResult {
    let adapter_index = target.adapter_index.unwrap_or(0);
    match GpuSpoofService::restore_audited(paths, adapter_index, GpuRestoreMode::Backup) {
        Ok(outcome) => {
            let mut warnings = outcome.legacy_warnings;
            if let Some(code) = outcome.acl_restore_error {
                warnings.push(format!("gpu spoof ACL restore returned Win32 code {code}"));
            }
            BatchRestoreItemResult {
                category: target.category.clone(),
                game_name: display_name(target),
                target_dir: None,
                status: "restored".to_string(),
                restored_files: 0,
                removed_files: 0,
                conflicts: Vec::new(),
                warnings,
                error_code: None,
                error_context: Vec::new(),
            }
        }
        Err(error) => failed_result(target, error),
    }
}

fn resolve_executable(
    target: &BatchRestoreTarget,
    target_dir: &Path,
    paths: &AppPaths,
) -> Option<PathBuf> {
    if let Some(raw) = target
        .exe_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        && let Ok(abs) = std::path::absolute(Path::new(raw))
    {
        return Some(abs);
    }
    if target.category == "smooth-motion" {
        let store = SmProfileStore::new(paths.backups().join("sm-profiles"));
        if let Ok(Some(record)) = store.load(target_dir)
            && !record.exe_path.trim().is_empty()
            && let Ok(abs) = std::path::absolute(Path::new(&record.exe_path))
        {
            return Some(abs);
        }
    }
    render_exe_for_target(paths, target_dir).or_else(|| {
        let key = path_key(target_dir);
        LibraryService::removed(paths)
            .into_iter()
            .find(|game| path_key(&game.target_directory) == key)
            .and_then(|game| game.render_exe)
    })
}

fn wrap_report(
    target: &BatchRestoreTarget,
    outcome: Result<RestoreReport, AppError>,
) -> BatchRestoreItemResult {
    match outcome {
        Ok(report) => BatchRestoreItemResult {
            category: target.category.clone(),
            game_name: display_name(target),
            target_dir: target.target_dir.clone(),
            status: if report.conflicts.is_empty() {
                "restored".to_string()
            } else {
                "conflict".to_string()
            },
            restored_files: report.restored_files,
            removed_files: report.removed_files,
            conflicts: report.conflicts,
            warnings: report.warnings,
            error_code: None,
            error_context: Vec::new(),
        },
        Err(error) => failed_result(target, error),
    }
}

fn failed_result(target: &BatchRestoreTarget, error: AppError) -> BatchRestoreItemResult {
    BatchRestoreItemResult {
        category: target.category.clone(),
        game_name: display_name(target),
        target_dir: target.target_dir.clone(),
        status: "failed".to_string(),
        restored_files: 0,
        removed_files: 0,
        conflicts: Vec::new(),
        warnings: Vec::new(),
        error_code: Some(format!("{:?}", error.code)),
        error_context: error.context,
    }
}

fn cancelled_result(target: &BatchRestoreTarget) -> BatchRestoreItemResult {
    BatchRestoreItemResult {
        category: target.category.clone(),
        game_name: display_name(target),
        target_dir: target.target_dir.clone(),
        status: "cancelled".to_string(),
        restored_files: 0,
        removed_files: 0,
        conflicts: Vec::new(),
        warnings: Vec::new(),
        error_code: Some("OperationCancelled".to_string()),
        error_context: Vec::new(),
    }
}

fn display_name(target: &BatchRestoreTarget) -> String {
    target
        .game_name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            target
                .target_dir
                .as_deref()
                .and_then(|dir| Path::new(dir).file_name())
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| target.category.clone())
}
