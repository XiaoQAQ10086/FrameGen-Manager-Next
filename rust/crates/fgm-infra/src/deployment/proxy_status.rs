use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use fgm_domain::deployment::{DeploymentFamily, DeploymentManifestState};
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
    pub const fn from_family(family: DeploymentFamily) -> Self {
        match family {
            DeploymentFamily::Framegen => Self::Framegen,
            DeploymentFamily::SmoothMotion => Self::SmoothMotion,
            DeploymentFamily::Dlss5 => Self::Dlss5,
            DeploymentFamily::Anr => Self::Anr,
            DeploymentFamily::Frayxel => Self::Frayxel,
            DeploymentFamily::Reframework => Self::Reframework,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Framegen => DeploymentFamily::Framegen.owner_key(),
            Self::Dlss5 => DeploymentFamily::Dlss5.owner_key(),
            Self::Anr => DeploymentFamily::Anr.owner_key(),
            Self::Frayxel => DeploymentFamily::Frayxel.owner_key(),
            Self::SmoothMotion => DeploymentFamily::SmoothMotion.owner_key(),
            Self::Reframework => DeploymentFamily::Reframework.owner_key(),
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

/// Preloaded known-proxy index so library-wide `gameModes` scans do not
/// re-discover pack roots, re-parse 5 `pack.json` files, or re-hash ANR's
/// `dxgi.dll` for every game card.
pub struct KnownProxyCache {
    entries: HashMap<String, Vec<KnownPackProxy>>,
    anr_dxgi: Option<(PathBuf, u64)>,
    anr_hash: OnceLock<Option<String>>,
}

struct KnownPackProxy {
    owner: ProxyOwner,
    size: Option<u64>,
    sha256: String,
    requires_sm_asi: bool,
}

impl KnownProxyCache {
    pub fn load(data_root: Option<&Path>) -> Self {
        let roots = PackLocator::roots();
        let mut entries: HashMap<String, Vec<KnownPackProxy>> = HashMap::new();
        let specs: [(&str, ProxyOwner, &[&str]); 5] = [
            (
                "framegen.sm86",
                ProxyOwner::Framegen,
                &[
                    "version.dll",
                    "winmm.dll",
                    "dbghelp.dll",
                    "dinput8.dll",
                    "dxgi.dll",
                    "d3d12.dll",
                ],
            ),
            (
                "smooth-motion.rtx30",
                ProxyOwner::SmoothMotion,
                &[
                    "version.dll",
                    "winmm.dll",
                    "dinput8.dll",
                    "d3d11.dll",
                    "dsound.dll",
                ],
            ),
            (
                "smooth-motion.rtx20",
                ProxyOwner::SmoothMotion,
                &[
                    "version.dll",
                    "winmm.dll",
                    "dinput8.dll",
                    "d3d11.dll",
                    "dsound.dll",
                ],
            ),
            (
                "frayxel.optiscaler",
                ProxyOwner::Frayxel,
                &[
                    "dxgi.dll",
                    "version.dll",
                    "winmm.dll",
                    "dbghelp.dll",
                    "d3d12.dll",
                ],
            ),
            ("reframework", ProxyOwner::Reframework, &["dinput8.dll"]),
        ];

        for (pack_id, owner, allowed_slots) in specs {
            let Some(pack_dir) = PackLocator::find_in(&roots, pack_id) else {
                continue;
            };
            let Ok(pack) = PackJson::load(&pack_dir.join("pack.json")) else {
                continue;
            };
            for file in pack.files.iter().flatten() {
                let lower = file.target.to_ascii_lowercase();
                if !allowed_slots.contains(&lower.as_str()) {
                    continue;
                }
                let Some(sha256) = file.sha256.as_ref().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let requires_sm_asi = owner == ProxyOwner::SmoothMotion && lower != "version.dll";
                entries.entry(lower).or_default().push(KnownPackProxy {
                    owner,
                    size: file.size.map(|s| s as u64),
                    sha256: sha256.clone(),
                    requires_sm_asi,
                });
            }
        }

        let anr_dxgi = data_root
            .and_then(AnrPackageService::load_current)
            .and_then(|package| {
                let reference = package.payload_directory.join("dxgi.dll");
                let len = std::fs::metadata(&reference).ok()?.len();
                Some((reference, len))
            });

        Self {
            entries,
            anr_dxgi,
            anr_hash: OnceLock::new(),
        }
    }

    fn match_file(
        &self,
        target_directory: &Path,
        module_lower: &str,
        path: &Path,
    ) -> Option<ProxyOwner> {
        let size = std::fs::metadata(path).ok()?.len();
        let pack_candidates: Vec<&KnownPackProxy> = self
            .entries
            .get(module_lower)
            .map(|list| {
                list.iter()
                    .filter(|item| item.size.is_none_or(|expected| expected == size))
                    .filter(|item| {
                        !item.requires_sm_asi
                            || target_directory.join("SmoothMotion30.asi").is_file()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let anr_candidate = matches!(module_lower, "dxgi.dll" | "winmm.dll" | "version.dll")
            && self.anr_dxgi.as_ref().is_some_and(|(_, len)| *len == size);
        if pack_candidates.is_empty() && !anr_candidate {
            return None;
        }
        let hash = FileHasher::sha256_file(path).ok()?;
        if let Some(found) = pack_candidates
            .iter()
            .find(|item| item.sha256.eq_ignore_ascii_case(&hash))
        {
            return Some(found.owner);
        }
        if anr_candidate {
            let ref_hash = self.anr_hash.get_or_init(|| {
                let (reference, _) = self.anr_dxgi.as_ref()?;
                FileHasher::sha256_file(reference).ok()
            });
            if ref_hash
                .as_deref()
                .is_some_and(|expected| expected.eq_ignore_ascii_case(&hash))
            {
                return Some(ProxyOwner::Anr);
            }
        }
        None
    }
}

/// Reports occupied proxy slots and their owning deployment family.
pub struct ProxyStatus;

impl ProxyStatus {
    pub fn inspect(
        target_directory: &Path,
        backups_root: &Path,
    ) -> Result<Vec<ProxyEntry>, AppError> {
        let store = BackupStore::new(backups_root.to_path_buf());
        let mut loaded = Vec::new();
        for family in DeploymentFamily::ALL {
            let id = family.family_id();
            if let Some(manifest) = store.load_manifest(id, target_directory)? {
                loaded.push((id.to_string(), manifest));
            }
        }
        let cache = KnownProxyCache::load(backups_root.parent());
        Ok(Self::inspect_loaded_owned(
            target_directory,
            &loaded,
            &cache,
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
        let cache = KnownProxyCache::load(data_root);
        Self::inspect_loaded_with_cache(target_directory, manifests, &cache)
    }

    pub fn inspect_loaded_with_cache(
        target_directory: &Path,
        manifests: &[(&str, &fgm_domain::deployment::DeploymentManifest)],
        cache: &KnownProxyCache,
    ) -> Vec<ProxyEntry> {
        Self::inspect_loaded_owned(
            target_directory,
            &manifests
                .iter()
                .map(|(family, manifest)| ((*family).to_string(), (*manifest).clone()))
                .collect::<Vec<_>>(),
            cache,
        )
    }

    fn inspect_loaded_owned(
        target_directory: &Path,
        manifests: &[(String, fgm_domain::deployment::DeploymentManifest)],
        cache: &KnownProxyCache,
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
            let Some(owner) = DeploymentFamily::from_family_id(family).map(ProxyOwner::from_family)
            else {
                continue;
            };
            if owner == ProxyOwner::Dlss5 {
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
                owners.push((rel, owner));
            }
            if let Some(slot) = manifest.options.get("proxySlot") {
                let slot = slot.trim().to_ascii_lowercase();
                if !slot.is_empty() {
                    owners.push((slot, owner));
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
                cache
                    .match_file(target_directory, &lower, &path)
                    .or_else(|| {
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
                            Some(ProxyOwner::Dlss5)
                        } else {
                            None
                        }
                    })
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

#[cfg(test)]
#[path = "proxy_status_tests.rs"]
mod tests;
