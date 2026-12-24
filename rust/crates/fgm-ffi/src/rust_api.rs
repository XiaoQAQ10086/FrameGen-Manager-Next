//! Rust-facing command dispatcher used by the napi-rs bridge.
//!
//! It forwards to the same C ABI entry points as the Flutter bridge so both
//! frontends share one implementation and one JSON envelope contract.

use std::ffi::{CStr, CString};

use crate::commands_batch_restore::{
    fgm_batch_restore_execute_json, fgm_batch_restore_inspect_json,
};
use crate::commands_dlss5::fgm_dlss5_process_hotkey_queue_json;
use crate::commands_gpu_spoof::{
    fgm_gpu_spoof_apply_json, fgm_gpu_spoof_inspect_json, fgm_gpu_spoof_restore_json,
};
use crate::commands_library::{
    fgm_library_forget_json, fgm_library_remove_json, fgm_library_removed_json,
    fgm_library_restore_removed_json, fgm_library_set_graphics_api_json,
    fgm_library_set_target_json, fgm_pick_executable_request_json, fgm_proxy_status_json,
};
use crate::commands_logs::fgm_logs_clear_json;
use crate::commands_operation::{fgm_operation_cancel_json, fgm_operation_progress_json};
use crate::commands_system::{
    fgm_open_folder_json, fgm_open_hags_json, fgm_open_path_json, fgm_paths_json,
    fgm_restart_computer_json,
};
use crate::commands_window::{fgm_window_restore_json, fgm_window_save_json};

type JsonPointer = *mut std::ffi::c_char;

fn take(pointer: JsonPointer) -> Result<String, String> {
    if pointer.is_null() {
        return Err("ffi returned a null pointer".to_string());
    }
    let text = unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned();
    unsafe { crate::fgm_string_free(pointer) };
    Ok(text)
}

type RequestFn = extern "C" fn(*const u8, usize) -> JsonPointer;

fn request(call: RequestFn, payload: &str) -> Result<String, String> {
    let buffer = CString::new(payload).map_err(|error| error.to_string())?;
    let length = buffer.as_bytes().len();
    take(call(buffer.as_ptr() as *const u8, length))
}

fn payload(payload: Option<&str>) -> &str {
    payload.unwrap_or("{}")
}

fn envelope(
    result: Result<serde_json::Value, fgm_domain::error::AppError>,
) -> Result<String, String> {
    let value = match result {
        Ok(value) => value,
        Err(error) => serde_json::json!({
            "ok": false,
            "code": format!("{:?}", error.code),
            "context": error.context,
        }),
    };
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

/// Rounds the native window corners on Windows 11 and later.
pub fn set_rounded_corners(hwnd: f64) -> bool {
    fgm_infra::platform::set_rounded_corners(hwnd as isize)
}

/// Applies a rounded window region, used as the Windows 10 fallback.
pub fn set_rounded_region(hwnd: f64, radius: f64) -> bool {
    fgm_infra::platform::set_rounded_region(hwnd as isize, radius as i32)
}

/// Removes the fallback window region.
pub fn clear_rounded_region(hwnd: f64) -> bool {
    fgm_infra::platform::clear_rounded_region(hwnd as isize)
}

/// Dispatches `name` to the matching FFI entry and returns its JSON envelope.
pub fn invoke(name: &str, body: Option<&str>) -> Result<String, String> {
    let result = dispatch(name, body);
    match &result {
        Ok(text) => log_failed_envelope(name, text),
        Err(reason) => log_invoke_failure(name, "FfiError", reason, ""),
    }
    result
}

/// Keeps failures visible in diagnostics without leaking user text to the UI.
fn log_failed_envelope(name: &str, text: &str) {
    let Some((code, reason, path)) = failed_envelope(text) else {
        return;
    };
    log_invoke_failure(name, &code, &reason, &path);
}

fn failed_envelope(text: &str) -> Option<(String, String, String)> {
    if !text.contains("\"ok\":false") {
        return None;
    }
    let value = serde_json::from_str::<serde_json::Value>(text).ok()?;
    if value.get("ok").and_then(|value| value.as_bool()) != Some(false) {
        return None;
    }
    let code = value
        .get("code")
        .and_then(|value| value.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let context_value = |key: &str| {
        value
            .get("context")
            .and_then(|value| value.as_array())
            .and_then(|entries| {
                entries.iter().find_map(|entry| {
                    let pair = entry.as_array()?;
                    if pair.first()?.as_str()? != key {
                        return None;
                    }
                    Some(pair.get(1).and_then(|value| value.as_str()).unwrap_or(""))
                })
            })
            .unwrap_or("")
            .to_string()
    };
    Some((code, context_value("reason"), context_value("path")))
}

fn log_invoke_failure(name: &str, code: &str, reason: &str, path: &str) {
    let reason: String = reason.chars().take(300).collect();
    let path: String = path.chars().take(300).collect();
    if let Ok(paths) = fgm_infra::paths::AppPaths::create_default(None) {
        crate::commands::log_event(
            &paths,
            "warn",
            "command failed",
            &[
                ("command", name),
                ("code", code),
                ("reason", &reason),
                ("path", &path),
            ],
        );
    }
}

fn dispatch(name: &str, body: Option<&str>) -> Result<String, String> {
    match name {
        "version" => Ok(fgm_domain::version::VERSION.to_string()),
        "assets.reconcile" => crate::commands::assets_reconcile()
            .map_err(|error| format!("{:?}", error.code))
            .and_then(|value| serde_json::to_string(&value).map_err(|error| error.to_string())),
        "assets.upgrade" => request(crate::fgm_assets_upgrade_json, payload(body)),
        "assets.inventory" => envelope(crate::commands_packs::assets_inventory(payload(body))),
        "assets.revertPack" => envelope(crate::commands_packs::assets_revert_pack(payload(body))),
        "packs.check" => envelope(crate::commands_packs::packs_check(payload(body))),
        "packs.install" => envelope(crate::commands_packs::packs_install(payload(body))),
        "library.list" => take(crate::fgm_library_list_json()),
        "library.scan" => take(crate::fgm_library_scan_json()),
        "library.removed" => take(fgm_library_removed_json()),
        "library.addManual" => request(crate::fgm_library_add_manual_json, payload(body)),
        "library.setTargetOverride" => request(fgm_library_set_target_json, payload(body)),
        "library.setGraphicsApi" => request(fgm_library_set_graphics_api_json, payload(body)),
        "library.remove" => request(fgm_library_remove_json, payload(body)),
        "library.restoreRemoved" => request(fgm_library_restore_removed_json, payload(body)),
        "library.forget" => request(fgm_library_forget_json, payload(body)),
        "pickExecutable" => request(fgm_pick_executable_request_json, payload(body)),
        "cover" => request(crate::fgm_cover_json, payload(body)),
        "covers" => request(crate::fgm_covers_json, payload(body)),
        "gameModes" => request(crate::fgm_game_modes_json, payload(body)),
        "launch" => request(crate::fgm_launch_game_json, payload(body)),
        "proxyStatus" => request(fgm_proxy_status_json, payload(body)),
        "gpu" => take(crate::fgm_gpu_json()),
        "paths" => take(fgm_paths_json()),
        "settings.get" => take(crate::fgm_settings_get_json()),
        "settings.set" => request(crate::fgm_settings_set_json, payload(body)),
        "logs.tail" => request(crate::fgm_logs_tail_json, payload(body)),
        "logs.clear" => take(fgm_logs_clear_json()),
        "diagnostics.export" => request(crate::fgm_diagnostics_export_json, payload(body)),
        "openFolder" => request(fgm_open_folder_json, payload(body)),
        "openPath" => request(fgm_open_path_json, payload(body)),
        "openHags" => take(fgm_open_hags_json()),
        "restartComputer" => take(fgm_restart_computer_json()),
        "deploy" => request(crate::fgm_deploy_json, payload(body)),
        "restore" => request(crate::fgm_restore_json, payload(body)),
        "batchRestore.inspect" => request(fgm_batch_restore_inspect_json, payload(body)),
        "batchRestore.execute" => request(fgm_batch_restore_execute_json, payload(body)),
        "inspect" => request(crate::fgm_inspect_json, payload(body)),
        "sm.inspect" => request(crate::fgm_sm_inspect_json, payload(body)),
        "sm.inspectMany" => request(crate::fgm_sm_inspect_many_json, payload(body)),
        "sm.enable" => request(crate::fgm_sm_enable_json, payload(body)),
        "sm.updateConfig" => envelope(crate::commands_sm::sm_update_config(payload(body))),
        "sm.disable" => request(crate::fgm_sm_disable_json, payload(body)),
        "sm.restore" => request(crate::fgm_sm_restore_json, payload(body)),
        "sm.packInfo" => envelope(crate::commands_sm::sm_pack_info()),
        "frayxel.packInfo" => envelope(crate::commands_frayxel::frayxel_pack_info()),
        "frayxel.deploy" => envelope(crate::commands_frayxel::frayxel_deploy(payload(body))),
        "frayxel.updateConfig" => envelope(crate::commands_frayxel::frayxel_update_config(
            payload(body),
        )),
        "frayxel.restore" => envelope(crate::commands_frayxel::frayxel_restore(payload(body))),
        "dlss5.install" => request(crate::fgm_dlss5_install_json, payload(body)),
        "dlss5.inspect" => request(crate::fgm_dlss5_inspect_json, payload(body)),
        "dlss5.inspectMany" => crate::commands_dlss5::dlss5_inspect_many(payload(body))
            .map_err(|error| format!("{:?}", error.code))
            .and_then(|value| serde_json::to_string(&value).map_err(|error| error.to_string())),
        "dlss5.restore" => request(crate::fgm_dlss5_restore_json, payload(body)),
        "dlss5.uninstall" => request(crate::fgm_dlss5_uninstall_json, payload(body)),
        "dlss5.cleanLegacy" => request(crate::fgm_dlss5_clean_legacy_json, payload(body)),
        "dlss5.modelStatus" => request(crate::fgm_dlss5_model_status_json, payload(body)),
        "dlss5.importModel" => request(crate::fgm_dlss5_import_model_json, payload(body)),
        "dlss5.deleteModel" => request(crate::fgm_dlss5_delete_model_json, payload(body)),
        "dlss5.selectModel" => request(crate::fgm_dlss5_select_model_json, payload(body)),
        "dlss5.setHotkey" => request(crate::fgm_dlss5_set_hotkey_json, payload(body)),
        "dlss5.processHotkeyQueue" => take(fgm_dlss5_process_hotkey_queue_json()),
        "anr.current" => take(crate::fgm_anr_current_json()),
        "anr.checkOnline" => envelope(crate::commands_anr::anr_check_online(payload(body))),
        "anr.import" => request(crate::fgm_anr_import_json, payload(body)),
        "anr.download" => request(crate::fgm_anr_download_json, payload(body)),
        "anr.deploy" => request(crate::fgm_anr_deploy_json, payload(body)),
        "anr.restore" => request(crate::fgm_anr_restore_json, payload(body)),
        "gpuSpoof.inspect" => take(fgm_gpu_spoof_inspect_json()),
        "gpuSpoof.apply" => request(fgm_gpu_spoof_apply_json, payload(body)),
        "gpuSpoof.restore" => request(fgm_gpu_spoof_restore_json, payload(body)),
        "feedback.bundle" => take(crate::fgm_feedback_bundle_json()),
        "update.check" => request(crate::fgm_update_check_request_json, payload(body)),
        "update.download" => take(crate::fgm_update_download_json()),
        "update.install" => request(crate::fgm_update_install_json, payload(body)),
        "update.open" => request(crate::fgm_update_open_json, payload(body)),
        "operation.progress" => take(fgm_operation_progress_json()),
        "operation.cancel" => take(fgm_operation_cancel_json()),
        "window.restore" => take(fgm_window_restore_json()),
        "window.save" => take(fgm_window_save_json()),
        other => Err(format!("unknown command: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_failure_code_and_reason() {
        let text = r#"{"ok":false,"code":"AccessDenied","context":[["path","D:\\game"],["reason","the file is locked"]]}"#;
        assert_eq!(
            failed_envelope(text),
            Some((
                "AccessDenied".to_string(),
                "the file is locked".to_string(),
                "D:\\game".to_string()
            ))
        );
    }

    #[test]
    fn ignores_successful_envelopes_and_plain_text() {
        assert_eq!(failed_envelope(r#"{"ok":true,"games":[]}"#), None);
        assert_eq!(failed_envelope("2.3.6"), None);
    }
}
