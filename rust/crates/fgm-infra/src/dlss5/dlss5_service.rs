use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::library::GraphicsApi;
use fgm_domain::pack::AssetPackStep;

use crate::deployment::{
    BackupStore, DeploymentEngine, DeploymentFile, DeploymentProgress, PackDeploymentPlanner,
    RestoreReport,
};
use crate::hashing::{FileHasher, sha256_hex};
use crate::pack_json::PackJson;
use crate::paths::{AppPaths, TargetPath};
use crate::reframework::ReframeworkService;

use super::dlss5_config::Dlss5Config;
use super::dlss5_hotkey_outcome::HotkeyOutcome;
use super::dlss5_hotkey_queue::HotkeyQueue;
use super::dlss5_hotkey_store::Dlss5HotkeyStore;
use super::dlss5_inspect::legacy_residue;
use super::dlss5_legacy_cleanup::{cleanup_csharp_reshade, is_csharp_manifest};
use super::dlss5_model_store::Dlss5ModelStore;
use super::dlss5_report::Dlss5Report;
use super::reshade_installer::ReShadeInstaller;

pub(super) const PROXY_CANDIDATES: [&str; 7] = [
    "dxgi.dll",
    "d3d9.dll",
    "d3d10.dll",
    "d3d11.dll",
    "d3d12.dll",
    "opengl32.dll",
    "vulkan-1.dll",
];

/// DLSS5 pack deployment plus offline ReShade proxy installation.
pub struct Dlss5Service;

impl Dlss5Service {
    pub const FAMILY: &'static str = "dlss5";
    pub const PACK_ID: &'static str = "dlss5.reshade-gitc";

    pub fn proxy_for(api: GraphicsApi) -> Result<&'static str, AppError> {
        match api {
            GraphicsApi::Dx12 | GraphicsApi::Dx11 | GraphicsApi::Dx10 => Ok("dxgi.dll"),
            GraphicsApi::Dx9 => Ok("d3d9.dll"),
            // Vulkan uses a global ReShade layer instead of a proxy DLL.
            GraphicsApi::Vulkan => Err(AppError::new(ErrorCode::InvalidArgument).with(
                "reason",
                "the Vulkan ReShade layer is installed by the official setup",
            )),
            GraphicsApi::OpenGl => Ok("opengl32.dll"),
            GraphicsApi::Unknown => Err(AppError::new(ErrorCode::InvalidArgument)
                .with("reason", "the graphics API could not be determined")),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn install(
        pack_directory: &Path,
        game_exe: &Path,
        target_directory: &Path,
        api: GraphicsApi,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
        proxy_override: Option<&str>,
    ) -> Result<Dlss5Report, AppError> {
        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        let pending_hotkey = Dlss5HotkeyStore::pending(target_directory, paths);
        let legacy = legacy_residue(target_directory);
        if !legacy.is_empty() {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("reason", "legacy DLSS5/RenoDX files must be cleaned first")
                .with("files", legacy.join(",")));
        }
        let model = Dlss5ModelStore::require(paths)?;
        ReframeworkService::install_before_deploy(
            game_exe,
            target_directory,
            app_version,
            paths,
            proxy_override,
        )?;
        let proxy_module = if api == GraphicsApi::Vulkan {
            if proxy_override.is_some_and(|proxy| !proxy.trim().is_empty()) {
                return Err(AppError::new(ErrorCode::InvalidArgument)
                    .with("reason", "Vulkan does not use a proxy DLL"));
            }
            None
        } else {
            let expected = Self::proxy_for(api)?;
            let chosen = proxy_override.unwrap_or(expected);
            let Some(canonical) = canonical_proxy(api, chosen) else {
                return Err(AppError::new(ErrorCode::InvalidArgument)
                    .with("api", api_key(api))
                    .with("proxy", chosen.to_string())
                    .with(
                        "reason",
                        "proxy module is not compatible with the selected graphics API",
                    ));
            };
            Some(canonical)
        };
        let setup_path = verified_installer_path(pack_directory, &pack)?;
        let module = match proxy_module {
            Some(_) => Some(ReShadeInstaller::extract_module(&setup_path, game_exe)?),
            None => {
                super::dlss5_vulkan::install_vulkan_layer(&setup_path, game_exe, target_directory)?;
                None
            }
        };

        let plan = PackDeploymentPlanner::plan(
            &pack,
            pack_directory,
            target_directory,
            &BTreeMap::new(),
            &[],
            Some(app_version),
        )?;

        let mut files = plan.files;
        // The render model is user-imported in 2.5+; drop any legacy pack
        // entry and place the imported DLL at the fixed GITC location.
        files.retain(|file| !file.role.eq_ignore_ascii_case("model"));
        files.push(DeploymentFile {
            relative_path: "GITC-Uplift/nvngx_dlssnr.dll".to_string(),
            source: Some(model.path),
            content: None,
            sha256: model.sha256,
            size: model.size as i64,
            role: "model".to_string(),
        });
        if let Some(proxy_module) = proxy_module {
            let module = module.as_deref().unwrap_or_default();
            let module_hash = sha256_hex(module);
            let previous_manifest =
                BackupStore::new(paths.backups()).load_manifest(Self::FAMILY, target_directory)?;
            ensure_no_competing_reshade_proxy(
                target_directory,
                proxy_module,
                &module_hash,
                previous_manifest.as_ref(),
            )?;
            let proxy_path = TargetPath::combine(target_directory, proxy_module)?;
            if proxy_path.is_file() && !ReShadeInstaller::is_reshade_module(&proxy_path) {
                let same_module = FileHasher::sha256_file(&proxy_path)
                    .is_ok_and(|hash| hash.eq_ignore_ascii_case(&module_hash));
                if !same_module {
                    return Err(AppError::new(ErrorCode::Conflict)
                        .with("module", proxy_module)
                        .with("path", proxy_path.display().to_string())
                        .with("reason", "the target module belongs to another program"));
                }
            }
            files.push(DeploymentFile {
                relative_path: proxy_module.to_string(),
                source: None,
                content: Some(module.to_vec()),
                sha256: module_hash,
                size: module.len() as i64,
                role: "proxy".to_string(),
            });

            let ini_path = TargetPath::combine(target_directory, "ReShade.ini")?;
            let ini_text = if ini_path.is_file() {
                std::fs::read_to_string(&ini_path).map_err(|error| {
                    AppError::new(ErrorCode::FileLocked)
                        .with("path", ini_path.display().to_string())
                        .with("reason", error.to_string())
                })?
            } else {
                ReShadeInstaller::default_ini().to_string()
            };
            let mut merged = Dlss5Config::merge(&ini_text);
            if let Some(virtual_key) = pending_hotkey {
                merged = Dlss5Config::with_hotkey(&merged, virtual_key);
            }
            let content = merged.into_bytes();
            files.push(DeploymentFile {
                relative_path: "ReShade.ini".to_string(),
                source: None,
                content: Some(content.clone()),
                sha256: sha256_hex(&content),
                size: content.len() as i64,
                role: "config".to_string(),
            });
        }

        let mut options = BTreeMap::new();
        if let Some(proxy_module) = proxy_module {
            options.insert("proxySlot".to_string(), proxy_module.to_string());
        }
        options.insert("api".to_string(), api_key(api).to_string());
        options.insert("packDir".to_string(), pack_directory.display().to_string());
        options.insert("gameExe".to_string(), game_exe.display().to_string());

        let report = DeploymentEngine::apply(
            &files,
            target_directory,
            Self::FAMILY,
            &pack.id,
            &pack.version,
            &options,
            &pack.owned_directories,
            Some(game_exe),
            &paths.backups(),
            &paths.state().join("locks"),
            cancelled,
            progress,
        )?;

        if proxy_module.is_none()
            && let Some(virtual_key) = pending_hotkey
        {
            let ini_path = TargetPath::combine(target_directory, "ReShade.ini")?;
            Dlss5Config::set_hotkey(&ini_path, virtual_key)?;
        }
        if pending_hotkey.is_some() {
            Dlss5HotkeyStore::clear(target_directory, paths);
        }

        Ok(Dlss5Report {
            files_written: report.files_written,
            proxy_module: proxy_module.unwrap_or("vulkan").to_string(),
        })
    }

    /// Removes a pre-2.4 deployment during an asset update. C# 2.x tracked the
    /// GITC pack files but left the ReShade proxy and INI outside its manifest,
    /// so those need a verified cleanup as well.
    pub fn clear_for_update(
        target_directory: &Path,
        paths: &AppPaths,
    ) -> Result<RestoreReport, AppError> {
        let store = BackupStore::new(paths.backups());
        let previous = store.load_manifest(Self::FAMILY, target_directory)?;
        if !previous.as_ref().is_some_and(is_csharp_manifest) {
            return Self::restore_keeping_reshade(target_directory, paths);
        }
        let mut report = DeploymentEngine::restore(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
        )?;
        if let Some(manifest) = previous.as_ref() {
            cleanup_csharp_reshade(target_directory, manifest, paths, &mut report);
        }
        Ok(report)
    }

    /// Writes `[INPUT] KeyOverlay` for an installed game. When the game is
    /// running or the INI is locked the request is queued instead of failing.
    pub fn set_hotkey(
        target_directory: &Path,
        virtual_key: u32,
        game_exe: Option<&Path>,
        paths: &AppPaths,
    ) -> Result<HotkeyOutcome, AppError> {
        let deployed = crate::deployment::BackupStore::new(paths.backups())
            .load_manifest(Self::FAMILY, target_directory)?
            .is_some();
        if !deployed {
            Dlss5HotkeyStore::save(target_directory, virtual_key, paths)?;
            return Ok(HotkeyOutcome::Deferred);
        }
        if game_exe.is_some_and(crate::process::GameProcessProbe::is_running) {
            HotkeyQueue::enqueue(paths, target_directory, game_exe, virtual_key)?;
            return Ok(HotkeyOutcome::Queued);
        }
        match Self::apply_hotkey_now(target_directory, virtual_key, paths) {
            Ok(()) => {
                HotkeyQueue::remove(paths, target_directory);
                Ok(HotkeyOutcome::Applied)
            }
            Err(error) if super::dlss5_lifecycle::is_locked(&error) => {
                HotkeyQueue::enqueue(paths, target_directory, game_exe, virtual_key)?;
                Ok(HotkeyOutcome::Queued)
            }
            Err(error) => Err(error),
        }
    }
}

fn ensure_no_competing_reshade_proxy(
    target_directory: &Path,
    chosen_proxy: &str,
    module_hash: &str,
    previous: Option<&fgm_domain::deployment::DeploymentManifest>,
) -> Result<(), AppError> {
    let active_previous = previous.filter(|manifest| {
        !matches!(
            manifest.state,
            fgm_domain::deployment::DeploymentManifestState::Planned
                | fgm_domain::deployment::DeploymentManifestState::RolledBack
                | fgm_domain::deployment::DeploymentManifestState::Restored
        )
    });
    for candidate in PROXY_CANDIDATES {
        if candidate.eq_ignore_ascii_case(chosen_proxy)
            || candidate.eq_ignore_ascii_case("vulkan-1.dll")
        {
            continue;
        }
        let other_path = target_directory.join(candidate);
        if !other_path.is_file() {
            continue;
        }
        let other_hash = FileHasher::sha256_file(&other_path).ok();
        let is_reshade = ReShadeInstaller::is_reshade_module(&other_path)
            || other_hash
                .as_deref()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(module_hash));
        if !is_reshade {
            continue;
        }
        let will_be_deleted = active_previous.is_some_and(|manifest| {
            manifest.files.iter().any(|record| {
                record.role.eq_ignore_ascii_case("proxy")
                    && record.relative_path.eq_ignore_ascii_case(candidate)
                    && !record.existed_before
                    && other_hash
                        .as_deref()
                        .is_some_and(|hash| hash.eq_ignore_ascii_case(&record.sha256))
            })
        });
        if !will_be_deleted {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("existingModule", candidate)
                .with("module", chosen_proxy)
                .with("path", other_path.display().to_string())
                .with(
                    "reason",
                    "another ReShade proxy module is already present in the target directory",
                ));
        }
    }
    Ok(())
}

fn canonical_proxy(api: GraphicsApi, proxy: &str) -> Option<&'static str> {
    let allowed: &[&'static str] = match api {
        GraphicsApi::Dx12 => &["dxgi.dll", "d3d12.dll"],
        GraphicsApi::Dx11 => &["dxgi.dll", "d3d11.dll"],
        GraphicsApi::Dx10 => &["dxgi.dll", "d3d10.dll"],
        GraphicsApi::Dx9 => &["d3d9.dll"],
        GraphicsApi::OpenGl => &["opengl32.dll"],
        GraphicsApi::Vulkan | GraphicsApi::Unknown => &[],
    };
    allowed
        .iter()
        .copied()
        .find(|candidate| candidate.eq_ignore_ascii_case(proxy))
}

fn api_key(api: GraphicsApi) -> &'static str {
    match api {
        GraphicsApi::Dx12 => "dx12",
        GraphicsApi::Dx11 => "dx11",
        GraphicsApi::Dx10 => "dx10",
        GraphicsApi::Dx9 => "dx9",
        GraphicsApi::Vulkan => "vulkan",
        GraphicsApi::OpenGl => "opengl",
        GraphicsApi::Unknown => "unknown",
    }
}

pub(super) fn first_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("operation failed", |(_, value)| value.as_str())
}

pub(super) fn verified_installer_path(
    pack_directory: &Path,
    pack: &fgm_domain::pack::AssetPack,
) -> Result<std::path::PathBuf, AppError> {
    if pack.trust != fgm_domain::pack::PackTrust::Bundled {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("reason", "runInstaller requires trust = bundled"));
    }
    let (source, expected_sha256) = installer_spec(&pack.steps).ok_or_else(|| {
        AppError::new(ErrorCode::PackInvalid)
            .with("reason", "the DLSS5 pack has no valid runInstaller step")
    })?;
    let setup_path = TargetPath::combine(pack_directory, &source)?;
    let actual = FileHasher::sha256_file(&setup_path)?;
    if !actual.eq_ignore_ascii_case(&expected_sha256) {
        return Err(AppError::new(ErrorCode::PackHashMismatch)
            .with("target", source)
            .with("expected", expected_sha256)
            .with("actual", actual));
    }
    Ok(setup_path)
}

pub(super) fn installer_source(steps: &[Option<AssetPackStep>]) -> Option<String> {
    installer_spec(steps).map(|(source, _)| source)
}

fn installer_spec(steps: &[Option<AssetPackStep>]) -> Option<(String, String)> {
    for step in steps.iter().flatten() {
        if !step.kind.eq_ignore_ascii_case("runInstaller") {
            continue;
        }
        let Some(arguments) = step.arguments.as_ref() else {
            continue;
        };
        let source = arguments
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("source"))
            .map(|(_, value)| value.clone())?;
        let sha256 = arguments
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("sha256"))
            .map(|(_, value)| value.clone())
            .filter(|value| !value.trim().is_empty())?;
        return Some((source, sha256));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_apis_to_proxy_modules() {
        assert_eq!(
            Dlss5Service::proxy_for(GraphicsApi::Dx12).unwrap(),
            "dxgi.dll"
        );
        assert_eq!(
            Dlss5Service::proxy_for(GraphicsApi::Dx11).unwrap(),
            "dxgi.dll"
        );
        assert_eq!(
            Dlss5Service::proxy_for(GraphicsApi::Dx9).unwrap(),
            "d3d9.dll"
        );
        assert!(Dlss5Service::proxy_for(GraphicsApi::Vulkan).is_err());
        assert_eq!(
            Dlss5Service::proxy_for(GraphicsApi::OpenGl).unwrap(),
            "opengl32.dll"
        );
        assert!(Dlss5Service::proxy_for(GraphicsApi::Unknown).is_err());
    }

    #[test]
    fn enforces_proxy_compatibility_per_api() {
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx12, "dxgi.dll"),
            Some("dxgi.dll")
        );
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx12, "D3D12.DLL"),
            Some("d3d12.dll")
        );
        assert_eq!(canonical_proxy(GraphicsApi::Dx12, "d3d11.dll"), None);
        assert_eq!(canonical_proxy(GraphicsApi::Dx12, "d3d9.dll"), None);
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx11, "dxgi.dll"),
            Some("dxgi.dll")
        );
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx11, "d3d11.dll"),
            Some("d3d11.dll")
        );
        assert_eq!(canonical_proxy(GraphicsApi::Dx11, "d3d12.dll"), None);
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx10, "dxgi.dll"),
            Some("dxgi.dll")
        );
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx10, "d3d10.dll"),
            Some("d3d10.dll")
        );
        assert_eq!(
            canonical_proxy(GraphicsApi::Dx9, "d3d9.dll"),
            Some("d3d9.dll")
        );
        assert_eq!(canonical_proxy(GraphicsApi::Dx9, "dxgi.dll"), None);
        assert_eq!(
            canonical_proxy(GraphicsApi::OpenGl, "opengl32.dll"),
            Some("opengl32.dll")
        );
        assert_eq!(canonical_proxy(GraphicsApi::Vulkan, "dxgi.dll"), None);
    }
}
