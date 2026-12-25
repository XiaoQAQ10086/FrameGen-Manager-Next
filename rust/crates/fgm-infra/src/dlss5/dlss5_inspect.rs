use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::ini::IniDocument;
use fgm_domain::pack::AssetPack;

use crate::deployment::DeploymentInspector;
use crate::hashing::FileHasher;
use crate::paths::{AppPaths, TargetPath};

use super::dlss5_hotkey_queue::HotkeyQueue;
use super::dlss5_hotkey_store::Dlss5HotkeyStore;
use super::dlss5_inspection::Dlss5Inspection;
use super::dlss5_model_store::Dlss5ModelStore;
use super::dlss5_service::{Dlss5Service, PROXY_CANDIDATES};
use super::reshade_installer::ReShadeInstaller;

impl Dlss5Service {
    /// Reports pack state plus ReShade presence and legacy RenoDX residue.
    pub fn inspect(
        target_directory: &Path,
        pack: Option<&AssetPack>,
        paths: &AppPaths,
    ) -> Result<Dlss5Inspection, AppError> {
        let inspection =
            DeploymentInspector::inspect(Self::FAMILY, target_directory, &paths.backups(), pack)?;
        let mut state = inspection.state;
        let mut details = inspection.details.clone();
        // A C#-era or manually restored deployment may have valid pack files
        // but no manifest, or a `Restored` manifest whose pack files were put
        // back later. Treat recognizable DLSS5 payload as deployed so the UI
        // offers uninstall/redeploy instead of showing "not deployed".
        if state == fgm_domain::deployment::DeploymentState::NotDeployed
            && let Some(pack) = pack
            && has_unmanaged_dlss5_payload(target_directory, pack)
        {
            state = fgm_domain::deployment::DeploymentState::InstalledWithoutManifest;
            details.push("DLSS5 pack files are present without a usable manifest".to_string());
        }
        let proxy_module = inspection
            .options
            .as_ref()
            .and_then(|options| options.get("proxySlot").cloned());
        let tracked_proxy_present = proxy_module.as_deref().is_some_and(|name| {
            TargetPath::combine(target_directory, name).is_ok_and(|path| path.is_file())
        });
        let vulkan = inspection
            .options
            .as_ref()
            .and_then(|options| options.get("api"))
            .is_some_and(|api| api == "vulkan");
        let re_shade_present = tracked_proxy_present
            || PROXY_CANDIDATES.iter().any(|name| {
                let path = target_directory.join(name);
                path.is_file() && ReShadeInstaller::is_reshade_module(&path)
            })
            || (vulkan
                && (target_directory.join("ReShade.ini").is_file()
                    || super::dlss5_vulkan::vulkan_layer_present()));

        let model = Dlss5ModelStore::active(paths);
        Ok(Dlss5Inspection {
            state,
            has_manifest: inspection.has_manifest,
            pack_version: inspection.pack_version,
            proxy_module,
            re_shade_present,
            model_present: model.is_some(),
            model_name: model.map(|model| model.name),
            hotkey_vk: Dlss5HotkeyStore::pending(target_directory, paths)
                .or_else(|| HotkeyQueue::pending(paths, target_directory))
                .or_else(|| read_hotkey(target_directory)),
            legacy_files: legacy_residue(target_directory),
            details,
        })
    }

    /// Deletes legacy RenoDX/DLSS5 files that this app never deployed.
    pub fn clean_legacy(target_directory: &Path) -> Result<usize, AppError> {
        let mut removed = 0;
        for name in legacy_residue(target_directory) {
            let path = TargetPath::combine(target_directory, &name)?;
            if path.is_file() {
                std::fs::remove_file(&path).map_err(|error| {
                    AppError::new(ErrorCode::AccessDenied)
                        .with("path", path.display().to_string())
                        .with("reason", error.to_string())
                })?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

pub(super) fn is_gitc_exclusive_target(relative: &str) -> bool {
    let normalized = relative.replace('\\', "/").to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "gitc-uplift.addon64" | "gitc-uplift.addon32" | "gitc-uplift-helper64.exe"
    ) || normalized.starts_with("gitc-uplift/")
        || normalized.starts_with("reshade-shaders/shaders/gitc-uplift/")
}

fn has_unmanaged_dlss5_payload(target_directory: &Path, pack: &AssetPack) -> bool {
    let has_gitc_entries = pack
        .files
        .iter()
        .flatten()
        .any(|file| is_gitc_exclusive_target(&file.target));
    pack.files.iter().flatten().any(|file| {
        // When a pack contains GITC-exclusive entries, generic upstream ReShade
        // shaders alone must NOT classify a vanilla ReShade install as DLSS5.
        if has_gitc_entries && !is_gitc_exclusive_target(&file.target) {
            return false;
        }
        let Ok(path) = TargetPath::combine(target_directory, &file.target) else {
            return false;
        };
        if !path.is_file() {
            return false;
        }
        if !has_gitc_entries || is_gitc_exclusive_target(&file.target) {
            return true;
        }
        file.sha256.as_deref().is_some_and(|expected| {
            FileHasher::sha256_file(&path).is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
        })
    })
}

fn read_hotkey(target_directory: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(target_directory.join("ReShade.ini")).ok()?;
    let document = IniDocument::parse(&text);
    document
        .get_value("INPUT", "KeyOverlay")?
        .split(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

pub(super) fn legacy_residue(target_directory: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(target_directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            let lower = name.to_lowercase();
            lower.starts_with("renodx-dlss") || lower == "nvngx_dlssnr.dll"
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}
