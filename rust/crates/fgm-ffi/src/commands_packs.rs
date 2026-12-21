use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::version::VERSION;
use fgm_infra::fs::AtomicFile;
use fgm_infra::packs::{
    DLSS5_GITC_ID, DLSS5_PACK_ID, DLSS5_RESHADE_ID, Dlss5ReleaseService, FLUXMOTION_PACK_ID,
    FRAMEGEN_PACK_ID, FluxMotionReleaseService, FramegenReleaseService, PackCheckReport,
    PackIndexSource, PackInventoryService, PackLocator, PackUpdateService, REFRAMEWORK_PACK_ID,
    ReframeworkReleaseService,
};
use fgm_infra::paths::AppPaths;
use fgm_infra::settings::SettingsStore;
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
    channel: Option<String>,
    #[serde(default)]
    stable_games: Option<Vec<String>>,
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

fn active_pack_signature(include_prerelease: bool, ref_channel: &str) -> String {
    let packs = PackLocator::active_versions(VERSION)
        .into_iter()
        .map(|(id, version)| format!("{id}:{version}"))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{packs}|pre={}|ref={ref_channel}",
        usize::from(include_prerelease)
    )
}

fn load_cached(
    paths: &AppPaths,
    force: bool,
    include_prerelease: bool,
    ref_channel: &str,
) -> Option<Value> {
    if force || std::env::var_os("FGM_PACK_INDEX_URL").is_some() {
        return None;
    }
    let bytes = std::fs::read(cache_path(paths)).ok()?;
    let cached: CachedPackCheck = serde_json::from_slice(&bytes).ok()?;
    if cached.app_version != VERSION
        || cached.active_packs != active_pack_signature(include_prerelease, ref_channel)
    {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(cached.checked_at) >= PACK_CHECK_TTL_SECONDS {
        return None;
    }
    Some(cached.payload)
}

fn save_cached(paths: &AppPaths, payload: &Value, include_prerelease: bool, ref_channel: &str) {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let cached = CachedPackCheck {
        checked_at: now.as_secs(),
        app_version: VERSION.to_string(),
        active_packs: active_pack_signature(include_prerelease, ref_channel),
        payload: payload.clone(),
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&cached) {
        let _ = AtomicFile::write(&cache_path(paths), &bytes);
    }
}

fn current_reframework_channel(paths: &AppPaths) -> &'static str {
    SettingsStore::new(paths.config().join("app.json"))
        .load()
        .map(|settings| ReframeworkReleaseService::normalize_channel(&settings.reframework_channel))
        .unwrap_or("nightly")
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
    let ref_channel = current_reframework_channel(&paths);
    if let Some(cached) = load_cached(&paths, request.force, include_prerelease, ref_channel) {
        return Ok(cached);
    }
    let urls = PackIndexSource::index_urls();
    let operation = super::commands_operation::begin("packCheck");
    let result = run_packs_check(
        &urls,
        include_prerelease,
        ref_channel,
        &paths,
        &operation.cancelled,
    );
    super::commands_operation::finish_op(&operation);
    let report = result?;
    let payload = report_json(&report);
    save_cached(&paths, &payload, include_prerelease, ref_channel);
    Ok(payload)
}

fn run_packs_check(
    urls: &[String],
    include_prerelease: bool,
    ref_channel: &str,
    paths: &AppPaths,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<PackCheckReport, AppError> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(AppError::new(ErrorCode::OperationCancelled));
    }
    let (idx_res, fg_res, flux_res, ref_res, dlss5_res) = std::thread::scope(|scope| {
        let h1 = scope.spawn(|| PackUpdateService::check(urls, VERSION, cancelled));
        let h_fg = scope.spawn(|| {
            if std::env::var_os("FGM_PACK_INDEX_URL").is_some() {
                return Ok(None);
            }
            FramegenReleaseService::check(VERSION, paths, cancelled)
        });
        let h2 = scope.spawn(|| {
            FluxMotionReleaseService::check(include_prerelease, VERSION, paths, cancelled)
        });
        let h3 = scope
            .spawn(|| ReframeworkReleaseService::check(ref_channel, VERSION, paths, cancelled));
        let h4 = scope.spawn(|| Dlss5ReleaseService::check_components(VERSION, paths, cancelled));
        (
            h1.join()
                .unwrap_or_else(|_| Err(AppError::new(ErrorCode::Internal))),
            h_fg.join()
                .unwrap_or_else(|_| Err(AppError::new(ErrorCode::Internal))),
            h2.join()
                .unwrap_or_else(|_| Err(AppError::new(ErrorCode::Internal))),
            h3.join()
                .unwrap_or_else(|_| Err(AppError::new(ErrorCode::Internal))),
            h4.join()
                .unwrap_or_else(|_| Err(AppError::new(ErrorCode::Internal))),
        )
    });

    for err in [
        idx_res.as_ref().err(),
        fg_res.as_ref().err(),
        flux_res.as_ref().err(),
        ref_res.as_ref().err(),
        dlss5_res.as_ref().err(),
    ]
    .into_iter()
    .flatten()
    {
        if err.code == ErrorCode::OperationCancelled {
            return Err(err.clone());
        }
    }

    let mut any_succeeded = false;
    let mut last_error: Option<AppError> = None;
    let mut report = match idx_res {
        Ok(report) => {
            any_succeeded = true;
            report
        }
        Err(error) => {
            last_error = Some(error);
            PackCheckReport::default()
        }
    };
    match fg_res {
        Ok(Some(fg_candidate)) => {
            any_succeeded = true;
            report
                .updates
                .retain(|item| !item.id.eq_ignore_ascii_case(FRAMEGEN_PACK_ID));
            report.updates.push(fg_candidate);
        }
        Ok(None) => any_succeeded = true,
        Err(error) => {
            if last_error.is_none() {
                last_error = Some(error);
            }
        }
    }
    match flux_res {
        Ok(Some(flux_candidate)) => {
            any_succeeded = true;
            report
                .updates
                .retain(|item| !item.id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID));
            report.updates.push(flux_candidate);
        }
        Ok(None) => any_succeeded = true,
        Err(error) => {
            if last_error.is_none() {
                last_error = Some(error);
            }
        }
    }
    match ref_res {
        Ok(Some(ref_candidate)) => {
            any_succeeded = true;
            report
                .updates
                .retain(|item| !item.id.eq_ignore_ascii_case(REFRAMEWORK_PACK_ID));
            report.updates.push(ref_candidate);
        }
        Ok(None) => any_succeeded = true,
        Err(error) => {
            if last_error.is_none() {
                last_error = Some(error);
            }
        }
    }
    match dlss5_res {
        Ok(dlss5_candidates) => {
            any_succeeded = true;
            report.updates.retain(|item| {
                !item.id.eq_ignore_ascii_case(DLSS5_PACK_ID)
                    && !item.id.eq_ignore_ascii_case(DLSS5_RESHADE_ID)
                    && !item.id.eq_ignore_ascii_case(DLSS5_GITC_ID)
            });
            report.updates.extend(dlss5_candidates);
        }
        Err(error) => {
            if last_error.is_none() {
                last_error = Some(error);
            }
        }
    }
    if !any_succeeded && let Some(error) = last_error {
        return Err(error);
    }
    Ok(report)
}

pub(crate) fn packs_install(request: &str) -> Result<Value, AppError> {
    let request: PackInstallRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let operation = super::commands_operation::begin("packUpdate");
    let result = if request.pack_id.eq_ignore_ascii_case(FRAMEGEN_PACK_ID)
        && std::env::var_os("FGM_PACK_INDEX_URL").is_none()
    {
        FramegenReleaseService::install(VERSION, &paths, &operation.cancelled, |done, total| {
            super::commands_operation::report_total(&operation, total);
            super::commands_operation::report_bytes(&operation, done);
        })
    } else if request.pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID) {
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
    } else if request.pack_id.eq_ignore_ascii_case(REFRAMEWORK_PACK_ID)
        && std::env::var_os("FGM_PACK_INDEX_URL").is_none()
    {
        let channel = request
            .channel
            .as_deref()
            .unwrap_or_else(|| current_reframework_channel(&paths));
        ReframeworkReleaseService::install(
            channel,
            request.stable_games.as_deref(),
            VERSION,
            &paths,
            &operation.cancelled,
            |done, total| {
                super::commands_operation::report_total(&operation, total);
                super::commands_operation::report_bytes(&operation, done);
            },
        )
    } else if Dlss5ReleaseService::is_dlss5_pack_id(&request.pack_id)
        && std::env::var_os("FGM_PACK_INDEX_URL").is_none()
    {
        Dlss5ReleaseService::install_component(
            &request.pack_id,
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

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssetInventoryRequest {
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn assets_inventory(request: &str) -> Result<Value, AppError> {
    let request: AssetInventoryRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let report = PackInventoryService::inspect(VERSION, &paths);
    Ok(json!({
        "ok": true,
        "appVersion": VERSION,
        "packs": report.packs,
        "anr": report.anr,
        "dlss5Models": report.dlss5_models,
        "reframeworkChannel": report.reframework_channel,
        "reframeworkStable": report.reframework_stable,
    }))
}

pub(crate) fn assets_revert_pack(request: &str) -> Result<Value, AppError> {
    let request: PackInstallRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let version = PackInventoryService::revert_downloaded_pack(&request.pack_id, VERSION, &paths)?;
    let _ = std::fs::remove_file(cache_path(&paths));
    log_event(
        &paths,
        "info",
        "pack reverted to bundled",
        &[("packId", &request.pack_id), ("version", &version)],
    );
    Ok(json!({
        "ok": true,
        "id": request.pack_id,
        "version": version,
    }))
}
