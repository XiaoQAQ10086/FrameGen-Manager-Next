use std::path::Path;

use fgm_domain::deployment::DeploymentManifestState;
use fgm_domain::error::AppError;

use crate::anr::AnrPackageService;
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
    Frayxel,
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
            Self::Frayxel => "frayxel",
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
    pub is_reshade: bool,
}

const CANDIDATES: [&str; 11] = [
    "version.dll",
    "winmm.dll",
    "dbghelp.dll",
    "dinput8.dll",
    "dxgi.dll",
    "d3d9.dll",
    "d3d10.dll",
    "d3d11.dll",
    "d3d12.dll",
    "dsound.dll",
    "opengl32.dll",
];
const FAMILIES: [(&str, ProxyOwner); 6] = [
    ("framegen.sm86", ProxyOwner::Framegen),
    ("smooth-motion", ProxyOwner::SmoothMotion),
    ("dlss5", ProxyOwner::Dlss5),
    ("anr", ProxyOwner::Anr),
    ("frayxel", ProxyOwner::Frayxel),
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
        Ok(Self::inspect_loaded_owned(
            target_directory,
            &loaded,
            backups_root.parent(),
        ))
    }

    pub fn inspect_loaded(
        target_directory: &Path,
        manifests: &[(&str, &fgm_domain::deployment::DeploymentManifest)],
    ) -> Vec<ProxyEntry> {
        Self::inspect_loaded_with_data_root(target_directory, manifests, None)
    }

    pub fn inspect_loaded_with_data_root(
        target_directory: &Path,
        manifests: &[(&str, &fgm_domain::deployment::DeploymentManifest)],
        data_root: Option<&Path>,
    ) -> Vec<ProxyEntry> {
        Self::inspect_loaded_owned(
            target_directory,
            &manifests
                .iter()
                .map(|(family, manifest)| ((*family).to_string(), (*manifest).clone()))
                .collect::<Vec<_>>(),
            data_root,
        )
    }

    fn inspect_loaded_owned(
        target_directory: &Path,
        manifests: &[(String, fgm_domain::deployment::DeploymentManifest)],
        data_root: Option<&Path>,
    ) -> Vec<ProxyEntry> {
        let mut owners: Vec<(String, ProxyOwner)> = Vec::new();
        let mut has_dlss5_manifest = false;
        let mut has_explicit_dlss5_proxy = false;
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
                if manifest
                    .files
                    .iter()
                    .any(|record| record.role.eq_ignore_ascii_case("proxy"))
                    || manifest
                        .options
                        .get("proxySlot")
                        .is_some_and(|slot| !slot.trim().is_empty())
                {
                    has_explicit_dlss5_proxy = true;
                }
            }
            for record in &manifest.files {
                let rel = record
                    .relative_path
                    .replace('\\', "/")
                    .trim_start_matches("./")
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
            if !path.is_file() || crate::platform::is_microsoft_module(&path) {
                continue;
            }
            let lower = module.to_ascii_lowercase();
            let is_reshade = ReShadeInstaller::is_reshade_module(&path);
            let owner = owners
                .iter()
                .find(|(path, _)| path == &lower)
                .map_or(ProxyOwner::Other, |(_, owner)| *owner);
            // A previous deployment can leave its proxy behind when the data
            // directory was reset (portable rebuild, wiped cache) or migrated
            // from C# 2.x without a proxy entry in the manifest.
            let owner = if owner == ProxyOwner::Other {
                matches_known_proxy(
                    target_directory,
                    module,
                    data_root,
                    is_reshade,
                    has_dlss5_manifest,
                    has_explicit_dlss5_proxy,
                )
                .unwrap_or(ProxyOwner::Other)
            } else {
                owner
            };
            entries.push(ProxyEntry {
                module: module.to_string(),
                owner,
                owned_by_framegen: owner == ProxyOwner::Framegen,
                is_reshade,
            });
        }
        entries
    }
}

fn matches_known_proxy(
    target_directory: &Path,
    module: &str,
    data_root: Option<&Path>,
    is_reshade: bool,
    has_dlss5_manifest: bool,
    has_explicit_dlss5_proxy: bool,
) -> Option<ProxyOwner> {
    let lower = module.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "version.dll" | "winmm.dll" | "dbghelp.dll" | "dinput8.dll" | "dxgi.dll" | "d3d12.dll"
    ) && matches_pack_proxy(target_directory, module, "framegen.sm86")
    {
        return Some(ProxyOwner::Framegen);
    }
    if (lower == "version.dll"
        || (matches!(
            lower.as_str(),
            "winmm.dll" | "dinput8.dll" | "d3d11.dll" | "dsound.dll"
        ) && target_directory.join("SmoothMotion30.asi").is_file()))
        && (matches_pack_proxy(target_directory, module, "smooth-motion.rtx30")
            || matches_pack_proxy(target_directory, module, "smooth-motion.rtx20"))
    {
        return Some(ProxyOwner::SmoothMotion);
    }
    if matches!(
        lower.as_str(),
        "dxgi.dll" | "version.dll" | "winmm.dll" | "dbghelp.dll" | "d3d12.dll"
    ) && matches_pack_proxy(target_directory, module, "frayxel.optiscaler")
    {
        return Some(ProxyOwner::Frayxel);
    }
    if lower == "dinput8.dll" && matches_pack_proxy(target_directory, module, "reframework") {
        return Some(ProxyOwner::Reframework);
    }
    if matches!(lower.as_str(), "dxgi.dll" | "winmm.dll" | "version.dll")
        && let Some(root) = data_root
        && matches_anr_proxy(target_directory, module, root)
    {
        return Some(ProxyOwner::Anr);
    }

    if !has_explicit_dlss5_proxy
        && is_reshade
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

fn matches_anr_proxy(target_directory: &Path, module: &str, data_root: &Path) -> bool {
    let Some(package) = AnrPackageService::load_current(data_root) else {
        return false;
    };
    let reference = package.payload_directory.join("dxgi.dll");
    let target = target_directory.join(module);
    let (Ok(ref_meta), Ok(target_meta)) =
        (std::fs::metadata(&reference), std::fs::metadata(&target))
    else {
        return false;
    };
    if ref_meta.len() != target_meta.len() {
        return false;
    }
    let (Ok(ref_hash), Ok(target_hash)) = (
        FileHasher::sha256_file(&reference),
        FileHasher::sha256_file(&target),
    ) else {
        return false;
    };
    ref_hash.eq_ignore_ascii_case(&target_hash)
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
#[path = "proxy_status_tests.rs"]
mod tests;
