pub mod downloader;

mod winhttp;
mod winhttp_conditional;
mod winhttp_ffi;
mod winhttp_probe;
mod winhttp_url;

pub use downloader::Downloader;
pub(crate) use winhttp_conditional::{
    ConditionalText, fetch_conditional as fetch_text_conditional,
};

use std::sync::atomic::AtomicBool;

#[cfg(windows)]
#[link(name = "wininet")]
unsafe extern "system" {
    fn InternetGetConnectedState(flags: *mut u32, reserved: u32) -> i32;
}

/// Best-effort connectivity check used to skip artwork downloads offline.
pub fn is_online() -> bool {
    #[cfg(windows)]
    unsafe {
        let mut flags = 0_u32;
        InternetGetConnectedState(&mut flags, 0) != 0
    }
    #[cfg(not(windows))]
    false
}

use fgm_domain::error::{AppError, ErrorCode};

/// Downloads a small text resource directly into memory without creating or
/// fsyncing a temporary file on disk.
pub(crate) fn fetch_text(url: &str, cancelled: &AtomicBool) -> Result<String, AppError> {
    match winhttp_conditional::fetch_conditional(url, None, cancelled)? {
        ConditionalText::Modified { body, .. } => Ok(body),
        ConditionalText::NotModified => Ok(String::new()),
    }
}

/// Stops proxy-mode fallback when the operation was cancelled or when the
/// origin already answered with a definitive HTTP 4xx response (401/403/404/410/429).
pub(crate) fn should_stop_proxy_retry(error: &AppError) -> bool {
    if matches!(
        error.code,
        ErrorCode::OperationCancelled | ErrorCode::FileNotFound
    ) {
        return true;
    }
    error
        .context
        .iter()
        .find(|(key, _)| key == "status")
        .and_then(|(_, value)| value.parse::<u32>().ok())
        .is_some_and(|status| (400..500).contains(&status))
}

/// Maps a non-200 HTTP status to an error.
///
/// A 404 means "this URL exists but has nothing at it", which update sources
/// answer before their manifest is published. Keeping it apart from transport
/// failures lets callers report "no update" instead of "network error".
pub(crate) fn status_error(status: u32) -> AppError {
    let code = if status == 404 {
        ErrorCode::FileNotFound
    } else {
        ErrorCode::NetworkError
    };
    AppError::new(code)
        .with("status", status.to_string())
        .with("reason", format!("HTTP status {status}"))
}
