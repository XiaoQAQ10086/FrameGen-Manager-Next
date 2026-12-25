use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::safety::SafePath;

use crate::hashing::FileHasher;
use crate::net::Downloader;
use crate::updates::UpdateSource;

use super::pack_index::PackIndex;
use super::pack_version::compare_pack_version_total;

const MIN_MIRROR_BYTES_PER_SEC: u64 = 32 * 1024;
const KEEP_PREVIOUS_VERSIONS: usize = 1;

pub(super) fn fetch_index(urls: &[String], cancelled: &AtomicBool) -> Result<PackIndex, AppError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp = std::env::temp_dir()
        .join("FrameGen-Manager-Next")
        .join("packs")
        .join(format!("index-{}-{stamp}.json", std::process::id()));
    download_verified(urls, &temp, None, cancelled, &mut |_| {})?;
    let bytes = std::fs::read(&temp).map_err(|error| io_error(&temp, error))?;
    let _ = std::fs::remove_file(&temp);
    serde_json::from_slice(&bytes).map_err(|error| {
        AppError::new(ErrorCode::PackInvalid)
            .with("reason", format!("invalid pack index json: {error}"))
    })
}

pub(super) fn download_verified(
    urls: &[String],
    destination: &Path,
    expected_sha256: Option<&str>,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), AppError> {
    let candidates = expand_urls(urls);
    let total_candidates = candidates.len();
    let mut last_error = None;
    for (index, url) in candidates.into_iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        if let Some(local_path) = url.strip_prefix("file://") {
            let source = Path::new(local_path.trim_start_matches('/'));
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
            }
            if let Err(error) = std::fs::copy(source, destination) {
                last_error = Some(io_error(source, error));
                continue;
            }
        } else {
            let min_speed = if index + 1 < total_candidates {
                Some(MIN_MIRROR_BYTES_PER_SEC)
            } else {
                None
            };
            let outcome = Downloader::download_with_min_speed(
                &url,
                destination,
                cancelled,
                min_speed,
                &mut *progress,
            );
            if let Err(error) = outcome {
                let _ = std::fs::remove_file(destination);
                if error.code == ErrorCode::OperationCancelled {
                    return Err(error);
                }
                last_error = Some(error);
                continue;
            }
        }
        if let Some(expected) = expected_sha256 {
            let actual = FileHasher::sha256_file(destination)?;
            if !actual.eq_ignore_ascii_case(expected) {
                let _ = std::fs::remove_file(destination);
                last_error = Some(
                    AppError::new(ErrorCode::PackHashMismatch)
                        .with("expected", expected.to_string())
                        .with("actual", actual),
                );
                continue;
            }
        }
        return Ok(());
    }
    Err(last_error.unwrap_or_else(|| {
        AppError::new(ErrorCode::NetworkError).with("reason", "all pack sources failed")
    }))
}

fn expand_urls(urls: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for url in urls {
        let expanded = UpdateSource::mirrors(url);
        let list = if expanded.is_empty() {
            vec![url.clone()]
        } else {
            expanded
        };
        for item in list {
            if seen.insert(item.clone()) {
                out.push(item);
            }
        }
    }
    out
}

pub(super) fn prune_old_versions(pack_root: &Path, keep_current: &str) {
    prune_old_versions_keeping(pack_root, keep_current, KEEP_PREVIOUS_VERSIONS);
}

pub(super) fn prune_old_versions_keeping(
    pack_root: &Path,
    keep_current: &str,
    keep_previous: usize,
) {
    let Ok(entries) = std::fs::read_dir(pack_root) else {
        return;
    };
    let mut others: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().to_str()?.to_string();
            if name == keep_current {
                return None;
            }
            Some((name, path))
        })
        .collect();
    others.sort_by(|(a, _), (b, _)| compare_pack_version_total(b, a));
    for (_, path) in others.into_iter().skip(keep_previous) {
        let _ = std::fs::remove_dir_all(path);
    }
}

pub(super) fn activate_staged_pack(
    paths: &crate::paths::AppPaths,
    pack_id: &str,
    staging: &Path,
    safe_version: &str,
    keep_previous: usize,
) -> Result<PathBuf, AppError> {
    let pack_root = paths.packs().join(pack_id);
    std::fs::create_dir_all(&pack_root).map_err(|error| io_error(&pack_root, error))?;
    let final_dir = pack_root.join(safe_version);
    if final_dir.exists() {
        let _ = std::fs::remove_dir_all(&final_dir);
    }
    if let Err(error) = std::fs::rename(staging, &final_dir) {
        let _ = std::fs::remove_dir_all(staging);
        return Err(io_error(&final_dir, error));
    }
    prune_old_versions_keeping(&pack_root, safe_version, keep_previous);
    crate::deployment::asset_update_service::invalidate_fingerprint(paths);
    Ok(final_dir)
}

pub(super) fn single_segment(value: &str) -> Result<String, AppError> {
    let normalized = SafePath::normalize_relative(value)?;
    if normalized.contains('/') || normalized.contains('\\') {
        return Err(AppError::new(ErrorCode::UnsafePath)
            .with("path", value.to_string())
            .with("reason", "expected a single path segment"));
    }
    Ok(normalized)
}

pub(super) fn io_error(path: &Path, error: std::io::Error) -> AppError {
    AppError::new(ErrorCode::Internal)
        .with("path", path.display().to_string())
        .with("reason", error.to_string())
}
