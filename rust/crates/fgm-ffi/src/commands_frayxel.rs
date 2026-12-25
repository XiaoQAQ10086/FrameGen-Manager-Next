use std::path::Path;

use fgm_domain::error::AppError;
use fgm_domain::version::VERSION;
use fgm_infra::frayxel::{FRAYXEL_PACK_ID, FrayxelConfig, FrayxelService};
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::PackLocator;
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, log_event, parse};
use super::commands_operation::{begin, finish_op};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrayxelDeployRequest {
    target_dir: String,
    #[serde(default)]
    game_exe: Option<String>,
    #[serde(default)]
    proxy_slot: Option<String>,
    #[serde(default = "default_mode")]
    mode: String,
    #[serde(default = "default_multiplier")]
    multiplier: u8,
    #[serde(default = "default_shortcut")]
    shortcut_key: String,
    #[serde(default)]
    app_version: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

fn default_mode() -> String {
    "standard".to_string()
}

const fn default_multiplier() -> u8 {
    2
}

fn default_shortcut() -> String {
    "0x2D".to_string()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrayxelConfigRequest {
    target_dir: String,
    #[serde(default)]
    game_exe: Option<String>,
    #[serde(default = "default_mode")]
    mode: String,
    #[serde(default = "default_multiplier")]
    multiplier: u8,
    #[serde(default = "default_shortcut")]
    shortcut_key: String,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrayxelRestoreRequest {
    target_dir: String,
    #[serde(default)]
    game_exe: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn frayxel_pack_info() -> Result<Value, AppError> {
    let dir = PackLocator::find(FRAYXEL_PACK_ID);
    let pack = dir
        .as_deref()
        .and_then(|path| PackJson::load(&path.join("pack.json")).ok());
    Ok(json!({
        "ok": true,
        "packId": FRAYXEL_PACK_ID,
        "version": pack.as_ref().map(|item| item.version.clone()),
        "displayName": pack.as_ref().map(|item| item.display_name.clone()),
        "directory": dir.map(|path| path.display().to_string()),
    }))
}

pub(crate) fn frayxel_deploy(request: &str) -> Result<Value, AppError> {
    let request: FrayxelDeployRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let exe = request
        .game_exe
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new)
        .map(absolute)
        .transpose()?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let app_version = request.app_version.unwrap_or_else(|| VERSION.to_string());
    let config = FrayxelConfig {
        mode: request.mode,
        multiplier: request.multiplier,
        shortcut_key: request.shortcut_key,
        proxy_slot: request.proxy_slot,
    };

    let operation = begin("deploy");
    let result = FrayxelService::deploy(
        &target,
        exe.as_deref(),
        &config,
        &app_version,
        &paths,
        &operation.cancelled,
        Some(operation.as_ref()),
    );
    finish_op(&operation);
    let report = result?;
    let warnings = report.warnings.len().to_string();
    log_event(
        &paths,
        "info",
        "frayxel deploy",
        &[
            ("target", &target.display().to_string()),
            ("mode", &config.mode),
            ("multiplier", &config.multiplier.to_string()),
            ("shortcutKey", &config.shortcut_key),
            ("files", &report.files_written.to_string()),
            ("warnings", &warnings),
        ],
    );
    Ok(json!({
        "ok": true,
        "filesWritten": report.files_written,
        "filesBackedUp": report.files_backed_up,
        "warnings": report.warnings,
    }))
}

pub(crate) fn frayxel_update_config(request: &str) -> Result<Value, AppError> {
    let request: FrayxelConfigRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let exe = request
        .game_exe
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new)
        .map(absolute)
        .transpose()?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let config = FrayxelConfig {
        mode: request.mode,
        multiplier: request.multiplier,
        shortcut_key: request.shortcut_key,
        proxy_slot: None,
    };
    let saved = FrayxelService::update_config(&target, exe.as_deref(), &config, &paths)?;
    log_event(
        &paths,
        "info",
        "frayxel config updated",
        &[
            ("target", &target.display().to_string()),
            ("mode", &saved.mode),
            ("multiplier", &saved.multiplier.to_string()),
            ("shortcutKey", &saved.shortcut_key),
        ],
    );
    Ok(json!({ "ok": true, "config": saved }))
}

pub(crate) fn frayxel_restore(request: &str) -> Result<Value, AppError> {
    let request: FrayxelRestoreRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let exe = request
        .game_exe
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new)
        .map(absolute)
        .transpose()?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let report = FrayxelService::restore(&target, exe.as_deref(), &paths)?;
    log_event(
        &paths,
        "info",
        "frayxel restore",
        &[
            ("target", &target.display().to_string()),
            ("restored", &report.restored_files.to_string()),
            ("removed", &report.removed_files.to_string()),
            ("conflicts", &report.conflicts.len().to_string()),
        ],
    );
    Ok(json!({
        "ok": true,
        "restoredFiles": report.restored_files,
        "removedFiles": report.removed_files,
        "conflicts": report.conflicts,
        "warnings": report.warnings,
    }))
}
