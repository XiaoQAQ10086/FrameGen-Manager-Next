use fgm_domain::error::{AppError, ErrorCode};
use fgm_infra::gpu_spoof::{DisplayAdapter, GpuRestoreMode, GpuSpoofInspection, GpuSpoofService};
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{data_paths, log_event, parse};

pub(crate) fn inspect() -> Result<Value, AppError> {
    let paths = fgm_infra::paths::AppPaths::create_default(None)?;
    paths.ensure_created()?;
    let inspection = GpuSpoofService::inspect(&paths)?;
    if let Some(instance) = inspection.stale_cleared_instance.as_deref() {
        log_event(
            &paths,
            "info",
            "gpu spoof stale manifest cleared",
            &[("instance", instance)],
        );
    }
    Ok(inspection_reply(&inspection))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyRequest {
    adapter_index: usize,
    preset: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn apply(request: &str) -> Result<Value, AppError> {
    let request: ApplyRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let index_str = request.adapter_index.to_string();
    let elevated_str = if fgm_infra::platform::is_elevated() {
        "true"
    } else {
        "false"
    };
    log_event(
        &paths,
        "info",
        "gpu spoof apply start",
        &[
            ("adapterIndex", &index_str),
            ("preset", &request.preset),
            ("elevated", elevated_str),
        ],
    );
    match GpuSpoofService::apply_audited(&paths, request.adapter_index, &request.preset) {
        Ok(outcome) => {
            let acl_used = if outcome.acl_used { "true" } else { "false" };
            let acl_err = outcome
                .acl_restore_error
                .map(|code| code.to_string())
                .unwrap_or_default();
            log_event(
                &paths,
                if outcome.acl_restore_error.is_some() {
                    "warn"
                } else {
                    "info"
                },
                "gpu spoof apply",
                &[
                    ("adapterIndex", &index_str),
                    ("instance", &outcome.adapter.instance_path),
                    ("from", &outcome.from_value),
                    ("to", &outcome.to_value),
                    ("aclUsed", acl_used),
                    ("aclRestoreError", &acl_err),
                ],
            );
            Ok(json!({
                "ok": true,
                "adapter": adapter_json(request.adapter_index, &outcome.adapter)
            }))
        }
        Err(error) => {
            let code = format!("{:?}", error.code);
            let reason = error_reason(&error);
            log_event(
                &paths,
                "warn",
                "gpu spoof apply failed",
                &[
                    ("adapterIndex", &index_str),
                    ("preset", &request.preset),
                    ("code", &code),
                    ("reason", reason),
                ],
            );
            Err(error)
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreRequest {
    adapter_index: usize,
    mode: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn restore(request: &str) -> Result<Value, AppError> {
    let request: RestoreRequest = parse(request)?;
    let mode = match request.mode.as_str() {
        "driver" => GpuRestoreMode::Driver,
        "backup" => GpuRestoreMode::Backup,
        _ => {
            return Err(
                AppError::new(ErrorCode::InvalidArgument).with("mode", request.mode.clone())
            );
        }
    };
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let index_str = request.adapter_index.to_string();
    let elevated_str = if fgm_infra::platform::is_elevated() {
        "true"
    } else {
        "false"
    };
    log_event(
        &paths,
        "info",
        "gpu spoof restore start",
        &[
            ("adapterIndex", &index_str),
            ("mode", &request.mode),
            ("elevated", elevated_str),
        ],
    );
    match GpuSpoofService::restore_audited(&paths, request.adapter_index, mode) {
        Ok(outcome) => {
            let acl_used = if outcome.acl_used { "true" } else { "false" };
            let acl_err = outcome
                .acl_restore_error
                .map(|code| code.to_string())
                .unwrap_or_default();
            let legacy_count = outcome.legacy_values_restored.to_string();
            let legacy_warn = outcome.legacy_warnings.join("; ");
            log_event(
                &paths,
                if outcome.acl_restore_error.is_some() || !outcome.legacy_warnings.is_empty() {
                    "warn"
                } else {
                    "info"
                },
                "gpu spoof restore",
                &[
                    ("adapterIndex", &index_str),
                    ("mode", &request.mode),
                    ("instance", &outcome.adapter.instance_path),
                    ("from", &outcome.from_value),
                    ("to", &outcome.to_value),
                    ("aclUsed", acl_used),
                    ("aclRestoreError", &acl_err),
                    ("legacyRestored", &legacy_count),
                    ("legacyWarnings", &legacy_warn),
                ],
            );
            Ok(json!({
                "ok": true,
                "adapter": adapter_json(request.adapter_index, &outcome.adapter)
            }))
        }
        Err(error) => {
            let code = format!("{:?}", error.code);
            let reason = error_reason(&error);
            log_event(
                &paths,
                "warn",
                "gpu spoof restore failed",
                &[
                    ("adapterIndex", &index_str),
                    ("mode", &request.mode),
                    ("code", &code),
                    ("reason", reason),
                ],
            );
            Err(error)
        }
    }
}

fn error_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("", |(_, value)| value.as_str())
}

fn inspection_reply(inspection: &GpuSpoofInspection) -> Value {
    json!({
        "ok": true,
        "elevated": inspection.elevated,
        "adapters": inspection.adapters.iter().enumerate()
            .map(|(index, adapter)| adapter_json(index, adapter))
            .collect::<Vec<Value>>(),
        "presets": inspection.presets,
        "liveName": inspection.live_name,
        "applied": inspection.applied.as_ref().map(|manifest| json!({
            "appliedName": manifest.applied_name,
            "originalDeviceDesc": manifest.original_device_desc,
            "driverName": manifest.driver_name,
        })),
    })
}

fn adapter_json(index: usize, adapter: &DisplayAdapter) -> Value {
    json!({
        "index": index,
        "displayName": adapter.display_name,
        "driverName": adapter.driver_name,
        "deviceDesc": adapter.device_desc,
        "instancePath": adapter.instance_path,
    })
}
