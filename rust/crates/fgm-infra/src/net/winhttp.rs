use std::ffi::c_void;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fgm_domain::error::{AppError, ErrorCode};

use super::winhttp_ffi::{
    Handle, MAX_REDIRECTS, WINHTTP_FLAG_SECURE, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    proxy_attempts, query_location, query_status,
};
use super::winhttp_url::{io_error, last_network_error, network, parse_url, temp_path, wide};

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
    for (access, proxy) in proxy_attempts() {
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
                // Stop immediately on cancel or definitive HTTP 4xx responses
                // (e.g. 404 missing cover, 403 GitHub rate-limit).
                if super::should_stop_proxy_retry(&error) {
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
            let next_url = super::winhttp_url::resolve_redirect(&parsed, &location)?;
            if parsed.secure && !parse_url(&next_url)?.secure {
                return Err(network("refused HTTPS-to-HTTP redirect downgrade"));
            }
            current = next_url;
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
        if let Err(error) = file.write_all(chunk) {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(io_error(&temp, error));
        }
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

    if let Err(error) = file.sync_all() {
        drop(file);
        let _ = std::fs::remove_file(&temp);
        return Err(io_error(&temp, error));
    }
    drop(file);
    if let Err(error) = std::fs::rename(&temp, destination) {
        let _ = std::fs::remove_file(&temp);
        return Err(io_error(destination, error));
    }
    Ok(total)
}
