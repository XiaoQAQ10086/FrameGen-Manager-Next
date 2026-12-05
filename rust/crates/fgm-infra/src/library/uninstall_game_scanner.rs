use std::collections::HashSet;
use std::path::PathBuf;

use fgm_domain::library::{GameEntry, LibrarySource};

use crate::platform::registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, read_any_string, read_dword, subkeys,
};

use super::game_dir_probe::GameDirProbe;
use super::render_exe_selector::RenderExeSelector;

const UNINSTALL_KEYS: [(usize, &str); 3] = [
    (
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ),
    (
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ),
    (
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ),
];

const IGNORED_PUBLISHERS: [&str; 12] = [
    "microsoft corporation",
    "nvidia corporation",
    "advanced micro devices",
    "intel corporation",
    "google llc",
    "adobe",
    "mozilla",
    "oracle",
    "valve",
    "epic games",
    "jetbrains",
    "python software foundation",
];

#[derive(Clone, Debug)]
pub struct UninstallRecord {
    pub display_name: String,
    pub publisher: Option<String>,
    pub install_location: Option<String>,
    pub display_icon: Option<String>,
    pub uninstall_string: Option<String>,
}

/// Discovers standalone / repack / installer-based PC games registered in
/// Windows Uninstall keys, gated by strict game-evidence checks.
pub struct UninstallGameScanner;

impl UninstallGameScanner {
    pub fn scan() -> Vec<GameEntry> {
        let mut games = Vec::new();
        let mut seen = HashSet::new();
        for (root, base) in UNINSTALL_KEYS {
            for child in subkeys(root, base) {
                let subkey = format!("{base}\\{child}");
                if read_dword(root, &subkey, "SystemComponent") == Some(1) {
                    continue;
                }
                let Some(display_name) = read_any_string(root, &subkey, "DisplayName") else {
                    continue;
                };
                let record = UninstallRecord {
                    display_name,
                    publisher: read_any_string(root, &subkey, "Publisher"),
                    install_location: read_any_string(root, &subkey, "InstallLocation"),
                    display_icon: read_any_string(root, &subkey, "DisplayIcon"),
                    uninstall_string: read_any_string(root, &subkey, "UninstallString"),
                };
                if let Some(entry) = Self::entry_from_record(&record)
                    && seen.insert(super::path_key(&entry.install_directory))
                {
                    games.push(entry);
                }
            }
        }
        games
    }

    pub fn entry_from_record(record: &UninstallRecord) -> Option<GameEntry> {
        if is_ignored_publisher(record.publisher.as_deref()) {
            return None;
        }
        let name = record.display_name.trim();
        if name.is_empty() || is_non_game_title(name) {
            return None;
        }
        let install_directory = resolve_install_dir(record)?;
        if !install_directory.is_dir() || GameDirProbe::is_ignored_path(&install_directory) {
            return None;
        }

        let render = RenderExeSelector::select(&install_directory)?;
        if !GameDirProbe::has_game_evidence(&install_directory, &render.path) {
            return None;
        }
        GameDirProbe::build_entry(
            name.to_string(),
            LibrarySource::Loose,
            install_directory,
            render.path,
        )
    }
}

fn resolve_install_dir(record: &UninstallRecord) -> Option<PathBuf> {
    if let Some(raw) = record.install_location.as_deref()
        && let Some(dir) = clean_directory(raw)
        && dir.is_dir()
    {
        return Some(dir);
    }
    if let Some(icon) = record.display_icon.as_deref()
        && let Some(exe) = clean_exe_path(icon)
        && exe.is_file()
        && let Some(root) = GameDirProbe::resolve_root_from_exe(&exe)
    {
        return Some(root);
    }
    if let Some(uninstall) = record.uninstall_string.as_deref()
        && let Some(exe) = clean_exe_path(uninstall)
        && exe.is_file()
        && let Some(root) = GameDirProbe::resolve_root_from_exe(&exe)
    {
        return Some(root);
    }
    None
}

fn clean_directory(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim_end_matches(['\\', '/']);
    if trimmed.is_empty() || (trimmed.len() == 2 && trimmed.ends_with(':')) {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

fn clean_exe_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let extracted = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        let idx = trimmed.to_ascii_lowercase().find(".exe")?;
        &trimmed[..idx + 4]
    };
    let candidate = PathBuf::from(extracted.trim());
    candidate
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        .then_some(candidate)
}

fn is_ignored_publisher(publisher: Option<&str>) -> bool {
    let Some(value) = publisher else {
        return false;
    };
    let lower = value.to_ascii_lowercase();
    IGNORED_PUBLISHERS
        .iter()
        .any(|ignored| lower.contains(ignored))
}

fn is_non_game_title(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "redistributable",
        "runtime",
        "sdk",
        "driver",
        "update",
        "launcher",
        "visual c++",
        "directx",
        ".net",
    ]
    .iter()
    .any(|part| lower.contains(part))
}
