use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::net::{self, Downloader};
use crate::updates::{UpdateDownloader, UpdateInstaller};
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::safety::SafePath;
use serde_json::Value;

use super::anr_package_info::AnrPackageInfo;
use super::anr_package_service::AnrPackageService;

const DEFAULT_RELEASE_API: &str = "https://api.github.com/repos/apex-compute/ANR/releases/latest";
const RELEASES_FEED: &str = "https://github.com/apex-compute/ANR/releases.atom";
const RELEASES_BASE: &str = "https://github.com/apex-compute/ANR/releases";
const MIRRORS: [&str; 3] = [
    "https://ghfast.top/",
    "https://gh-proxy.com/",
    "https://ghproxy.net/",
];

/// Lightweight online release metadata for ANR without downloading the archive.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnrOnlineRelease {
    pub version: String,
    pub asset_name: Option<String>,
    pub size: Option<u64>,
}

/// Downloads the latest ANR full package and imports it.
pub struct AnrOnlineService;

impl AnrOnlineService {
    /// Checks GitHub for the newest ANR release tag/size without downloading the zip.
    pub fn check_latest(
        data_root: &Path,
        cancelled: &AtomicBool,
    ) -> Result<AnrOnlineRelease, AppError> {
        match Self::check_from_api(DEFAULT_RELEASE_API, data_root, cancelled) {
            Ok(release) => Ok(release),
            Err(error) if !cancelled.load(Ordering::Relaxed) => {
                let tag = latest_tag(cancelled)
                    .map_err(|fallback| fallback.with("apiReason", first_reason(&error)))?;
                Ok(AnrOnlineRelease {
                    version: tag.trim_start_matches(['v', 'V']).to_string(),
                    asset_name: None,
                    size: None,
                })
            }
            Err(error) => Err(error),
        }
    }

    fn check_from_api(
        api_url: &str,
        data_root: &Path,
        cancelled: &AtomicBool,
    ) -> Result<AnrOnlineRelease, AppError> {
        let release_path = release_json_path(data_root);
        if let Some(parent) = release_path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                AppError::new(ErrorCode::Internal)
                    .with("path", parent.display().to_string())
                    .with("reason", error.to_string())
            })?;
        }
        Downloader::download(api_url, &release_path, cancelled)?;
        let text = std::fs::read_to_string(&release_path).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        let _ = std::fs::remove_file(&release_path);

        let release: Value = serde_json::from_str(&text).map_err(|error| {
            AppError::new(ErrorCode::NetworkError).with("reason", error.to_string())
        })?;
        let version = release
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .trim_start_matches(['v', 'V'])
            .to_string();
        let installer = select_installer(&release).ok();
        Ok(AnrOnlineRelease {
            version,
            asset_name: installer.as_ref().map(|item| item.name.clone()),
            size: installer.map(|item| item.size),
        })
    }

    pub fn download_latest(
        data_root: &Path,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64),
        mut on_total: impl FnMut(u64),
    ) -> Result<AnrPackageInfo, AppError> {
        match Self::download_from(
            DEFAULT_RELEASE_API,
            data_root,
            cancelled,
            &mut progress,
            &mut on_total,
        ) {
            Ok(info) => Ok(info),
            // The API allows 60 unauthenticated requests an hour per address;
            // once that runs out every download fails with 403 even though
            // GitHub itself is reachable. The release pages carry the same
            // information and have no such quota.
            Err(error)
                if !cancelled.load(Ordering::Relaxed)
                    && error.code != ErrorCode::PackHashMismatch =>
            {
                Self::download_from_pages(data_root, cancelled, &mut progress)
                    .map_err(|fallback| fallback.with("apiReason", first_reason(&error)))
            }
            Err(error) => Err(error),
        }
    }

    pub fn download_from(
        api_url: &str,
        data_root: &Path,
        cancelled: &AtomicBool,
        progress: &mut impl FnMut(u64),
        on_total: &mut impl FnMut(u64),
    ) -> Result<AnrPackageInfo, AppError> {
        let release_path = release_json_path(data_root);
        if let Some(parent) = release_path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                AppError::new(ErrorCode::Internal)
                    .with("path", parent.display().to_string())
                    .with("reason", error.to_string())
            })?;
        }
        Downloader::download(api_url, &release_path, cancelled)?;
        let text = std::fs::read_to_string(&release_path).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        let _ = std::fs::remove_file(&release_path);

        let release: Value = serde_json::from_str(&text).map_err(|error| {
            AppError::new(ErrorCode::NetworkError).with("reason", error.to_string())
        })?;
        let tag = release
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .trim_start_matches(['v', 'V'])
            .to_string();
        let installer = select_installer(&release)?;
        // The UI needs a denominator to draw a determinate bar; the release
        // manifest already carries the package size.
        on_total(installer.size);
        let zip = UpdateDownloader::download(&installer, &tag, cancelled, progress)?;
        let fallback =
            (!tag.is_empty() && !tag.eq_ignore_ascii_case("unknown")).then_some(tag.as_str());
        let info = AnrPackageService::import_with_fallback_version(&zip, data_root, fallback)?;
        let _ = std::fs::remove_file(zip);
        Ok(info)
    }

    /// Resolves and downloads the package through the release pages.
    ///
    /// No size or checksum is available this way, so the UI keeps the
    /// indeterminate bar it shows before the manifest arrives.
    fn download_from_pages(
        data_root: &Path,
        cancelled: &AtomicBool,
        progress: &mut impl FnMut(u64),
    ) -> Result<AnrPackageInfo, AppError> {
        let tag = latest_tag(cancelled)?;
        let url = package_url(&tag, cancelled)?;
        let raw_name = url.rsplit('/').next().unwrap_or("anr-package.zip");
        let safe_tag = SafePath::normalize_relative(&tag)?;
        let safe_name = SafePath::normalize_relative(raw_name)?;
        if safe_tag.contains('/') || safe_name.contains('/') {
            return Err(AppError::new(ErrorCode::UnsafePath).with(
                "reason",
                "release tag or asset name contains path separators",
            ));
        }
        let directory = std::env::temp_dir()
            .join("FrameGen-Manager-Next")
            .join("updates")
            .join(&safe_tag);
        std::fs::create_dir_all(&directory).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", directory.display().to_string())
                .with("reason", error.to_string())
        })?;
        let zip = directory.join(&safe_name);
        Downloader::download_with_progress(&url, &zip, cancelled, progress)?;
        let fallback_tag = tag.trim_start_matches(['v', 'V']);
        let fallback = (!fallback_tag.is_empty()).then_some(fallback_tag);
        let info = AnrPackageService::import_with_fallback_version(&zip, data_root, fallback)?;
        let _ = std::fs::remove_file(&zip);
        Ok(info)
    }
}

/// Tag of the newest release, read from the releases feed.
fn latest_tag(cancelled: &AtomicBool) -> Result<String, AppError> {
    tag_from_feed(&net::fetch_text(RELEASES_FEED, cancelled)?)
}

fn tag_from_feed(feed: &str) -> Result<String, AppError> {
    let marker = "releases/tag/";
    let start = feed
        .find(marker)
        .ok_or_else(|| no_package("release feed has no entries"))?;
    let rest = &feed[start + marker.len()..];
    let end = rest.find(['"', '<', '&']).unwrap_or(rest.len());
    let tag = rest[..end].trim();
    if tag.is_empty() {
        return Err(no_package("release feed has no tag"));
    }
    Ok(tag.to_string())
}

/// Download URL of the full package for a tag, read from the asset list page.
fn package_url(tag: &str, cancelled: &AtomicBool) -> Result<String, AppError> {
    let html = net::fetch_text(&format!("{RELEASES_BASE}/expanded_assets/{tag}"), cancelled)?;
    package_from_assets(&html, tag)
}

fn package_from_assets(html: &str, tag: &str) -> Result<String, AppError> {
    let marker = format!("releases/download/{tag}/");
    let mut names: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(index) = rest.find(&marker) {
        let after = &rest[index + marker.len()..];
        let end = after.find(['"', '<', '&']).unwrap_or(after.len());
        let name = after[..end].trim();
        if name.ends_with(".zip") {
            names.push(name.to_string());
        }
        rest = after;
    }
    let name = names
        .iter()
        .find(|name| is_full_package_asset(name))
        .or_else(|| {
            names.iter().find(|name| {
                let lower = name.to_ascii_lowercase();
                lower.contains("-full")
                    && !lower.contains("source")
                    && !lower.contains("kit")
                    && !lower.contains("sdk")
            })
        })
        .or_else(|| {
            names
                .iter()
                .find(|name| name.to_ascii_lowercase().contains("-addon"))
        })
        .ok_or_else(|| no_package("release has no package asset"))?;
    Ok(format!("{RELEASES_BASE}/download/{tag}/{name}"))
}

fn is_full_package_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("anr-") || !lower.ends_with("-full.zip") {
        return false;
    }
    if lower.contains("addon")
        || lower.contains("source")
        || lower.contains("kit")
        || lower.contains("sdk")
    {
        return false;
    }
    // Supports both ANR 0.2+ (`anr-<ver>-optiscaler-full.zip`) and legacy (`anr-fg-<ver>-full.zip`).
    lower.contains("-optiscaler-full.zip") || lower.starts_with("anr-fg-")
}

fn no_package(reason: &str) -> AppError {
    AppError::new(ErrorCode::NetworkError).with("reason", reason)
}

fn first_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("API request failed", |(_, value)| value.as_str())
}

fn select_installer(release: &Value) -> Result<UpdateInstaller, AppError> {
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            AppError::new(ErrorCode::NetworkError).with("reason", "release has no assets")
        })?;

    for asset in assets {
        let name = asset
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_full_package_asset(name) {
            continue;
        }

        let url = asset
            .get("browser_download_url")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AppError::new(ErrorCode::NetworkError).with("reason", "asset URL is missing")
            })?;
        let size = asset.get("size").and_then(Value::as_u64).ok_or_else(|| {
            AppError::new(ErrorCode::NetworkError).with("reason", "asset size is missing")
        })?;
        let digest = asset.get("digest").and_then(Value::as_str).ok_or_else(|| {
            AppError::new(ErrorCode::PackHashMismatch).with("reason", "asset digest is missing")
        })?;
        let sha256 = digest.strip_prefix("sha256:").unwrap_or(digest).to_string();
        if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(AppError::new(ErrorCode::PackHashMismatch)
                .with("reason", "asset digest is not a SHA-256"));
        }

        let mut urls = vec![url.to_string()];
        for mirror in MIRRORS {
            urls.push(format!("{mirror}{url}"));
        }

        return Ok(UpdateInstaller {
            name: name.to_string(),
            size,
            sha256,
            urls,
        });
    }

    Err(AppError::new(ErrorCode::PackNotFound).with("reason", "no ANR full package asset found"))
}

fn release_json_path(data_root: &Path) -> PathBuf {
    data_root
        .join("cache")
        .join(format!("anr-release-{}.json", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<feed>
        <link rel="alternate" href="https://github.com/apex-compute/ANR/releases"/>
        <entry><id>tag:github.com,2008:Repository/1/FG-V.B20</id>
          <link rel="alternate" href="https://github.com/apex-compute/ANR/releases/tag/FG-V.B20"/></entry>
        </feed>"#;

    const ASSETS: &str = r#"<div>
        <a href="/apex-compute/ANR/releases/download/FG-V.B20/anr-fg-V.B20-addon.zip">addon</a>
        <a href="/apex-compute/ANR/releases/download/FG-V.B20/anr-fg-V.B20-full-optiscaler-source.zip">src</a>
        <a href="/apex-compute/ANR/releases/download/FG-V.B20/anr-fg-V.B20-full.zip">full</a>
        </div>"#;

    #[test]
    fn reads_the_newest_tag_from_the_feed() {
        assert_eq!(tag_from_feed(FEED).unwrap(), "FG-V.B20");
    }

    #[test]
    fn prefers_the_full_package_over_the_addon_and_the_source_kit() {
        assert_eq!(
            package_from_assets(ASSETS, "FG-V.B20").unwrap(),
            "https://github.com/apex-compute/ANR/releases/download/FG-V.B20/anr-fg-V.B20-full.zip"
        );
    }

    #[test]
    fn reports_a_feed_without_entries() {
        assert!(tag_from_feed("<feed/>").is_err());
    }

    #[test]
    fn reports_a_release_without_a_package() {
        assert!(package_from_assets("<div/>", "FG-V.B20").is_err());
    }

    #[test]
    fn selects_v0_2_optiscaler_full_package_over_addon_standalone_and_sdk() {
        let release = serde_json::json!({
            "tag_name": "v0.2.1",
            "assets": [
                {
                    "name": "anr-0.2.1-optiscaler-addon.zip",
                    "size": 75255241,
                    "digest": "sha256:8d9d6e56d27bfa79dd74ebd11b536b543c933857a685e1082d47db74f21c6dd4",
                    "browser_download_url": "https://example.invalid/addon.zip"
                },
                {
                    "name": "anr-0.2.1-standalone.zip",
                    "size": 71012276,
                    "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "browser_download_url": "https://example.invalid/standalone.zip"
                },
                {
                    "name": "anr-0.2.1-optiscaler-full.zip",
                    "size": 83297898,
                    "digest": "sha256:75313f139f91cd06cdc0d9f5d7594c494977f07a8cceb76da227246c165206a5",
                    "browser_download_url": "https://example.invalid/full.zip"
                },
                {
                    "name": "anr-sdk-windows-x64-0.2.1.zip",
                    "size": 70477670,
                    "digest": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    "browser_download_url": "https://example.invalid/sdk.zip"
                }
            ]
        });

        let installer = select_installer(&release).unwrap();
        assert_eq!(installer.name, "anr-0.2.1-optiscaler-full.zip");
        assert_eq!(installer.size, 83297898);
        assert_eq!(installer.urls.len(), 4);
    }

    #[test]
    fn page_fallback_selects_v0_2_optiscaler_full_package() {
        let html = r#"<div>
            <a href="/apex-compute/ANR/releases/download/v0.2.1/anr-0.2.1-optiscaler-addon.zip">addon</a>
            <a href="/apex-compute/ANR/releases/download/v0.2.1/anr-0.2.1-standalone.zip">standalone</a>
            <a href="/apex-compute/ANR/releases/download/v0.2.1/anr-0.2.1-optiscaler-full.zip">full</a>
        </div>"#;
        assert_eq!(
            package_from_assets(html, "v0.2.1").unwrap(),
            "https://github.com/apex-compute/ANR/releases/download/v0.2.1/anr-0.2.1-optiscaler-full.zip"
        );
    }
}
