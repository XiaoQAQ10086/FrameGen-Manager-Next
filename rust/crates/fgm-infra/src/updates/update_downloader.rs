use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::safety::SafePath;

use crate::hashing::FileHasher;
use crate::net::Downloader;

use super::update_installer::UpdateInstaller;
use super::update_source::UpdateSource;

const PROBE_BYTES: u64 = 512 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MIN_MIRROR_BYTES_PER_SEC: u64 = 32 * 1024;

/// Downloads an installer, picking the fastest mirror first and falling back
/// only when the chosen mirror fails or returns the wrong file.
pub struct UpdateDownloader;

impl UpdateDownloader {
    pub fn download(
        installer: &UpdateInstaller,
        version: &str,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64),
    ) -> Result<PathBuf, AppError> {
        let name = Path::new(&installer.name)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        if name.is_empty() || installer.urls.is_empty() {
            return Err(AppError::new(ErrorCode::PackInvalid)
                .with("reason", "installer name or URLs are missing"));
        }
        let safe_version = SafePath::normalize_relative(version)?;
        if safe_version.contains('/') || safe_version.contains('\\') {
            return Err(AppError::new(ErrorCode::UnsafePath)
                .with("path", version)
                .with("reason", "version must be a single path segment"));
        }
        let safe_name = SafePath::normalize_relative(&name)?;
        if safe_name.contains('/') || safe_name.contains('\\') {
            return Err(AppError::new(ErrorCode::UnsafePath)
                .with("path", &name)
                .with("reason", "installer name must be a single path segment"));
        }

        let directory = std::env::temp_dir()
            .join("FrameGen-Manager-Next")
            .join("updates")
            .join(&safe_version);
        std::fs::create_dir_all(&directory).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", directory.display().to_string())
                .with("reason", error.to_string())
        })?;

        let destination = directory.join(&safe_name);
        if installer_matches(&destination, installer.size, &installer.sha256) {
            progress(installer.size);
            return Ok(destination);
        }
        let part = directory.join(format!("{safe_name}.part"));
        let mut last_error = None;
        let mut candidates = self::candidates(installer);
        if candidates.len() > 1
            && let Some(fastest) = rank(&candidates, cancelled)
        {
            candidates.retain(|url| url != &fastest);
            candidates.insert(0, fastest);
        }

        let total_candidates = candidates.len();
        for (index, url) in candidates.into_iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&part);
                return Err(AppError::new(ErrorCode::OperationCancelled));
            }
            let _ = std::fs::remove_file(&part);
            let min_speed = (index + 1 < total_candidates).then_some(MIN_MIRROR_BYTES_PER_SEC);
            let downloaded = Downloader::download_with_min_speed(
                &url,
                &part,
                cancelled,
                min_speed,
                &mut progress,
            );
            if let Err(error) = downloaded {
                // A cancel is the user's decision, not a broken mirror; walking
                // the remaining mirrors would keep the dialog on "cancelling"
                // until every one of them timed out.
                if error.code == ErrorCode::OperationCancelled {
                    let _ = std::fs::remove_file(&part);
                    return Err(error);
                }
                last_error = Some(error);
                continue;
            }

            if !installer_matches(&part, installer.size, &installer.sha256) {
                last_error = Some(
                    AppError::new(ErrorCode::PackHashMismatch)
                        .with("path", part.display().to_string()),
                );
                let _ = std::fs::remove_file(&part);
                continue;
            }

            std::fs::rename(&part, &destination).map_err(|error| {
                AppError::new(ErrorCode::Internal)
                    .with("path", destination.display().to_string())
                    .with("reason", error.to_string())
            })?;
            return Ok(destination);
        }

        Err(last_error.unwrap_or_else(|| {
            AppError::new(ErrorCode::NetworkError).with("reason", "no installer mirror")
        }))
    }
}

fn candidates(installer: &UpdateInstaller) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    for url in &installer.urls {
        let mut expanded = UpdateSource::mirrors(url);
        if expanded.is_empty() {
            expanded.push(url.clone());
        }
        for candidate in expanded {
            if seen.insert(candidate.clone()) {
                urls.push(candidate);
            }
        }
    }
    urls
}

fn installer_matches(path: &Path, expected_size: u64, expected_sha256: &str) -> bool {
    let size_ok = std::fs::metadata(path)
        .map(|metadata| metadata.len() == expected_size)
        .unwrap_or(false);
    if !size_ok {
        return false;
    }
    FileHasher::sha256_file(path)
        .map(|hash| hash.eq_ignore_ascii_case(expected_sha256))
        .unwrap_or(false)
}

/// Races mirrors in parallel and returns the first one to complete the probe
/// within `PROBE_TIMEOUT`, aborting slower probes immediately.
fn rank(candidates: &[String], cancelled: &AtomicBool) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(cancelled.load(Ordering::Relaxed)));
    for url in candidates {
        let url = url.clone();
        let tx = tx.clone();
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            if let Ok(bytes) = Downloader::probe(&url, PROBE_BYTES, &stop)
                && bytes > 0
            {
                let _ = tx.send(url);
            }
        });
    }
    drop(tx);

    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
            return None;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            stop.store(true, Ordering::Relaxed);
            return None;
        }
        match rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(winner) => {
                stop.store(true, Ordering::Relaxed);
                return Some(winner);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_verified_cached_installer_without_network() {
        let version = format!("0.0.0-test-{}", std::process::id());
        let dir = std::env::temp_dir()
            .join("FrameGen-Manager-Next")
            .join("updates")
            .join(&version);
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("cached-setup.exe");
        let payload = b"framegen-verified-installer";
        std::fs::write(&file, payload).expect("write cached installer");
        let sha256 = FileHasher::sha256_file(&file).expect("hash cached installer");

        let installer = UpdateInstaller {
            name: "cached-setup.exe".to_string(),
            size: payload.len() as u64,
            sha256,
            urls: vec!["https://127.0.0.1:1/unreachable.exe".to_string()],
        };
        let mut reported = 0_u64;
        let result =
            UpdateDownloader::download(&installer, &version, &AtomicBool::new(false), |n| {
                reported = n;
            });

        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(result.expect("reuse cached installer"), file);
        assert_eq!(reported, payload.len() as u64);
    }
}
