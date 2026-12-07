use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::AppError;
use fgm_domain::version::VERSION;
use fgm_infra::fs::AtomicFile;
use fgm_infra::packs::{PackCheckReport, PackIndexSource, PackLocator, PackUpdateService};
use fgm_infra::paths::AppPaths;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::commands::{data_paths, log_event, parse};

const PACK_CHECK_TTL_SECONDS: u64 = 6 * 60 * 60;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackCheckRequest {
    #[serde(default)]
    force: bool,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackInstallRequest {
    pack_id: String,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct CachedPackCheck {
    checked_at: u64,
    app_version: String,
    active_packs: String,
    payload: Value,
}

fn cache_path(paths: &AppPaths) -> PathBuf {
    paths.state().join("pack-update-check.json")
}

fn active_pack_signature() -> String {
    PackLocator::active_versions(VERSION)
        .into_iter()
        .map(|(id, version)| format!("{id}:{version}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn load_cached(paths: &AppPaths, force: bool) -> Option<Value> {
    if force || std::env::var_os("FGM_PACK_INDEX_URL").is_some() {
        return None;
    }
    let bytes = std::fs::read(cache_path(paths)).ok()?;
    let cached: CachedPackCheck = serde_json::from_slice(&bytes).ok()?;
    if cached.app_version != VERSION || cached.active_packs != active_pack_signature() {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(cached.checked_at) >= PACK_CHECK_TTL_SECONDS {
        return None;
    }
    Some(cached.payload)
}

fn save_cached(paths: &AppPaths, payload: &Value) {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let cached = CachedPackCheck {
        checked_at: now.as_secs(),
        app_version: VERSION.to_string(),
        active_packs: active_pack_signature(),
        payload: payload.clone(),
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&cached) {
        let _ = AtomicFile::write(&cache_path(paths), &bytes);
    }
}

fn report_json(report: &PackCheckReport) -> Value {
    json!({
        "ok": true,
        "appVersion": VERSION,
        "updates": report.updates,
        "requiresAppUpdate": report.requires_app_update,
    })
}

pub(crate) fn packs_check(request: &str) -> Result<Value, AppError> {
    let request: PackCheckRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    if let Some(cached) = load_cached(&paths, request.force) {
        return Ok(cached);
    }
    let urls = PackIndexSource::index_urls();
    let report = PackUpdateService::check(&urls, VERSION, &AtomicBool::new(false))?;
    let payload = report_json(&report);
    save_cached(&paths, &payload);
    Ok(payload)
}

pub(crate) fn packs_install(request: &str) -> Result<Value, AppError> {
    let request: PackInstallRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let urls = PackIndexSource::index_urls();
    let operation = super::commands_operation::begin("packUpdate");
    let result = PackUpdateService::install(
        &urls,
        &request.pack_id,
        VERSION,
        &paths,
        &operation.cancelled,
        |done, total| {
            super::commands_operation::report_total(&operation, total);
            super::commands_operation::report_bytes(&operation, done);
        },
    );
    super::commands_operation::finish();
    let report = result?;
    let _ = std::fs::remove_file(cache_path(&paths));
    log_event(
        &paths,
        "info",
        "pack update installed",
        &[
            ("packId", &report.id),
            ("version", &report.version),
            ("reusedFiles", &report.reused_files.to_string()),
            ("reusedBytes", &report.reused_bytes.to_string()),
            ("downloadedFiles", &report.downloaded_files.to_string()),
            ("downloadedBytes", &report.downloaded_bytes.to_string()),
        ],
    );
    Ok(json!({
        "ok": true,
        "id": report.id,
        "version": report.version,
        "directory": report.directory,
        "reusedFiles": report.reused_files,
        "reusedBytes": report.reused_bytes,
        "downloadedFiles": report.downloaded_files,
        "downloadedBytes": report.downloaded_bytes,
    }))
}
