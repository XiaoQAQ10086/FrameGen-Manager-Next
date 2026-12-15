use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::error::{AppError, ErrorCode};

use super::winhttp::{
    Handle, MAX_REDIRECTS, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, query_location, query_status,
};
use super::winhttp_url::{last_network_error, network, parse_url, resolve_redirect, wide};

/// Reads up to `max_bytes` from a ranged GET to estimate mirror throughput.
pub(crate) fn probe(url: &str, max_bytes: u64, cancelled: &AtomicBool) -> Result<u64, AppError> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(AppError::new(ErrorCode::OperationCancelled));
    }
    let mut last_error = None;
    let mut attempts: Vec<(u32, Option<String>)> = Vec::new();
    if let Some(proxy) = crate::platform::system_proxy() {
        attempts.push((WINHTTP_ACCESS_TYPE_NAMED_PROXY, Some(proxy)));
    }
    attempts.push((WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, None));
    attempts.push((WINHTTP_ACCESS_TYPE_NO_PROXY, None));
    for (access, proxy) in attempts {
        match probe_with_access(url, max_bytes, cancelled, access, proxy.as_deref()) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => {
                if error.code == ErrorCode::OperationCancelled {
                    return Err(error);
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| network("probe failed")))
}

fn probe_with_access(
    url: &str,
    max_bytes: u64,
    cancelled: &AtomicBool,
    access: u32,
    proxy: Option<&str>,
) -> Result<u64, AppError> {
    let agent = wide("FrameGen-Manager-Next");
    let proxy = proxy.map(wide);
    let session = Handle::new(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            access,
            proxy
                .as_ref()
                .map_or(std::ptr::null(), |value| value.as_ptr()),
            std::ptr::null(),
            0,
        )
    })?;
    unsafe {
        let _ = WinHttpSetTimeouts(session.0, 2_000, 3_000, 5_000, 8_000);
    }
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let parsed = parse_url(&current)?;
        let connect = Handle::new(unsafe {
            WinHttpConnect(session.0, wide(&parsed.host).as_ptr(), parsed.port, 0)
        })?;
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connect.0,
                wide("GET").as_ptr(),
                wide(&parsed.path).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                if parsed.secure {
                    WINHTTP_FLAG_SECURE
                } else {
                    0
                },
            )
        })?;
        let headers = wide(&format!(
            "Range: bytes=0-{}\r\n",
            max_bytes.saturating_sub(1)
        ));
        let sent = unsafe {
            WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                headers.len() as u32 - 1,
                std::ptr::null_mut(),
                0,
                0,
                0,
            )
        } != 0
            && unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) } != 0;
        if !sent {
            return Err(last_network_error());
        }
        let status = query_status(request.0)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = query_location(request.0)?
                .ok_or_else(|| network("redirect without a Location header"))?;
            current = resolve_redirect(&parsed, &location)?;
            continue;
        }
        if status != 200 && status != 206 {
            return Err(super::status_error(status));
        }
        let mut buffer = vec![0_u8; 64 * 1024];
        let mut total = 0_u64;
        while total < max_bytes {
            if cancelled.load(Ordering::Relaxed) {
                return Err(AppError::new(ErrorCode::OperationCancelled));
            }
            let mut read = 0_u32;
            if unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
            } == 0
            {
                return Err(last_network_error());
            }
            if read == 0 {
                break;
            }
            total += read as u64;
        }
        return Ok(total.min(max_bytes));
    }
    Err(network("too many redirects"))
}
