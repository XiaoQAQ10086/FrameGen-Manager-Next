use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};

use fgm_domain::deployment::DeploymentState;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::library::{GameEntry, LibrarySource};

use crate::deployment::DeploymentSummary;
use crate::hashing::sha256_hex;
use crate::paths::AppPaths;
use crate::platform::file_version::product_name;
use crate::platform::{DriveRoots, normalize_display_path};
use crate::process::ProcessLauncher;

use super::graphics_api_detector::GraphicsApiDetector;
use super::library_cache::LibraryCache;
use super::library_scanner::LibraryScanner;
use super::library_store::LibraryStore;
use super::path_key;
use super::steam_game_scanner::SteamGameScanner;
use super::steam_launcher::launch_steam_app;
use super::steam_locator::SteamLocator;

/// Library cache operations: scanning with manual entries, manual add, launch.
pub struct LibraryService;

impl LibraryService {
    pub fn scan(paths: &AppPaths) -> Result<Vec<GameEntry>, AppError> {
        Self::scan_with_progress(paths, |_, _, _| {})
    }

    /// Same as `scan`, forwarding launcher phases and game counts to the UI.
    pub fn scan_with_progress(
        paths: &AppPaths,
        report: impl FnMut(&'static str, usize, usize),
    ) -> Result<Vec<GameEntry>, AppError> {
        let cancelled = AtomicBool::new(false);
        Self::scan_with_progress_cancelled(paths, &cancelled, report)
    }

    pub fn scan_with_progress_cancelled(
        paths: &AppPaths,
        cancelled: &AtomicBool,
        report: impl FnMut(&'static str, usize, usize),
    ) -> Result<Vec<GameEntry>, AppError> {
        let store = Self::store(paths);
        let mut cache = store.load()?;
        let manual: Vec<GameEntry> = cache
            .games
            .iter()
            .filter(|game| game.is_manual)
            .cloned()
            .collect();

        let scanned = LibraryScanner::scan_system_with_progress_cancelled(
            &DriveRoots::roots(),
            Some(cancelled),
            report,
        );
        cache.schema_version = 1;
        let mut games = merge(manual, scanned);
        apply_overrides(&mut games, &cache.target_overrides);
        cache.games = games;
        cache.normalize_paths();
        store.save(&cache)?;
        mark_paths_normalized(store.path());
        Ok(visible(&cache))
    }

    pub fn list(paths: &AppPaths) -> Vec<GameEntry> {
        let store = Self::store(paths);
        let mut cache = load_normalized(&store);
        // C# applied per-game target overrides when listing; keep that behavior
        // so a corrected render executable is used immediately.
        apply_overrides(&mut cache.games, &cache.target_overrides);
        visible(&cache)
    }

    /// Games the user removed from the library but whose records are kept.
    pub fn removed(paths: &AppPaths) -> Vec<GameEntry> {
        let store = Self::store(paths);
        let cache = load_normalized(&store);
        cache
            .games
            .into_iter()
            .filter(|game| cache.ignored_ids.contains(&game.id))
            .collect()
    }

    pub fn remove(paths: &AppPaths, game_id: &str) -> Result<(), AppError> {
        let store = Self::store(paths);
        let mut cache = store.load()?;
        if !cache.games.iter().any(|game| game.id == game_id) {
            return Err(AppError::new(ErrorCode::FileNotFound).with("gameId", game_id.to_string()));
        }
        if !cache.ignored_ids.iter().any(|id| id == game_id) {
            cache.ignored_ids.push(game_id.to_string());
        }
        store.save(&cache)
    }

    pub fn restore_removed(paths: &AppPaths, game_id: &str) -> Result<(), AppError> {
        let store = Self::store(paths);
        let mut cache = store.load()?;
        cache.ignored_ids.retain(|id| id != game_id);
        store.save(&cache)
    }

    pub fn forget(paths: &AppPaths, game_id: &str) -> Result<(), AppError> {
        let store = Self::store(paths);
        let mut cache = store.load()?;
        cache.games.retain(|game| game.id != game_id);
        cache.ignored_ids.retain(|id| id != game_id);
        cache.target_overrides.remove(game_id);
        store.save(&cache)
    }

    pub fn add_manual(paths: &AppPaths, executable: &Path) -> Result<GameEntry, AppError> {
        let executable =
            normalize_display_path(&std::path::absolute(executable).map_err(|error| {
                AppError::new(ErrorCode::InvalidPath)
                    .with("path", executable.display().to_string())
                    .with("reason", error.to_string())
            })?);
        if !executable.is_file() {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("path", executable.display().to_string())
                .with("reason", "the selected executable does not exist"));
        }
        let is_exe = executable
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
        if !is_exe {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("path", executable.display().to_string())
                .with("reason", "select a Windows executable"));
        }
        let Some(directory) = executable.parent() else {
            return Err(AppError::new(ErrorCode::InvalidPath)
                .with("path", executable.display().to_string()));
        };
        let directory = directory.to_path_buf();

        let name = product_name(&executable)
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                executable
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Game".to_string());
        let graphics_api = GraphicsApiDetector::detect(&executable, &directory);
        let mut entry = GameEntry {
            id: manual_id(&executable),
            name,
            source: LibrarySource::Manual,
            install_directory: directory.clone(),
            render_exe: Some(executable),
            target_directory: directory,
            graphics_api,
            app_id: None,
            is_manual: true,
        };
        apply_steam_identity(&mut entry);

        let store = Self::store(paths);
        let mut cache = store.load()?;
        let key = path_key(&entry.install_directory);
        cache
            .games
            .retain(|game| game.id != entry.id && path_key(&game.install_directory) != key);
        cache.ignored_ids.retain(|id| id != &entry.id);
        cache.games.insert(0, entry.clone());
        store.save(&cache)?;
        Ok(entry)
    }

    /// Remembers the executable the user picked for a game and applies it to
    /// the cached entry, so rescans keep using it.
    pub fn set_target_override(
        paths: &AppPaths,
        game_id: &str,
        executable: &Path,
    ) -> Result<GameEntry, AppError> {
        let executable =
            normalize_display_path(&std::path::absolute(executable).map_err(|error| {
                AppError::new(ErrorCode::InvalidPath)
                    .with("path", executable.display().to_string())
                    .with("reason", error.to_string())
            })?);
        if !executable.is_file() {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("path", executable.display().to_string())
                .with("reason", "the selected executable does not exist"));
        }
        let Some(directory) = executable.parent().map(Path::to_path_buf) else {
            return Err(AppError::new(ErrorCode::InvalidPath)
                .with("path", executable.display().to_string()));
        };
        let store = Self::store(paths);
        let mut cache = store.load()?;
        let Some(game) = cache.games.iter_mut().find(|game| game.id == game_id) else {
            return Err(AppError::new(ErrorCode::FileNotFound).with("gameId", game_id.to_string()));
        };
        if path_key(&game.target_directory) != path_key(&directory) {
            ensure_nothing_deployed(paths, &game.target_directory)?;
            // REFramework is auxiliary and is recreated by the next deploy.
            // Remove our copy instead of leaving it behind in the old folder.
            crate::reframework::ReframeworkService::uninstall(&game.target_directory, paths)?;
        }
        let graphics_api = GraphicsApiDetector::detect(&executable, &directory);
        let was_manual = matches!(game.source, LibrarySource::Manual);
        game.render_exe = Some(executable.clone());
        game.target_directory = directory;
        game.graphics_api = graphics_api;
        if was_manual {
            game.install_directory = game.target_directory.clone();
        }
        apply_steam_identity(&mut *game);
        let updated = game.clone();
        cache
            .target_overrides
            .insert(game_id.to_string(), executable.display().to_string());
        store.save(&cache)?;
        Ok(updated)
    }

    /// Persists a user-selected graphics API for a game entry.
    pub fn set_graphics_api(
        paths: &AppPaths,
        game_id: &str,
        api: fgm_domain::library::GraphicsApi,
    ) -> Result<GameEntry, AppError> {
        let store = Self::store(paths);
        let mut cache = store.load()?;
        let Some(game) = cache.games.iter_mut().find(|game| game.id == game_id) else {
            return Err(AppError::new(ErrorCode::FileNotFound).with("gameId", game_id.to_string()));
        };
        game.graphics_api = api;
        let updated = game.clone();
        store.save(&cache)?;
        Ok(updated)
    }

    /// Launches through the store's protocol handler; the UI never supplies paths.
    pub fn launch(paths: &AppPaths, game_id: &str) -> Result<(), AppError> {
        let game = Self::list(paths)
            .into_iter()
            .find(|game| game.id == game_id)
            .ok_or_else(|| {
                AppError::new(ErrorCode::FileNotFound).with("gameId", game_id.to_string())
            })?;

        match game.source {
            LibrarySource::Steam => {
                let app_id = game.app_id.as_deref().ok_or_else(|| {
                    AppError::new(ErrorCode::InvalidArgument)
                        .with("gameId", game_id.to_string())
                        .with("reason", "the Steam app id is missing")
                })?;
                if !app_id.chars().all(|character| character.is_ascii_digit()) {
                    return Err(AppError::new(ErrorCode::InvalidArgument)
                        .with("gameId", game_id.to_string()));
                }
                launch_steam_app(app_id, game.render_exe, game.install_directory)
            }
            LibrarySource::Epic => {
                let app_name = game.app_id.as_deref().ok_or_else(|| {
                    AppError::new(ErrorCode::InvalidArgument)
                        .with("gameId", game_id.to_string())
                        .with("reason", "the Epic app name is missing")
                })?;
                if !app_name
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
                {
                    return Err(AppError::new(ErrorCode::InvalidArgument)
                        .with("gameId", game_id.to_string()));
                }
                ProcessLauncher::open_protocol(&format!(
                    "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
                ))
            }
            LibrarySource::Xbox => Err(AppError::new(ErrorCode::InvalidArgument)
                .with("gameId", game_id.to_string())
                .with("reason", "Xbox games must be started from the Xbox app")),
            LibrarySource::Manual | LibrarySource::WeGame | LibrarySource::Loose => {
                let executable: PathBuf = game.render_exe.ok_or_else(|| {
                    AppError::new(ErrorCode::FileNotFound)
                        .with("gameId", game_id.to_string())
                        .with("reason", "no render executable is known")
                })?;
                let target = resolve_launch_target(&executable);
                let directory = target.parent().map(Path::to_path_buf);
                ProcessLauncher::launch_detached(&target, directory.as_deref())
            }
        }
    }

    fn store(paths: &AppPaths) -> LibraryStore {
        LibraryStore::new(paths.library().join("library.json"))
    }
}

/// Resolves the actual process to spawn for standalone/manual titles.
///
/// Kuro's Wuthering Waves client (`Client-Win64-Shipping.exe`) crashes at
/// startup unless launched through its top-level `launcher.exe`.
pub fn resolve_launch_target(executable: &Path) -> PathBuf {
    let is_kuro_shipping = executable
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("client-win64-shipping.exe"));
    if is_kuro_shipping
        && is_client_binaries_win64(executable)
        && let Some(dir) = executable.parent()
    {
        for ancestor in dir.ancestors().skip(1).take(4) {
            let launcher = ancestor.join("launcher.exe");
            if launcher.is_file() {
                return launcher;
            }
        }
    }
    executable.to_path_buf()
}

fn is_client_binaries_win64(executable: &Path) -> bool {
    let mut parents = executable
        .parent()
        .into_iter()
        .flat_map(|dir| dir.ancestors().take(3))
        .filter_map(|dir| dir.file_name().and_then(|name| name.to_str()));
    let win64 = parents
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("win64"));
    let binaries = parents
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("binaries"));
    let client = parents
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("client"));
    win64 && binaries && client
}

/// A game added by hand may still be a Steam install. Remember its AppID so
/// the launch button uses `steam://rungameid` (online) instead of running the
/// executable directly (offline for Steamworks titles).
fn apply_steam_identity(entry: &mut GameEntry) {
    if !matches!(entry.source, LibrarySource::Manual | LibrarySource::Loose) {
        return;
    }
    let Some(executable) = entry.render_exe.as_deref() else {
        return;
    };
    let Some(steam_root) = SteamLocator::locate() else {
        return;
    };
    let Some(app) = SteamGameScanner::identify_executable(&steam_root, executable) else {
        return;
    };
    entry.source = LibrarySource::Steam;
    entry.app_id = Some(app.app_id);
    entry.install_directory = normalize_display_path(&app.install_directory);
}

fn normalized_stores() -> &'static Mutex<HashSet<PathBuf>> {
    static STORES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    STORES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn mark_paths_normalized(path: &Path) {
    if let Ok(mut set) = normalized_stores().lock() {
        set.insert(path.to_path_buf());
    }
}

/// Normalizes persisted game paths once per process so existing caches written
/// by older builds (e.g. `d:/steam\steamapps\...`) self-heal on first launch
/// without re-probing disk on every `list()` call.
fn load_normalized(store: &LibraryStore) -> LibraryCache {
    let mut cache = store.load().unwrap_or_default();
    let already_done = normalized_stores()
        .lock()
        .is_ok_and(|set| set.contains(store.path()));
    if !already_done {
        if cache.normalize_paths() {
            let _ = store.save(&cache);
        }
        mark_paths_normalized(store.path());
    }
    cache
}

/// Moving a target while files are deployed would orphan the old deployment.
fn ensure_nothing_deployed(paths: &AppPaths, target: &Path) -> Result<(), AppError> {
    for family in ["framegen.sm86", "smooth-motion", "dlss5", "anr"] {
        let state = DeploymentSummary::state(family, target, &paths.backups(), None)?;
        if !matches!(state, DeploymentState::NotDeployed) {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("family", family.to_string())
                .with(
                    "reason",
                    "restore existing deployments before changing the target executable",
                ));
        }
    }
    Ok(())
}

fn apply_overrides(
    games: &mut [GameEntry],
    overrides: &std::collections::BTreeMap<String, String>,
) {
    for game in games {
        let Some(path) = overrides.get(&game.id) else {
            continue;
        };
        let executable = PathBuf::from(path);
        let Some(directory) = executable.parent().map(Path::to_path_buf) else {
            continue;
        };
        game.render_exe = Some(executable);
        game.target_directory = directory;
    }
}

fn visible(cache: &LibraryCache) -> Vec<GameEntry> {
    cache
        .games
        .iter()
        .filter(|game| !cache.ignored_ids.contains(&game.id))
        .cloned()
        .collect()
}

fn merge(manual: Vec<GameEntry>, scanned: Vec<GameEntry>) -> Vec<GameEntry> {
    let mut games = manual;
    for game in scanned {
        let key = path_key(&game.install_directory);
        if games
            .iter()
            .any(|existing| path_key(&existing.install_directory) == key)
        {
            continue;
        }
        games.push(game);
    }
    games
}

fn manual_id(executable: &Path) -> String {
    let key = executable
        .to_string_lossy()
        .to_lowercase()
        .replace('/', "\\");
    format!("manual-{}", &sha256_hex(key.as_bytes())[..16])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_manual_entries_first_and_drops_duplicates() {
        let manual = GameEntry {
            id: "manual-1".into(),
            name: "Manual".into(),
            source: LibrarySource::Manual,
            install_directory: PathBuf::from("C:\\Games\\Same"),
            render_exe: None,
            target_directory: PathBuf::from("C:\\Games\\Same"),
            graphics_api: Default::default(),
            app_id: None,
            is_manual: true,
        };
        let scanned = GameEntry {
            id: "steam-1".into(),
            name: "Steam".into(),
            source: LibrarySource::Steam,
            install_directory: PathBuf::from("c:/games/same"),
            render_exe: None,
            target_directory: PathBuf::from("c:/games/same"),
            graphics_api: Default::default(),
            app_id: Some("42".into()),
            is_manual: false,
        };
        let ignored = GameEntry {
            id: "loose-ignored".into(),
            install_directory: PathBuf::from("D:\\Games\\Ignored"),
            ..scanned.clone()
        };

        let merged = merge(vec![manual.clone()], vec![scanned, ignored.clone()]);

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0], manual);
        assert_eq!(merged[1].id, "loose-ignored");
    }
}
