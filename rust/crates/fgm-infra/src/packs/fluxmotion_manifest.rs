use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::{
    AssetPack, AssetPackFile, AssetPackIni, AssetPackStep, IniSetting, PackTrust,
};
use fgm_domain::safety::SafePath;
use serde::{Deserialize, Serialize};

use crate::hashing::FileHasher;

pub const FLUXMOTION_PACK_ID: &str = "smooth-motion.fluxmotion";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FluxMotionManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub min_app_version: Option<String>,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub repo: String,
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub generated_utc: String,
    #[serde(default)]
    pub archive: Option<String>,
    #[serde(default)]
    pub full_archive: Option<FluxMotionArchive>,
    #[serde(default)]
    pub files: Vec<FluxMotionManifestFile>,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FluxMotionArchive {
    pub asset: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FluxMotionManifestFile {
    pub path: String,
    #[serde(default)]
    pub asset: Option<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub preserve_user_config: bool,
    pub size: u64,
    pub sha256: String,
}

impl FluxMotionManifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, AppError> {
        let parsed: Self = serde_json::from_slice(bytes).map_err(|error| {
            AppError::new(ErrorCode::PackInvalid).with(
                "reason",
                format!("invalid FluxMotion manifest.json: {error}"),
            )
        })?;
        if parsed.schema_version != 1 {
            return Err(AppError::new(ErrorCode::PackInvalid)
                .with("layoutChanged", "true")
                .with(
                    "reason",
                    format!(
                        "unsupported FluxMotion manifest schema_version {}",
                        parsed.schema_version
                    ),
                ));
        }
        if parsed.version.trim().is_empty() || parsed.files.is_empty() {
            return Err(AppError::new(ErrorCode::PackInvalid)
                .with("layoutChanged", "true")
                .with(
                    "reason",
                    "FluxMotion manifest.json is missing version or files",
                ));
        }
        Ok(parsed)
    }

    pub fn archive_asset(&self) -> Option<&str> {
        self.full_archive
            .as_ref()
            .map(|item| item.asset.as_str())
            .or(self.archive.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

impl FluxMotionManifestFile {
    pub fn asset_name(&self) -> Option<String> {
        if let Some(explicit) = self
            .asset
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return Some(explicit.to_string());
        }
        let normalized = self.path.replace('\\', "/");
        normalized
            .rsplit('/')
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    }

    pub fn normalized_path(&self) -> Result<String, AppError> {
        SafePath::normalize_relative(&self.path)
    }
}

/// Converts a verified FluxMotion `manifest.json` into a standard `AssetPack`
/// (`pack.json`) understood by `PackLocator`, `PackDeploymentPlanner`, and
/// `PackPayloadValidator`.
pub fn build_asset_pack(manifest: &FluxMotionManifest) -> Result<AssetPack, AppError> {
    build_asset_pack_with_title(manifest, None)
}

pub fn build_asset_pack_with_title(
    manifest: &FluxMotionManifest,
    release_title: Option<&str>,
) -> Result<AssetPack, AppError> {
    let mut files: Vec<Option<AssetPackFile>> = Vec::new();
    let mut ini: Option<AssetPackIni> = None;

    for entry in &manifest.files {
        let source = entry.normalized_path()?;
        let sha256 = entry.sha256.to_ascii_lowercase();
        let size = i64::try_from(entry.size).map_err(|_| {
            AppError::new(ErrorCode::PackInvalid).with("reason", "file size exceeds i64 range")
        })?;
        let lower_role = entry.role.to_ascii_lowercase();
        let file_name = source.rsplit('/').next().unwrap_or(&source);

        if lower_role == "config" || file_name.eq_ignore_ascii_case("fluxmotion.ini") {
            ini = Some(AssetPackIni {
                target: "fluxmotion.ini".to_string(),
                template: source,
                mode: "merge".to_string(),
                template_sha256: Some(sha256),
                template_size: Some(size),
                stock_values: default_ini_stock_values(),
            });
            continue;
        }

        if lower_role == "core" || source.eq_ignore_ascii_case("fluxmotion/fluxmotion_core.dll") {
            files.push(Some(AssetPackFile {
                source: source.clone(),
                target: "fluxmotion/fluxmotion_core.dll".to_string(),
                role: "runtime".to_string(),
                required: true,
                proxy_slot: false,
                sha256: Some(sha256),
                size: Some(size),
            }));
            continue;
        }

        if lower_role == "proxy_asi" || file_name.eq_ignore_ascii_case("FluxMotion.asi") {
            for target in ["FluxMotion.asi", "plugins/FluxMotion.asi"] {
                files.push(Some(AssetPackFile {
                    source: source.clone(),
                    target: target.to_string(),
                    role: "proxy".to_string(),
                    required: true,
                    proxy_slot: true,
                    sha256: Some(sha256.clone()),
                    size: Some(size),
                }));
            }
            continue;
        }

        if lower_role.starts_with("proxy") || file_name.to_ascii_lowercase().ends_with(".dll") {
            files.push(Some(AssetPackFile {
                source: source.clone(),
                target: file_name.to_string(),
                role: "proxy".to_string(),
                required: true,
                proxy_slot: true,
                sha256: Some(sha256),
                size: Some(size),
            }));
        }
    }

    let has_core = files
        .iter()
        .flatten()
        .any(|file| file.role.eq_ignore_ascii_case("runtime"));
    let has_proxy = files.iter().flatten().any(|file| file.proxy_slot);
    if !has_core || !has_proxy {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("layoutChanged", "true")
            .with(
                "reason",
                "upstream FluxMotion layout changed: missing required core runtime or proxy DLL",
            ));
    }

    // Ensure default proxy (`version.dll`) comes first so PackDeploymentPlanner
    // picks it automatically when no explicit `proxySlot` option is supplied.
    files.sort_by_key(|item| {
        let Some(file) = item else { return 3 };
        if file.proxy_slot && file.target.eq_ignore_ascii_case("version.dll") {
            0
        } else if file.proxy_slot {
            1
        } else {
            2
        }
    });

    let mut steps = vec![Some(AssetPackStep {
        kind: "copyFiles".to_string(),
        arguments: None,
    })];
    if ini.is_some() {
        steps.push(Some(AssetPackStep {
            kind: "writeIni".to_string(),
            arguments: None,
        }));
    }

    let display_name = release_title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if !manifest.tag.trim().is_empty() {
                manifest.tag.trim().to_string()
            } else {
                manifest.version.trim().to_string()
            }
        });

    Ok(AssetPack {
        schema_version: 1,
        id: FLUXMOTION_PACK_ID.to_string(),
        version: manifest
            .version
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string(),
        display_name,
        min_app_version: manifest
            .min_app_version
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("2.0.0")
            .to_string(),
        gpu_routes: vec!["Sm86".to_string(), "Sm75".to_string()],
        owned_directories: vec!["fluxmotion".to_string()],
        files,
        ini,
        steps,
        trust: PackTrust::Verified,
    })
}

/// Synthesizes a `FluxMotionManifest` from an extracted release archive when an
/// older release (such as `v0.1.0-preview`) did not ship a `manifest.json`.
pub fn synthesize_from_directory(
    dir: &Path,
    version: &str,
    tag: &str,
) -> Result<FluxMotionManifest, AppError> {
    let candidates: [(&str, &str, bool, bool); 8] = [
        ("fluxmotion/fluxmotion_core.dll", "core", true, false),
        ("version.dll", "proxy_default", false, false),
        ("fluxmotion.ini", "config", false, true),
        ("alternatives/winmm.dll", "proxy_alt", false, false),
        ("alternatives/dxgi.dll", "proxy_alt", false, false),
        ("alternatives/dbghelp.dll", "proxy_alt", false, false),
        ("alternatives/dinput8.dll", "proxy_alt", false, false),
        ("alternatives/FluxMotion.asi", "proxy_asi", false, false),
    ];

    let mut files = Vec::new();
    for (rel, role, required, preserve) in candidates {
        let full = dir.join(rel.replace('/', "\\"));
        if !full.is_file() {
            if required {
                return Err(AppError::new(ErrorCode::PackInvalid)
                    .with("path", rel)
                    .with("reason", "archive is missing required FluxMotion file"));
            }
            continue;
        }
        let size = std::fs::metadata(&full)
            .map_err(|error| {
                AppError::new(ErrorCode::Internal)
                    .with("path", full.display().to_string())
                    .with("reason", error.to_string())
            })?
            .len();
        let sha256 = FileHasher::sha256_file(&full)?;
        files.push(FluxMotionManifestFile {
            path: rel.to_string(),
            asset: None,
            role: role.to_string(),
            required,
            preserve_user_config: preserve,
            size,
            sha256,
        });
    }

    Ok(FluxMotionManifest {
        schema_version: 1,
        min_app_version: None,
        project: "FluxMotion".to_string(),
        repo: "XiaoQAQ10086/FluxMotion".to_string(),
        version: version.trim_start_matches(['v', 'V']).to_string(),
        tag: tag.to_string(),
        generated_utc: String::new(),
        archive: None,
        full_archive: None,
        files,
    })
}

fn default_ini_stock_values() -> Vec<Option<IniSetting>> {
    let entries = [
        ("General", "Enabled", "1"),
        ("Overlay", "Enabled", "1"),
        ("Overlay", "ToggleKey", "F10"),
        ("Overlay", "PosX", "16"),
        ("Overlay", "PosY", "16"),
        ("Overlay", "Opacity", "215"),
        ("Logging", "Level", "2"),
        ("Logging", "Directory", r"fluxmotion\logs"),
        ("Logging", "PeriodicStatsSeconds", "10"),
    ];
    entries
        .into_iter()
        .map(|(section, key, value)| {
            Some(IniSetting {
                section: section.to_string(),
                key: key.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fgm_domain::pack::PackValidator;

    #[test]
    fn parses_real_manifest_with_string_archive_and_omitted_asset_field() {
        let json = r#"{
            "schema_version": 1,
            "project": "FluxMotion",
            "repo": "XiaoQAQ10086/FluxMotion",
            "version": "0.1.1-preview",
            "tag": "v0.1.1-preview",
            "archive": "FluxMotion-v0.1.1-preview-win64.zip",
            "files": [
                {
                    "path": "fluxmotion/fluxmotion_core.dll",
                    "role": "core",
                    "required": true,
                    "preserve_user_config": false,
                    "size": 532480,
                    "sha256": "53a8f0ea015dba3cc3dc3d832148b59c4d13b9f928b00d5a508f82c984b2e495"
                },
                {
                    "path": "version.dll",
                    "role": "proxy_default",
                    "required": false,
                    "preserve_user_config": false,
                    "size": 108544,
                    "sha256": "16cf787bf438951748302208983c3a3c7672eabd3accc54b4cd8c0e36b66668c"
                },
                {
                    "path": "alternatives/FluxMotion.asi",
                    "role": "proxy_asi",
                    "required": false,
                    "preserve_user_config": false,
                    "size": 106496,
                    "sha256": "02d6f9fceda598009e21119f0cab4e56784f6f397e84b97d3e76885de5fc3448"
                },
                {
                    "path": "fluxmotion.ini",
                    "role": "config",
                    "required": false,
                    "preserve_user_config": true,
                    "size": 583,
                    "sha256": "6a5393fab976ad17f1ce630d1d8c312272533a7357e675871cde027b84fc9449"
                }
            ]
        }"#;
        let manifest = FluxMotionManifest::parse(json.as_bytes()).unwrap();
        assert_eq!(
            manifest.archive_asset(),
            Some("FluxMotion-v0.1.1-preview-win64.zip")
        );
        assert_eq!(
            manifest.files[0].asset_name().as_deref(),
            Some("fluxmotion_core.dll")
        );
        assert_eq!(
            manifest.files[2].asset_name().as_deref(),
            Some("FluxMotion.asi")
        );
        let pack = build_asset_pack(&manifest).unwrap();
        assert!(PackValidator::validate(&pack, Some("2.6.7")).is_valid());
        assert_eq!(pack.files[0].as_ref().unwrap().target, "version.dll");
        assert!(
            pack.files
                .iter()
                .flatten()
                .any(|f| f.target == "plugins/FluxMotion.asi")
        );
    }
}
