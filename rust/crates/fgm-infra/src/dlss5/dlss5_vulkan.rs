use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use fgm_domain::error::{AppError, ErrorCode};

use crate::process::ProcessRunner;

pub(super) fn vulkan_layer_present() -> bool {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .is_some_and(|root| root.join("ReShade").join("ReShade64.json").is_file())
}

pub(super) fn install_vulkan_layer(
    setup_path: &Path,
    game_exe: &Path,
    target_directory: &Path,
    cancelled: &AtomicBool,
) -> Result<(), AppError> {
    if !crate::platform::is_elevated() {
        return Err(AppError::new(ErrorCode::AccessDenied).with(
            "reason",
            "administrator rights are required for the Vulkan layer",
        ));
    }
    let arguments = vec![
        game_exe.display().to_string(),
        "--headless".to_string(),
        "--api".to_string(),
        "vulkan".to_string(),
    ];
    let result = ProcessRunner::run(
        setup_path,
        &arguments,
        Some(target_directory),
        Duration::from_secs(240),
        cancelled,
    )?;
    if result.timed_out {
        return Err(AppError::new(ErrorCode::OperationTimedOut)
            .with("reason", "the ReShade setup did not finish"));
    }
    if result.exit_code != 0 {
        return Err(AppError::new(ErrorCode::Internal)
            .with("exitCode", result.exit_code.to_string())
            .with("reason", "the ReShade setup failed"));
    }
    Ok(())
}

pub(super) fn uninstall_vulkan_layer(
    pack_directory: &Path,
    game_exe: &Path,
    paths: &crate::paths::AppPaths,
) -> Result<(), AppError> {
    if !crate::platform::is_elevated() {
        return Err(AppError::new(ErrorCode::AccessDenied).with(
            "reason",
            "administrator rights are required for the Vulkan layer",
        ));
    }
    let pack = crate::pack_json::PackJson::load(&pack_directory.join("pack.json"))?;
    let setup_path = super::reshade_installer::ReShadeInstaller::resolve_bundled_vulkan_installer(
        pack_directory,
        &pack,
        fgm_domain::version::VERSION,
        paths,
    )?;
    let arguments = [
        game_exe.display().to_string(),
        "--headless".to_string(),
        "--elevated".to_string(),
        "--api".to_string(),
        "vulkan".to_string(),
        "--state".to_string(),
        "uninstall".to_string(),
    ];
    let result = ProcessRunner::run(
        &setup_path,
        &arguments,
        Some(pack_directory),
        Duration::from_secs(120),
        &AtomicBool::new(false),
    )?;
    if result.timed_out {
        return Err(AppError::new(ErrorCode::OperationTimedOut)
            .with("reason", "the ReShade uninstall did not finish"));
    }
    if result.exit_code != 0 {
        return Err(AppError::new(ErrorCode::Internal)
            .with("exitCode", result.exit_code.to_string())
            .with("reason", "the ReShade uninstall failed"));
    }
    Ok(())
}
