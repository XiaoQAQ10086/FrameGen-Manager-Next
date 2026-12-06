use std::path::Path;

use fgm_domain::deployment::DeploymentManifestState;
use fgm_domain::error::AppError;

use crate::dlss5::ReShadeInstaller;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::packs::PackLocator;

use super::backup_store::BackupStore;

/// Which deployment family owns a proxy module in a game directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyOwner {
    Framegen,
    Dlss5,
    Anr,
    SmoothMotion,
    Reframework,
    Other,
}

impl ProxyOwner {
    pub fn key(self) -> &'static str {
        match self {
            Self::Framegen => "framegen",
            Self::Dlss5 => "dlss5",
            Self::Anr => "anr",
            Self::SmoothMotion => "smoothMotion",
            Self::Reframework => "reframework",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyEntry {
    pub module: String,
    pub owner: ProxyOwner,
    pub owned_by_framegen: bool,
}

const CANDIDATES: [&str; 10] = [
    "version.dll",
    "winmm.dll",
    "dbghelp.dll",
    "dinput8.dll",
    "dxgi.dll",
    "d3d9.dll",
    "d3d10.dll",
    "d3d11.dll",
    "d3d12.dll",
    "opengl32.dll",
];
const FAMILIES: [(&str, ProxyOwner); 5] = [
    ("framegen.sm86", ProxyOwner::Framegen),
    ("smooth-motion", ProxyOwner::SmoothMotion),
    ("dlss5", ProxyOwner::Dlss5),
    ("anr", ProxyOwner::Anr),
    ("reframework", ProxyOwner::Reframework),
];

/// Reports occupied proxy slots and their owning deployment family.
pub struct ProxyStatus;

impl ProxyStatus {
    pub fn inspect(
        target_directory: &Path,
        backups_root: &Path,
    ) -> Result<Vec<ProxyEntry>, AppError> {
        let store = BackupStore::new(backups_root.to_path_buf());
        let mut loaded = Vec::new();
        for (family, _) in FAMILIES {
            if let Some(manifest) = store.load_manifest(family, target_directory)? {
                loaded.push((family.to_string(), manifest));
            }
        }
        Ok(Self::inspect_loaded_owned(target_directory, &loaded))
    }

    pub fn inspect_loaded(
        target_directory: &Path,
        manifests: &[(&str, &fgm_domain::deployment::DeploymentManifest)],
    ) -> Vec<ProxyEntry> {
        Self::inspect_loaded_owned(
            target_directory,
            &manifests
                .iter()
                .map(|(family, manifest)| ((*family).to_string(), (*manifest).clone()))
                .collect::<Vec<_>>(),
        )
    }

    fn inspect_loaded_owned(
        target_directory: &Path,
        manifests: &[(String, fgm_domain::deployment::DeploymentManifest)],
    ) -> Vec<ProxyEntry> {
        let mut owners: Vec<(String, ProxyOwner)> = Vec::new();
        let mut has_dlss5_manifest = false;
        for (family, manifest) in manifests {
            if matches!(
                manifest.state,
                DeploymentManifestState::Planned
                    | DeploymentManifestState::RolledBack
                    | DeploymentManifestState::Restored
            ) {
                continue;
            }
            let Some((_, owner)) = FAMILIES.iter().find(|(name, _)| name == family) else {
                continue;
            };
            if *owner == ProxyOwner::Dlss5 {
                has_dlss5_manifest = true;
            }
            for record in &manifest.files {
                let rel = record
                    .relative_path
                    .trim_start_matches("./")
                    .trim_start_matches(".\\")
                    .to_ascii_lowercase();
                owners.push((rel, *owner));
            }
            if let Some(slot) = manifest.options.get("proxySlot") {
                let slot = slot.trim().to_ascii_lowercase();
                if !slot.is_empty() {
                    owners.push((slot, *owner));
                }
            }
        }

        let mut entries = Vec::new();
        for module in CANDIDATES {
            let path = target_directory.join(module);
            if !path.is_file() {
                continue;
            }
            if is_microsoft_file(&path) {
                continue;
            }
            let lower = module.to_ascii_lowercase();
            let owner = owners
                .iter()
                .find(|(path, _)| path == &lower)
                .map_or(ProxyOwner::Other, |(_, owner)| *owner);
            // A previous deployment can leave its proxy behind when the data
            // directory was reset (portable rebuild, wiped cache) or migrated
            // from C# 2.x without a proxy entry in the manifest.
            let owner = if owner == ProxyOwner::Other {
                matches_known_proxy(target_directory, module, has_dlss5_manifest)
                    .unwrap_or(ProxyOwner::Other)
            } else {
                owner
            };
            entries.push(ProxyEntry {
                module: module.to_string(),
                owner,
                owned_by_framegen: owner == ProxyOwner::Framegen,
            });
        }
        entries
    }
}

fn is_microsoft_file(path: &Path) -> bool {
    crate::platform::company_name(path)
        .is_some_and(|company| company.to_ascii_lowercase().contains("microsoft"))
}

fn matches_known_proxy(
    target_directory: &Path,
    module: &str,
    has_dlss5_manifest: bool,
) -> Option<ProxyOwner> {
    if let Some(owner) = [
        ("framegen.sm86", ProxyOwner::Framegen),
        ("smooth-motion.rtx30", ProxyOwner::SmoothMotion),
        ("smooth-motion.rtx20", ProxyOwner::SmoothMotion),
        ("anr", ProxyOwner::Anr),
    ]
    .into_iter()
    .find_map(|(pack_id, owner)| {
        matches_pack_proxy(target_directory, module, pack_id).then_some(owner)
    }) {
        return Some(owner);
    }

    let path = target_directory.join(module);
    if ReShadeInstaller::is_reshade_module(&path)
        && (has_dlss5_manifest
            || target_directory.join("GITC-Uplift").is_dir()
            || target_directory.join("Shaders").join("Uplift.fx").is_file()
            || target_directory
                .join("reshade-shaders")
                .join("Shaders")
                .join("Uplift.fx")
                .is_file())
    {
        return Some(ProxyOwner::Dlss5);
    }
    None
}

fn matches_pack_proxy(target_directory: &Path, module: &str, pack_id: &str) -> bool {
    let Some(pack_directory) = PackLocator::find(pack_id) else {
        return false;
    };
    let Ok(pack) = PackJson::load(&pack_directory.join("pack.json")) else {
        return false;
    };
    let path = target_directory.join(module);
    let Ok(metadata) = std::fs::metadata(&path) else {
        return false;
    };
    let candidates = pack
        .files
        .iter()
        .flatten()
        .filter(|file| {
            file.target.eq_ignore_ascii_case(module)
                && file.size.is_none_or(|size| size as u64 == metadata.len())
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return false;
    }
    let Ok(hash) = FileHasher::sha256_file(&path) else {
        return false;
    };
    candidates.iter().any(|file| {
        file.sha256
            .as_deref()
            .is_some_and(|expected| expected.eq_ignore_ascii_case(&hash))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest};
    use std::collections::BTreeMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn recognizes_dlss5_proxy_from_manifest_files_and_proxy_slot_option() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fgm-proxy-dlss5-{stamp}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("d3d12.dll"), b"reshade").unwrap();

        let mut options = BTreeMap::new();
        options.insert("proxySlot".to_string(), "d3d12.dll".to_string());
        let manifest = DeploymentManifest {
            family_id: "dlss5".to_string(),
            state: DeploymentManifestState::Installed,
            options,
            files: vec![DeployedFileRecord {
                relative_path: "./d3d12.dll".to_string(),
                ..DeployedFileRecord::default()
            }],
            ..DeploymentManifest::default()
        };

        let proxies = ProxyStatus::inspect_loaded(&dir, &[("dlss5", &manifest)]);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(proxies.len(), 1);
        assert_eq!(proxies[0].module, "d3d12.dll");
        assert_eq!(proxies[0].owner, ProxyOwner::Dlss5);
        assert!(!proxies[0].owned_by_framegen);
    }

    #[test]
    fn ignores_restored_manifest_when_attributing_proxy_owner() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fgm-proxy-restored-{stamp}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dxgi.dll"), b"thirdparty").unwrap();

        let manifest = DeploymentManifest {
            family_id: "dlss5".to_string(),
            state: DeploymentManifestState::Restored,
            files: vec![DeployedFileRecord {
                relative_path: "dxgi.dll".to_string(),
                ..DeployedFileRecord::default()
            }],
            ..DeploymentManifest::default()
        };

        let proxies = ProxyStatus::inspect_loaded(&dir, &[("dlss5", &manifest)]);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(proxies.len(), 1);
        assert_eq!(proxies[0].owner, ProxyOwner::Other);
    }
}
