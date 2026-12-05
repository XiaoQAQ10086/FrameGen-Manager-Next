use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fgm_domain::library::{GameEntry, LibrarySource};
use serde_json::Value;

use super::game_dir_probe::GameDirProbe;
use super::render_exe_selector::RenderExeSelector;

/// Reads NVIDIA App's local `ApplicationStorage.json` (read-only) to discover
/// games NVIDIA already detected across custom folders and runtime launches.
pub struct NvidiaAppScanner;

impl NvidiaAppScanner {
    pub fn scan() -> Vec<GameEntry> {
        let Some(path) = storage_path() else {
            return Vec::new();
        };
        Self::scan_file(&path)
    }

    pub fn scan_file(path: &Path) -> Vec<GameEntry> {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        Self::scan_json(&text)
    }

    pub fn scan_json(json_text: &str) -> Vec<GameEntry> {
        let Ok(root) = serde_json::from_str::<Value>(json_text) else {
            return Vec::new();
        };
        let Some(apps) = root.get("Applications").and_then(Value::as_array) else {
            return Vec::new();
        };

        let mut games = Vec::new();
        let mut seen = HashSet::new();
        for item in apps {
            if let Some(entry) = parse_application(item, &mut seen) {
                games.push(entry);
            }
        }
        games
    }
}

fn storage_path() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    let base = PathBuf::from(local_app_data).join("NVIDIA Corporation");
    [
        base.join("NVIDIA App")
            .join("NvBackend")
            .join("ApplicationStorage.json"),
        base.join("NvBackend").join("ApplicationStorage.json"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

fn parse_application(item: &Value, seen: &mut HashSet<String>) -> Option<GameEntry> {
    let app = item.get("Application")?;
    if app
        .get("IsCreativeApplication")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }

    let name = app
        .get("DisplayName")
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    let install_raw = app.get("InstallDirectory").and_then(Value::as_str)?;
    let install_directory = normalize_dir(install_raw);
    if !install_directory.is_dir() || GameDirProbe::is_ignored_path(&install_directory) {
        return None;
    }

    // Prefer our render EXE selector first because NVIDIA's DriverProfile may
    // occasionally point to a root bootstrapper while the actual shipping binary
    // sits in Binaries\Win64.
    let render_exe = RenderExeSelector::select(&install_directory)
        .map(|candidate| candidate.path)
        .or_else(|| pick_nvidia_image_file(app))?;
    if !GameDirProbe::has_game_evidence(&install_directory, &render_exe) {
        return None;
    }

    let dir_key = super::path_key(&install_directory);
    if !seen.insert(dir_key) {
        return None;
    }

    let source = if app
        .get("Version")
        .and_then(Value::as_str)
        .is_some_and(|version| version.eq_ignore_ascii_case("wegame"))
        || app
            .get("Distributor")
            .and_then(Value::as_str)
            .is_some_and(|dist| dist.eq_ignore_ascii_case("tgp"))
    {
        LibrarySource::WeGame
    } else {
        LibrarySource::Loose
    };
    GameDirProbe::build_entry(name, source, install_directory, render_exe)
}

fn pick_nvidia_image_file(app: &Value) -> Option<PathBuf> {
    if let Some(files) = app.get("ImageFiles").and_then(Value::as_array) {
        for candidate in files.iter().filter_map(Value::as_str) {
            let path = PathBuf::from(candidate);
            if path.is_file()
                && !GameDirProbe::is_ignored_path(&path)
                && !GameDirProbe::has_launcher_stem(&path)
            {
                return Some(path);
            }
        }
    }
    let profile = app.get("DriverProfile").and_then(Value::as_str)?;
    let path = PathBuf::from(profile);
    (path.is_file()
        && !GameDirProbe::is_ignored_path(&path)
        && !GameDirProbe::has_launcher_stem(&path))
    .then_some(path)
}

fn normalize_dir(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_end_matches(['\\', '/']);
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        PathBuf::from(format!("{trimmed}\\"))
    } else {
        PathBuf::from(trimmed)
    }
}
