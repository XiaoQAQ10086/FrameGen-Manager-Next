use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::net::{self, ConditionalText};
use crate::paths::AppPaths;

use super::pack_download::io_error;
use super::pack_version::is_newer_pack;
use crate::updates::UpdateSource;

pub(super) const RESHADE_HOME_URL: &str = "https://reshade.me/";
const RESHADE_DOWNLOAD_BASE: &str = "https://reshade.me/downloads/";
const GITC_API: &str =
    "https://api.github.com/repos/ghostinthecamera/GITC-Uplift/releases?per_page=5";
const GITC_FEED: &str = "https://github.com/ghostinthecamera/GITC-Uplift/releases.atom";
const GITC_BASE: &str = "https://github.com/ghostinthecamera/GITC-Uplift/releases";

#[derive(Clone, Debug)]
pub(super) struct ResolvedReShade {
    pub(super) version: String,
    pub(super) url: String,
}

#[derive(Clone, Debug)]
pub(super) struct ResolvedGitc {
    pub(super) version: String,
    pub(super) archive_url: String,
    pub(super) archive_size: u64,
    pub(super) archive_sha256: Option<String>,
    pub(super) checksums_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    browser_download_url: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EtagCache {
    etag: String,
    releases: Vec<GhRelease>,
}

/// Resolves the latest ReShade Add-on setup link directly from `reshade.me`.
pub(super) fn resolve_latest_reshade(
    source_override: Option<&str>,
    cancelled: &AtomicBool,
) -> Result<Option<ResolvedReShade>, AppError> {
    let source = source_override
        .map(str::to_string)
        .or_else(|| {
            std::env::var("FGM_RESHADE_INDEX_URL")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| RESHADE_HOME_URL.to_string());
    let html = if let Some(local_path) = source.strip_prefix("file://") {
        std::fs::read_to_string(local_path.trim_start_matches('/'))
            .map_err(|error| io_error(Path::new(local_path), error))?
    } else {
        net::fetch_text(&source, cancelled)?
    };
    Ok(parse_reshade_addon_from_html(&html))
}

pub(super) fn parse_reshade_addon_from_html(html: &str) -> Option<ResolvedReShade> {
    let marker = "ReShade_Setup_";
    let suffix = "_Addon.exe";
    let mut best: Option<(String, String)> = None;
    let mut rest = html;
    while let Some(idx) = rest.find(marker) {
        let after = &rest[idx..];
        let end = after
            .find(['"', '\'', '<', '>', ' ', '\r', '\n'])
            .unwrap_or(after.len());
        let token = &after[..end];
        if let Some(ver) = token
            .strip_prefix(marker)
            .and_then(|s| s.strip_suffix(suffix))
            && is_semver_triplet(ver)
        {
            let replace = best
                .as_ref()
                .is_none_or(|(best_ver, _)| is_newer_pack(ver, best_ver));
            if replace {
                let url = extract_full_url_if_present(html, idx, token);
                best = Some((ver.to_string(), url));
            }
        }
        rest = &after[marker.len()..];
    }
    let (version, url) = best?;
    Some(ResolvedReShade { version, url })
}

fn extract_full_url_if_present(html: &str, token_pos_in_slice: usize, token: &str) -> String {
    let _ = token_pos_in_slice;
    // Allow file:// or custom http(s):// links in HTML (used in offline tests
    // and direct mirrors); otherwise resolve against official reshade.me.
    for prefix in ["file:///", "file://", "https://", "http://"] {
        if let Some(pos) = html.find(token) {
            let before = &html[..pos];
            let quote = before.rfind(['"', '\'', '=']).map_or(0, |i| i + 1);
            let candidate = &html[quote..pos + token.len()];
            if candidate.starts_with(prefix) {
                return candidate.to_string();
            }
        }
    }
    format!("{RESHADE_DOWNLOAD_BASE}{token}")
}

/// Resolves the latest stable GITC Uplift release from GitHub API + Atom fallback.
pub(super) fn resolve_latest_gitc(
    source_override: Option<&str>,
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Option<ResolvedGitc>, AppError> {
    let releases = fetch_gitc_releases(source_override, paths, cancelled)?;
    let Some(selected) = releases
        .into_iter()
        .find(|item| !item.draft && !item.prerelease && !item.tag_name.trim().is_empty())
    else {
        return Ok(None);
    };
    let tag = selected.tag_name.trim().to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if !is_semver_triplet(&version) {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", "dlss5.reshade-gitc")
            .with("layoutChanged", "true")
            .with("reason", format!("unexpected GITC Uplift tag: {tag}")));
    }

    let zip_asset = selected.assets.iter().find(|asset| {
        let lower = asset.name.to_ascii_lowercase();
        lower.starts_with("gitc-uplift") && lower.ends_with(".zip")
    });
    let archive_url = zip_asset
        .map(|asset| asset.browser_download_url.clone())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| format!("{GITC_BASE}/download/{tag}/GITC-Uplift-{version}.zip"));
    let archive_size = zip_asset.map_or(0, |asset| asset.size);
    let archive_sha256 = zip_asset.and_then(parse_asset_sha256);

    let checksums_url = selected
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|asset| asset.browser_download_url.clone())
        .filter(|url| !url.is_empty())
        .or_else(|| {
            (!archive_url.starts_with("file://"))
                .then(|| format!("{GITC_BASE}/download/{tag}/SHA256SUMS.txt"))
        });

    Ok(Some(ResolvedGitc {
        version,
        archive_url,
        archive_size,
        archive_sha256,
        checksums_url,
    }))
}

pub(super) fn fetch_gitc_checksums(
    resolved: &ResolvedGitc,
    cancelled: &AtomicBool,
) -> HashMap<String, String> {
    let Some(url) = resolved.checksums_url.as_deref() else {
        return HashMap::new();
    };
    let text = if let Some(local_path) = url.strip_prefix("file://") {
        std::fs::read_to_string(local_path.trim_start_matches('/')).ok()
    } else {
        let mut found = None;
        for candidate in UpdateSource::mirrors(url) {
            if let Ok(body) = net::fetch_text(&candidate, cancelled) {
                found = Some(body);
                break;
            }
        }
        found
    };
    text.map(|body| parse_sha256sums(&body)).unwrap_or_default()
}

pub(super) fn parse_sha256sums(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.len() < 66 {
            continue;
        }
        let Some((hash, rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let path = rest
            .trim()
            .trim_start_matches('*')
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_ascii_lowercase();
        if !path.is_empty() {
            map.insert(path, hash.to_ascii_lowercase());
        }
    }
    map
}

fn fetch_gitc_releases(
    source_override: Option<&str>,
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Vec<GhRelease>, AppError> {
    let effective = source_override
        .map(str::to_string)
        .or_else(|| {
            std::env::var("FGM_GITC_RELEASE_URL")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| GITC_API.to_string());
    if let Some(local_path) = effective.strip_prefix("file://") {
        let bytes = std::fs::read(local_path.trim_start_matches('/'))
            .map_err(|error| io_error(Path::new(local_path), error))?;
        return serde_json::from_slice(&bytes).map_err(|error| {
            AppError::new(ErrorCode::PackInvalid).with("reason", error.to_string())
        });
    }
    let cache_file = paths.state().join("gitc-uplift-etag.json");
    let cached = std::fs::read(&cache_file)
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
                    let _ = AtomicFile::write(&cache_file, &bytes);
                }
            }
            Ok(releases)
        }
        Err(error) if error.code == ErrorCode::OperationCancelled => Err(error),
        Err(_) => fetch_feed_tags(GITC_FEED, cancelled),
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
            tag_name: tag,
            draft: false,
            prerelease: false,
            assets: Vec::new(),
        })
        .collect())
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

pub(super) fn is_semver_triplet(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}
