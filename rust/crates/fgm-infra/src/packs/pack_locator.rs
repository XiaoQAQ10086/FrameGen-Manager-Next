use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use fgm_domain::pack::PackValidator;
use fgm_domain::safety::SafePath;

use crate::pack_json::PackJson;
use crate::paths::AppPaths;

use super::pack_version::is_newer_pack;

/// Finds the highest compatible pack directory across standard pack roots.
pub struct PackLocator;

impl PackLocator {
    pub fn find(pack_id: &str) -> Option<PathBuf> {
        Self::find_for_app(pack_id, fgm_domain::version::VERSION)
    }

    pub fn find_for_app(pack_id: &str, app_version: &str) -> Option<PathBuf> {
        Self::find_in_for_app(&Self::roots(), pack_id, app_version)
    }

    /// Finds the bundled (non-user-downloaded) baseline pack directory.
    pub fn find_bundled_for_app(
        pack_id: &str,
        app_version: &str,
        paths: &AppPaths,
    ) -> Option<PathBuf> {
        let data_packs = paths.packs().to_string_lossy().to_lowercase();
        let bundled_roots: Vec<PathBuf> = Self::roots()
            .into_iter()
            .filter(|root| root.to_string_lossy().to_lowercase() != data_packs)
            .collect();
        Self::find_in_for_app(&bundled_roots, pack_id, app_version)
    }

    /// Returns the active resolved version for every discoverable pack id.
    pub fn active_versions(app_version: &str) -> BTreeMap<String, String> {
        let roots = Self::roots();
        let mut ids = BTreeSet::new();
        for root in &roots {
            let Ok(entries) = std::fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.path().is_dir()
                    && let Some(name) = entry.file_name().to_str()
                {
                    ids.insert(name.to_string());
                }
            }
        }
        let mut versions = BTreeMap::new();
        for id in ids {
            if let Some(directory) = Self::find_in_for_app(&roots, &id, app_version)
                && let Ok(pack) = PackJson::load(&directory.join("pack.json"))
            {
                versions.insert(id, pack.version);
            }
        }
        versions
    }

    pub fn roots() -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Some(root) = std::env::var_os("FGM_PACKS_DIR") {
            roots.push(PathBuf::from(root));
        }
        if let Ok(executable) = std::env::current_exe()
            && let Some(directory) = executable.parent()
        {
            roots.push(directory.join("packs"));
        }
        if let Ok(paths) = AppPaths::create_default(None) {
            roots.push(paths.packs());
        }
        let current = std::env::current_dir().unwrap_or_default();
        roots.push(current.join("packs"));
        roots.push(current.join("assets").join("packs"));
        if let Some(parent) = current.parent() {
            roots.push(parent.join("packs"));
        }

        let mut seen = HashSet::new();
        roots.retain(|root| seen.insert(root.to_string_lossy().to_lowercase()));
        roots
    }

    pub fn find_in_for_app(roots: &[PathBuf], pack_id: &str, app_version: &str) -> Option<PathBuf> {
        let normalized = SafePath::normalize_relative(pack_id).ok()?;
        if normalized.contains('/') {
            return None;
        }

        let mut best: Option<(String, PathBuf)> = None;
        let mut fallback: Option<PathBuf> = None;

        for root in roots {
            let base = root.join(&normalized);
            for candidate in candidate_dirs(&base) {
                if fallback.is_none() {
                    fallback = Some(candidate.clone());
                }
                let Ok(pack) = PackJson::load(&candidate.join("pack.json")) else {
                    continue;
                };
                if !pack.id.eq_ignore_ascii_case(&normalized) {
                    continue;
                }
                if !PackValidator::validate(&pack, Some(app_version)).is_valid() {
                    continue;
                }
                let replace = match &best {
                    None => true,
                    Some((best_version, _)) => is_newer_pack(&pack.version, best_version),
                };
                if replace {
                    best = Some((pack.version, candidate));
                }
            }
        }

        best.map(|(_, path)| path).or(fallback)
    }
}

fn candidate_dirs(base: &std::path::Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if base.join("pack.json").is_file() {
        dirs.push(base.to_path_buf());
    }
    if let Ok(entries) = std::fs::read_dir(base) {
        let mut versioned: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.join("pack.json").is_file())
            .collect();
        versioned.sort();
        dirs.extend(versioned);
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_minimal_pack(dir: &std::path::Path, id: &str, version: &str, min_app: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let manifest = format!(
            r#"{{
  "schemaVersion": 1,
  "id": "{id}",
  "version": "{version}",
  "displayName": "Test {version}",
  "minAppVersion": "{min_app}",
  "gpuRoutes": ["Any"],
  "files": [{{
    "source": "a.dll",
    "target": "a.dll",
    "role": "runtime",
    "required": true,
    "proxySlot": false,
    "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
    "size": 1
  }}],
  "trust": "bundled"
}}"#
        );
        std::fs::write(dir.join("pack.json"), manifest).unwrap();
    }

    #[test]
    fn picks_highest_compatible_version_across_flat_and_versioned_roots() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-pack-locator-{nanos}"));
        let bundled = root.join("bundled");
        let downloaded = root.join("downloaded");

        let bundled_dir = bundled.join("framegen.sm86");
        let online_ok = downloaded.join("framegen.sm86").join("0.4.3-bugfix3");
        let online_future = downloaded.join("framegen.sm86").join("0.5.0");

        write_minimal_pack(&bundled_dir, "framegen.sm86", "0.4.3-bugfix2", "2.0.0");
        write_minimal_pack(&online_ok, "framegen.sm86", "0.4.3-bugfix3", "2.6.0");
        write_minimal_pack(&online_future, "framegen.sm86", "0.5.0", "2.7.0");

        let roots = vec![bundled.clone(), downloaded.clone()];
        let picked_261 = PackLocator::find_in_for_app(&roots, "framegen.sm86", "2.6.1");
        assert_eq!(picked_261.as_deref(), Some(online_ok.as_path()));

        let picked_270 = PackLocator::find_in_for_app(&roots, "framegen.sm86", "2.7.0");
        assert_eq!(picked_270.as_deref(), Some(online_future.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_path_like_ids() {
        assert!(PackLocator::find_in_for_app(&[], "../escape", "2.6.1").is_none());
        assert!(PackLocator::find_in_for_app(&[], "a/b", "2.6.1").is_none());
    }
}
