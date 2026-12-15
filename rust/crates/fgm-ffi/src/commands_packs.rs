use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::version::VERSION;
use fgm_infra::fs::AtomicFile;
use fgm_infra::packs::{
    FLUXMOTION_PACK_ID, FluxMotionReleaseService, PackCheckReport, PackIndexSource, PackLocator,
    PackUpdateService,
};
use fgm_infra::paths::AppPaths;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::commands::{data_paths, log_event, parse};

const PACK_CHECK_TTL_SECONDS: u64 = 6 * 60 * 60;
const FLUXMOTION_INCLUDE_PRERELEASE: bool = true;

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

fn active_pack_signature(include_prerelease: bool) -> String {
    let packs = PackLocator::active_versions(VERSION)
        .into_iter()
        .map(|(id, version)| format!("{id}:{version}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{packs}|pre={}", usize::from(include_prerelease))
}

fn load_cached(paths: &AppPaths, force: bool, include_prerelease: bool) -> Option<Value> {
    if force || std::env::var_os("FGM_PACK_INDEX_URL").is_some() {
        return None;
    }
    let bytes = std::fs::read(cache_path(paths)).ok()?;
    let cached: CachedPackCheck = serde_json::from_slice(&bytes).ok()?;
    if cached.app_version != VERSION
        || cached.active_packs != active_pack_signature(include_prerelease)
    {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(cached.checked_at) >= PACK_CHECK_TTL_SECONDS {
        return None;
    }
    Some(cached.payload)
}

fn save_cached(paths: &AppPaths, payload: &Value, include_prerelease: bool) {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let cached = CachedPackCheck {
        checked_at: now.as_secs(),
        app_version: VERSION.to_string(),
        active_packs: active_pack_signature(include_prerelease),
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
    let include_prerelease = FLUXMOTION_INCLUDE_PRERELEASE;
    if let Some(cached) = load_cached(&paths, request.force, include_prerelease) {
        return Ok(cached);
    }
    let urls = PackIndexSource::index_urls();
    let operation = super::commands_operation::begin("packCheck");
    let result = run_packs_check(&urls, include_prerelease, &paths, &operation.cancelled);
    super::commands_operation::finish_op(&operation);
    let report = result?;
    let payload = report_json(&report);
    save_cached(&paths, &payload, include_prerelease);
    Ok(payload)
}

fn run_packs_check(
    urls: &[String],
    include_prerelease: bool,
    paths: &AppPaths,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<PackCheckReport, AppError> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(AppError::new(ErrorCode::OperationCancelled));
    }
    let mut report = match PackUpdateService::check(urls, VERSION, cancelled) {
        Ok(report) => report,
        Err(error) if error.code == ErrorCode::OperationCancelled => return Err(error),
        Err(index_err) => {
            if cancelled.load(Ordering::Relaxed) {
                return Err(AppError::new(ErrorCode::OperationCancelled));
            }
            match FluxMotionReleaseService::check(include_prerelease, VERSION, paths, cancelled) {
                Ok(Some(flux_candidate)) => {
                    let mut fallback = PackCheckReport::default();
                    fallback.updates.push(flux_candidate);
                    return Ok(fallback);
                }
                Err(error) if error.code == ErrorCode::OperationCancelled => return Err(error),
                _ => return Err(index_err),
            }
        }
    };
    if cancelled.load(Ordering::Relaxed) {
        return Err(AppError::new(ErrorCode::OperationCancelled));
    }
    match FluxMotionReleaseService::check(include_prerelease, VERSION, paths, cancelled) {
        Ok(Some(flux_candidate)) => {
            report
                .updates
                .retain(|item| !item.id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID));
            report.updates.push(flux_candidate);
        }
        Err(error) if error.code == ErrorCode::OperationCancelled => return Err(error),
        Ok(None) | Err(_) => {}
    }
    Ok(report)
}

pub(crate) fn packs_install(request: &str) -> Result<Value, AppError> {
    let request: PackInstallRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let operation = super::commands_operation::begin("packUpdate");
    let result = if request.pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID) {
        FluxMotionReleaseService::install(
            FLUXMOTION_INCLUDE_PRERELEASE,
            VERSION,
            &paths,
            &operation.cancelled,
            |done, total| {
                super::commands_operation::report_total(&operation, total);
                super::commands_operation::report_bytes(&operation, done);
            },
        )
    } else {
        let urls = PackIndexSource::index_urls();
        PackUpdateService::install(
            &urls,
            &request.pack_id,
            VERSION,
            &paths,
            &operation.cancelled,
            |done, total| {
                super::commands_operation::report_total(&operation, total);
                super::commands_operation::report_bytes(&operation, done);
            },
        )
    };
    super::commands_operation::finish_op(&operation);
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
