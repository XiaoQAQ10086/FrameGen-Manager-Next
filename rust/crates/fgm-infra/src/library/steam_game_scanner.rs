use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};

use crate::platform::normalize_display_path_cached;

use super::graphics_api_detector::GraphicsApiDetector;
use super::render_exe_selector::RenderExeSelector;
use super::valve_key_values::{ValveDocument, ValveValue};

const JUNK_NAMES: [&str; 16] = [
    "steamworks common redistributables",
    "steamvr",
    "steamvr beta",
    "proton experimental",
    "proton hotfix",
    "proton - experimental",
    "steam linux runtime",
    "obs studio",
    "wallpaper engine",
    "lossless scaling",
    "3dmark",
    "blender",
    "soundpad",
    "crosshair x",
    "fps monitor",
    "borderless gaming",
];

/// The Steam app that owns an executable, used when a game was added by hand
/// inside a Steam library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamAppIdentity {
    pub app_id: String,
    pub name: String,
    pub install_directory: PathBuf,
}

/// Reads Steam library folders and `appmanifest_*.acf` files.
pub struct SteamGameScanner;

impl SteamGameScanner {
    pub fn scan(steam_root: &Path) -> Vec<GameEntry> {
        Self::scan_libraries(&libraries(steam_root))
    }

    /// Scans both the registered Steam installation's `libraryfolders.vdf` and
    /// any Steam library folders found directly on fixed/removable drives
    /// (covering unmounted/migrated libraries or stale registry Steam roots).
    pub fn scan_roots(steam_root: Option<&Path>, roots: &[PathBuf]) -> Vec<GameEntry> {
        let mut libs = steam_root.map(libraries).unwrap_or_default();
        let mut seen: HashSet<String> = libs.iter().map(|path| super::path_key(path)).collect();
        for root in roots {
            for candidate in [
                root.join("SteamLibrary"),
                root.join("Steam"),
                root.join("Games").join("SteamLibrary"),
                root.join("Program Files (x86)").join("Steam"),
                root.join("Program Files").join("Steam"),
            ] {
                if candidate.join("steamapps").is_dir() && seen.insert(super::path_key(&candidate))
                {
                    libs.push(candidate);
                }
            }
        }
        Self::scan_libraries(&libs)
    }

    fn scan_libraries(libs: &[PathBuf]) -> Vec<GameEntry> {
        let mut games = Vec::new();
        let mut seen = HashSet::new();
        for library in libs {
            let steamapps = library.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let file_name = path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
                if !(file_name.starts_with("appmanifest_") && file_name.ends_with(".acf")) {
                    continue;
                }
                let Some(game) = read_manifest(&path, &steamapps) else {
                    continue;
                };
                let key = super::path_key(&game.install_directory);
                if seen.insert(key) {
                    games.push(game);
                }
            }
        }

        games
    }

    /// Finds the Steam app whose install directory contains `executable`.
    pub fn identify_executable(steam_root: &Path, executable: &Path) -> Option<SteamAppIdentity> {
        let executable = normalized_path(executable);
        for library in libraries(steam_root) {
            let steamapps = library.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let file_name = path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
                if !(file_name.starts_with("appmanifest_") && file_name.ends_with(".acf")) {
                    continue;
                }
                let Some(identity) = read_identity(&path, &steamapps) else {
                    continue;
                };
                if is_junk(&identity.name) {
                    continue;
                }
                let install = normalized_path(&identity.install_directory);
                if executable == install || executable.starts_with(&format!("{install}\\")) {
                    return Some(identity);
                }
            }
        }
        None
    }
}

fn libraries(steam_root: &Path) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    let mut seen = HashSet::new();
    let mut path_cache = HashMap::new();
    let mut push_lib = |path: PathBuf| {
        if path.is_dir() && seen.insert(super::path_key(&path)) {
            libraries.push(normalize_display_path_cached(&path, &mut path_cache));
        }
    };
    push_lib(steam_root.to_path_buf());

    for library_file in [
        steam_root.join("steamapps").join("libraryfolders.vdf"),
        steam_root.join("config").join("libraryfolders.vdf"),
    ] {
        let Ok(text) = std::fs::read_to_string(&library_file) else {
            continue;
        };
        let Some(document) = ValveDocument::parse(&text) else {
            continue;
        };
        for path in document.all_strings("path") {
            push_lib(PathBuf::from(path));
        }
        // Legacy libraryfolders.vdf stored extra library paths directly under
        // numeric string keys ("1" "E:\\SteamLibrary").
        if let Some(root_obj) = document.object("libraryfolders") {
            for (key, value) in root_obj {
                if !key.is_empty()
                    && key.chars().all(|c| c.is_ascii_digit())
                    && let ValveValue::String(path) = value
                {
                    push_lib(PathBuf::from(path));
                }
            }
        }
    }
    libraries
}

fn read_manifest(manifest_path: &Path, steamapps: &Path) -> Option<GameEntry> {
    let identity = read_identity(manifest_path, steamapps)?;
    if is_junk(&identity.name) {
        return None;
    }

    let install_directory = identity.install_directory;
    if !install_directory.is_dir() {
        return None;
    }

    let render = RenderExeSelector::select(&install_directory);
    let target_directory = render
        .as_ref()
        .and_then(|candidate| candidate.path.parent())
        .map_or_else(|| install_directory.clone(), Path::to_path_buf);
    let graphics_api = render.as_ref().map_or(GraphicsApi::Unknown, |candidate| {
        GraphicsApiDetector::detect(&candidate.path, &install_directory)
    });

    Some(GameEntry {
        id: format!("steam:{}", identity.app_id),
        name: identity.name,
        source: LibrarySource::Steam,
        install_directory,
        render_exe: render.map(|candidate| candidate.path),
        target_directory,
        graphics_api,
        app_id: Some(identity.app_id),
        is_manual: false,
    })
}

fn read_identity(manifest_path: &Path, steamapps: &Path) -> Option<SteamAppIdentity> {
    let text = std::fs::read_to_string(manifest_path).ok()?;
    let document = ValveDocument::parse(&text)?;
    let app_state = document.object("AppState")?;
    let app_id = object_string(app_state, "appid")?;
    let name = object_string(app_state, "name")?;
    let install_dir = object_string(app_state, "installdir")?;
    Some(SteamAppIdentity {
        app_id,
        name,
        install_directory: steamapps.join("common").join(install_dir),
    })
}

fn normalized_path(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    absolute
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn object_string(entries: &[(String, ValveValue)], key: &str) -> Option<String> {
    entries.iter().find_map(|(name, value)| {
        if !name.eq_ignore_ascii_case(key) {
            return None;
        }
        match value {
            ValveValue::String(text) => Some(text.clone()),
            ValveValue::Object(_) => None,
        }
    })
}

fn is_junk(name: &str) -> bool {
    let name = name.to_lowercase();
    JUNK_NAMES.contains(&name.as_str())
        || name.starts_with("steam linux runtime ")
        || (name.starts_with("proton ")
            && name
                .chars()
                .nth("proton ".len())
                .is_some_and(|character| character.is_ascii_digit()))
}
