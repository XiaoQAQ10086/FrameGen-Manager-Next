use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::version::VERSION;
use fgm_infra::deployment::{AssetUpdateService, invalidate_fingerprint};
use fgm_infra::packs::PackLocator;
use fgm_infra::paths::AppPaths;
use fgm_infra::reframework::ReframeworkService;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) use super::commands_logging::log_event;

pub(crate) fn parse<T: for<'de> Deserialize<'de>>(request: &str) -> Result<T, AppError> {
    serde_json::from_str(request).map_err(|error| {
        AppError::new(ErrorCode::InvalidArgument).with("reason", error.to_string())
    })
}

pub(crate) fn pack_directory(explicit: Option<&str>, pack_id: &str) -> Result<PathBuf, AppError> {
    if let Some(directory) = explicit {
        return absolute(Path::new(directory));
    }
    PackLocator::find(pack_id)
        .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("packId", pack_id))
}

pub(crate) fn data_paths(directory: Option<&str>) -> Result<AppPaths, AppError> {
    match directory {
        Some(directory) => AppPaths::new(Path::new(directory), false),
        None => AppPaths::create_default(None),
    }
}

pub(crate) fn absolute(path: &Path) -> Result<PathBuf, AppError> {
    std::path::absolute(path).map_err(|error| {
        AppError::new(ErrorCode::InvalidPath)
            .with("path", path.display().to_string())
            .with("reason", error.to_string())
    })
}

pub(crate) fn assets_reconcile() -> Result<Value, AppError> {
    let paths = data_paths(None)?;
    paths.ensure_created()?;
    let report = AssetUpdateService::reconcile(&paths, VERSION);
    if !report.cleared.is_empty() || !report.upgraded.is_empty() || !report.failed.is_empty() {
        log_event(
            &paths,
            "info",
            "assets reconcile",
            &[
                ("cleared", &report.cleared.len().to_string()),
                ("upgraded", &report.upgraded.len().to_string()),
                ("failed", &report.failed.len().to_string()),
            ],
        );
    }
    Ok(json!({
        "ok": true,
        "cleared": report.cleared.iter().map(|item| json!({
            "family": item.family,
            "targetDirectory": item.target_directory,
            "oldVersion": item.old_version,
            "newVersion": item.new_version,
        })).collect::<Vec<Value>>(),
        "upgraded": report.upgraded.iter().map(|item| json!({
            "family": item.family,
            "targetDirectory": item.target_directory,
            "oldVersion": item.old_version,
            "newVersion": item.new_version,
        })).collect::<Vec<Value>>(),
        "failed": report.failed.iter().map(|item| json!({
            "family": item.family,
            "targetDirectory": item.target_directory,
            "code": item.code,
            "reason": item.reason,
        })).collect::<Vec<Value>>(),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssetUpgradeRequest {
    target_dir: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn assets_upgrade(request: &str) -> Result<Value, AppError> {
    let request: AssetUpgradeRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let upgraded = ReframeworkService::upgrade(&target, VERSION, &paths)?;
    invalidate_fingerprint(&paths);
    Ok(json!({ "ok": true, "upgraded": upgraded }))
}

pub(crate) fn settings_get() -> Result<Value, AppError> {
    let paths = AppPaths::create_default(None)?;
    let store = fgm_infra::settings::SettingsStore::new(paths.config().join("app.json"));
    let settings = store.load()?;
    super::commands_logging::log_startup(&paths, &settings);
    Ok(json!({ "ok": true, "settings": settings }))
}

pub(crate) fn settings_set(request: &str) -> Result<Value, AppError> {
    let settings: fgm_infra::settings::AppSettings = parse(request)?;
    let paths = AppPaths::create_default(None)?;
    paths.ensure_created()?;
    let store = fgm_infra::settings::SettingsStore::new(paths.config().join("app.json"));
    store.save(&settings)?;
    log_event(
        &paths,
        "info",
        "settings saved",
        &[("theme", &settings.theme)],
    );
    Ok(json!({ "ok": true, "settings": settings }))
}

pub(crate) fn gpu() -> Result<Value, AppError> {
    let paths = AppPaths::create_default(None)?;
    let info = fgm_infra::gpu::GpuDetector::detect_cached(&paths);
    let rtss = fgm_infra::platform::rtss_running();
    let nv_present = fgm_infra::gpu::nv_present_available();
    let value = info.map(|info| {
        json!({
            "name": info.name,
            "driverVersion": info.driver_version,
            "route": info.route,
            "driverSupported": info.driver_supported,
            "hags": hags_key(info.hags),
            "nvPresent": nv_present,
        })
    });
    Ok(json!({ "ok": true, "gpu": value, "rtss": rtss, "nvPresent": nv_present }))
}

fn hags_key(state: fgm_infra::gpu::HagsState) -> &'static str {
    match state {
        fgm_infra::gpu::HagsState::Unknown => "unknown",
        fgm_infra::gpu::HagsState::Disabled => "off",
        fgm_infra::gpu::HagsState::Enabled => "on",
        fgm_infra::gpu::HagsState::PendingReboot => "pending",
        fgm_infra::gpu::HagsState::Unsupported => "unsupported",
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LogsTailRequest {
    #[serde(default = "default_log_lines")]
    max_lines: usize,
}

const fn default_log_lines() -> usize {
    500
}

pub(crate) fn logs_tail(request: &str) -> Result<Value, AppError> {
    let request: LogsTailRequest = parse(request)?;
    let paths = AppPaths::create_default(None)?;
    let log = fgm_infra::logging::OperationLog::new(paths.logs().join("fgm.log"));
    let lines = log.tail(request.max_lines.min(5_000))?;
    Ok(json!({ "ok": true, "lines": lines }))
}

#[cfg(test)]
mod tests {
    use crate::commands_sm::sm_inspect_many;
    use serde_json::json;

    #[test]
    fn sm_inspect_many_is_read_only() {
        let exe = std::env::current_exe().unwrap();
        let request = json!({ "exePaths": [exe] }).to_string();
        let value = sm_inspect_many(&request).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["states"].as_array().unwrap().len(), 1);
    }
}
