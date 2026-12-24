use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;
use fgm_domain::pack::IniSetting;
use fgm_domain::version::VERSION;
use fgm_infra::deployment::DeploymentInspector;
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::PackLocator;
use fgm_infra::paths::AppPaths;
use fgm_infra::smooth_motion::{
    LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID, SmoothMotionChange, SmoothMotionComponents,
    SmoothMotionConfig, SmoothMotionDeployOptions,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, parse};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmInspectRequest {
    exe_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmEnableRequest {
    game: String,
    exe_path: String,
    target_dir: String,
    #[serde(default)]
    proxy_slot: Option<String>,
    #[serde(default)]
    chain_existing: bool,
    #[serde(default)]
    source_fps_cap: Option<String>,
    #[serde(default)]
    toggle_key: Option<String>,
    #[serde(default)]
    logging: Option<bool>,
    #[serde(default)]
    ini: Vec<IniSetting>,
    #[serde(default)]
    app_version: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmUpdateConfigRequest {
    game: String,
    #[serde(default)]
    exe_path: Option<String>,
    target_dir: String,
    #[serde(default)]
    source_fps_cap: Option<String>,
    #[serde(default)]
    toggle_key: Option<String>,
    #[serde(default)]
    logging: Option<bool>,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmChangeRequest {
    game: String,
    exe_path: String,
    target_dir: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn sm_inspect(request: &str) -> Result<Value, AppError> {
    let request: SmInspectRequest = parse(request)?;
    let executable = absolute(Path::new(&request.exe_path))?;
    let state = fgm_infra::smooth_motion::SmoothMotionService::inspect(&executable);
    Ok(json!({
        "ok": true,
        "enabled": state.enabled,
        "profiles": state.profile_names,
        "ours": state.ours,
        "detail": state.detail,
    }))
}

pub(crate) fn sm_enable(request: &str) -> Result<Value, AppError> {
    let request: SmEnableRequest = parse(request)?;
    let executable = absolute(Path::new(&request.exe_path))?;
    let target_directory = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let route = fgm_infra::gpu::GpuDetector::detect_cached(&paths)
        .map_or(GpuRoute::Unsupported, |gpu| gpu.route);
    for (family, owner) in [
        ("framegen.sm86", "framegen"),
        ("anr", "anr"),
        ("frayxel", "frayxel"),
    ] {
        let other =
            DeploymentInspector::inspect(family, &target_directory, &paths.backups(), None)?;
        if other.has_manifest && other.state != fgm_domain::deployment::DeploymentState::NotDeployed
        {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("owner", owner)
                .with(
                    "reason",
                    "another frame generation mode is already deployed",
                ));
        }
    }
    let app_version = request.app_version.unwrap_or_else(|| VERSION.to_string());
    let config = Some(SmoothMotionConfig {
        source_fps_cap: request.source_fps_cap.unwrap_or_else(|| "auto".to_string()),
        toggle_key: request.toggle_key.unwrap_or_else(|| "F11".to_string()),
        logging: request.logging.unwrap_or(false),
    });
    let options = SmoothMotionDeployOptions {
        proxy_slot: request.proxy_slot,
        chain_existing: request.chain_existing,
        ini: request.ini,
        config,
    };
    let outcome = fgm_infra::smooth_motion::SmoothMotionFacade::enable_with_options(
        route,
        &request.game,
        &executable,
        &target_directory,
        &options,
        &app_version,
        &paths,
    );
    finish(&paths, "sm enable", &request.game, outcome)
}

pub(crate) fn sm_update_config(request: &str) -> Result<Value, AppError> {
    let request: SmUpdateConfigRequest = parse(request)?;
    let target_directory = absolute(Path::new(&request.target_dir))?;
    let executable = request
        .exe_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new)
        .map(absolute)
        .transpose()?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let route = fgm_infra::gpu::GpuDetector::detect_cached(&paths)
        .map_or(GpuRoute::Unsupported, |gpu| gpu.route);
    let config = SmoothMotionConfig {
        source_fps_cap: request.source_fps_cap.unwrap_or_else(|| "auto".to_string()),
        toggle_key: request.toggle_key.unwrap_or_else(|| "F11".to_string()),
        logging: request.logging.unwrap_or(false),
    };
    let saved = SmoothMotionComponents::update_config(
        route,
        &target_directory,
        executable.as_deref(),
        &config,
        &paths,
    )?;
    super::commands::log_event(
        &paths,
        "info",
        "sm updateConfig",
        &[
            ("game", &request.game),
            ("sourceFpsCap", &saved.source_fps_cap),
            ("toggleKey", &saved.toggle_key),
            ("logging", if saved.logging { "1" } else { "0" }),
        ],
    );
    Ok(json!({
        "ok": true,
        "sourceFpsCap": saved.source_fps_cap,
        "toggleKey": saved.toggle_key,
        "logging": saved.logging,
    }))
}

pub(crate) fn sm_disable(request: &str) -> Result<Value, AppError> {
    let request: SmChangeRequest = parse(request)?;
    let executable = absolute(Path::new(&request.exe_path))?;
    let target_directory = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let outcome = fgm_infra::smooth_motion::SmoothMotionFacade::disable(
        &request.game,
        &executable,
        &target_directory,
        &paths,
    );
    finish(&paths, "sm disable", &request.game, outcome)
}

pub(crate) fn sm_restore(request: &str) -> Result<Value, AppError> {
    let request: SmChangeRequest = parse(request)?;
    let executable = absolute(Path::new(&request.exe_path))?;
    let target_directory = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let outcome = fgm_infra::smooth_motion::SmoothMotionFacade::restore(
        &request.game,
        &executable,
        &target_directory,
        &paths,
    );
    finish(&paths, "sm restore", &request.game, outcome)
}

fn finish(
    paths: &AppPaths,
    action: &str,
    game: &str,
    outcome: Result<SmoothMotionChange, AppError>,
) -> Result<Value, AppError> {
    match outcome {
        Ok(change) => {
            super::commands::log_event(paths, "info", action, &[("game", game)]);
            Ok(change_json(change))
        }
        Err(error) => {
            log_failure(paths, action, game, &error);
            Err(error)
        }
    }
}

/// Records why a toggle failed; the dialog only shows the code, the log keeps
/// the NVAPI status and reason that explain it.
fn log_failure(paths: &AppPaths, action: &str, game: &str, error: &AppError) {
    let code = format!("{:?}", error.code);
    let field = |key: &str| {
        error
            .context
            .iter()
            .find(|(name, _)| name == key)
            .map_or("", |(_, value)| value.as_str())
    };
    super::commands::log_event(
        paths,
        "warn",
        &format!("{action} failed"),
        &[
            ("game", game),
            ("code", code.as_str()),
            ("reason", field("reason")),
            ("operation", field("operation")),
            ("status", field("status")),
        ],
    );
}

fn change_json(change: fgm_infra::smooth_motion::SmoothMotionChange) -> Value {
    json!({
        "ok": change.ok,
        "enabled": change.enabled,
        "profiles": change.profile_names,
        "detail": change.detail,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmInspectManyRequest {
    exe_paths: Vec<String>,
}

pub(crate) fn sm_inspect_many(request: &str) -> Result<Value, AppError> {
    let request: SmInspectManyRequest = parse(request)?;
    let mut valid_indices = Vec::new();
    let mut executables = Vec::new();
    for (index, raw) in request.exe_paths.iter().enumerate() {
        if let Ok(path) = absolute(Path::new(raw)) {
            valid_indices.push(index);
            executables.push(path);
        }
    }
    let inspected = fgm_infra::smooth_motion::SmoothMotionService::inspect_many(&executables);
    let mut values = vec![
        json!({
            "enabled": null,
            "profiles": [],
            "ours": false,
            "detail": null,
        });
        request.exe_paths.len()
    ];
    for (index, state) in valid_indices.into_iter().zip(inspected) {
        values[index] = json!({
            "enabled": state.enabled,
            "profiles": state.profile_names,
            "ours": state.ours,
            "detail": state.detail,
        });
    }
    Ok(json!({ "ok": true, "states": values }))
}

pub(crate) fn sm_pack_info() -> Result<Value, AppError> {
    let pack_meta = |pack_id: &str| {
        let pdir = PackLocator::find(pack_id);
        let loaded = pdir
            .as_deref()
            .and_then(|path| PackJson::load(&path.join("pack.json")).ok());
        json!({
            "packId": pack_id,
            "version": loaded.as_ref().map(|item| item.version.clone()),
            "displayName": loaded.as_ref().map(|item| item.display_name.clone()),
            "directory": pdir.map(|path| path.display().to_string()),
        })
    };
    let rtx30 = pack_meta(LEGACY_SM_RTX30_PACK_ID);
    let rtx20 = pack_meta(LEGACY_SM_RTX20_PACK_ID);
    Ok(json!({
        "ok": true,
        "packId": LEGACY_SM_RTX30_PACK_ID,
        "version": rtx30.get("version").cloned().unwrap_or(Value::Null),
        "displayName": rtx30.get("displayName").cloned().unwrap_or(Value::Null),
        "directory": rtx30.get("directory").cloned().unwrap_or(Value::Null),
        "legacy": {
            "rtx30": rtx30,
            "rtx20": rtx20,
        },
    }))
}
