use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::paths::AppPaths;

/// One deferred `ReShade.ini` hotkey write.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyRequest {
    // C# 2.x used `targetDirectory`; keep reading its queue after an upgrade.
    #[serde(alias = "targetDirectory")]
    pub target_dir: String,
    #[serde(default)]
    pub exe_path: Option<String>,
    pub virtual_key: u32,
}

/// `state/hotkey-queue.json`: retried by the UI every 30 seconds.
pub struct HotkeyQueue;

impl HotkeyQueue {
    pub fn path(paths: &AppPaths) -> PathBuf {
        paths.state().join("hotkey-queue.json")
    }

    /// Queued key for a target directory, matching case and separators.
    pub fn pending(paths: &AppPaths, target_directory: &Path) -> Option<u32> {
        let key = normalized(target_directory);
        Self::load(paths)
            .ok()?
            .into_iter()
            .find(|entry| normalized(Path::new(&entry.target_dir)) == key)
            .map(|entry| entry.virtual_key)
    }

    pub fn load(paths: &AppPaths) -> Result<Vec<HotkeyRequest>, AppError> {
        let path = Self::path(paths);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(AppError::new(ErrorCode::FileNotFound)
                    .with("path", path.display().to_string())
                    .with("reason", error.to_string()));
            }
        };
        serde_json::from_slice(&bytes).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", path.display().to_string())
                .with("reason", error.to_string())
        })
    }

    pub fn save(paths: &AppPaths, entries: &[HotkeyRequest]) -> Result<(), AppError> {
        let path = Self::path(paths);
        if entries.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(entries).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&path, &bytes)
    }

    pub fn enqueue(
        paths: &AppPaths,
        target_directory: &Path,
        exe_path: Option<&Path>,
        virtual_key: u32,
    ) -> Result<(), AppError> {
        let mut entries = Self::load(paths)?;
        let key = normalized(target_directory);
        entries.retain(|entry| normalized(Path::new(&entry.target_dir)) != key);
        entries.push(HotkeyRequest {
            target_dir: target_directory.to_string_lossy().into_owned(),
            exe_path: exe_path.map(|path| path.to_string_lossy().into_owned()),
            virtual_key,
        });
        Self::save(paths, &entries)
    }

    /// Drops a queued write after the same key was applied directly, so an
    /// older queued value cannot overwrite the newer choice later.
    pub fn remove(paths: &AppPaths, target_directory: &Path) {
        let Ok(mut entries) = Self::load(paths) else {
            return;
        };
        let key = normalized(target_directory);
        let before = entries.len();
        entries.retain(|entry| normalized(Path::new(&entry.target_dir)) != key);
        if entries.len() != before {
            let _ = Self::save(paths, &entries);
        }
    }
}

fn normalized(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn pending_matches_case_and_separators_and_replaces_duplicates() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let paths = AppPaths::new(
            std::env::temp_dir().join(format!("fgm-hotkey-queue-{stamp}")),
            false,
        )
        .unwrap();
        paths.ensure_created().unwrap();

        HotkeyQueue::enqueue(&paths, Path::new("C:\\Games\\Foo"), None, 0x70).unwrap();
        assert_eq!(
            HotkeyQueue::pending(&paths, Path::new("c:/games/foo/")),
            Some(0x70)
        );
        HotkeyQueue::enqueue(&paths, Path::new("c:/GAMES/FOO"), None, 0x71).unwrap();
        assert_eq!(
            HotkeyQueue::pending(&paths, Path::new("C:\\Games\\Foo")),
            Some(0x71)
        );
        assert_eq!(HotkeyQueue::load(&paths).unwrap().len(), 1);

        std::fs::write(
            HotkeyQueue::path(&paths),
            br#"[{"targetDirectory":"C:\\Games\\Bar","exePath":null,"virtualKey":112,"attempts":1,"enqueuedUtc":"2026-11-29T00:00:00+00:00"}]"#,
        )
        .unwrap();
        assert_eq!(
            HotkeyQueue::pending(&paths, Path::new("c:/games/bar")),
            Some(0x70)
        );
        let _ = std::fs::remove_dir_all(paths.root());
    }
}
