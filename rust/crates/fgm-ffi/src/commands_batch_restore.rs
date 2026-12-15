use std::ffi::c_char;

use fgm_domain::error::AppError;
use fgm_infra::deployment::{BatchRestoreService, BatchRestoreTarget};
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{data_paths, log_event, parse};
use super::commands_operation::{begin, finish_op};
use super::execute_request;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchInspectRequest {
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchExecuteRequest {
    items: Vec<BatchRestoreTarget>,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn inspect(request: &str) -> Result<Value, AppError> {
    let request: BatchInspectRequest = if request.trim().is_empty() {
        BatchInspectRequest::default()
    } else {
        parse(request)?
    };
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let inventory = BatchRestoreService::inspect(&paths)?;
    Ok(json!({
        "ok": true,
        "games": inventory.games,
        "systemItems": inventory.system_items,
    }))
}

pub(crate) fn execute(request: &str) -> Result<Value, AppError> {
    let request: BatchExecuteRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;

    let operation = begin("batchRestore");
    let report = BatchRestoreService::execute(
        &request.items,
        &paths,
        &operation.cancelled,
        Some(operation.as_ref()),
    );
    finish_op(&operation);

    let total = report.results.len();
    let restored = report
        .results
        .iter()
        .filter(|item| item.status == "restored")
        .count();
    let conflicts = report
        .results
        .iter()
        .filter(|item| item.status == "conflict")
        .count();
    let failed = report
        .results
        .iter()
        .filter(|item| item.status == "failed")
        .count();
    let skipped = report
        .results
        .iter()
        .filter(|item| item.status == "skipped")
        .count();
    let cancelled = report
        .results
        .iter()
        .filter(|item| item.status == "cancelled")
        .count();

    log_event(
        &paths,
        if failed > 0 { "warn" } else { "info" },
        "batch restore",
        &[
            ("total", &total.to_string()),
            ("restored", &restored.to_string()),
            ("conflicts", &conflicts.to_string()),
            ("failed", &failed.to_string()),
            ("skipped", &skipped.to_string()),
            ("cancelled", &cancelled.to_string()),
            (
                "rebootRequired",
                if report.reboot_required {
                    "true"
                } else {
                    "false"
                },
            ),
        ],
    );

    Ok(json!({
        "ok": true,
        "results": report.results,
        "rebootRequired": report.reboot_required,
        "cancelled": report.cancelled,
    }))
}

/// Lists all restorable game deployments and system-level modifications.
#[unsafe(no_mangle)]
pub extern "C" fn fgm_batch_restore_inspect_json(request: *const u8, length: usize) -> *mut c_char {
    execute_request(request, length, inspect)
}

/// Serially restores a user-selected list of deployments and system items.
#[unsafe(no_mangle)]
pub extern "C" fn fgm_batch_restore_execute_json(request: *const u8, length: usize) -> *mut c_char {
    execute_request(request, length, execute)
}
