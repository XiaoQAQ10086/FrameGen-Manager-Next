use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::error::{AppError, ErrorCode};

use super::winhttp::{
    Handle, MAX_REDIRECTS, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, query_location, query_status,
};
use super::winhttp_url::{last_network_error, network, parse_url, resolve_redirect, wide};

const WINHTTP_QUERY_ETAG: u32 = 54;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConditionalText {
    NotModified,
    Modified { body: String, etag: Option<String> },
}

/// Performs a GET request with optional `If-None-Match` ETag revalidation and
/// returns `NotModified` on HTTP 304 without counting against GitHub API quota.
pub(crate) fn fetch_conditional(
    url: &str,
    etag: Option<&str>,
    cancelled: &AtomicBool,
) -> Result<ConditionalText, AppError> {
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
        match fetch_with_access(url, etag, cancelled, access, proxy.as_deref()) {
            Ok(result) => return Ok(result),
            Err(error) => {
                if error.code == ErrorCode::OperationCancelled {
                    return Err(error);
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| network("conditional request failed")))
}

fn fetch_with_access(
    url: &str,
    etag: Option<&str>,
    cancelled: &AtomicBool,
    access: u32,
    proxy: Option<&str>,
) -> Result<ConditionalText, AppError> {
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

        let mut header_text = String::from("Accept: application/vnd.github+json\r\n");
        if let Some(tag) = etag.map(str::trim).filter(|value| !value.is_empty()) {
            header_text.push_str(&format!("If-None-Match: {tag}\r\n"));
        }
        let headers = wide(&header_text);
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
        if status == 304 {
            return Ok(ConditionalText::NotModified);
        }
        if status != 200 {
            return Err(super::status_error(status));
        }
        let response_etag = query_etag(request.0);
        let body = read_text(request.0, cancelled)?;
        return Ok(ConditionalText::Modified {
            body,
            etag: response_etag,
        });
    }
    Err(network("too many redirects"))
}

fn query_etag(request: *mut c_void) -> Option<String> {
    let mut length = 0_u32;
    unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_ETAG,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
            std::ptr::null_mut(),
        );
    }
    if length == 0 || length > 2048 {
        return None;
    }
    let mut buffer = vec![0_u16; length as usize / 2 + 1];
    let mut length = (buffer.len() * 2) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_ETAG,
            std::ptr::null(),
            buffer.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..end]).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn read_text(request: *mut c_void, cancelled: &AtomicBool) -> Result<String, AppError> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 32 * 1024];
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        let mut read = 0_u32;
        if unsafe {
            WinHttpReadData(
                request,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
        } == 0
        {
            return Err(last_network_error());
        }
        if read == 0 {
            break;
        }
        if bytes.len() + read as usize > MAX_RESPONSE_BYTES {
            return Err(network("response exceeded maximum allowed size"));
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
    String::from_utf8(bytes)
        .map_err(|error| network(&format!("response is not valid UTF-8: {error}")))
}
