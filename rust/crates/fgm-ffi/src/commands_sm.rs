use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;
use fgm_domain::pack::IniSetting;
use fgm_domain::version::VERSION;
use fgm_infra::deployment::{BackupStore, DeploymentInspector};
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::{FLUXMOTION_PACK_ID, PackLocator};
use fgm_infra::paths::AppPaths;
use fgm_infra::settings::SettingsStore;
use fgm_infra::smooth_motion::{
    FluxMotionConfig, FluxMotionSync, LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID,
    SmoothMotionChange, SmoothMotionComponents, SmoothMotionDeployOptions, SmoothMotionEngine,
    resolve_log_info,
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
    engine: Option<String>,
    #[serde(default)]
    proxy_slot: Option<String>,
    #[serde(default)]
    chain_existing: bool,
    #[serde(default)]
    ini: Vec<IniSetting>,
    #[serde(default)]
    app_version: Option<String>,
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
    for (family, owner) in [("framegen.sm86", "framegen"), ("anr", "anr")] {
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
    let configured_engine = request.engine.or_else(|| {
        SettingsStore::new(paths.config().join("app.json"))
            .load()
            .ok()
            .map(|s| s.smooth_motion_engine)
    });
    let options = SmoothMotionDeployOptions {
        engine: SmoothMotionEngine::from_str_opt(configured_engine.as_deref()),
        proxy_slot: request.proxy_slot,
        chain_existing: request.chain_existing,
        ini: request.ini,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmConfigGetRequest {
    target_dir: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn sm_config_get(request: &str) -> Result<Value, AppError> {
    let request: SmConfigGetRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let config = FluxMotionConfig::load(&target);
    let (log_dir, log_dir_exists, latest_log) = resolve_log_info(&target, &config);
    let store = BackupStore::new(paths.backups());
    let manifest = store
        .load_manifest(SmoothMotionComponents::FAMILY, &target)
        .ok()
        .flatten();
    let proxy_slot = manifest
        .as_ref()
        .and_then(|item| item.options.get("proxySlot").cloned())
        .unwrap_or_else(|| "version.dll".to_string());
    let chained_original = manifest
        .as_ref()
        .and_then(|item| item.options.get("chainedOriginal").cloned());
    Ok(json!({
        "ok": true,
        "config": config,
        "proxySlot": proxy_slot,
        "chainedOriginal": chained_original,
        "logDir": log_dir.display().to_string(),
        "logDirExists": log_dir_exists,
        "latestLog": latest_log.map(|path| path.display().to_string()),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmConfigSetRequest {
    target_dir: String,
    config: FluxMotionConfig,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn sm_config_set(request: &str) -> Result<Value, AppError> {
    let request: SmConfigSetRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    request.config.save(&target, &paths)?;
    super::commands::log_event(
        &paths,
        "info",
        "sm config saved",
        &[("target", &target.display().to_string())],
    );
    Ok(json!({ "ok": true, "config": request.config }))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmSyncGamesRequest {
    #[serde(default)]
    target_dir: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn sm_sync_games(request: &str) -> Result<Value, AppError> {
    let request: SmSyncGamesRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let target = request
        .target_dir
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new)
        .map(absolute)
        .transpose()?;
    let report = FluxMotionSync::sync(&paths, target.as_deref())?;
    let updated = report
        .items
        .iter()
        .filter(|item| item.status == "updated")
        .count();
    super::commands::log_event(
        &paths,
        "info",
        "sm sync games",
        &[
            ("packVersion", &report.pack_version),
            ("updated", &updated.to_string()),
            ("total", &report.items.len().to_string()),
        ],
    );
    Ok(json!({
        "ok": true,
        "packVersion": report.pack_version,
        "items": report.items,
    }))
}

pub(crate) fn sm_pack_info() -> Result<Value, AppError> {
    let dir = PackLocator::find(FLUXMOTION_PACK_ID);
    let pack = dir
        .as_deref()
        .and_then(|path| PackJson::load(&path.join("pack.json")).ok());
    let release_title = dir.as_deref().map(|path| {
        fgm_infra::packs::FluxMotionReleaseService::local_release_title(
            path,
            pack.as_ref().map_or("", |item| item.version.as_str()),
        )
    });
    let legacy_meta = |pack_id: &str| {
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
    let engine = AppPaths::create_default(None)
        .ok()
        .and_then(|paths| {
            SettingsStore::new(paths.config().join("app.json"))
                .load()
                .ok()
        })
        .map(|s| SmoothMotionEngine::from_str_opt(Some(&s.smooth_motion_engine)).as_str())
        .unwrap_or("legacy");
    Ok(json!({
        "ok": true,
        "engine": engine,
        "packId": FLUXMOTION_PACK_ID,
        "version": pack.as_ref().map(|item| item.version.clone()),
        "releaseTitle": release_title,
        "displayName": pack.as_ref().map(|item| item.display_name.clone()),
        "directory": dir.map(|path| path.display().to_string()),
        "legacy": {
            "rtx30": legacy_meta(LEGACY_SM_RTX30_PACK_ID),
            "rtx20": legacy_meta(LEGACY_SM_RTX20_PACK_ID),
        },
    }))
}
