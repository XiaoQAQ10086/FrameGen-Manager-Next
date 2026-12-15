use std::ffi::c_void;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fgm_domain::error::{AppError, ErrorCode};

use super::winhttp_url::{io_error, last_network_error, network, parse_url, temp_path, wide};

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

#[derive(Clone, Copy)]
pub(crate) struct Timeouts {
    pub resolve_ms: i32,
    pub connect_ms: i32,
    pub send_ms: i32,
    pub receive_ms: i32,
}

impl Timeouts {
    const DEFAULT: Self = Self {
        resolve_ms: 2_000,
        connect_ms: 3_000,
        send_ms: 5_000,
        receive_ms: 10_000,
    };

    const FAST: Self = Self {
        resolve_ms: 1_500,
        connect_ms: 2_000,
        send_ms: 3_000,
        receive_ms: 4_000,
    };
}

/// Downloads `url` to `destination` using short timeouts suited for cover art.
pub(crate) fn download_to_fast(
    url: &str,
    destination: &Path,
    cancelled: &AtomicBool,
) -> Result<u64, AppError> {
    download_to_inner(url, destination, cancelled, None, Timeouts::FAST, |_| {})
}

/// Downloads `url` to `destination`, following redirects and reporting bytes.
pub(crate) fn download_to(
    url: &str,
    destination: &Path,
    cancelled: &AtomicBool,
    progress: impl FnMut(u64),
) -> Result<u64, AppError> {
    download_to_with_min_speed(url, destination, cancelled, None, progress)
}

/// Downloads `url` to `destination`, optionally aborting if sustained speed
/// drops below `min_bytes_per_sec` after warmup so callers can switch mirrors.
pub(crate) fn download_to_with_min_speed(
    url: &str,
    destination: &Path,
    cancelled: &AtomicBool,
    min_bytes_per_sec: Option<u64>,
    progress: impl FnMut(u64),
) -> Result<u64, AppError> {
    download_to_inner(
        url,
        destination,
        cancelled,
        min_bytes_per_sec,
        Timeouts::DEFAULT,
        progress,
    )
}

fn download_to_inner(
    url: &str,
    destination: &Path,
    cancelled: &AtomicBool,
    min_bytes_per_sec: Option<u64>,
    timeouts: Timeouts,
    mut progress: impl FnMut(u64),
) -> Result<u64, AppError> {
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
        match download_with_access(
            url,
            destination,
            cancelled,
            access,
            proxy.as_deref(),
            min_bytes_per_sec,
            timeouts,
            &mut progress,
        ) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => {
                // Cancelling is the user's decision, not a transport failure;
                // retrying the other proxy modes would keep the dialog waiting.
                if error.code == ErrorCode::OperationCancelled {
                    return Err(error);
                }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| network("download failed")))
}

#[allow(clippy::too_many_arguments)]
fn download_with_access(
    url: &str,
    destination: &Path,
    cancelled: &AtomicBool,
    access: u32,
    proxy: Option<&str>,
    min_bytes_per_sec: Option<u64>,
    timeouts: Timeouts,
    progress: &mut impl FnMut(u64),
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
        let _ = WinHttpSetTimeouts(
            session.0,
            timeouts.resolve_ms,
            timeouts.connect_ms,
            timeouts.send_ms,
            timeouts.receive_ms,
        );
    }

    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let parsed = parse_url(&current)?;
        let connect = Handle::new(unsafe {
            WinHttpConnect(session.0, wide(&parsed.host).as_ptr(), parsed.port, 0)
        })?;
        let path = wide(&parsed.path);
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connect.0,
                wide("GET").as_ptr(),
                path.as_ptr(),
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

        if unsafe {
            WinHttpSendRequest(
                request.0,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                0,
                0,
            )
        } == 0
            || unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) } == 0
        {
            return Err(last_network_error());
        }

        let status = query_status(request.0)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = query_location(request.0)?
                .ok_or_else(|| network("redirect without a Location header"))?;
            current = super::winhttp_url::resolve_redirect(&parsed, &location)?;
            continue;
        }
        if status != 200 {
            return Err(super::status_error(status));
        }

        return write_body(
            request.0,
            destination,
            cancelled,
            min_bytes_per_sec,
            progress,
        );
    }

    Err(network("too many redirects"))
}

struct SpeedGuard {
    min_bytes_per_sec: u64,
    started_at: Instant,
    window_start: Instant,
    window_bytes: u64,
}

impl SpeedGuard {
    fn new(min_bytes_per_sec: u64) -> Self {
        let now = Instant::now();
        Self {
            min_bytes_per_sec,
            started_at: now,
            window_start: now,
            window_bytes: 0,
        }
    }

    fn record(&mut self, bytes: u64) -> Result<(), AppError> {
        let now = Instant::now();
        if now.duration_since(self.started_at) < Duration::from_secs(5) {
            self.window_start = now;
            self.window_bytes = 0;
            return Ok(());
        }
        self.window_bytes = self.window_bytes.saturating_add(bytes);
        let elapsed = now.duration_since(self.window_start);
        if elapsed >= Duration::from_secs(8) {
            let rate = (self.window_bytes as f64 / elapsed.as_secs_f64().max(0.001)) as u64;
            if rate < self.min_bytes_per_sec {
                return Err(network("download speed below minimum threshold"));
            }
            self.window_start = now;
            self.window_bytes = 0;
        }
        Ok(())
    }
}

fn write_body(
    request: *mut c_void,
    destination: &Path,
    cancelled: &AtomicBool,
    min_bytes_per_sec: Option<u64>,
    progress: &mut impl FnMut(u64),
) -> Result<u64, AppError> {
    let parent = destination.parent().ok_or_else(|| {
        AppError::new(ErrorCode::InvalidPath).with("path", destination.display().to_string())
    })?;
    std::fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;

    let temp = temp_path(destination);
    let mut file = std::fs::File::create(&temp).map_err(|error| io_error(&temp, error))?;
    let mut buffer = vec![0_u8; 256 * 1024];
    let mut total = 0_u64;
    let mut guard = min_bytes_per_sec.map(SpeedGuard::new);

    loop {
        if cancelled.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        let mut read = 0_u32;
        if unsafe {
            WinHttpReadData(
                request,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
        } == 0
        {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(last_network_error());
        }
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read as usize];
        file.write_all(chunk)
            .map_err(|error| io_error(&temp, error))?;
        total += read as u64;
        progress(total);
        if let Some(guard) = guard.as_mut()
            && let Err(error) = guard.record(read as u64)
        {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
    }

    file.sync_all().map_err(|error| io_error(&temp, error))?;
    drop(file);
    std::fs::rename(&temp, destination).map_err(|error| io_error(destination, error))?;
    Ok(total)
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
