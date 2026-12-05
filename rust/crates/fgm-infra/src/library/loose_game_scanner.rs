use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::library::{GameEntry, LibrarySource};

use super::game_dir_probe::GameDirProbe;
use super::render_exe_selector::RenderExeSelector;

const KNOWN_DIRECTORIES: [&str; 24] = [
    "Games",
    "Game",
    "My Games",
    "SteamLibrary",
    "GOG Games",
    "Epic Games",
    "Origin Games",
    "Repacks",
    "Tencent Games",
    "Riot Games",
    "miHoYo",
    "HoYoverse",
    "Ubisoft",
    "Ubisoft Game Launcher",
    "EA Games",
    "Blizzard",
    "NetEase",
    "PCGames",
    "Standalone",
    "游戏",
    "单机游戏",
    "游戏库",
    "游戏目录",
    "电脑游戏",
];
const MAX_SUBDIRECTORIES: usize = 300;
const MAX_ROOT_DIRECTORIES: usize = 120;
const MAX_GAMES_PER_ROOT: usize = 100;

/// Finds games in well-known folders (up to 2 levels) and drive-root folders
/// on fixed/removable drives.
pub struct LooseGameScanner;

impl LooseGameScanner {
    pub fn scan(roots: &[PathBuf]) -> Vec<GameEntry> {
        Self::scan_cancelled(roots, None)
    }

    pub fn scan_cancelled(roots: &[PathBuf], cancelled: Option<&AtomicBool>) -> Vec<GameEntry> {
        let mut games = Vec::new();
        let mut seen = HashSet::new();

        for root in roots {
            if is_cancelled(cancelled) {
                break;
            }
            let mut found_for_root = 0;
            for known in KNOWN_DIRECTORIES {
                if found_for_root >= MAX_GAMES_PER_ROOT || is_cancelled(cancelled) {
                    break;
                }
                let base = root.join(known);
                if !base.is_dir() {
                    continue;
                }
                scan_known_base(
                    &base,
                    known,
                    &mut games,
                    &mut seen,
                    &mut found_for_root,
                    cancelled,
                );
            }

            // On actual Windows drive roots (e.g. D:\, E:\), also inspect direct
            // top-level folders such as D:\HogwartsLegacy\ under strict game
            // evidence checks so non-standard placements still work zero-config.
            if root.parent().is_none() && found_for_root < MAX_GAMES_PER_ROOT {
                scan_drive_root(root, &mut games, &mut seen, &mut found_for_root, cancelled);
            }
        }

        games
    }
}

fn scan_known_base(
    base: &Path,
    known_name: &str,
    games: &mut Vec<GameEntry>,
    seen: &mut HashSet<String>,
    found_for_root: &mut usize,
    cancelled: Option<&AtomicBool>,
) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    let is_tencent = known_name.eq_ignore_ascii_case("Tencent Games");
    let source = if is_tencent {
        LibrarySource::WeGame
    } else {
        LibrarySource::Loose
    };

    for entry in entries.flatten().take(MAX_SUBDIRECTORIES) {
        if *found_for_root >= MAX_GAMES_PER_ROOT || is_cancelled(cancelled) {
            break;
        }
        let directory = entry.path();
        if !is_scannable_dir(&directory) {
            continue;
        }
        let Some(name) = directory.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.eq_ignore_ascii_case("steamapps") || name.eq_ignore_ascii_case("common") {
            continue;
        }
        if GameDirProbe::is_ignored_path(&directory) {
            continue;
        }

        if !looks_like_category_folder(&directory)
            && try_collect(&directory, source, false, games, seen)
        {
            *found_for_root += 1;
            continue;
        }

        // Support one extra category subfolder inside KNOWN_DIRECTORIES
        // (e.g. D:\Games\RPG\Cyberpunk 2077 or D:\Ubisoft\games\<Title>),
        // requiring game-evidence confirmation to avoid false positives.
        let Ok(children) = std::fs::read_dir(&directory) else {
            continue;
        };
        for child in children.flatten().take(60) {
            if *found_for_root >= MAX_GAMES_PER_ROOT || is_cancelled(cancelled) {
                break;
            }
            let sub = child.path();
            if is_scannable_dir(&sub) && try_collect(&sub, source, true, games, seen) {
                *found_for_root += 1;
            }
        }
    }
}

fn looks_like_category_folder(directory: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return false;
    };
    let mut subdirs_with_exes = 0_usize;
    for entry in entries.flatten().take(64) {
        let path = entry.path();
        if path.is_file() {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase);
            if matches!(ext.as_deref(), Some("exe" | "dll")) {
                return false;
            }
        } else if path.is_dir() {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if matches!(
                name.as_str(),
                "engine" | "bin" | "binaries" | "content" | "live" | "win64" | "win32" | "x64"
            ) || name.ends_with("_data")
            {
                return false;
            }
            if has_direct_exe_or_game_tree(&path) {
                subdirs_with_exes += 1;
            }
        }
    }
    subdirs_with_exes > 0
}

fn has_direct_exe_or_game_tree(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().take(32).any(|entry| {
        let p = entry.path();
        if p.is_file() {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        } else if p.is_dir() {
            p.join("Binaries").is_dir()
                || p.join("bin").is_dir()
                || p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.eq_ignore_ascii_case("binaries") || n.eq_ignore_ascii_case("bin")
                })
        } else {
            false
        }
    })
}

fn scan_drive_root(
    root: &Path,
    games: &mut Vec<GameEntry>,
    seen: &mut HashSet<String>,
    found_for_root: &mut usize,
    cancelled: Option<&AtomicBool>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten().take(MAX_ROOT_DIRECTORIES) {
        if *found_for_root >= MAX_GAMES_PER_ROOT || is_cancelled(cancelled) {
            break;
        }
        let directory = entry.path();
        if !is_scannable_dir(&directory) {
            continue;
        }
        let Some(name) = directory.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_skipped_root_folder(name) {
            continue;
        }
        if try_collect(&directory, LibrarySource::Loose, true, games, seen) {
            *found_for_root += 1;
        }
    }
}

fn try_collect(
    directory: &Path,
    source: LibrarySource,
    require_evidence: bool,
    games: &mut Vec<GameEntry>,
    seen: &mut HashSet<String>,
) -> bool {
    if GameDirProbe::is_ignored_path(directory) {
        return false;
    }
    let Some(render) = RenderExeSelector::select(directory) else {
        return false;
    };
    let depth = render
        .path
        .strip_prefix(directory)
        .map_or(usize::MAX, |relative| relative.components().count());
    if depth > 4 {
        return false;
    }
    if require_evidence && !GameDirProbe::has_game_evidence(directory, &render.path) {
        return false;
    }
    let key = super::path_key(directory);
    if !seen.insert(key) {
        return false;
    }
    let name = directory.file_name().map_or_else(
        || "Unknown".to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let Some(entry) = GameDirProbe::build_entry(name, source, directory.to_path_buf(), render.path)
    else {
        return false;
    };
    games.push(entry);
    true
}

fn is_scannable_dir(path: &Path) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return false;
    };
    metadata.is_dir() && !is_reparse_point(&metadata) && !is_hidden_or_system(&metadata)
}

fn is_skipped_root_folder(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with('$') || lower.starts_with('.') {
        return true;
    }
    if KNOWN_DIRECTORIES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(&lower))
    {
        return true;
    }
    matches!(
        lower.as_str(),
        "windows"
            | "users"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "xboxgames"
            | "windowsapps"
            | "steam"
            | "perflogs"
            | "recovery"
            | "msocache"
            | "system volume information"
            | "temp"
            | "tmp"
            | "downloads"
    )
}

fn is_cancelled(cancelled: Option<&AtomicBool>) -> bool {
    cancelled.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(windows)]
fn is_hidden_or_system(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & (0x2 | 0x4) != 0
}

#[cfg(not(windows))]
fn is_hidden_or_system(_: &std::fs::Metadata) -> bool {
    false
}
