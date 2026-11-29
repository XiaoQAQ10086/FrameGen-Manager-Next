use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};

use crate::fs::AtomicFile;

use super::library_cache::LibraryCache;

/// Loads and saves `library/library.json` without touching game directories.
pub struct LibraryStore {
    path: PathBuf,
}

impl LibraryStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<LibraryCache, AppError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                if let Ok(cache) = serde_json::from_slice::<LibraryCache>(&bytes) {
                    // A C# cache quarantined on the first Rust launch leaves a
                    // valid but empty cache behind. Prefer the old data.
                    if cache.games.is_empty()
                        && cache.ignored_ids.is_empty()
                        && let Some(legacy) = self.load_legacy_backup()
                    {
                        return Ok(legacy);
                    }
                    return Ok(cache);
                }
                if let Some(cache) = LibraryCache::from_legacy_bytes(&bytes) {
                    let _ = self.save(&cache);
                    return Ok(cache);
                }
                if let Some(cache) = self.load_legacy_backup() {
                    return Ok(cache);
                }
                quarantine(&self.path);
                Ok(LibraryCache::default())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Some(cache) = self.load_legacy_backup() {
                    return Ok(cache);
                }
                Ok(LibraryCache::default())
            }
            Err(error) => Err(io_error(&self.path, error)),
        }
    }

    pub fn save(&self, cache: &LibraryCache) -> Result<(), AppError> {
        let bytes = serde_json::to_vec_pretty(cache).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&self.path, &bytes)
    }

    /// `library.json.bad` is what the Rust build wrote when it first met the
    /// C# cache; migrate it back once and keep a `.csharp.bak` copy.
    fn load_legacy_backup(&self) -> Option<LibraryCache> {
        let bad = self.path.with_extension("json.bad");
        let bytes = std::fs::read(&bad).ok()?;
        let cache = LibraryCache::from_legacy_bytes(&bytes)?;
        if self.save(&cache).is_ok() {
            let _ = std::fs::rename(&bad, self.path.with_extension("json.csharp.bak"));
        }
        Some(cache)
    }
}

fn quarantine(path: &Path) -> Option<PathBuf> {
    let mut bad = path.with_extension("json.bad");
    if bad.exists() {
        bad = path.with_extension("json.bad2");
    }
    std::fs::rename(path, &bad).ok().map(|()| bad)
}

fn io_error(path: &Path, error: std::io::Error) -> AppError {
    let code = match error.kind() {
        std::io::ErrorKind::NotFound => ErrorCode::FileNotFound,
        std::io::ErrorKind::PermissionDenied => ErrorCode::AccessDenied,
        _ => ErrorCode::Internal,
    };
    AppError::new(code)
        .with("path", path.display().to_string())
        .with("reason", error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const LEGACY: &[u8] = br#"{
      "schemaVersion": 1,
      "scanned": [
        {
          "id": "steam-42",
          "name": "Game",
          "launcher": "steam",
          "installDirectory": "C:\\Games\\Game",
          "renderExePath": "C:\\Games\\Game\\bin\\game.exe",
          "targetDirectory": "C:\\Games\\Game\\bin",
          "graphicsApi": "direct3D12",
          "appId": "42",
          "isManual": false
        }
      ],
      "manual": [],
      "ignoredIds": [],
      "targetOverrides": {}
    }"#;

    fn directory(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fgm-library-{name}-{stamp}"));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn migrates_a_csharp_library_file_in_place() {
        let directory = directory("migrate");
        let path = directory.join("library.json");
        std::fs::write(&path, LEGACY).unwrap();

        let cache = LibraryStore::new(&path).load().unwrap();

        assert_eq!(cache.games.len(), 1);
        assert_eq!(cache.games[0].id, "steam-42");
        assert_eq!(
            cache.games[0].target_directory,
            PathBuf::from("C:\\Games\\Game\\bin")
        );
        let rewritten = std::fs::read(&path).unwrap();
        assert!(serde_json::from_slice::<LibraryCache>(&rewritten).is_ok());
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn recovers_a_csharp_library_that_was_quarantined_as_bad() {
        let directory = directory("recover");
        let path = directory.join("library.json");
        std::fs::write(path.with_extension("json.bad"), LEGACY).unwrap();

        let cache = LibraryStore::new(&path).load().unwrap();

        assert_eq!(cache.games.len(), 1);
        assert_eq!(cache.games[0].id, "steam-42");
        assert!(path.is_file());
        assert!(!path.with_extension("json.bad").exists());
        assert!(path.with_extension("json.csharp.bak").is_file());
        let _ = std::fs::remove_dir_all(directory);
    }
}
