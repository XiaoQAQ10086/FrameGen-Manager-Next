//! Pure-Rust command dispatcher used by the napi-rs bridge (`fgm-node`).
//!
//! Every command returns a uniform JSON envelope (`{"ok":true,...}` or
//! `{"ok":false,"code":"...","context":[...]}`) with panic isolation and
//! structured failure logging.

use std::panic::{AssertUnwindSafe, catch_unwind};

use fgm_domain::error::AppError;
use serde_json::{Value, json};

fn payload(payload: Option<&str>) -> &str {
    payload.unwrap_or("{}")
}

fn envelope(result: Result<Value, AppError>) -> Result<String, String> {
    let value = match result {
        Ok(value) => value,
        Err(error) => json!({
            "ok": false,
            "code": format!("{:?}", error.code),
            "context": error.context,
        }),
    };
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

fn json_string(value: Value) -> Result<String, String> {
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

/// Rounds the native window corners on Windows 11 and later.
pub fn set_rounded_corners(hwnd: f64) -> bool {
    fgm_infra::platform::set_rounded_corners(hwnd as isize)
}

/// Dispatches `name` to the matching command handler and returns its JSON envelope.
pub fn invoke(name: &str, body: Option<&str>) -> Result<String, String> {
    let result = catch_unwind(AssertUnwindSafe(|| dispatch(name, body))).unwrap_or_else(|_| {
        Ok(json!({
            "ok": false,
            "code": "Internal",
            "context": [["reason", "command panic"]]
        })
        .to_string())
    });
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
    let value = serde_json::from_str::<Value>(text).ok()?;
    if value.get("ok").and_then(Value::as_bool) != Some(false) {
        return None;
    }
    let code = value
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .to_string();
    let context_value = |key: &str| {
        value
            .get("context")
            .and_then(Value::as_array)
            .and_then(|entries| {
                entries.iter().find_map(|entry| {
                    let pair = entry.as_array()?;
                    if pair.first()?.as_str()? != key {
                        return None;
                    }
                    Some(pair.get(1).and_then(Value::as_str).unwrap_or(""))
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
    let raw = payload(body);
    match name {
        "version" => Ok(fgm_domain::version::VERSION.to_string()),
        "assets.reconcile" => envelope(crate::commands::assets_reconcile()),
        "assets.inventory" => envelope(crate::commands_packs::assets_inventory(raw)),
        "assets.revertPack" => envelope(crate::commands_packs::assets_revert_pack(raw)),
        "packs.check" => envelope(crate::commands_packs::packs_check(raw)),
        "packs.install" => envelope(crate::commands_packs::packs_install(raw)),
        "library.list" => envelope(
            crate::commands_library::list_library()
                .map(|games| json!({ "ok": true, "games": games })),
        ),
        "library.scan" => envelope(
            crate::commands_library::scan_library()
                .map(|games| json!({ "ok": true, "games": games })),
        ),
        "library.removed" => envelope(crate::commands_library::removed()),
        "library.addManual" => envelope(crate::commands_library::add_manual(raw)),
        "library.setTargetOverride" => envelope(crate::commands_library::set_target(raw)),
        "library.setGraphicsApi" => envelope(crate::commands_library::set_graphics_api(raw)),
        "library.remove" => envelope(crate::commands_library::remove(raw)),
        "library.restoreRemoved" => envelope(crate::commands_library::restore_removed(raw)),
        "library.forget" => envelope(crate::commands_library::forget(raw)),
        "pickExecutable" => envelope(crate::commands_library::pick_executable(raw)),
        "cover" => envelope(crate::commands_library::cover(raw)),
        "covers" => envelope(crate::commands_library::covers(raw)),
        "gameModes" => envelope(crate::commands_modes::game_modes(raw)),
        "launch" => envelope(crate::commands_library::launch(raw)),
        "proxyStatus" => envelope(crate::commands_modes::proxy_status(raw)),
        "gpu" => envelope(crate::commands::gpu()),
        "paths" => envelope(crate::commands_system::paths()),
        "settings.get" => envelope(crate::commands::settings_get()),
        "settings.set" => envelope(crate::commands::settings_set(raw)),
        "logs.tail" => envelope(crate::commands::logs_tail(raw)),
        "logs.clear" => envelope(crate::commands_logs::logs_clear()),
        "diagnostics.export" => envelope(crate::commands_diagnostics::export(raw)),
        "openFolder" => envelope(crate::commands_system::open_folder(raw)),
        "openPath" => envelope(crate::commands_system::open_path(raw)),
        "openHags" => envelope(crate::commands_system::open_hags()),
        "restartComputer" => envelope(crate::commands_system::restart_computer()),
        "deploy" => envelope(crate::commands_deploy::deploy(raw)),
        "restore" => envelope(crate::commands_deploy::restore(raw)),
        "batchRestore.inspect" => envelope(crate::commands_batch_restore::inspect(raw)),
        "batchRestore.execute" => envelope(crate::commands_batch_restore::execute(raw)),
        "inspect" => envelope(crate::commands_deploy::inspect(raw)),
        "sm.enable" => envelope(crate::commands_sm::sm_enable(raw)),
        "sm.updateConfig" => envelope(crate::commands_sm::sm_update_config(raw)),
        "sm.disable" => envelope(crate::commands_sm::sm_disable(raw)),
        "sm.restore" => envelope(crate::commands_sm::sm_restore(raw)),
        "sm.packInfo" => envelope(crate::commands_sm::sm_pack_info()),
        "frayxel.packInfo" => envelope(crate::commands_frayxel::frayxel_pack_info()),
        "frayxel.deploy" => envelope(crate::commands_frayxel::frayxel_deploy(raw)),
        "frayxel.updateConfig" => envelope(crate::commands_frayxel::frayxel_update_config(raw)),
        "frayxel.restore" => envelope(crate::commands_frayxel::frayxel_restore(raw)),
        "dlss5.install" => envelope(crate::commands_dlss5::dlss5_install(raw)),
        "dlss5.inspect" => envelope(crate::commands_dlss5::dlss5_inspect(raw)),
        "dlss5.inspectMany" => envelope(crate::commands_dlss5::dlss5_inspect_many(raw)),
        "dlss5.uninstall" => envelope(crate::commands_dlss5::dlss5_uninstall(raw)),
        "dlss5.modelStatus" => envelope(crate::commands_dlss5::dlss5_model_status(raw)),
        "dlss5.importModel" => envelope(crate::commands_dlss5::dlss5_import_model(raw)),
        "dlss5.deleteModel" => envelope(crate::commands_dlss5::dlss5_delete_model(raw)),
        "dlss5.selectModel" => envelope(crate::commands_dlss5::dlss5_select_model(raw)),
        "dlss5.setHotkey" => envelope(crate::commands_dlss5::dlss5_set_hotkey(raw)),
        "dlss5.processHotkeyQueue" => envelope(crate::commands_dlss5::process_hotkey_queue()),
        "anr.current" => envelope(crate::commands_anr::anr_current()),
        "anr.checkOnline" => envelope(crate::commands_anr::anr_check_online(raw)),
        "anr.import" => envelope(crate::commands_anr::anr_import(raw)),
        "anr.download" => envelope(crate::commands_anr::anr_download(raw)),
        "anr.deploy" => envelope(crate::commands_anr::anr_deploy(raw)),
        "anr.restore" => envelope(crate::commands_anr::anr_restore(raw)),
        "gpuSpoof.inspect" => envelope(crate::commands_gpu_spoof::inspect()),
        "gpuSpoof.apply" => envelope(crate::commands_gpu_spoof::apply(raw)),
        "gpuSpoof.restore" => envelope(crate::commands_gpu_spoof::restore(raw)),
        "feedback.bundle" => envelope(crate::commands_feedback::bundle()),
        "announcements.fetch" => envelope(crate::commands_update::announcements_fetch(raw)),
        "update.check" => envelope(crate::commands_update::update_check(raw)),
        "update.download" => envelope(crate::commands_update::update_download()),
        "update.install" => envelope(crate::commands_update::update_install(raw)),
        "operation.progress" => json_string(crate::commands_operation::progress()),
        "operation.cancel" => json_string(crate::commands_operation::cancel()),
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
