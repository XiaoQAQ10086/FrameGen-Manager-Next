use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::safety::SafePath;
use serde_json::Value;

use crate::archive::ZipArchive;
use crate::fs::AtomicFile;

use super::anr_package_info::AnrPackageInfo;
use super::anr_package_kind::AnrPackageKind;

pub(crate) const PROVIDER_DIR_UNIFIED: &str = "Apex Neural Rendering";
pub(crate) const PROVIDER_DIR_LEGACY_FG: &str = "Apex Neural Rendering FG";

/// Imports ANR full/addon zip packages into the data directory.
pub struct AnrPackageService;

impl AnrPackageService {
    pub fn import(zip_path: &Path, data_root: &Path) -> Result<AnrPackageInfo, AppError> {
        Self::import_with_fallback_version(zip_path, data_root, None)
    }

    pub fn import_with_fallback_version(
        zip_path: &Path,
        data_root: &Path,
        fallback_version: Option<&str>,
    ) -> Result<AnrPackageInfo, AppError> {
        let bytes = std::fs::read(zip_path).map_err(|error| {
            AppError::new(ErrorCode::FileNotFound)
                .with("path", zip_path.display().to_string())
                .with("reason", error.to_string())
        })?;
        let temp = temp_directory(data_root);
        std::fs::create_dir_all(&temp).map_err(|error| io_error(&temp, error))?;
        ZipArchive::extract_to(&bytes, &temp)?;

        let (kind, source_root, provider_name) = if let Some(game) = find_game_directory(&temp) {
            (AnrPackageKind::Full, game, None)
        } else if let Some((addon, provider)) = find_addon_directory(&temp) {
            (AnrPackageKind::Addon, addon, Some(provider))
        } else {
            let _ = std::fs::remove_dir_all(&temp);
            return Err(AppError::new(ErrorCode::PackInvalid).with(
                "reason",
                "the archive is neither an ANR full nor addon package",
            ));
        };

        let raw_version = find_version(&temp)
            .or_else(|| {
                fallback_version
                    .map(|value| value.trim().trim_start_matches(['v', 'V']))
                    .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("unknown"))
                    .map(str::to_string)
            })
            .or_else(|| version_from_zip_name(zip_path))
            .unwrap_or_else(|| "unknown".to_string());
        let version = SafePath::normalize_relative(&raw_version)
            .unwrap_or_else(|_| "unknown".to_string())
            .replace('/', "_");
        let package_root = data_root.join("packs").join("anr-fg");
        let payload = package_root.join(&version).join("payload");
        if payload.exists() {
            std::fs::remove_dir_all(&payload).map_err(|error| io_error(&payload, error))?;
        }
        std::fs::create_dir_all(&payload).map_err(|error| io_error(&payload, error))?;

        match kind {
            AnrPackageKind::Full => copy_directory_contents(&source_root, &payload)?,
            AnrPackageKind::Addon => {
                let destination = payload.join(provider_name.unwrap_or(PROVIDER_DIR_LEGACY_FG));
                copy_directory_contents(&source_root, &destination)?;
            }
        }

        let info = AnrPackageInfo {
            kind,
            version: version.clone(),
            payload_directory: payload,
        };
        let current = serde_json::to_vec_pretty(&info).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&package_root.join("current.json"), &current)?;
        prune_stale_version_dirs(&package_root, &version);
        let _ = std::fs::remove_dir_all(&temp);
        Ok(info)
    }

    pub fn load_current(data_root: &Path) -> Option<AnrPackageInfo> {
        let package_root = data_root.join("packs").join("anr-fg");
        let path = package_root.join("current.json");
        let bytes = std::fs::read(path).ok()?;
        let mut info: AnrPackageInfo = serde_json::from_slice(&bytes).ok()?;
        if info.payload_directory.is_dir() {
            return Some(info);
        }
        // Portable builds can move folders or change drive letters; recover
        // the payload directory relative to the active `data_root`.
        let relocated = package_root.join(&info.version).join("payload");
        if relocated.is_dir() {
            info.payload_directory = relocated;
            return Some(info);
        }
        None
    }
}

fn find_game_directory(root: &Path) -> Option<PathBuf> {
    find_directory(root, "game", &|directory| {
        directory.join("dxgi.dll").is_file() && directory.join("OptiScaler.ini").is_file()
    })
}

fn find_addon_directory(root: &Path) -> Option<(PathBuf, &'static str)> {
    if let Some(unified) = find_directory(root, PROVIDER_DIR_UNIFIED, &|directory| {
        directory.join("dlssg").join("nvngx_dlssg.dll").is_file()
            || directory.join("dlss").join("nvngx.dll").is_file()
    }) {
        return Some((unified, PROVIDER_DIR_UNIFIED));
    }
    find_directory(root, PROVIDER_DIR_LEGACY_FG, &|directory| {
        directory.join("dlssg").join("nvngx_dlssg.dll").is_file()
    })
    .map(|legacy| (legacy, PROVIDER_DIR_LEGACY_FG))
}

fn find_directory(root: &Path, name: &str, predicate: &impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if path
                .file_name()
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
                && predicate(&path)
            {
                return Some(path);
            }
            stack.push(path);
        }
    }
    None
}

fn find_version(root: &Path) -> Option<String> {
    let mut legacy_version = None;
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let is_new = file_name.eq_ignore_ascii_case("anr_package.json");
            let is_legacy = file_name.eq_ignore_ascii_case("nr_fg_package.json");
            if !is_new && !is_legacy {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(version) = json
                .get("version")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            if is_new {
                return Some(version.to_string());
            }
            legacy_version = Some(version.to_string());
        }
    }
    legacy_version
}

fn version_from_zip_name(zip_path: &Path) -> Option<String> {
    let stem = zip_path.file_stem()?.to_str()?.trim();
    let lower = stem.to_ascii_lowercase();
    let rest = if lower.starts_with("anr-fg-") {
        &stem[7..]
    } else if lower.starts_with("anr-") {
        &stem[4..]
    } else {
        return None;
    };
    let lower_rest = rest.to_ascii_lowercase();
    let end = [
        "-optiscaler-full",
        "-optiscaler-addon",
        "-standalone",
        "-full",
        "-addon",
    ]
    .iter()
    .filter_map(|suffix| lower_rest.find(suffix))
    .min()
    .unwrap_or(rest.len());
    let candidate = rest[..end].trim().trim_start_matches(['v', 'V']);
    if candidate.is_empty()
        || candidate.eq_ignore_ascii_case("unknown")
        || !candidate.chars().any(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    Some(candidate.to_string())
}

fn prune_stale_version_dirs(package_root: &Path, active_version: &str) {
    let Ok(entries) = std::fs::read_dir(package_root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let keep = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(active_version));
        if !keep {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

fn copy_directory_contents(source: &Path, destination: &Path) -> Result<(), AppError> {
    std::fs::create_dir_all(destination).map_err(|error| io_error(destination, error))?;
    for entry in std::fs::read_dir(source).map_err(|error| io_error(source, error))? {
        let entry = entry.map_err(|error| io_error(source, error))?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        if from.is_dir() {
            copy_directory_contents(&from, &to)?;
        } else if from.is_file() {
            std::fs::copy(&from, &to).map_err(|error| io_error(&to, error))?;
        }
    }
    Ok(())
}

fn temp_directory(data_root: &Path) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    data_root
        .join("cache")
        .join(format!("anr-import-{}-{nanos}", std::process::id()))
}

fn io_error(path: &Path, error: std::io::Error) -> AppError {
    let code = match error.kind() {
        std::io::ErrorKind::PermissionDenied => ErrorCode::AccessDenied,
        _ => ErrorCode::Internal,
    };
    AppError::new(code)
        .with("path", path.display().to_string())
        .with("reason", error.to_string())
}
