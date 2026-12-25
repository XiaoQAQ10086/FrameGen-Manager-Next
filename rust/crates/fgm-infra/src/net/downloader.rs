use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::AppError;

use super::winhttp;

/// HTTP/HTTPS downloader backed by WinHTTP (Windows certificate store).
pub struct Downloader;

impl Downloader {
    pub fn download(
        url: &str,
        destination: &Path,
        cancelled: &AtomicBool,
    ) -> Result<u64, AppError> {
        winhttp::download_to(url, destination, cancelled, |_| {})
    }

    pub fn download_fast(url: &str, destination: &Path) -> Result<u64, AppError> {
        winhttp::download_to_fast(url, destination, &AtomicBool::new(false))
    }

    pub fn download_fast_cancellable(
        url: &str,
        destination: &Path,
        cancelled: &AtomicBool,
    ) -> Result<u64, AppError> {
        winhttp::download_to_fast(url, destination, cancelled)
    }

    pub fn probe(url: &str, max_bytes: u64, cancelled: &AtomicBool) -> Result<u64, AppError> {
        super::winhttp_probe::probe(url, max_bytes, cancelled)
    }

    pub fn download_with_progress(
        url: &str,
        destination: &Path,
        cancelled: &AtomicBool,
        progress: impl FnMut(u64),
    ) -> Result<u64, AppError> {
        winhttp::download_to(url, destination, cancelled, progress)
    }

    pub fn download_with_min_speed(
        url: &str,
        destination: &Path,
        cancelled: &AtomicBool,
        min_bytes_per_sec: Option<u64>,
        progress: impl FnMut(u64),
    ) -> Result<u64, AppError> {
        winhttp::download_to_with_min_speed(
            url,
            destination,
            cancelled,
            min_bytes_per_sec,
            progress,
        )
    }
}
