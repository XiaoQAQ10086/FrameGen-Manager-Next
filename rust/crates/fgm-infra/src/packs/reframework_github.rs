use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::library::LibraryService;
use crate::net::{self, ConditionalText};
use crate::paths::AppPaths;

use super::pack_download::io_error;

pub(super) const NIGHTLY_REPO: &str = "praydog/REFramework-nightly";
pub(super) const STABLE_REPO: &str = "praydog/REFramework";
const NIGHTLY_API: &str =
    "https://api.github.com/repos/praydog/REFramework-nightly/releases?per_page=5";
const NIGHTLY_FEED: &str = "https://github.com/praydog/REFramework-nightly/releases.atom";
const NIGHTLY_BASE: &str = "https://github.com/praydog/REFramework-nightly/releases";
const STABLE_API: &str = "https://api.github.com/repos/praydog/REFramework/releases?per_page=5";
const STABLE_FEED: &str = "https://github.com/praydog/REFramework/releases.atom";
const STABLE_BASE: &str = "https://github.com/praydog/REFramework/releases";

/// Official per-game archive names published by `praydog/REFramework` Stable releases.
pub const STABLE_GAME_KEYS: [&str; 10] = [
    "RE2", "RE3", "RE4", "RE7", "RE8", "DMC5", "MHRISE", "MHWILDS", "DD2", "SF6",
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct GhRelease {
    pub(super) tag_name: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) draft: bool,
    #[serde(default)]
    pub(super) prerelease: bool,
    #[serde(default)]
    pub(super) body: String,
    #[serde(default)]
    pub(super) assets: Vec<GhAsset>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct GhAsset {
    pub(super) name: String,
    #[serde(default)]
    pub(super) size: u64,
    #[serde(default)]
    pub(super) digest: Option<String>,
    #[serde(default)]
    pub(super) browser_download_url: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EtagCache {
    etag: String,
    releases: Vec<GhRelease>,
}

#[derive(Clone, Debug)]
pub(super) struct ResolvedNightly {
    pub(super) tag: String,
    pub(super) label: String,
    pub(super) build: u64,
    pub(super) pack_version: String,
    pub(super) archive_url: String,
    pub(super) archive_size: u64,
    pub(super) archive_sha256: Option<String>,
    pub(super) notes: String,
}

#[derive(Clone, Debug)]
pub(super) struct ResolvedStable {
    pub(super) tag: String,
    pub(super) version: String,
    pub(super) assets: Vec<GhAsset>,
    pub(super) notes: String,
}

/// Maps a known RE Engine game render executable to its `praydog/REFramework`
/// official Stable release archive key (e.g. `re4.exe` -> `"RE4"`).
pub fn stable_game_key_for_exe(exe: &Path) -> Option<&'static str> {
    let name = exe.file_name()?.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        "re2.exe" => Some("RE2"),
        "re3.exe" => Some("RE3"),
        "re4.exe" => Some("RE4"),
        "re7.exe" => Some("RE7"),
        "re8.exe" => Some("RE8"),
        "devilmaycry5.exe" => Some("DMC5"),
        "monsterhunterrise.exe" => Some("MHRISE"),
        "monsterhunterwilds.exe" => Some("MHWILDS"),
        "dd2.exe" => Some("DD2"),
        "streetfighter6.exe" => Some("SF6"),
        _ => None,
    }
}

/// Returns sorted unique Stable game keys detected in the user's game library.
pub fn matched_stable_games(paths: &AppPaths) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for game in LibraryService::list(paths) {
        if let Some(exe) = game.render_exe.as_deref()
            && let Some(key) = stable_game_key_for_exe(exe)
        {
            keys.insert(key.to_string());
        }
    }
    keys.into_iter().collect()
}

pub fn normalize_stable_game_key(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    STABLE_GAME_KEYS
        .iter()
        .copied()
        .find(|candidate| candidate.eq_ignore_ascii_case(trimmed))
}

pub(super) fn parse_nightly_build(tag: &str) -> Option<u64> {
    let lower = tag.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("nightly-")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

pub(super) fn resolve_latest_nightly(
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Option<ResolvedNightly>, AppError> {
    let releases = fetch_channel_releases(
        "FGM_REFRAMEWORK_NIGHTLY_URL",
        NIGHTLY_API,
        NIGHTLY_FEED,
        &paths.state().join("reframework-nightly-etag.json"),
        cancelled,
    )?;
    let Some(selected) = releases
        .into_iter()
        .filter(|item| !item.draft && !item.tag_name.trim().is_empty())
        .max_by_key(|item| parse_nightly_build(&item.tag_name).unwrap_or(0))
    else {
        return Ok(None);
    };
    let tag = selected.tag_name.trim().to_string();
    let build = parse_nightly_build(&tag).ok_or_else(|| {
        AppError::new(ErrorCode::PackInvalid)
            .with("packId", "reframework")
            .with("layoutChanged", "true")
            .with(
                "reason",
                format!("unexpected REFramework nightly tag: {tag}"),
            )
    })?;
    let label = format!("nightly-{build:05}");
    let pack_version = format!("1.4.{build}");
    let asset = selected
        .assets
        .iter()
        .find(|item| item.name.eq_ignore_ascii_case("REFramework.zip"))
        .cloned();
    let archive_url = asset
        .as_ref()
        .map(|item| item.browser_download_url.clone())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| format!("{NIGHTLY_BASE}/download/{tag}/REFramework.zip"));
    let archive_size = asset.as_ref().map_or(0, |item| item.size);
    let archive_sha256 = asset.as_ref().and_then(parse_asset_sha256);

    Ok(Some(ResolvedNightly {
        tag,
        label,
        build,
        pack_version,
        archive_url,
        archive_size,
        archive_sha256,
        notes: format!("GitHub {NIGHTLY_REPO}"),
    }))
}

pub(super) fn resolve_latest_stable(
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Option<ResolvedStable>, AppError> {
    let releases = fetch_channel_releases(
        "FGM_REFRAMEWORK_STABLE_URL",
        STABLE_API,
        STABLE_FEED,
        &paths.state().join("reframework-stable-etag.json"),
        cancelled,
    )?;
    let Some(selected) = releases
        .into_iter()
        .find(|item| !item.draft && !item.prerelease && !item.tag_name.trim().is_empty())
    else {
        return Ok(None);
    };
    let tag = selected.tag_name.trim().to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    Ok(Some(ResolvedStable {
        tag,
        version,
        assets: selected.assets,
        notes: format!("GitHub {STABLE_REPO}"),
    }))
}

pub(super) fn stable_asset_url(
    resolved: &ResolvedStable,
    game_key: &str,
) -> (String, u64, Option<String>) {
    let file_name = format!("{game_key}.zip");
    if let Some(asset) = resolved
        .assets
        .iter()
        .find(|item| item.name.eq_ignore_ascii_case(&file_name))
    {
        return (
            asset.browser_download_url.clone(),
            asset.size,
            parse_asset_sha256(asset),
        );
    }
    if let Ok(base) = std::env::var("FGM_REFRAMEWORK_STABLE_DOWNLOAD_BASE")
        && !base.trim().is_empty()
    {
        return (
            format!("{}/{file_name}", base.trim().trim_end_matches('/')),
            0,
            None,
        );
    }
    (
        format!("{STABLE_BASE}/download/{}/{file_name}", resolved.tag),
        0,
        None,
    )
}

fn parse_asset_sha256(asset: &GhAsset) -> Option<String> {
    asset
        .digest
        .as_deref()
        .map(|raw| {
            raw.strip_prefix("sha256:")
                .unwrap_or(raw)
                .trim()
                .to_string()
        })
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn fetch_channel_releases(
    env_override: &str,
    api_url: &str,
    feed_url: &str,
    cache_file: &Path,
    cancelled: &AtomicBool,
) -> Result<Vec<GhRelease>, AppError> {
    let effective = std::env::var(env_override)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| api_url.to_string());
    if let Some(local_path) = effective.strip_prefix("file://") {
        let bytes = std::fs::read(local_path.trim_start_matches('/'))
            .map_err(|error| io_error(Path::new(local_path), error))?;
        return serde_json::from_slice(&bytes).map_err(|error| {
            AppError::new(ErrorCode::PackInvalid).with("reason", error.to_string())
        });
    }
    let cached = std::fs::read(cache_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<EtagCache>(&bytes).ok());
    let etag = cached.as_ref().map(|item| item.etag.as_str());

    match net::fetch_text_conditional(&effective, etag, cancelled) {
        Ok(ConditionalText::NotModified) => Ok(cached.map_or_else(Vec::new, |item| item.releases)),
        Ok(ConditionalText::Modified { body, etag }) => {
            let releases: Vec<GhRelease> = serde_json::from_str(&body).map_err(|error| {
                AppError::new(ErrorCode::NetworkError).with("reason", error.to_string())
            })?;
            if let Some(new_etag) = etag {
                let entry = EtagCache {
                    etag: new_etag,
                    releases: releases.clone(),
                };
                if let Ok(bytes) = serde_json::to_vec_pretty(&entry) {
                    let _ = AtomicFile::write(cache_file, &bytes);
                }
            }
            Ok(releases)
        }
        Err(error) if error.code == ErrorCode::OperationCancelled => Err(error),
        Err(_) => fetch_feed_tags(feed_url, cancelled),
    }
}

fn fetch_feed_tags(feed_url: &str, cancelled: &AtomicBool) -> Result<Vec<GhRelease>, AppError> {
    let feed = net::fetch_text(feed_url, cancelled)?;
    let marker = "releases/tag/";
    let mut tags = Vec::new();
    let mut rest = feed.as_str();
    while let Some(idx) = rest.find(marker) {
        let after = &rest[idx + marker.len()..];
        let end = after.find(['"', '<', '&']).unwrap_or(after.len());
        let tag = after[..end].trim();
        if !tag.is_empty() && !tags.iter().any(|existing| existing == tag) {
            tags.push(tag.to_string());
        }
        rest = after;
    }
    Ok(tags
        .into_iter()
        .map(|tag| GhRelease {
            name: tag.clone(),
            tag_name: tag,
            draft: false,
            prerelease: false,
            body: String::new(),
            assets: Vec::new(),
        })
        .collect())
}
