use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::safety::SafePath;

use crate::hashing::FileHasher;
use crate::net::Downloader;

use super::update_installer::UpdateInstaller;
use super::update_source::UpdateSource;

const PROBE_BYTES: u64 = 2 * 1024 * 1024;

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
        let part = directory.join(format!("{safe_name}.part"));
        let mut last_error = None;
        let mut candidates = self::candidates(installer);
        if candidates.len() > 1
            && let Some(fastest) = rank(&candidates, cancelled)
        {
            candidates.retain(|url| url != &fastest);
            candidates.insert(0, fastest);
        }

        for url in candidates {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = std::fs::remove_file(&part);
                return Err(AppError::new(ErrorCode::OperationCancelled));
            }
            let _ = std::fs::remove_file(&part);
            let downloaded =
                Downloader::download_with_progress(&url, &part, cancelled, &mut progress);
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

            let size_ok = std::fs::metadata(&part)
                .map(|metadata| metadata.len() == installer.size)
                .unwrap_or(false);
            let hash_ok = FileHasher::sha256_file(&part)
                .map(|hash| hash.eq_ignore_ascii_case(&installer.sha256))
                .unwrap_or(false);
            if !size_ok || !hash_ok {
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

/// Probes mirrors in parallel and returns the one with the highest measured
/// throughput. The caller stays on that mirror; only a failure switches away.
fn rank(candidates: &[String], cancelled: &AtomicBool) -> Option<String> {
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = candidates
            .iter()
            .map(|url| {
                let url = url.clone();
                scope.spawn(move || {
                    let start = Instant::now();
                    let bytes = Downloader::probe(&url, PROBE_BYTES, cancelled).ok()?;
                    let seconds = start.elapsed().as_secs_f64().max(0.001);
                    Some((url, bytes as f64 / seconds))
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect::<Vec<_>>()
    });
    results
        .into_iter()
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(url, _)| url)
}
