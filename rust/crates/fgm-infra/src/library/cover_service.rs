use std::path::PathBuf;

use fgm_domain::error::AppError;
use fgm_domain::library::{GameEntry, LibrarySource};

use crate::net::Downloader;
use crate::paths::AppPaths;

use super::cover_local::find_local_cover;

/// Downloads and caches Steam library covers.
pub struct CoverService;

/// GDI+ icon extraction is serialized; cached files and HTTP downloads can run
/// concurrently so a large library starts painting instantly.
static ICON_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const MISS_TTL_SECONDS: u64 = 24 * 60 * 60;

impl CoverService {
    pub fn cover(
        paths: &AppPaths,
        game: &GameEntry,
        allow_network: bool,
    ) -> Result<Option<PathBuf>, AppError> {
        let online = allow_network && crate::net::is_online();
        let marker = miss_marker(paths, game);
        if online && is_recent_miss(&marker) {
            return Ok(icon_cover(paths, game));
        }
        let art = if let Some(path) = steam_cover(paths, game, online)? {
            Some(path)
        } else if online {
            log_cover(paths, "request", game);
            search_cover(paths, game)
        } else {
            None
        };
        if art.is_some() {
            let _ = std::fs::remove_file(&marker);
            return Ok(art);
        }
        if online {
            // Persist negative lookup even when an EXE icon fallback exists so
            // subsequent launches skip repeated failed store queries.
            let _ = crate::fs::AtomicFile::write(&marker, b"1");
        }
        Ok(icon_cover(paths, game))
    }
}

fn miss_marker(paths: &AppPaths, game: &GameEntry) -> PathBuf {
    paths
        .cache()
        .join("covers")
        .join(format!("miss-{}", text_hash(&game.id)))
}

fn is_recent_miss(path: &std::path::Path) -> bool {
    let Ok(modified) = path.metadata().and_then(|metadata| metadata.modified()) else {
        return false;
    };
    let Ok(age) = std::time::SystemTime::now().duration_since(modified) else {
        return false;
    };
    age.as_secs() < MISS_TTL_SECONDS
}

/// Steam store/local artwork; `None` when the game has no usable Steam art.
fn steam_cover(
    paths: &AppPaths,
    game: &GameEntry,
    online: bool,
) -> Result<Option<PathBuf>, AppError> {
    {
        if game.source != LibrarySource::Steam {
            return Ok(None);
        }
        let Some(app_id) = game
            .app_id
            .as_deref()
            .filter(|id| !id.is_empty() && id.chars().all(|character| character.is_ascii_digit()))
        else {
            return Ok(None);
        };

        let directory = paths.cache().join("covers");
        // The C# build cached downloads as `<appid>_2x.jpg`; reuse them so
        // upgrades keep their artwork without going online again.
        for name in [format!("{app_id}_2x.jpg"), format!("{app_id}.jpg")] {
            let cached = directory.join(name);
            if cached
                .metadata()
                .is_ok_and(|metadata| metadata.len() > 1024)
            {
                return Ok(Some(cached));
            }
        }
        if let Some(local) = find_local_cover(game, app_id) {
            return Ok(Some(local));
        }
        if !online {
            return Ok(None);
        }

        std::fs::create_dir_all(&directory).map_err(|error| {
            AppError::new(fgm_domain::error::ErrorCode::Internal)
                .with("path", directory.display().to_string())
                .with("reason", error.to_string())
        })?;
        let path = directory.join(format!("{app_id}.jpg"));
        // Try fast CDN image URLs before hitting store.steampowered.com/api/appdetails,
        // which is slower and more frequently rate-limited/blocked.
        let urls = [
            format!(
                "https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
            ),
            format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg"),
            format!(
                "https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id}/header.jpg"
            ),
            format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/capsule_616x353.jpg"
            ),
        ];
        for url in urls {
            if Downloader::download_fast(&url, &path).is_ok()
                && path.metadata().is_ok_and(|metadata| metadata.len() > 1024)
            {
                return Ok(Some(path));
            }
            let _ = std::fs::remove_file(&path);
        }
        if let Some(path) = appdetails_cover(paths, app_id) {
            return Ok(Some(path));
        }
        Ok(None)
    }
}

/// Store search by title, used when the launcher id has no usable artwork.
fn search_cover(paths: &AppPaths, game: &GameEntry) -> Option<PathBuf> {
    let mut names = vec![game.name.clone()];
    let trimmed = game
        .name
        .trim_end_matches(" Demo")
        .trim_end_matches(" demo")
        .trim()
        .to_string();
    if trimmed != game.name && trimmed.len() > 3 {
        names.push(trimmed);
    }
    if let Some(executable) = game.render_exe.as_deref()
        && let Some(product) = crate::platform::product_name(executable)
    {
        let product = product.trim().to_string();
        let lower = product.to_lowercase();
        if product.len() > 3
            && lower != "game"
            && lower != "launcher"
            && !product.contains('%')
            && !names.contains(&product)
        {
            names.push(product);
        }
    }
    for name in names {
        if let Some(path) = search_cover_name(paths, &name) {
            return Some(path);
        }
    }
    None
}

fn search_cover_name(paths: &AppPaths, name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.len() < 3 {
        return None;
    }
    let directory = paths.cache().join("covers");
    std::fs::create_dir_all(&directory).ok()?;
    let key = text_hash(name);
    let destination = directory.join(format!("search-{key}.jpg"));
    if destination
        .metadata()
        .is_ok_and(|metadata| metadata.len() > 1024)
    {
        return Some(destination);
    }
    let query = percent_encode(name);
    let json_path = directory.join(format!("search-{key}.json"));
    let url =
        format!("https://store.steampowered.com/api/storesearch/?term={query}&l=english&cc=US");
    if Downloader::download_fast(&url, &json_path).is_err() {
        let _ = std::fs::remove_file(&json_path);
        return None;
    }
    let search = std::fs::read_to_string(&json_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("items")
                .and_then(|items| items.as_array())
                .and_then(|items| items.first())
                .cloned()
        });
    let _ = std::fs::remove_file(&json_path);
    let search = search?;
    let app_id = search.get("id").and_then(|id| id.as_u64())?;
    let urls = [
        format!(
            "https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
        ),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg"),
        format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id}/header.jpg"),
    ];
    for url in urls {
        if Downloader::download_fast(&url, &destination).is_ok()
            && destination
                .metadata()
                .is_ok_and(|metadata| metadata.len() > 1024)
        {
            return Some(destination);
        }
        let _ = std::fs::remove_file(&destination);
    }
    None
}

fn text_hash(value: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in value.trim().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn percent_encode(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

/// Last resort: the executable's own icon, cached as PNG.
fn icon_cover(paths: &AppPaths, game: &GameEntry) -> Option<PathBuf> {
    let Some(executable) = game.render_exe.as_deref() else {
        log_cover(paths, "missing render exe", game);
        return None;
    };
    if !executable.is_file() {
        log_cover(paths, "render exe not found", game);
        return None;
    }
    let directory = paths.cache().join("icons");
    std::fs::create_dir_all(&directory).ok()?;
    let hash = path_hash(executable);
    let destination = directory.join(format!("{hash}.png"));
    if destination
        .metadata()
        .is_ok_and(|metadata| metadata.len() > 0)
    {
        return Some(destination);
    }
    let _guard = ICON_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    if let Err(error) = crate::platform::extract_exe_icon(executable, &destination) {
        log_cover(paths, &format!("icon extract failed: {error:?}"), game);
        return None;
    }
    destination
        .metadata()
        .is_ok_and(|metadata| metadata.len() > 0)
        .then_some(destination)
}

fn log_cover(paths: &AppPaths, reason: &str, game: &GameEntry) {
    let log = crate::logging::OperationLog::new(paths.logs().join("fgm.log"));
    let _ = log.append(
        0,
        "debug",
        "cover fallback",
        &[("game", &game.name), ("reason", reason)],
    );
}

fn path_hash(path: &std::path::Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Uses the public appdetails endpoint, which exposes hashed CDN paths that
/// still work for demos (their plain `header.jpg` URLs 404).
fn appdetails_cover(paths: &AppPaths, app_id: &str) -> Option<PathBuf> {
    let directory = paths.cache().join("covers");
    std::fs::create_dir_all(&directory).ok()?;
    let destination = directory.join(format!("{app_id}.jpg"));
    if destination
        .metadata()
        .is_ok_and(|metadata| metadata.len() > 1024)
    {
        return Some(destination);
    }
    let json_path = directory.join(format!("appdetails-{app_id}.json"));
    let url =
        format!("https://store.steampowered.com/api/appdetails?appids={app_id}&filters=basic");
    if Downloader::download_fast(&url, &json_path).is_err() {
        let _ = std::fs::remove_file(&json_path);
        return None;
    }
    let data = std::fs::read_to_string(&json_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get(app_id).cloned())
        .and_then(|entry| entry.get("data").cloned());
    let _ = std::fs::remove_file(&json_path);
    let data = data?;
    for key in ["header_image", "capsule_image", "capsule_imagev5"] {
        if let Some(url) = data.get(key).and_then(|value| value.as_str())
            && url.starts_with("http")
            && Downloader::download_fast(url, &destination).is_ok()
            && destination
                .metadata()
                .is_ok_and(|metadata| metadata.len() > 1024)
        {
            return Some(destination);
        }
        let _ = std::fs::remove_file(&destination);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use fgm_domain::library::GraphicsApi;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("fgm-cover-{name}-{nanos}"))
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
    fn reuses_the_csharp_cache_file() {
        let root = unique_dir("cache");
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        let cache = paths.cache().join("covers");
        std::fs::create_dir_all(&cache).unwrap();
        let cached = cache.join("123_2x.jpg");
        std::fs::write(&cached, vec![b'x'; 2048]).unwrap();
        let game = steam_game(root.join("steamapps").join("common").join("Game"));

        let found = CoverService::cover(&paths, &game, true).unwrap();

        assert_eq!(found, Some(cached));
        let _ = std::fs::remove_dir_all(root);
    }
}
