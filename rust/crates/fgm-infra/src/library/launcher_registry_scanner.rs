use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fgm_domain::library::{GameEntry, LibrarySource};
use serde_json::Value;

use crate::platform::registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, read_any_string, subkeys};

use super::game_dir_probe::GameDirProbe;
use super::render_exe_selector::RenderExeSelector;

#[derive(Clone, Debug)]
pub struct LauncherCandidate {
    pub name: String,
    pub install_directory: PathBuf,
    pub hint_executable: Option<PathBuf>,
    pub source: LibrarySource,
}

/// Discovers games registered by GOG, Ubisoft, EA, Riot, Battle.net, Tencent,
/// and miHoYo/HoYoverse via standard Windows registry keys and manifest files.
pub struct LauncherRegistryScanner;

impl LauncherRegistryScanner {
    pub fn scan() -> Vec<GameEntry> {
        let mut candidates = Vec::new();
        collect_gog(&mut candidates);
        collect_ubisoft(&mut candidates);
        collect_ea(&mut candidates);
        collect_riot(&mut candidates);
        collect_blizzard(&mut candidates);
        collect_tencent(&mut candidates);
        collect_hoyoverse(&mut candidates);
        Self::resolve_candidates(candidates)
    }

    pub fn resolve_candidates(candidates: Vec<LauncherCandidate>) -> Vec<GameEntry> {
        let mut games = Vec::new();
        let mut seen = HashSet::new();
        for item in candidates {
            if let Some(entry) = build_entry(item, &mut seen) {
                games.push(entry);
            }
        }
        games
    }

    /// Extracts install roots from Riot's `%ProgramData%\Riot Games\RiotClientInstalls.json`.
    pub fn parse_riot_installs_json(json_text: &str) -> Vec<LauncherCandidate> {
        let Ok(value) = serde_json::from_str::<Value>(json_text) else {
            return Vec::new();
        };
        let mut results = Vec::new();
        for key in ["associated_client", "patchlines"] {
            let Some(map) = value.get(key).and_then(Value::as_object) else {
                continue;
            };
            for path_str in map.keys() {
                let candidate_path = PathBuf::from(path_str);
                if !candidate_path.is_dir() || GameDirProbe::is_ignored_path(&candidate_path) {
                    continue;
                }
                let name = candidate_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Riot Game".to_string());
                results.push(LauncherCandidate {
                    name,
                    install_directory: candidate_path,
                    hint_executable: None,
                    source: LibrarySource::Loose,
                });
            }
        }
        results
    }
}

fn build_entry(item: LauncherCandidate, seen: &mut HashSet<String>) -> Option<GameEntry> {
    if !item.install_directory.is_dir() || GameDirProbe::is_ignored_path(&item.install_directory) {
        return None;
    }
    let dir_key = super::path_key(&item.install_directory);
    if !seen.insert(dir_key) {
        return None;
    }

    let render_exe = RenderExeSelector::select(&item.install_directory)
        .map(|r| r.path)
        .or_else(|| {
            item.hint_executable
                .filter(|exe| exe.is_file() && !GameDirProbe::has_launcher_stem(exe))
        })?;
    GameDirProbe::build_entry(
        clean_display_name(&item.name),
        item.source,
        item.install_directory,
        render_exe,
    )
}

fn collect_gog(out: &mut Vec<LauncherCandidate>) {
    for base in [
        "SOFTWARE\\WOW6432Node\\GOG.com\\Games",
        "SOFTWARE\\GOG.com\\Games",
    ] {
        for id in subkeys(HKEY_LOCAL_MACHINE, base) {
            let subkey = format!("{base}\\{id}");
            let Some(path) = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "path") else {
                continue;
            };
            let name = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "gameName")
                .unwrap_or_else(|| folder_name(Path::new(&path), "GOG Game"));
            let hint_executable = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "exe")
                .map(PathBuf::from)
                .filter(|p| p.is_file());
            out.push(LauncherCandidate {
                name,
                install_directory: PathBuf::from(path),
                hint_executable,
                source: LibrarySource::Loose,
            });
        }
    }
}

fn collect_ubisoft(out: &mut Vec<LauncherCandidate>) {
    let base = "SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs";
    for id in subkeys(HKEY_LOCAL_MACHINE, base) {
        let subkey = format!("{base}\\{id}");
        let Some(install_dir) = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "InstallDir") else {
            continue;
        };
        let uninstall_key = format!(
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Uplay Install {id}"
        );
        let name = read_any_string(HKEY_LOCAL_MACHINE, &uninstall_key, "DisplayName")
            .unwrap_or_else(|| folder_name(Path::new(&install_dir), "Ubisoft Game"));
        out.push(LauncherCandidate {
            name,
            install_directory: PathBuf::from(install_dir),
            hint_executable: None,
            source: LibrarySource::Loose,
        });
    }
}

fn collect_ea(out: &mut Vec<LauncherCandidate>) {
    for base in [
        "SOFTWARE\\WOW6432Node\\Electronic Arts",
        "SOFTWARE\\Electronic Arts",
    ] {
        for child in subkeys(HKEY_LOCAL_MACHINE, base) {
            let subkey = format!("{base}\\{child}");
            let install = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "Install Dir")
                .or_else(|| read_any_string(HKEY_LOCAL_MACHINE, &subkey, "InstallDir"));
            let Some(path) = install else {
                continue;
            };
            let lower = child.to_ascii_lowercase();
            if lower.contains("ea desktop") || lower == "origin" {
                continue;
            }
            let name = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "DisplayName").unwrap_or(child);
            out.push(LauncherCandidate {
                name,
                install_directory: PathBuf::from(path),
                hint_executable: None,
                source: LibrarySource::Loose,
            });
        }
    }
}

fn collect_riot(out: &mut Vec<LauncherCandidate>) {
    if let Some(program_data) = std::env::var_os("ProgramData") {
        let installs = PathBuf::from(program_data)
            .join("Riot Games")
            .join("RiotClientInstalls.json");
        if let Ok(text) = std::fs::read_to_string(installs) {
            out.extend(LauncherRegistryScanner::parse_riot_installs_json(&text));
        }
    }
    let uninstall_base = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    for key_name in subkeys(HKEY_CURRENT_USER, uninstall_base) {
        if !key_name.to_ascii_lowercase().starts_with("riot game ") {
            continue;
        }
        let subkey = format!("{uninstall_base}\\{key_name}");
        let Some(install_location) = read_any_string(HKEY_CURRENT_USER, &subkey, "InstallLocation")
        else {
            continue;
        };
        let name = read_any_string(HKEY_CURRENT_USER, &subkey, "DisplayName")
            .unwrap_or_else(|| folder_name(Path::new(&install_location), "Riot Game"));
        out.push(LauncherCandidate {
            name,
            install_directory: PathBuf::from(install_location),
            hint_executable: None,
            source: LibrarySource::Loose,
        });
    }
}

fn collect_blizzard(out: &mut Vec<LauncherCandidate>) {
    let base = "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    for key_name in subkeys(HKEY_LOCAL_MACHINE, base) {
        let subkey = format!("{base}\\{key_name}");
        let Some(publisher) = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "Publisher") else {
            continue;
        };
        if !publisher.to_ascii_lowercase().contains("blizzard") {
            continue;
        }
        let Some(install) = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "InstallLocation") else {
            continue;
        };
        let name = read_any_string(HKEY_LOCAL_MACHINE, &subkey, "DisplayName").unwrap_or(key_name);
        if name.eq_ignore_ascii_case("Battle.net") {
            continue;
        }
        out.push(LauncherCandidate {
            name,
            install_directory: PathBuf::from(install),
            hint_executable: None,
            source: LibrarySource::Loose,
        });
    }
}

fn collect_tencent(out: &mut Vec<LauncherCandidate>) {
    let base = "Software\\Tencent";
    for key_name in subkeys(HKEY_CURRENT_USER, base) {
        let lower = key_name.to_ascii_lowercase();
        if matches!(lower.as_str(), "qqnt" | "qqprotect" | "wechat" | "aclos") {
            continue;
        }
        let subkey = format!("{base}\\{key_name}");
        let Some(install) = read_any_string(HKEY_CURRENT_USER, &subkey, "InstallLocation")
            .or_else(|| read_any_string(HKEY_CURRENT_USER, &subkey, "InstallPath"))
        else {
            continue;
        };
        let dir = PathBuf::from(install);
        if key_name.eq_ignore_ascii_case("WeGame") {
            collect_wegame_apps(&dir, out);
            continue;
        }
        let name = read_any_string(HKEY_CURRENT_USER, &subkey, "DisplayName")
            .unwrap_or_else(|| folder_name(&dir, &key_name));
        out.push(LauncherCandidate {
            name,
            install_directory: dir,
            hint_executable: None,
            source: LibrarySource::WeGame,
        });
    }
}

fn collect_wegame_apps(wegame_root: &Path, out: &mut Vec<LauncherCandidate>) {
    for sub in ["rail_apps", "WeGameApps"] {
        let apps_dir = wegame_root.join(sub);
        let Ok(entries) = std::fs::read_dir(apps_dir) else {
            continue;
        };
        for entry in entries.flatten().take(100) {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let name = folder_name(&dir, "WeGame");
            out.push(LauncherCandidate {
                name,
                install_directory: dir,
                hint_executable: None,
                source: LibrarySource::WeGame,
            });
        }
    }
}

fn collect_hoyoverse(out: &mut Vec<LauncherCandidate>) {
    for base in ["Software\\miHoYo", "Software\\Cognosphere"] {
        for key_name in subkeys(HKEY_CURRENT_USER, base) {
            if key_name.eq_ignore_ascii_case("HYP") {
                continue;
            }
            let subkey = format!("{base}\\{key_name}");
            let Some(install) = read_any_string(HKEY_CURRENT_USER, &subkey, "InstallLocation")
                .or_else(|| read_any_string(HKEY_CURRENT_USER, &subkey, "GameInstallPath"))
            else {
                continue;
            };
            let dir = PathBuf::from(install);
            out.push(LauncherCandidate {
                name: folder_name(&dir, &key_name),
                install_directory: dir,
                hint_executable: None,
                source: LibrarySource::Loose,
            });
        }
    }
}

fn folder_name(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn clean_display_name(raw: &str) -> String {
    raw.trim().trim_end_matches("登录器").trim().to_string()
}
