use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::{AssetPack, PackTrust};

use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::packs::{
    DLSS5_PACK_ID, Dlss5ReleaseService, PackLocator, RESHADE_DLL_32_REL, RESHADE_DLL_64_REL,
};
use crate::paths::{AppPaths, TargetPath};
use crate::pe::PeImports;
use crate::platform::file_version::product_name;

use super::dlss5_service::verified_installer_path;
use super::reshade_zip::extract_entry;

const DEFAULT_INI: &str = "[GENERAL]\r\n\
EffectSearchPaths=.\\reshade-shaders\\Shaders\\**\r\n\
TextureSearchPaths=.\\reshade-shaders\\Textures\\**\r\n\
PreprocessorDefinitions=RESHADE_DEPTH_LINEARIZATION_FAR_PLANE=1000.0,RESHADE_DEPTH_INPUT_IS_UPSIDE_DOWN=0,RESHADE_DEPTH_INPUT_IS_REVERSED=1,RESHADE_DEPTH_INPUT_IS_LOGARITHMIC=0\r\n\
\r\n\
[INPUT]\r\n\
GamepadNavigation=0\r\n\
KeyOverlay=36,0,0,0\r\n";

/// Extracts and installs the ReShade module without running the setup EXE.
pub struct ReShadeInstaller;

impl ReShadeInstaller {
    pub fn extract_entry_from_bytes(data: &[u8], entry_name: &str) -> Option<Vec<u8>> {
        extract_entry(data, entry_name)
    }

    /// Loads verified ReShade DLL bytes from either a downloaded pure-DLL pack
    /// (`reshade/ReShade64.dll` / `ReShade32.dll` + `release-meta.json` hash)
    /// or a bundled pack's verified `runInstaller` archive.
    pub fn load_pack_module(
        pack_directory: &Path,
        pack: &AssetPack,
        game_exe: &Path,
    ) -> Result<Vec<u8>, AppError> {
        let is_64 = PeImports::is_64_bit(game_exe);
        let rel = if is_64 {
            RESHADE_DLL_64_REL
        } else {
            RESHADE_DLL_32_REL
        };
        let dll_path = TargetPath::combine(pack_directory, rel)?;
        if dll_path.is_file() {
            let meta = Dlss5ReleaseService::load_meta(pack_directory).ok_or_else(|| {
                AppError::new(ErrorCode::PackInvalid)
                    .with("packId", DLSS5_PACK_ID)
                    .with(
                        "reason",
                        "downloaded DLSS5 pack is missing release-meta.json",
                    )
            })?;
            let expected = if is_64 {
                &meta.reshade64_sha256
            } else {
                &meta.reshade32_sha256
            };
            let actual = FileHasher::sha256_file(&dll_path)?;
            if expected.is_empty() || !actual.eq_ignore_ascii_case(expected) {
                return Err(AppError::new(ErrorCode::PackHashMismatch)
                    .with("target", rel)
                    .with("expected", expected.clone())
                    .with("actual", actual));
            }
            return std::fs::read(&dll_path).map_err(|error| {
                AppError::new(ErrorCode::FileNotFound)
                    .with("path", dll_path.display().to_string())
                    .with("reason", error.to_string())
            });
        }

        let setup_path = verified_installer_path(pack_directory, pack)?;
        Self::extract_module(&setup_path, game_exe)
    }

    /// Resolves a verified `trust = bundled` ReShade setup executable for
    /// Vulkan global layer registration. Remote downloaded packs never execute
    /// downloaded EXEs; they safely fall back to the bundled baseline setup.
    pub fn resolve_bundled_vulkan_installer(
        pack_directory: &Path,
        pack: &AssetPack,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<PathBuf, AppError> {
        if pack.trust == PackTrust::Bundled
            && let Ok(path) = verified_installer_path(pack_directory, pack)
        {
            return Ok(path);
        }
        let bundled_dir = PackLocator::find_bundled_for_app(DLSS5_PACK_ID, app_version, paths)
            .ok_or_else(|| {
                AppError::new(ErrorCode::PackNotFound)
                    .with("packId", DLSS5_PACK_ID)
                    .with(
                        "reason",
                        "bundled ReShade setup is required for Vulkan layer registration",
                    )
            })?;
        let bundled_pack = PackJson::load(&bundled_dir.join("pack.json"))?;
        verified_installer_path(&bundled_dir, &bundled_pack)
    }

    pub fn extract_module(setup_path: &Path, game_exe: &Path) -> Result<Vec<u8>, AppError> {
        let data = std::fs::read(setup_path).map_err(|error| {
            AppError::new(ErrorCode::FileNotFound)
                .with("path", setup_path.display().to_string())
                .with("reason", error.to_string())
        })?;
        let entry = if PeImports::is_64_bit(game_exe) {
            "ReShade64.dll"
        } else {
            "ReShade32.dll"
        };
        extract_entry(&data, entry).ok_or_else(|| {
            AppError::new(ErrorCode::PackNotFound)
                .with("path", setup_path.display().to_string())
                .with(
                    "reason",
                    format!("{entry} was not found in the setup executable"),
                )
        })
    }

    pub fn is_reshade_module(path: &Path) -> bool {
        path.is_file()
            && product_name(path).is_some_and(|name| name.to_lowercase().contains("reshade"))
    }

    pub fn default_ini() -> &'static str {
        DEFAULT_INI
    }

    pub fn install_module(
        target_directory: &Path,
        proxy_module: &str,
        module: &[u8],
    ) -> Result<(), AppError> {
        if proxy_module.trim().is_empty() {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("reason", "an offline ReShade module name is required"));
        }

        let target = TargetPath::combine(target_directory, proxy_module)?;
        if target.is_file() && !Self::is_reshade_module(&target) {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("path", target.display().to_string())
                .with("reason", "the target module belongs to another program"));
        }

        AtomicFile::write(&target, module)?;
        let ini = TargetPath::combine(target_directory, "ReShade.ini")?;
        if !ini.is_file() {
            AtomicFile::write_text(&ini, DEFAULT_INI)?;
        }
        Ok(())
    }
}
