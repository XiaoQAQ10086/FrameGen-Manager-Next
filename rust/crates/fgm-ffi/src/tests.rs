//! Dispatcher contract tests for `fgm-ffi`.

use std::sync::atomic::Ordering;

use serde_json::Value;

use super::*;

#[test]
fn version_command_returns_workspace_version() {
    let version = rust_api::invoke("version", None).unwrap();
    assert_eq!(version, fgm_domain::version::VERSION);
}

#[test]
fn unknown_command_returns_error() {
    let err = rust_api::invoke("nonexistent.command", None).unwrap_err();
    assert!(err.contains("unknown command"));
}

#[test]
fn operation_progress_and_cancel_are_exposed() {
    fn invoke_json(cmd: &str) -> Value {
        let text = rust_api::invoke(cmd, None).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    let operation = commands_operation::begin("test");
    let progress = invoke_json("operation.progress");
    assert_eq!(progress["active"], true);
    assert_eq!(progress["kind"], "test");

    let cancelled = invoke_json("operation.cancel");
    assert_eq!(cancelled["cancelled"], true);
    assert!(operation.cancelled.load(Ordering::Relaxed));

    commands_operation::finish();
    let finished = invoke_json("operation.progress");
    assert_eq!(finished["active"], false);
}
