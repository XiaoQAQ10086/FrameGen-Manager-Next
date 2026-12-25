use std::ffi::c_void;

use fgm_domain::error::AppError;

use super::winhttp_url::last_network_error;

pub(super) const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
pub(super) const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
pub(super) const WINHTTP_ACCESS_TYPE_NAMED_PROXY: u32 = 3;
pub(super) const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_LOCATION: u32 = 33;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
pub(super) const MAX_REDIRECTS: usize = 5;

#[link(name = "winhttp")]
unsafe extern "system" {
    pub(super) fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> *mut c_void;
    pub(super) fn WinHttpConnect(
        session: *mut c_void,
        host: *const u16,
        port: u16,
        reserved: u32,
    ) -> *mut c_void;
    pub(super) fn WinHttpOpenRequest(
        connect: *mut c_void,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> *mut c_void;
    pub(super) fn WinHttpSendRequest(
        request: *mut c_void,
        headers: *const u16,
        headers_length: u32,
        optional: *mut c_void,
        optional_length: u32,
        total_length: u32,
        context: usize,
    ) -> i32;
    pub(super) fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
    pub(super) fn WinHttpQueryHeaders(
        request: *mut c_void,
        info: u32,
        name: *const u16,
        buffer: *mut c_void,
        length: *mut u32,
        index: *mut u32,
    ) -> i32;
    pub(super) fn WinHttpReadData(
        request: *mut c_void,
        buffer: *mut c_void,
        to_read: u32,
        read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
    pub(super) fn WinHttpSetTimeouts(
        session: *mut c_void,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
}

/// Ordered proxy modes attempted for every WinHTTP request: explicit system
/// HTTP/HTTPS proxy (if configured), WinHTTP default proxy, then direct.
pub(super) fn proxy_attempts() -> Vec<(u32, Option<String>)> {
    let mut attempts = Vec::with_capacity(3);
    if let Some(proxy) = crate::platform::system_proxy() {
        attempts.push((WINHTTP_ACCESS_TYPE_NAMED_PROXY, Some(proxy)));
    }
    attempts.push((WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, None));
    attempts.push((WINHTTP_ACCESS_TYPE_NO_PROXY, None));
    attempts
}

pub(super) fn query_status(request: *mut c_void) -> Result<u32, AppError> {
    let mut status = 0_u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_network_error());
    }
    Ok(status)
}

pub(super) fn query_location(request: *mut c_void) -> Result<Option<String>, AppError> {
    let mut length = 0_u32;
    unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if length == 0 {
        return Ok(None);
    }
    let mut buffer = vec![0_u16; length as usize / 2 + 1];
    let mut length = (buffer.len() * 2) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            std::ptr::null(),
            buffer.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_network_error());
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    Ok(Some(String::from_utf16_lossy(&buffer[..end])))
}

pub(super) struct Handle(pub(super) *mut c_void);

impl Handle {
    pub(super) fn new(handle: *mut c_void) -> Result<Self, AppError> {
        if handle.is_null() {
            Err(last_network_error())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
