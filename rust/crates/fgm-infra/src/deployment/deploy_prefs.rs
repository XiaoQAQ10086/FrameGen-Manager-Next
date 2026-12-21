use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::fs::AtomicFile;
use crate::paths::AppPaths;

const PREFS_FILE: &str = "framegen-last-options.json";

/// Persists each game directory's last FrameGen deployment options (`proxySlot`
/// and `ini.*`) so automatic asset upgrades that clear outdated deployments
/// still pre-fill the user's previous DLL and settings on redeploy.
pub struct DeployPrefs;

impl DeployPrefs {
    pub fn save(paths: &AppPaths, target: &Path, options: &BTreeMap<String, String>) {
        if options.is_empty() {
            return;
        }
        let mut all = Self::load_all(paths);
        all.insert(path_key(target), options.clone());
        let file = paths.state().join(PREFS_FILE);
        if let Ok(bytes) = serde_json::to_vec_pretty(&all) {
            let _ = AtomicFile::write(&file, &bytes);
        }
    }

    pub fn load_all(paths: &AppPaths) -> BTreeMap<String, BTreeMap<String, String>> {
        let file = paths.state().join(PREFS_FILE);
        let Ok(bytes) = std::fs::read(&file) else {
            return BTreeMap::new();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn get(
        all: &BTreeMap<String, BTreeMap<String, String>>,
        target: &Path,
    ) -> Option<BTreeMap<String, String>> {
        all.get(&path_key(target)).cloned()
    }
}

fn path_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| PathBuf::from(path))
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn round_trips_options_case_insensitively() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-deploy-prefs-{nanos}"));
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();

        let mut opts = BTreeMap::new();
        opts.insert("proxySlot".to_string(), "d3d12.dll".to_string());
        opts.insert("ini.DLSSG.Preset".to_string(), "B".to_string());

        let target_a = root.join("Games").join("Cyberpunk 2077");
        let target_b = root.join("games").join("cyberpunk 2077");
        DeployPrefs::save(&paths, &target_a, &opts);

        let all = DeployPrefs::load_all(&paths);
        assert_eq!(DeployPrefs::get(&all, &target_b), Some(opts));

        let _ = std::fs::remove_dir_all(&root);
    }
}
