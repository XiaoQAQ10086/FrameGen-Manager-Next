use std::path::{Path, PathBuf};

use crate::fs::DeploymentKey;
use crate::library::{LibraryService, path_key};
use crate::paths::AppPaths;
use crate::smooth_motion::SmProfileStore;

/// True when the target directory belongs to a game that is still in the
/// library. A missing directory may only mean that an external drive is
/// offline, so its backups and locks must not be discarded in that case.
pub(super) fn target_is_library_game(paths: &AppPaths, target: &Path) -> bool {
    let games = LibraryService::list(paths);
    if games.is_empty() {
        return true;
    }
    let target = path_key(target);
    games.iter().any(|game| {
        let install = path_key(&game.install_directory);
        let game_target = path_key(&game.target_directory);
        target == game_target || target == install || target.starts_with(&format!("{install}\\"))
    })
}

/// Removes a backup manifest whose target directory no longer exists and whose
/// game is no longer in the library. This is the stale-record case left behind
/// by uninstalled games; valid deployments and offline drives are never touched.
pub(super) fn prune(paths: &AppPaths, family: &str, target: &Path, manifest_directory: &Path) {
    let backups = paths.backups();
    if manifest_directory.starts_with(&backups) {
        let _ = std::fs::remove_dir_all(manifest_directory);
        if let Some(parent) = manifest_directory.parent()
            && parent != backups
        {
            let _ = std::fs::remove_dir(parent);
        }
    }

    let Ok(key) = DeploymentKey::for_path(target) else {
        return;
    };
    let locks = paths.state().join("locks");
    for family in [
        family,
        "framegen",
        "framegen.sm86",
        "smooth-motion",
        "dlss5",
        "anr",
        "frayxel",
        "reframework",
    ] {
        let _ = std::fs::remove_file(locks.join(format!("{family}-{key}.lock")));
    }

    let profiles = SmProfileStore::new(paths.backups().join("sm-profiles"));
    let _ = profiles.delete(target);
    let bad: PathBuf = paths
        .backups()
        .join("sm-profiles")
        .join(format!("{key}.json.bad"));
    let _ = std::fs::remove_file(bad);
}
