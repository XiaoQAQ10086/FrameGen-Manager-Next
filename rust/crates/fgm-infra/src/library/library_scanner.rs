use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use fgm_domain::library::GameEntry;

use crate::platform::normalize_display_path_cached;

use super::epic_game_scanner::EpicGameScanner;
use super::epic_locator::EpicLocator;
use super::launcher_registry_scanner::LauncherRegistryScanner;
use super::loose_game_scanner::LooseGameScanner;
use super::nvidia_app_scanner::NvidiaAppScanner;
use super::shortcut_game_scanner::ShortcutGameScanner;
use super::steam_game_scanner::SteamGameScanner;
use super::steam_locator::SteamLocator;
use super::uninstall_game_scanner::UninstallGameScanner;
use super::xbox_game_scanner::XboxGameScanner;

/// Aggregates Steam, Epic and loose-folder results with install-directory dedup.
pub struct LibraryScanner;

impl LibraryScanner {
    pub fn scan(roots: &[PathBuf]) -> Vec<GameEntry> {
        let steam = SteamLocator::locate();
        let epic = EpicLocator::manifests_directory();
        Self::scan_with(steam.as_deref(), epic.as_deref(), roots)
    }

    pub fn scan_with(
        steam_root: Option<&Path>,
        epic_manifests: Option<&Path>,
        roots: &[PathBuf],
    ) -> Vec<GameEntry> {
        Self::scan_with_progress(steam_root, epic_manifests, roots, |_, _, _| {})
    }

    /// Scans every launcher and reports `(phase, completed_sources, found)` as
    /// each source starts, so the UI can show progress instead of a spinner.
    pub fn scan_with_progress(
        steam_root: Option<&Path>,
        epic_manifests: Option<&Path>,
        roots: &[PathBuf],
        report: impl FnMut(&'static str, usize, usize),
    ) -> Vec<GameEntry> {
        Self::scan_with_progress_cancelled(steam_root, epic_manifests, roots, None, report)
    }

    pub fn scan_with_progress_cancelled(
        steam_root: Option<&Path>,
        epic_manifests: Option<&Path>,
        roots: &[PathBuf],
        cancelled: Option<&AtomicBool>,
        mut report: impl FnMut(&'static str, usize, usize),
    ) -> Vec<GameEntry> {
        let mut games = Vec::new();
        let mut seen_dirs = HashSet::new();
        let mut seen_exes = HashSet::new();
        let mut completed = 0;

        report("steam", completed, games.len());
        if let Some(steam_root) = steam_root {
            append(
                &mut games,
                &mut seen_dirs,
                &mut seen_exes,
                SteamGameScanner::scan(steam_root),
            );
        }
        completed += 1;
        if is_cancelled(cancelled) {
            report("finalizing", completed, games.len());
            return games;
        }

        report("epic", completed, games.len());
        if let Some(epic_manifests) = epic_manifests {
            append(
                &mut games,
                &mut seen_dirs,
                &mut seen_exes,
                EpicGameScanner::scan(epic_manifests),
            );
        }
        completed += 1;
        if is_cancelled(cancelled) {
            report("finalizing", completed, games.len());
            return games;
        }

        report("xbox", completed, games.len());
        append(
            &mut games,
            &mut seen_dirs,
            &mut seen_exes,
            XboxGameScanner::scan(roots),
        );
        completed += 1;
        if is_cancelled(cancelled) {
            report("finalizing", completed, games.len());
            return games;
        }

        report("loose", completed, games.len());
        append(
            &mut games,
            &mut seen_dirs,
            &mut seen_exes,
            LooseGameScanner::scan_cancelled(roots, cancelled),
        );
        completed += 1;

        report("finalizing", completed, games.len());
        games
    }

    /// Full zero-config system scan: Steam, Epic, third-party launchers
    /// (GOG/Ubisoft/EA/Riot/Battle.net/Tencent/HoYoverse), Xbox, NVIDIA App
    /// index, Uninstall & Shortcuts, and expanded loose/drive-root folders.
    pub fn scan_system_with_progress_cancelled(
        roots: &[PathBuf],
        cancelled: Option<&AtomicBool>,
        mut report: impl FnMut(&'static str, usize, usize),
    ) -> Vec<GameEntry> {
        let steam_root = SteamLocator::locate();
        let epic_manifests = EpicLocator::manifests_directory();
        let mut games = Vec::new();
        let mut seen_dirs = HashSet::new();
        let mut seen_exes = HashSet::new();
        let mut completed = 0;

        for phase in [
            "steam",
            "epic",
            "launchers",
            "xbox",
            "nvidia",
            "system",
            "loose",
        ] {
            report(phase, completed, games.len());
            let entries = match phase {
                "steam" => SteamGameScanner::scan_roots(steam_root.as_deref(), roots),
                "epic" => epic_manifests
                    .as_deref()
                    .map(EpicGameScanner::scan)
                    .unwrap_or_default(),
                "launchers" => LauncherRegistryScanner::scan(),
                "xbox" => XboxGameScanner::scan(roots),
                "nvidia" => NvidiaAppScanner::scan(),
                "system" => {
                    let mut out = UninstallGameScanner::scan();
                    out.extend(ShortcutGameScanner::scan());
                    out
                }
                "loose" => LooseGameScanner::scan_cancelled(roots, cancelled),
                _ => Vec::new(),
            };
            append(&mut games, &mut seen_dirs, &mut seen_exes, entries);
            completed += 1;
            if is_cancelled(cancelled) {
                break;
            }
        }

        report("finalizing", completed, games.len());
        games
    }
}

fn is_cancelled(cancelled: Option<&AtomicBool>) -> bool {
    cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
}

fn append(
    games: &mut Vec<GameEntry>,
    seen_dirs: &mut HashSet<String>,
    seen_exes: &mut HashSet<String>,
    entries: Vec<GameEntry>,
) {
    let mut path_cache = HashMap::new();
    for mut entry in entries {
        entry.install_directory =
            normalize_display_path_cached(&entry.install_directory, &mut path_cache);
        entry.target_directory =
            normalize_display_path_cached(&entry.target_directory, &mut path_cache);
        entry.render_exe = entry
            .render_exe
            .map(|exe| normalize_display_path_cached(&exe, &mut path_cache));
        let dir_key = super::path_key(&entry.install_directory);
        let exe_key = entry.render_exe.as_deref().map(super::path_key);
        if seen_dirs.contains(&dir_key)
            || exe_key.as_ref().is_some_and(|key| seen_exes.contains(key))
        {
            continue;
        }
        seen_dirs.insert(dir_key);
        if let Some(key) = exe_key {
            seen_exes.insert(key);
        }
        games.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fgm_domain::library::{GraphicsApi, LibrarySource};
    use std::path::PathBuf;

    #[test]
    fn deduplicates_mixed_separators_and_case() {
        let entry = |path: &str| GameEntry {
            id: path.to_string(),
            name: "Game".to_string(),
            source: LibrarySource::Steam,
            install_directory: PathBuf::from(path),
            render_exe: None,
            target_directory: PathBuf::from(path),
            graphics_api: GraphicsApi::Unknown,
            app_id: None,
            is_manual: false,
        };
        let mut games = Vec::new();
        let mut seen_dirs = HashSet::new();
        let mut seen_exes = HashSet::new();

        append(
            &mut games,
            &mut seen_dirs,
            &mut seen_exes,
            vec![
                entry("d:/steam/steamapps/common/Game"),
                entry("D:\\Steam\\steamapps\\common\\Game"),
            ],
        );

        assert_eq!(games.len(), 1);
    }
}
