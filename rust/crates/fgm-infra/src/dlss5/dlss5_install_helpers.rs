use std::path::{Path, PathBuf};

use fgm_domain::deployment::{DeploymentManifest, DeploymentManifestState};
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::library::GraphicsApi;
use fgm_domain::pack::{AssetPack, AssetPackStep, PackTrust};

use crate::hashing::FileHasher;
use crate::paths::TargetPath;

use super::dlss5_service::PROXY_CANDIDATES;
use super::reshade_installer::ReShadeInstaller;

pub(super) fn ensure_no_competing_reshade_proxy(
    target_directory: &Path,
    chosen_proxy: &str,
    module_hash: &str,
    previous: Option<&DeploymentManifest>,
) -> Result<(), AppError> {
    let active_previous = previous.filter(|manifest| {
        !matches!(
            manifest.state,
            DeploymentManifestState::Planned
                | DeploymentManifestState::RolledBack
                | DeploymentManifestState::Restored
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

pub(super) fn canonical_proxy(api: GraphicsApi, proxy: &str) -> Option<&'static str> {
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

pub(super) fn api_key(api: GraphicsApi) -> &'static str {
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
    pack: &AssetPack,
) -> Result<PathBuf, AppError> {
    if pack.trust != PackTrust::Bundled {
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
