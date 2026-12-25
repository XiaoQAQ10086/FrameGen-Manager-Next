use std::path::PathBuf;

use fgm_domain::library::GameEntry;

use super::steam_locator::SteamLocator;

/// Looks for artwork Steam already downloaded for this app (new per-app folder
/// layout first, then the legacy flat cache and user grid files).
pub(super) fn find_local_cover(game: &GameEntry, app_id: &str) -> Option<PathBuf> {
    let install = game.install_directory.as_path();
    let steam_root = find_steam_root(install).or_else(SteamLocator::locate)?;
    let cache_root = steam_root.join("appcache").join("librarycache");
    let folder = cache_root.join(app_id);
    if let Some(path) = best_cover_in_dir(&folder, 1) {
        return Some(path);
    }

    for suffix in [
        "_library_600x900_2x.jpg",
        "_library_600x900_2x.png",
        "_library_600x900.jpg",
        "_library_600x900.png",
        "_header.jpg",
        "_library_hero.jpg",
    ] {
        let flat = cache_root.join(format!("{app_id}{suffix}"));
        if flat
            .metadata()
            .is_ok_and(|metadata| metadata.len() > 8 * 1024)
        {
            return Some(flat);
        }
    }

    let userdata = steam_root.join("userdata");
    let Ok(users) = std::fs::read_dir(&userdata) else {
        return None;
    };
    let grids: Vec<PathBuf> = users
        .flatten()
        .map(|user| user.path().join("config").join("grid"))
        .collect();
    for suffix in [
        "_library_600x900_2x.jpg",
        "_library_600x900_2x.png",
        "_library_600x900.jpg",
        "_library_600x900.png",
        "_header.jpg",
        "_library_hero.jpg",
    ] {
        // Multiple Steam users can share one install; prefer the newest file
        // instead of whichever user directory `read_dir` happens to return.
        let newest = grids
            .iter()
            .filter_map(|grid| {
                let candidate = grid.join(format!("{app_id}{suffix}"));
                let metadata = candidate.metadata().ok()?;
                (metadata.len() > 8 * 1024).then(|| (metadata.modified().ok(), candidate))
            })
            .max_by_key(|(modified, _)| *modified);
        if let Some((_, path)) = newest {
            return Some(path);
        }
    }
    None
}

fn best_cover_in_dir(folder: &std::path::Path, depth: u8) -> Option<PathBuf> {
    let entries = std::fs::read_dir(folder).ok()?;
    let mut best: Option<(u8, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0
                && let Some(sub) = best_cover_in_dir(&path, depth - 1)
                && let Some(rank) = local_cover_rank(&sub)
                && best.as_ref().is_none_or(|(best_rank, _)| rank < *best_rank)
            {
                best = Some((rank, sub));
            }
            continue;
        }
        let Some(rank) = local_cover_rank(&path) else {
            continue;
        };
        let usable = path
            .metadata()
            .is_ok_and(|metadata| metadata.len() > 8 * 1024);
        if usable && best.as_ref().is_none_or(|(best_rank, _)| rank < *best_rank) {
            best = Some((rank, path));
        }
    }
    best.map(|(_, path)| path)
}

fn local_cover_rank(path: &std::path::Path) -> Option<u8> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if !(name.ends_with(".jpg") || name.ends_with(".jpeg") || name.ends_with(".png")) {
        return None;
    }
    if name.starts_with("library_600x900_2x") {
        Some(1)
    } else if name.starts_with("library_600x900") || name.starts_with("library_capsule") {
        Some(0)
    } else if name.starts_with("header") {
        Some(2)
    } else if name.starts_with("library_hero") {
        Some(3)
    } else {
        None
    }
}

fn find_steam_root(install_directory: &std::path::Path) -> Option<PathBuf> {
    let mut directory = install_directory;
    for _ in 0..6 {
        if directory
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
        {
            let candidate = directory.parent()?;
            // Only the primary Steam install root contains `appcache` / `userdata`;
            // secondary library roots (e.g. D:\SteamLibrary) must fall through to
            // `SteamLocator::locate()`.
            if candidate.join("appcache").is_dir() || candidate.join("userdata").is_dir() {
                return Some(candidate.to_path_buf());
            }
            return None;
        }
        directory = directory.parent()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use fgm_domain::library::{GraphicsApi, LibrarySource};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("fgm-cover-local-{name}-{nanos}"))
    }

    fn steam_game(install: PathBuf) -> GameEntry {
        GameEntry {
            id: "steam:123".to_string(),
            name: "Test Game".to_string(),
            source: LibrarySource::Steam,
            install_directory: install.clone(),
            render_exe: None,
            target_directory: install,
            graphics_api: GraphicsApi::Unknown,
            app_id: Some("123".to_string()),
            is_manual: false,
        }
    }

    #[test]
    fn prefers_the_newest_user_grid_file() {
        let root = unique_dir("grid");
        let steam = root.join("steam");
        let install = steam.join("steamapps").join("common").join("Game");
        std::fs::create_dir_all(&install).unwrap();
        for (user, payload) in [("100", b'a'), ("200", b'b')] {
            let grid = steam
                .join("userdata")
                .join(user)
                .join("config")
                .join("grid");
            std::fs::create_dir_all(&grid).unwrap();
            std::fs::write(grid.join("123_library_600x900.jpg"), [payload; 9000]).unwrap();
        }
        let newest = steam
            .join("userdata")
            .join("200")
            .join("config")
            .join("grid")
            .join("123_library_600x900.jpg");
        let newer = SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&newest)
            .unwrap()
            .set_modified(newer)
            .unwrap();

        let found = find_local_cover(&steam_game(install), "123");

        assert_eq!(found, Some(newest));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn finds_nested_hashed_steam_library_cover() {
        let root = unique_dir("nested");
        let steam = root.join("steam");
        let install = steam.join("steamapps").join("common").join("Game");
        let nested = steam
            .join("appcache")
            .join("librarycache")
            .join("123")
            .join("abcdef123456");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        let art = nested.join("library_capsule.jpg");
        std::fs::write(&art, [b'k'; 9000]).unwrap();

        let found = find_local_cover(&steam_game(install), "123");

        assert_eq!(found, Some(art));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn skips_secondary_steam_library_without_appcache_or_userdata() {
        let root = unique_dir("secondary");
        let install = root
            .join("SteamLibrary")
            .join("steamapps")
            .join("common")
            .join("Game");
        std::fs::create_dir_all(&install).unwrap();

        assert_eq!(find_steam_root(&install), None);
        let _ = std::fs::remove_dir_all(root);
    }
}
