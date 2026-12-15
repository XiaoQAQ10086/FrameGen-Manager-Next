use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::net::{self, ConditionalText};
use crate::paths::AppPaths;

use super::pack_download::io_error;
use super::pack_version::compare_pack_version_total;

pub(super) const REPO: &str = "XiaoQAQ10086/FluxMotion";
const RELEASES_API: &str = "https://api.github.com/repos/XiaoQAQ10086/FluxMotion/releases";
const RELEASES_FEED: &str = "https://github.com/XiaoQAQ10086/FluxMotion/releases.atom";
const RELEASES_BASE: &str = "https://github.com/XiaoQAQ10086/FluxMotion/releases";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct GitHubRelease {
    pub(super) tag_name: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) prerelease: bool,
    #[serde(default)]
    pub(super) draft: bool,
    #[serde(default)]
    pub(super) body: String,
    #[serde(default)]
    pub(super) assets: Vec<GitHubAsset>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct GitHubAsset {
    pub(super) name: String,
    #[serde(default)]
    pub(super) size: u64,
    #[serde(default)]
    pub(super) updated_at: String,
    #[serde(default)]
    pub(super) digest: Option<String>,
    #[serde(default)]
    pub(super) browser_download_url: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ReleasesEtagCache {
    etag: String,
    releases: Vec<GitHubRelease>,
}

#[derive(Clone, Debug)]
pub(super) struct ResolvedRelease {
    pub(super) tag: String,
    pub(super) release_title: String,
    pub(super) version: String,
    pub(super) notes: String,
    pub(super) archive_url: String,
    pub(super) archive_size: u64,
    pub(super) archive_sha256: Option<String>,
    pub(super) asset_updated_at: String,
}

/// Performs a zero-asset-download metadata check against GitHub Releases
/// (with ETag revalidation and quota-free Atom feed fallback).
pub(super) fn resolve_latest_release(
    include_prerelease: bool,
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Option<ResolvedRelease>, AppError> {
    let releases = match fetch_releases_api(paths, cancelled) {
        Ok(list) => list,
        Err(error) if error.code == ErrorCode::OperationCancelled => return Err(error),
        Err(_) => fetch_releases_feed(cancelled)?,
    };
    let Some(selected) = select_release(&releases, include_prerelease) else {
        return Ok(None);
    };
    let tag = selected.tag_name.trim().to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let release_title = if !selected.name.trim().is_empty() {
        selected.name.trim().to_string()
    } else {
        tag.clone()
    };

    let archive_asset = selected
        .assets
        .iter()
        .find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(".zip") && lower.contains("fluxmotion")
        })
        .or_else(|| {
            selected
                .assets
                .iter()
                .find(|asset| asset.name.to_ascii_lowercase().ends_with(".zip"))
        })
        .cloned();

    let archive_url = archive_asset
        .as_ref()
        .map(|asset| asset.browser_download_url.clone())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| asset_download_url(&tag, &format!("FluxMotion-{tag}-win64.zip")));

    let archive_size = archive_asset.as_ref().map_or(0, |asset| asset.size);
    let asset_updated_at = archive_asset
        .as_ref()
        .map(|asset| asset.updated_at.clone())
        .unwrap_or_default();
    let archive_sha256 = archive_asset
        .as_ref()
        .and_then(|asset| asset.digest.as_deref())
        .map(|raw| {
            raw.strip_prefix("sha256:")
                .unwrap_or(raw)
                .trim()
                .to_string()
        })
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()));

    Ok(Some(ResolvedRelease {
        tag,
        release_title,
        version,
        notes: summarize_notes(&selected.body),
        archive_url,
        archive_size,
        archive_sha256,
        asset_updated_at,
    }))
}

pub(super) fn asset_download_url(tag: &str, asset: &str) -> String {
    if let Ok(base) = std::env::var("FGM_FLUXMOTION_DOWNLOAD_BASE")
        && !base.trim().is_empty()
    {
        return format!("{}/{asset}", base.trim().trim_end_matches('/'));
    }
    format!("{RELEASES_BASE}/download/{tag}/{asset}")
}

fn select_release(releases: &[GitHubRelease], include_prerelease: bool) -> Option<&GitHubRelease> {
    let valid: Vec<&GitHubRelease> = releases
        .iter()
        .filter(|release| !release.draft && !release.tag_name.trim().is_empty())
        .collect();
    if !include_prerelease {
        if let Some(stable) = valid.iter().find(|release| !release.prerelease) {
            return Some(*stable);
        }
        return valid.first().copied();
    }
    valid.into_iter().max_by(|left, right| {
        let lv = left.tag_name.trim_start_matches(['v', 'V']);
        let rv = right.tag_name.trim_start_matches(['v', 'V']);
        compare_pack_version_total(lv, rv)
    })
}

fn fetch_releases_api(
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Vec<GitHubRelease>, AppError> {
    let api_url = std::env::var("FGM_FLUXMOTION_RELEASES_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| RELEASES_API.to_string());
    if let Some(local_path) = api_url.strip_prefix("file://") {
        let bytes = std::fs::read(local_path.trim_start_matches('/'))
            .map_err(|error| io_error(Path::new(local_path), error))?;
        return serde_json::from_slice(&bytes).map_err(|error| {
            AppError::new(ErrorCode::PackInvalid).with("reason", error.to_string())
        });
    }
    let cache_file = paths.state().join("fluxmotion-releases-etag.json");
    let cached = std::fs::read(&cache_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<ReleasesEtagCache>(&bytes).ok());
    let etag = cached.as_ref().map(|item| item.etag.as_str());

    match net::fetch_text_conditional(&api_url, etag, cancelled)? {
        ConditionalText::NotModified => Ok(cached.map_or_else(Vec::new, |item| item.releases)),
        ConditionalText::Modified { body, etag } => {
            let releases: Vec<GitHubRelease> = serde_json::from_str(&body).map_err(|error| {
                AppError::new(ErrorCode::NetworkError).with(
                    "reason",
                    format!("invalid FluxMotion releases json: {error}"),
                )
            })?;
            if let Some(new_etag) = etag {
                let entry = ReleasesEtagCache {
                    etag: new_etag,
                    releases: releases.clone(),
                };
                if let Ok(bytes) = serde_json::to_vec_pretty(&entry) {
                    let _ = AtomicFile::write(&cache_file, &bytes);
                }
            }
            Ok(releases)
        }
    }
}

fn fetch_releases_feed(cancelled: &AtomicBool) -> Result<Vec<GitHubRelease>, AppError> {
    let feed = net::fetch_text(RELEASES_FEED, cancelled)?;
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
        .map(|tag| {
            let lower = tag.to_ascii_lowercase();
            let prerelease = lower.contains("preview")
                || lower.contains("alpha")
                || lower.contains("beta")
                || lower.contains("rc");
            GitHubRelease {
                name: tag.clone(),
                tag_name: tag,
                prerelease,
                draft: false,
                body: String::new(),
                assets: Vec::new(),
            }
        })
        .collect())
}

fn summarize_notes(body: &str) -> String {
    let text = body.trim();
    if text.is_empty() {
        return format!("GitHub {REPO}");
    }
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_stable_when_available_or_falls_back_to_preview() {
        let preview_only = vec![GitHubRelease {
            tag_name: "v0.1.1-preview".to_string(),
            name: "v0.1.1-preview".to_string(),
            prerelease: true,
            draft: false,
            body: String::new(),
            assets: Vec::new(),
        }];
        assert_eq!(
            select_release(&preview_only, false).unwrap().tag_name,
            "v0.1.1-preview"
        );
        let mixed = vec![
            GitHubRelease {
                tag_name: "v0.2.0-preview".to_string(),
                name: "v0.2.0-preview".to_string(),
                prerelease: true,
                draft: false,
                body: String::new(),
                assets: Vec::new(),
            },
            GitHubRelease {
                tag_name: "v0.1.1".to_string(),
                name: "v0.1.1".to_string(),
                prerelease: false,
                draft: false,
                body: String::new(),
                assets: Vec::new(),
            },
        ];
        assert_eq!(select_release(&mixed, false).unwrap().tag_name, "v0.1.1");
        assert_eq!(
            select_release(&mixed, true).unwrap().tag_name,
            "v0.2.0-preview"
        );
    }
}
