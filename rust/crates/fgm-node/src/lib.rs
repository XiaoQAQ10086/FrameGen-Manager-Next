#![allow(unsafe_code)]

use napi::bindgen_prelude::{AsyncTask, Task};
use napi_derive::napi;
use serde_json::Value;

/// Returns the product version embedded in the Rust crates.
#[napi]
pub fn version() -> String {
    fgm_domain::version::VERSION.to_string()
}

/// Applies the Windows 11 rounded-corner DWM preference to a native window.
#[napi]
pub fn set_rounded_corners(hwnd: f64) -> bool {
    fgm_ffi::rust_api::set_rounded_corners(hwnd)
}

/// Runs a bridge command off the Electron main thread and returns its JSON
/// envelope as a JavaScript object.
#[napi]
pub fn invoke(name: String, payload: Option<Value>) -> AsyncTask<InvokeTask> {
    AsyncTask::new(InvokeTask { name, payload })
}

/// Runs fast, lock-free control commands (`operation.progress`,
/// `operation.cancel`, `version`) synchronously without competing for the
/// bounded libuv worker pool when blocking tasks are active.
#[napi]
pub fn invoke_sync(name: String, payload: Option<Value>) -> napi::Result<String> {
    let request = payload
        .as_ref()
        .map_or_else(|| "{}".to_string(), Value::to_string);
    fgm_ffi::rust_api::invoke(&name, Some(&request)).map_err(napi::Error::from_reason)
}

pub struct InvokeTask {
    name: String,
    payload: Option<Value>,
}

impl Task for InvokeTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        let request = self
            .payload
            .as_ref()
            .map_or_else(|| "{}".to_string(), Value::to_string);
        fgm_ffi::rust_api::invoke(&self.name, Some(&request)).map_err(napi::Error::from_reason)
    }

    fn resolve(&mut self, _env: napi::Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}
