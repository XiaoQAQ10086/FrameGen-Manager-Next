use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Engine family that decides whether REFramework is offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameEngine {
    #[default]
    Unknown,
    ReEngine,
    MtFramework,
}

/// Detects RE Engine by pak markers, with an MT Framework name fallback.
pub struct EngineDetector;

impl EngineDetector {
    const MT_FRAMEWORK_EXES: [&str; 5] = ["mhw", "mhworld", "re5", "re6", "dmc4"];

    pub fn detect(executable: &Path, install_directory: &Path) -> GameEngine {
        Self::detect_with_roots(executable, &[install_directory])
    }

    /// Checks the explicit roots (target and library install directory) plus
    /// the executable's parent, matching the C# detector.
    pub fn detect_with_roots(executable: &Path, roots: &[&Path]) -> GameEngine {
        let mut cache = HashMap::new();
        Self::detect_with_roots_cached(executable, roots, &mut cache)
    }

    /// Batch-friendly variant that shares per-directory probe results across
    /// all games in a library scan (`gameModes`).
    pub fn detect_with_roots_cached(
        executable: &Path,
        roots: &[&Path],
        dir_cache: &mut HashMap<String, bool>,
    ) -> GameEngine {
        let mut seen = HashSet::new();
        let mut candidates = Vec::with_capacity(roots.len() + 1);
        for root in roots {
            let key = super::path_key(root);
            if seen.insert(key) {
                candidates.push((*root).to_path_buf());
            }
        }
        if let Some(parent) = executable.parent() {
            let key = super::path_key(parent);
            if seen.insert(key) {
                candidates.push(parent.to_path_buf());
            }
        }
        if candidates
            .iter()
            .any(|root| Self::has_re_engine_marker(root, dir_cache))
        {
            return GameEngine::ReEngine;
        }
        let stem = executable
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if Self::MT_FRAMEWORK_EXES.iter().any(|name| stem == *name) {
            return GameEngine::MtFramework;
        }
        GameEngine::Unknown
    }

    fn has_re_engine_marker(directory: &Path, dir_cache: &mut HashMap<String, bool>) -> bool {
        let mut current = Some(directory);
        for depth in 0..4 {
            let Some(dir) = current else {
                break;
            };
            if depth > 0 && is_library_container_dir(dir) {
                break;
            }
            let key = super::path_key(dir);
            let found = if let Some(&cached) = dir_cache.get(&key) {
                cached
            } else {
                let result = contains_marker(dir);
                dir_cache.insert(key, result);
                result
            };
            if found {
                return true;
            }
            current = dir.parent();
        }
        false
    }
}

fn is_library_container_dir(directory: &Path) -> bool {
    if directory.parent().is_none() {
        return true;
    }
    let Some(name) = directory.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "common"
            | "steamapps"
            | "steamlibrary"
            | "steam"
            | "epic games"
            | "xboxgames"
            | "program files"
            | "program files (x86)"
    )
}

fn contains_marker(directory: &Path) -> bool {
    if directory.join("re_chunk_000.pak").is_file() || directory.join("re_dlc_000.pak").is_file() {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        name.starts_with("re_chunk_000.pak.patch_")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("fgm-engine-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn detects_re_engine_from_chunk_marker() {
        let root = temp_dir("chunk");
        fs::write(root.join("re_chunk_000.pak"), b"pak").unwrap();
        assert_eq!(
            EngineDetector::detect(&root.join("game.exe"), &root),
            GameEngine::ReEngine
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn detects_re_engine_from_patch_marker_in_parent() {
        let root = temp_dir("patch");
        let nested = root.join("bin");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("re_chunk_000.pak.patch_002.pak"), b"pak").unwrap();
        assert_eq!(
            EngineDetector::detect(&nested.join("game.exe"), &nested),
            GameEngine::ReEngine
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn detects_marker_from_the_library_install_root() {
        let root = temp_dir("install-root");
        let target = root.join("Binaries").join("Win64");
        std::fs::create_dir_all(&target).unwrap();
        fs::write(root.join("re_chunk_000.pak"), b"pak").unwrap();
        assert_eq!(
            EngineDetector::detect_with_roots(
                &target.join("game.exe"),
                &[target.as_path(), root.as_path()]
            ),
            GameEngine::ReEngine
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn mt_framework_names_do_not_trigger_reframework() {
        let root = temp_dir("mt");
        assert_eq!(
            EngineDetector::detect(&root.join("mhw.exe"), &root),
            GameEngine::MtFramework
        );
        assert_eq!(
            EngineDetector::detect(&root.join("other.exe"), &root),
            GameEngine::Unknown
        );
        let _ = fs::remove_dir_all(root);
    }
}
