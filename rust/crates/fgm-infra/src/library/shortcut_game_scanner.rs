use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fgm_domain::library::{GameEntry, LibrarySource};

use super::game_dir_probe::GameDirProbe;
use super::lnk_parser::LnkParser;
use super::render_exe_selector::RenderExeSelector;

const MAX_SHORTCUTS: usize = 500;
const MAX_DEPTH: usize = 3;

/// Discovers standalone / repack / portable games from Desktop and Start Menu
/// `.lnk` shortcuts, strictly gated by game-evidence checks.
pub struct ShortcutGameScanner;

impl ShortcutGameScanner {
    pub fn scan() -> Vec<GameEntry> {
        let roots = default_shortcut_roots();
        Self::scan_roots(&roots)
    }

    pub fn scan_roots(roots: &[PathBuf]) -> Vec<GameEntry> {
        let mut games = Vec::new();
        let mut seen = HashSet::new();
        let mut remaining = MAX_SHORTCUTS;

        for root in roots {
            if remaining == 0 || !root.is_dir() {
                continue;
            }
            let mut stack = vec![(root.clone(), 0_usize)];
            while let Some((dir, depth)) = stack.pop() {
                if remaining == 0 {
                    break;
                }
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    if remaining == 0 {
                        break;
                    }
                    let path = entry.path();
                    let Ok(meta) = std::fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if is_reparse_point(&meta) {
                        continue;
                    }
                    if meta.is_dir() {
                        if depth < MAX_DEPTH {
                            stack.push((path, depth + 1));
                        }
                        continue;
                    }
                    if !meta.is_file()
                        || path
                            .extension()
                            .is_none_or(|ext| !ext.eq_ignore_ascii_case("lnk"))
                    {
                        continue;
                    }
                    remaining -= 1;
                    if let Some(game) = entry_from_shortcut(&path)
                        && seen.insert(super::path_key(&game.install_directory))
                    {
                        games.push(game);
                    }
                }
            }
        }
        games
    }
}

fn default_shortcut_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        roots.push(PathBuf::from(profile).join("Desktop"));
    }
    if let Some(public) = std::env::var_os("PUBLIC") {
        roots.push(PathBuf::from(public).join("Desktop"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(program_data) = std::env::var_os("ProgramData") {
        roots.push(
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    roots
}

fn entry_from_shortcut(shortcut: &Path) -> Option<GameEntry> {
    let title = shortcut.file_stem()?.to_string_lossy().trim().to_string();
    if title.is_empty() || title_looks_non_game(&title) {
        return None;
    }

    let parsed = LnkParser::parse_file(shortcut)?;
    let target_exe = parsed.target.filter(|path| path.is_file()).filter(|path| {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    });

    let install_directory = if let Some(exe) = target_exe.as_deref() {
        if GameDirProbe::is_ignored_path(exe) || GameDirProbe::has_launcher_stem(exe) {
            return None;
        }
        GameDirProbe::resolve_root_from_exe(exe)?
    } else {
        let wd = parsed.working_dir.filter(|dir| dir.is_dir())?;
        if GameDirProbe::is_ignored_path(&wd) || wd.parent().is_none() {
            return None;
        }
        wd
    };

    if GameDirProbe::is_ignored_path(&install_directory) {
        return None;
    }

    let render = RenderExeSelector::select(&install_directory)?;
    if !GameDirProbe::has_game_evidence(&install_directory, &render.path) {
        return None;
    }

    GameDirProbe::build_entry(title, LibrarySource::Loose, install_directory, render.path)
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

fn title_looks_non_game(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    ["uninstall", "readme", "manual", "website", "卸载", "说明"]
        .iter()
        .any(|token| lower.contains(token))
}
