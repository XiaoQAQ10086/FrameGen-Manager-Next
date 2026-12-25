use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fgm_domain::deployment::{
    DeploymentFamily, DeploymentManifest, DeploymentManifestState, DeploymentState,
};

use super::backup_store::BackupStore;
use super::proxy_status::{KnownProxyCache, ProxyEntry, ProxyStatus};

/// Loads every deployment manifest for one game directory exactly once.
pub struct DeploymentSnapshot {
    manifests: BTreeMap<&'static str, Option<DeploymentManifest>>,
    data_root: Option<PathBuf>,
}

impl DeploymentSnapshot {
    pub fn new(target_directory: &Path, backups_root: &Path) -> Self {
        let store = BackupStore::new(backups_root.to_path_buf());
        let manifests = DeploymentFamily::ALL
            .into_iter()
            .map(|family| {
                let id = family.family_id();
                (id, store.load_manifest(id, target_directory).ok().flatten())
            })
            .collect();
        Self {
            manifests,
            data_root: backups_root.parent().map(Path::to_path_buf),
        }
    }

    pub fn state(&self, family: &str, current_pack_version: Option<&str>) -> DeploymentState {
        let Some(manifest) = self.manifests.get(family).and_then(Option::as_ref) else {
            return DeploymentState::NotDeployed;
        };
        match manifest.state {
            DeploymentManifestState::Installed => {
                if current_pack_version.is_some_and(|version| version != manifest.pack_version) {
                    DeploymentState::Outdated
                } else {
                    DeploymentState::Installed
                }
            }
            DeploymentManifestState::Partial
            | DeploymentManifestState::Installing
            | DeploymentManifestState::BackingUp
            | DeploymentManifestState::Writing
            | DeploymentManifestState::Verifying => DeploymentState::Partial,
            DeploymentManifestState::Planned
            | DeploymentManifestState::RolledBack
            | DeploymentManifestState::Restored => DeploymentState::NotDeployed,
        }
    }

    pub fn options(&self, family: &str) -> Option<std::collections::BTreeMap<String, String>> {
        self.manifests
            .get(family)
            .and_then(Option::as_ref)
            .map(|manifest| manifest.options.clone())
    }

    pub fn version(&self, family: &str) -> Option<String> {
        self.manifests
            .get(family)
            .and_then(Option::as_ref)
            .map(|manifest| manifest.pack_version.clone())
    }

    pub fn pack_id(&self, family: &str) -> Option<String> {
        self.manifests
            .get(family)
            .and_then(Option::as_ref)
            .map(|manifest| manifest.pack_id.clone())
    }

    pub fn files_present(&self, family: &str, target_directory: &Path) -> Option<bool> {
        let manifest = self.manifests.get(family).and_then(Option::as_ref)?;
        Some(
            manifest
                .files
                .iter()
                .all(|file| target_directory.join(&file.relative_path).is_file()),
        )
    }

    pub fn proxies(&self, target_directory: &Path) -> Vec<ProxyEntry> {
        let loaded = self
            .manifests
            .iter()
            .filter_map(|(family, manifest)| manifest.as_ref().map(|manifest| (*family, manifest)))
            .collect::<Vec<_>>();
        ProxyStatus::inspect_loaded_with_data_root(
            target_directory,
            &loaded,
            self.data_root.as_deref(),
        )
    }

    pub fn proxies_with_cache(
        &self,
        target_directory: &Path,
        cache: &KnownProxyCache,
    ) -> Vec<ProxyEntry> {
        let loaded = self
            .manifests
            .iter()
            .filter_map(|(family, manifest)| manifest.as_ref().map(|manifest| (*family, manifest)))
            .collect::<Vec<_>>();
        ProxyStatus::inspect_loaded_with_cache(target_directory, &loaded, cache)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;
    use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn reports_missing_deployed_files() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let paths = AppPaths::new(
            std::env::temp_dir().join(format!("fgm-snapshot-{stamp}")),
            false,
        )
        .unwrap();
        let target = paths.root().join("game");
        std::fs::create_dir_all(&target).unwrap();
        let manifest = DeploymentManifest {
            family_id: "smooth-motion".to_string(),
            target_directory: target.display().to_string(),
            files: vec![DeployedFileRecord {
                relative_path: "version.dll".to_string(),
                ..DeployedFileRecord::default()
            }],
            ..DeploymentManifest::default()
        };
        BackupStore::new(paths.backups())
            .save_manifest(&manifest)
            .unwrap();

        let snapshot = DeploymentSnapshot::new(&target, &paths.backups());
        assert_eq!(
            snapshot.files_present("smooth-motion", &target),
            Some(false)
        );

        std::fs::write(target.join("version.dll"), b"x").unwrap();
        let snapshot = DeploymentSnapshot::new(&target, &paths.backups());
        assert_eq!(snapshot.files_present("smooth-motion", &target), Some(true));
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn exposes_persisted_deploy_options() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let paths = AppPaths::new(
            std::env::temp_dir().join(format!("fgm-snapshot-options-{stamp}")),
            false,
        )
        .unwrap();
        let target = paths.root().join("game");
        std::fs::create_dir_all(&target).unwrap();
        let mut options = std::collections::BTreeMap::new();
        options.insert("proxySlot".to_string(), "winmm.dll".to_string());
        options.insert(
            "ini.FrameGeneration.MaxGeneratedFrames".to_string(),
            "5".to_string(),
        );
        let manifest = DeploymentManifest {
            family_id: "framegen.sm86".to_string(),
            target_directory: target.display().to_string(),
            options: options.clone(),
            state: fgm_domain::deployment::DeploymentManifestState::Installed,
            ..DeploymentManifest::default()
        };
        BackupStore::new(paths.backups())
            .save_manifest(&manifest)
            .unwrap();

        let snapshot = DeploymentSnapshot::new(&target, &paths.backups());

        assert_eq!(snapshot.options("framegen.sm86"), Some(options));
        let _ = std::fs::remove_dir_all(paths.root());
    }
}
