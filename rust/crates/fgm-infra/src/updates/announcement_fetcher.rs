use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fs::AtomicFile;
use crate::net::Downloader;
use crate::paths::AppPaths;

use super::update_checker::compare_versions;

const CACHE_TTL_SECONDS: u64 = 15 * 60;
const MAX_FEED_BYTES: usize = 256 * 1024;
const SUPPORTED_SCHEMA_VERSION: u32 = 1;

static NEXT_FETCH_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAnnouncementFeed {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub announcements: Vec<Value>,
}

const fn default_schema_version() -> u32 {
    SUPPORTED_SCHEMA_VERSION
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CachedAnnouncements {
    fetched_at: u64,
    announcements: Vec<Value>,
}

#[derive(Clone, Debug)]
pub struct AnnouncementFetchResult {
    pub source: &'static str,
    pub fetched_at: Option<u64>,
    pub announcements: Vec<Value>,
}

/// Fetches, validates, caches, and version-filters remote `announcements.json`.
pub struct AnnouncementFetcher;

impl AnnouncementFetcher {
    pub fn fetch(
        paths: &AppPaths,
        urls: &[String],
        current_version: &str,
        force: bool,
        cancelled: &AtomicBool,
    ) -> Result<AnnouncementFetchResult, AppError> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        let now = now_unix_secs();
        let cached = load_cache(paths);
        if !force
            && let Some(ref entry) = cached
            && now.saturating_sub(entry.fetched_at) < CACHE_TTL_SECONDS
        {
            return Ok(AnnouncementFetchResult {
                source: "cache",
                fetched_at: Some(entry.fetched_at),
                announcements: filter_for_version(&entry.announcements, current_version),
            });
        }

        match fetch_race(urls, cancelled) {
            Ok(feed) => {
                save_cache(paths, now, &feed.announcements);
                Ok(AnnouncementFetchResult {
                    source: "remote",
                    fetched_at: Some(now),
                    announcements: filter_for_version(&feed.announcements, current_version),
                })
            }
            Err(error) if error.code == ErrorCode::OperationCancelled => Err(error),
            Err(_) => {
                if let Some(entry) = cached {
                    Ok(AnnouncementFetchResult {
                        source: "stale-cache",
                        fetched_at: Some(entry.fetched_at),
                        announcements: filter_for_version(&entry.announcements, current_version),
                    })
                } else {
                    Ok(AnnouncementFetchResult {
                        source: "offline",
                        fetched_at: None,
                        announcements: Vec::new(),
                    })
                }
            }
        }
    }
}

fn fetch_race(urls: &[String], cancelled: &AtomicBool) -> Result<RemoteAnnouncementFeed, AppError> {
    if urls.is_empty() {
        return Err(
            AppError::new(ErrorCode::NetworkError).with("reason", "no announcement feed source")
        );
    }
    if urls.len() == 1 {
        return fetch_one(&urls[0], cancelled);
    }

    let won = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::sync_channel(urls.len());
    for url in urls {
        let url = url.clone();
        let won = Arc::clone(&won);
        let tx = tx.clone();
        std::thread::spawn(move || {
            let outcome = fetch_one(&url, &won);
            if outcome.is_ok() {
                won.store(true, Ordering::Relaxed);
            }
            let _ = tx.send(outcome);
        });
    }
    drop(tx);

    let mut last_error = None;
    for _ in 0..urls.len() {
        if cancelled.load(Ordering::Relaxed) {
            won.store(true, Ordering::Relaxed);
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        let Ok(outcome) = rx.recv() else {
            break;
        };
        match outcome {
            Ok(feed) => {
                won.store(true, Ordering::Relaxed);
                return Ok(feed);
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        AppError::new(ErrorCode::NetworkError).with("reason", "announcement fetch failed")
    }))
}

fn fetch_one(url: &str, cancelled: &AtomicBool) -> Result<RemoteAnnouncementFeed, AppError> {
    let path = temp_feed_path();
    let result = Downloader::download_fast_cancellable(url, &path, cancelled).and_then(|_| {
        let meta = std::fs::metadata(&path).map_err(|error| {
            AppError::new(ErrorCode::FileNotFound)
                .with("path", path.display().to_string())
                .with("reason", error.to_string())
        })?;
        if meta.len() as usize > MAX_FEED_BYTES {
            return Err(AppError::new(ErrorCode::PackInvalid)
                .with("reason", "announcement feed exceeds maximum size"));
        }
        std::fs::read(&path).map_err(|error| {
            AppError::new(ErrorCode::FileNotFound)
                .with("path", path.display().to_string())
                .with("reason", error.to_string())
        })
    });
    let _ = std::fs::remove_file(&path);
    parse_feed_bytes(&result?)
}

pub(crate) fn parse_feed_bytes(bytes: &[u8]) -> Result<RemoteAnnouncementFeed, AppError> {
    if bytes.len() > MAX_FEED_BYTES {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("reason", "announcement feed exceeds maximum size"));
    }
    let feed: RemoteAnnouncementFeed = serde_json::from_slice(bytes)
        .map_err(|error| AppError::new(ErrorCode::PackInvalid).with("reason", error.to_string()))?;
    if feed.schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("reason", "unsupported announcement schemaVersion"));
    }
    let valid: Vec<Value> = feed
        .announcements
        .into_iter()
        .filter(is_valid_entry)
        .collect();
    Ok(RemoteAnnouncementFeed {
        schema_version: feed.schema_version,
        announcements: valid,
    })
}

fn is_valid_entry(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    let Some(id) = obj.get("id").and_then(Value::as_str) else {
        return false;
    };
    if id.trim().is_empty() || id.len() > 128 {
        return false;
    }
    if obj.get("hidden").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    has_localized_text(obj.get("title"))
}

fn has_localized_text(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(text)) => !text.trim().is_empty(),
        Some(Value::Object(map)) => map
            .values()
            .any(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())),
        _ => false,
    }
}

pub(crate) fn filter_for_version(items: &[Value], current_version: &str) -> Vec<Value> {
    items
        .iter()
        .filter(|item| matches_version_bounds(item, current_version))
        .cloned()
        .collect()
}

fn matches_version_bounds(item: &Value, current_version: &str) -> bool {
    let Some(obj) = item.as_object() else {
        return false;
    };
    if let Some(min_ver) = obj
        .get("minVersion")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && compare_versions(current_version, min_ver).is_some_and(|ord| ord.is_lt())
    {
        return false;
    }
    if let Some(max_ver) = obj
        .get("maxVersion")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && compare_versions(current_version, max_ver).is_some_and(|ord| ord.is_gt())
    {
        return false;
    }
    true
}

fn cache_path(paths: &AppPaths) -> PathBuf {
    paths.state().join("announcements-cache.json")
}

fn load_cache(paths: &AppPaths) -> Option<CachedAnnouncements> {
    let bytes = std::fs::read(cache_path(paths)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_cache(paths: &AppPaths, fetched_at: u64, announcements: &[Value]) {
    let cached = CachedAnnouncements {
        fetched_at,
        announcements: announcements.to_vec(),
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&cached) {
        let _ = AtomicFile::write(&cache_path(paths), &bytes);
    }
}

fn temp_feed_path() -> PathBuf {
    let seq = NEXT_FETCH_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir()
        .join("FrameGen-Manager-Next")
        .join("updates")
        .join(format!("announcements-{}-{seq}.json", std::process::id()))
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_paths(label: &str) -> AppPaths {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fgm-announcements-{label}-{}-{nanos}",
            std::process::id()
        ));
        let paths = AppPaths::new(root, false).unwrap();
        paths.ensure_created().unwrap();
        paths
    }

    #[test]
    fn parses_valid_feed_and_drops_malformed_entries() {
        let raw = serde_json::to_vec(&json!({
            "schemaVersion": 1,
            "announcements": [
                { "id": "ok-1", "title": "Notice", "summary": "Hello" },
                { "id": "", "title": "Empty ID" },
                { "id": "missing-title", "summary": "No title" },
                { "id": "hide-old", "hidden": true }
            ]
        }))
        .unwrap();
        let feed = parse_feed_bytes(&raw).unwrap();
        let ids: Vec<&str> = feed
            .announcements
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(ids, vec!["ok-1", "hide-old"]);
    }

    #[test]
    fn rejects_unsupported_schema_and_oversized_payload() {
        let bad_schema = br#"{"schemaVersion":2,"announcements":[]}"#;
        assert!(parse_feed_bytes(bad_schema).is_err());

        let huge = vec![b' '; MAX_FEED_BYTES + 1];
        assert!(parse_feed_bytes(&huge).is_err());
    }

    #[test]
    fn filters_announcements_by_min_and_max_version() {
        let items = vec![
            json!({ "id": "all", "title": "All" }),
            json!({ "id": "old-only", "title": "Old", "maxVersion": "2.7.5" }),
            json!({ "id": "range", "title": "Range", "minVersion": "2.7.5", "maxVersion": "2.7.7" }),
            json!({ "id": "future", "title": "Future", "minVersion": "2.8.0" }),
        ];
        let filtered = filter_for_version(&items, "2.7.6");
        let ids: Vec<&str> = filtered
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(ids, vec!["all", "range"]);
    }

    #[test]
    fn returns_fresh_cache_without_network_and_falls_back_to_stale_cache_offline() {
        let paths = test_paths("cache");
        let now = now_unix_secs();
        let items = vec![json!({ "id": "n1", "title": "Cached notice" })];
        save_cache(&paths, now, &items);

        let fresh =
            AnnouncementFetcher::fetch(&paths, &[], "2.7.6", false, &AtomicBool::new(false))
                .unwrap();
        assert_eq!(fresh.source, "cache");
        assert_eq!(fresh.announcements.len(), 1);

        // Expire cache and verify graceful stale fallback when no network sources exist.
        save_cache(&paths, now.saturating_sub(CACHE_TTL_SECONDS + 60), &items);
        let stale =
            AnnouncementFetcher::fetch(&paths, &[], "2.7.6", false, &AtomicBool::new(false))
                .unwrap();
        assert_eq!(stale.source, "stale-cache");
        assert_eq!(stale.announcements.len(), 1);

        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn returns_empty_offline_when_no_cache_and_no_network() {
        let paths = test_paths("offline");
        let result =
            AnnouncementFetcher::fetch(&paths, &[], "2.7.6", false, &AtomicBool::new(false))
                .unwrap();
        assert_eq!(result.source, "offline");
        assert!(result.announcements.is_empty());
        let _ = std::fs::remove_dir_all(paths.root());
    }
}
