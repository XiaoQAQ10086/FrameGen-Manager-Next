pub mod cover_service;
pub mod engine_detector;
pub mod epic_game_scanner;
pub mod epic_locator;
pub mod game_dir_probe;
pub mod graphics_api_detector;
pub mod launcher_registry_scanner;
pub mod library_cache;
pub mod library_scanner;
pub mod library_service;
pub mod library_store;
pub mod lnk_parser;
pub mod loose_game_scanner;
pub mod nvidia_app_scanner;
pub mod render_exe;
pub mod render_exe_selector;
pub mod shortcut_game_scanner;
pub mod steam_game_scanner;
pub mod steam_locator;
pub mod uninstall_game_scanner;
pub mod xbox_game_scanner;

mod cover_local;
mod library_launch;
mod steam_launcher;
mod valve_key_values;

pub use cover_service::CoverService;
pub use engine_detector::{EngineDetector, GameEngine};
pub use epic_game_scanner::EpicGameScanner;
pub use epic_locator::EpicLocator;
pub use game_dir_probe::GameDirProbe;
pub use graphics_api_detector::GraphicsApiDetector;
pub use launcher_registry_scanner::{LauncherCandidate, LauncherRegistryScanner};
pub use library_cache::LibraryCache;
pub use library_scanner::LibraryScanner;
pub use library_service::LibraryService;
pub use library_store::LibraryStore;
pub use lnk_parser::{LnkParser, ShortcutTarget};
pub use loose_game_scanner::LooseGameScanner;
pub use nvidia_app_scanner::NvidiaAppScanner;
pub use render_exe::RenderExe;
pub use render_exe_selector::RenderExeSelector;
pub use shortcut_game_scanner::ShortcutGameScanner;
pub use steam_game_scanner::{SteamAppIdentity, SteamGameScanner};
pub use steam_locator::SteamLocator;
pub use uninstall_game_scanner::{UninstallGameScanner, UninstallRecord};
pub use xbox_game_scanner::XboxGameScanner;

pub fn render_exe_for_target(
    paths: &crate::paths::AppPaths,
    target: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let key = path_key(target);
    LibraryService::list(paths)
        .into_iter()
        .find(|game| path_key(&game.target_directory) == key)
        .and_then(|game| game.render_exe)
}

pub(crate) fn path_key(path: &std::path::Path) -> String {
    let mut value = path.to_string_lossy().replace('/', "\\").to_lowercase();
    while value.len() > 3 && value.ends_with('\\') {
        value.pop();
    }
    value
}
