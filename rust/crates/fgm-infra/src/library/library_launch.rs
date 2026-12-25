use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::library::{GameEntry, LibrarySource};

use crate::paths::AppPaths;
use crate::platform::normalize_display_path;
use crate::process::ProcessLauncher;

use super::library_service::LibraryService;
use super::steam_game_scanner::SteamGameScanner;
use super::steam_launcher::launch_steam_app;
use super::steam_locator::SteamLocator;

/// Launches through the store's protocol handler; the UI never supplies paths.
pub(super) fn launch(paths: &AppPaths, game_id: &str) -> Result<(), AppError> {
    let game = LibraryService::list(paths)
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
            if app_id.is_empty() || !app_id.chars().all(|character| character.is_ascii_digit()) {
                return Err(
                    AppError::new(ErrorCode::InvalidArgument).with("gameId", game_id.to_string())
                );
            }
            launch_steam_app(app_id, game.render_exe, game.install_directory)
        }
        LibrarySource::Epic => {
            let app_name = game.app_id.as_deref().ok_or_else(|| {
                AppError::new(ErrorCode::InvalidArgument)
                    .with("gameId", game_id.to_string())
                    .with("reason", "the Epic app name is missing")
            })?;
            if app_name.is_empty()
                || !app_name
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
            {
                return Err(
                    AppError::new(ErrorCode::InvalidArgument).with("gameId", game_id.to_string())
                );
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
pub(super) fn apply_steam_identity(entry: &mut GameEntry) {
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
