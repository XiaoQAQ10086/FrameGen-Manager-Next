use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use fgm_domain::error::{AppError, ErrorCode};

use crate::fs::AtomicFile;

use super::app_settings::AppSettings;

type CachedEntry = (Option<SystemTime>, AppSettings);

static SETTINGS_CACHE: LazyLock<Mutex<HashMap<PathBuf, CachedEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn file_modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

/// Reads and writes `config/app.json` with a mtime-validated memory cache.
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<AppSettings, AppError> {
        let modified = file_modified(&self.path);
        if modified.is_some()
            && let Ok(cache) = SETTINGS_CACHE.lock()
            && let Some((cached_mtime, cached_settings)) = cache.get(&self.path)
            && *cached_mtime == modified
        {
            return Ok(cached_settings.clone());
        }

        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Ok(mut cache) = SETTINGS_CACHE.lock() {
                    cache.remove(&self.path);
                }
                return Ok(AppSettings::default());
            }
            Err(error) => return Err(io_error(&self.path, error)),
        };

        let settings = match serde_json::from_slice::<AppSettings>(&bytes) {
            Ok(mut settings) => {
                // Schema 3 had no theme UI and always wrote `light`. Treat that
                // as "follow the OS" once, while keeping an explicit choice in
                // newer files untouched.
                let mut changed = false;
                if settings.schema_version < 4 {
                    if settings.theme == "light" {
                        settings.theme = "system".to_string();
                    }
                    settings.schema_version = 4;
                    changed = true;
                }
                if !matches!(settings.theme.as_str(), "system" | "light" | "dark") {
                    settings.theme = "system".to_string();
                    changed = true;
                }
                if changed {
                    let _ = self.save(&settings);
                }
                settings
            }
            Err(_) => {
                let bad = self.path.with_extension("json.bad");
                let _ = std::fs::remove_file(&bad);
                let _ = std::fs::rename(&self.path, bad);
                AppSettings::default()
            }
        };

        let refreshed_mtime = file_modified(&self.path);
        if let Ok(mut cache) = SETTINGS_CACHE.lock() {
            cache.insert(self.path.clone(), (refreshed_mtime, settings.clone()));
        }
        Ok(settings)
    }

    pub fn save(&self, settings: &AppSettings) -> Result<(), AppError> {
        let bytes = serde_json::to_vec_pretty(settings).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&self.path, &bytes)?;
        let modified = file_modified(&self.path);
        if let Ok(mut cache) = SETTINGS_CACHE.lock() {
            cache.insert(self.path.clone(), (modified, settings.clone()));
        }
        Ok(())
    }
}

fn io_error(path: &Path, error: std::io::Error) -> AppError {
    let code = match error.kind() {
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
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn caches_saved_settings_and_invalidates_on_mtime_or_removal() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fgm-settings-cache-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.json");
        let store = SettingsStore::new(&path);

        let first = AppSettings {
            theme: "dark".to_string(),
            local_covers_only: true,
            ..AppSettings::default()
        };
        store.save(&first).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.theme, "dark");
        assert!(loaded.local_covers_only);

        let updated = AppSettings {
            theme: "light".to_string(),
            local_covers_only: false,
            ..AppSettings::default()
        };
        std::fs::write(&path, serde_json::to_vec_pretty(&updated).unwrap()).unwrap();
        let future = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(future)
            .unwrap();
        let reloaded = store.load().unwrap();
        assert_eq!(reloaded.theme, "light");
        assert!(!reloaded.local_covers_only);

        std::fs::remove_file(&path).unwrap();
        let defaults = store.load().unwrap();
        assert_eq!(defaults.theme, "system");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
