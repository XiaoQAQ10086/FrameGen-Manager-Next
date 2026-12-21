use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::IniSetting;
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::net::{self, ConditionalText};
use crate::paths::AppPaths;

use super::pack_download::io_error;
use super::pack_version::compare_pack_version_total;

pub(super) const REPO: &str = "sdli1995/dlssg_for_sm86";
const RELEASES_API: &str = "https://api.github.com/repos/sdli1995/dlssg_for_sm86/releases";
const RELEASES_FEED: &str = "https://github.com/sdli1995/dlssg_for_sm86/releases.atom";
const RELEASES_BASE: &str = "https://github.com/sdli1995/dlssg_for_sm86/releases";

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
pub(super) struct ResolvedFramegenRelease {
    pub(super) release_title: String,
    pub(super) version: String,
    pub(super) notes: String,
    pub(super) archive_url: String,
    pub(super) archive_size: u64,
    pub(super) archive_sha256: Option<String>,
}

/// Resolves the latest stable `sdli1995/dlssg_for_sm86` release using ETag
/// conditional caching with an Atom feed fallback on API rate-limit.
pub(super) fn resolve_latest_release(
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Option<ResolvedFramegenRelease>, AppError> {
    let releases = match fetch_releases_api(paths, cancelled) {
        Ok(list) => list,
        Err(error) if error.code == ErrorCode::OperationCancelled => return Err(error),
        Err(_) => fetch_releases_feed(cancelled)?,
    };
    let Some(selected) = select_release(&releases) else {
        return Ok(None);
    };
    let tag = selected.tag_name.trim().to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let release_title = if !selected.name.trim().is_empty() {
        selected.name.trim().to_string()
    } else {
        format!("v{version}")
    };

    let archive_asset = selected
        .assets
        .iter()
        .find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(".zip") && lower.contains("x64")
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
        .unwrap_or_else(|| asset_download_url(&tag, &format!("dlssg-release-{version}-x64.zip")));

    let archive_size = archive_asset.as_ref().map_or(0, |asset| asset.size);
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

    Ok(Some(ResolvedFramegenRelease {
        release_title,
        version,
        notes: summarize_notes(&selected.body),
        archive_url,
        archive_size,
        archive_sha256,
    }))
}

fn asset_download_url(tag: &str, asset: &str) -> String {
    if let Ok(base) = std::env::var("FGM_FRAMEGEN_DOWNLOAD_BASE")
        && !base.trim().is_empty()
    {
        return format!("{}/{asset}", base.trim().trim_end_matches('/'));
    }
    format!("{RELEASES_BASE}/download/{tag}/{asset}")
}

fn select_release(releases: &[GitHubRelease]) -> Option<&GitHubRelease> {
    releases
        .iter()
        .filter(|release| {
            !release.draft && !release.prerelease && !release.tag_name.trim().is_empty()
        })
        .max_by(|left, right| {
            let lv = left.tag_name.trim_start_matches(['v', 'V']);
            let rv = right.tag_name.trim_start_matches(['v', 'V']);
            compare_pack_version_total(lv, rv)
        })
}

fn fetch_releases_api(
    paths: &AppPaths,
    cancelled: &AtomicBool,
) -> Result<Vec<GitHubRelease>, AppError> {
    let api_url = std::env::var("FGM_FRAMEGEN_RELEASES_URL")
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
    let cache_file = paths.state().join("framegen-releases-etag.json");
    let cached = std::fs::read(&cache_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<ReleasesEtagCache>(&bytes).ok());
    let etag = cached.as_ref().map(|item| item.etag.as_str());

    match net::fetch_text_conditional(&api_url, etag, cancelled)? {
        ConditionalText::NotModified => Ok(cached.map_or_else(Vec::new, |item| item.releases)),
        ConditionalText::Modified { body, etag } => {
            let releases: Vec<GitHubRelease> = serde_json::from_str(&body).map_err(|error| {
                AppError::new(ErrorCode::NetworkError)
                    .with("reason", format!("invalid FrameGen releases json: {error}"))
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
        .map(|tag| GitHubRelease {
            name: format!("v{}", tag.trim_start_matches(['v', 'V'])),
            tag_name: tag,
            prerelease: false,
            draft: false,
            body: String::new(),
            assets: Vec::new(),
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

pub(super) fn default_ini_stock_values() -> Vec<Option<IniSetting>> {
    [
        ("General", "Enabled", "1"),
        ("FrameGeneration", "Engine", "DLSS"),
        ("FrameGeneration", "MaxGeneratedFrames", "3"),
        ("DLSSG", "Optimized", "1"),
        ("DLSSG", "Mode", "Quality"),
        ("DLSSG", "Preset", "A"),
        ("XeSSFG", "Mode", "Quality"),
        ("XeSSFG", "FlowResolution", "Middle"),
        ("XeSSFG", "UseHudless", "Auto"),
        ("Logging", "Level", "1"),
        ("Logging", "Directory", r"dlssg_sm86\logs"),
        ("Runtime", "Mode", "Bundled"),
        ("SuperResolution", "Mode", "Off"),
        ("RayReconstruction", "Mode", "Off"),
    ]
    .into_iter()
    .map(|(section, key, value)| {
        Some(IniSetting {
            section: section.to_string(),
            key: key.to_string(),
            value: value.to_string(),
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_highest_bugfix_release_over_older_and_prerelease() {
        let list = vec![
            GitHubRelease {
                tag_name: "0.4.3-bugfix".to_string(),
                name: "0.4.3-bugfix".to_string(),
                prerelease: false,
                draft: false,
                body: String::new(),
                assets: Vec::new(),
            },
            GitHubRelease {
                tag_name: "0.4.3-bugfix2".to_string(),
                name: "v0.4.3-bugfix2".to_string(),
                prerelease: false,
                draft: false,
                body: String::new(),
                assets: Vec::new(),
            },
            GitHubRelease {
                tag_name: "0.5.0-alpha".to_string(),
                name: "v0.5.0-alpha".to_string(),
                prerelease: true,
                draft: false,
                body: String::new(),
                assets: Vec::new(),
            },
        ];
        let picked = select_release(&list).unwrap();
        assert_eq!(picked.tag_name, "0.4.3-bugfix2");
    }
}
