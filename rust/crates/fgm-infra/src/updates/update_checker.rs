use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;

use fgm_domain::error::{AppError, ErrorCode};

use crate::net::Downloader;

use super::update_info::UpdateInfo;
use super::update_manifest::UpdateManifest;

static NEXT_CHECK_ID: AtomicU64 = AtomicU64::new(0);

/// Fetches and compares `update.json` manifests.
pub struct UpdateChecker;

impl UpdateChecker {
    pub fn check(
        urls: &[String],
        current_version: &str,
        cancelled: &AtomicBool,
    ) -> Result<UpdateInfo, AppError> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        if urls.is_empty() {
            return Err(AppError::new(ErrorCode::NetworkError).with("reason", "no update source"));
        }
        if urls.len() == 1 {
            let manifest = fetch_manifest(&urls[0], cancelled)?;
            let available = is_newer(&manifest.version, current_version);
            return Ok(UpdateInfo {
                available,
                current_version: current_version.to_string(),
                manifest,
            });
        }

        let won = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(urls.len());
        for url in urls {
            let url = url.clone();
            let won = Arc::clone(&won);
            let tx = tx.clone();
            std::thread::spawn(move || {
                let outcome = fetch_manifest(&url, &won);
                if outcome.is_ok() {
                    won.store(true, Ordering::Relaxed);
                }
                let _ = tx.send(outcome);
            });
        }
        drop(tx);

        let mut last_error = None;
        let mut missing = 0_usize;
        for _ in 0..urls.len() {
            if cancelled.load(Ordering::Relaxed) {
                won.store(true, Ordering::Relaxed);
                return Err(AppError::new(ErrorCode::OperationCancelled));
            }
            let Ok(outcome) = rx.recv() else {
                break;
            };
            match outcome {
                Ok(manifest) => {
                    won.store(true, Ordering::Relaxed);
                    let available = is_newer(&manifest.version, current_version);
                    return Ok(UpdateInfo {
                        available,
                        current_version: current_version.to_string(),
                        manifest,
                    });
                }
                Err(error) => {
                    if error.code == ErrorCode::FileNotFound {
                        missing += 1;
                    }
                    last_error = Some(error);
                }
            }
        }
        if missing == urls.len() {
            return Err(AppError::new(ErrorCode::UpdateNotFound)
                .with("reason", "no update manifest published"));
        }
        Err(last_error.unwrap_or_else(|| {
            AppError::new(ErrorCode::NetworkError).with("reason", "no update source")
        }))
    }
}

fn fetch_manifest(url: &str, cancelled: &AtomicBool) -> Result<UpdateManifest, AppError> {
    let path = manifest_path();
    let result = Downloader::download_fast_cancellable(url, &path, cancelled).and_then(|_| {
        std::fs::read(&path).map_err(|error| {
            AppError::new(ErrorCode::FileNotFound)
                .with("path", path.display().to_string())
                .with("reason", error.to_string())
        })
    });
    let _ = std::fs::remove_file(&path);
    let bytes = result?;
    serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(ErrorCode::PackInvalid).with("reason", error.to_string()))
}

fn manifest_path() -> PathBuf {
    let seq = NEXT_CHECK_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir()
        .join("FrameGen-Manager-Next")
        .join("updates")
        .join(format!("update-{}-{seq}.json", std::process::id()))
}

pub(crate) fn is_newer(candidate: &str, current: &str) -> bool {
    compare_versions(candidate, current).is_some_and(|ord| ord.is_gt())
}

pub(crate) fn compare_versions(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    Some(parse_version(left)?.cmp(&parse_version(right)?))
}

fn parse_version(value: &str) -> Option<(u64, u64, u64)> {
    let value = value.trim().trim_start_matches(['v', 'V']);
    let core = value
        .split(['-', '+'])
        .next()?
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if core.is_empty() {
        return None;
    }
    Some((
        *core.first()?,
        *core.get(1).unwrap_or(&0),
        *core.get(2).unwrap_or(&0),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_ignoring_prefix_and_build() {
        assert!(is_newer("v2.3.4", "2.3.3"));
        assert!(is_newer("2.4.0+meta", "2.3.9"));
        assert!(!is_newer("2.3.3", "2.3.3"));
        assert!(!is_newer("2.3.2", "2.3.3"));
    }
}
