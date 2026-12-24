use std::collections::BTreeMap;
use std::path::Path;

use fgm_domain::deployment::DeployedFileRecord;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::gpu::GpuRoute;
use fgm_domain::ini::IniDocument;
use fgm_domain::pack::{AssetPack, IniSetting};

use crate::deployment::{BackupStore, DeploymentFile, PackPlan, ProxyOwner, ProxyStatus};
use crate::fs::AtomicFile;
use crate::hashing::{FileHasher, sha256_hex};
use crate::packs::PackLocator;
use crate::paths::{AppPaths, TargetPath};
use crate::process::GameProcessProbe;

use super::smooth_motion_components::{
    LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID, SmoothMotionComponents,
};

pub const SM_PROXY_SLOTS: [&str; 5] = [
    "version.dll",
    "winmm.dll",
    "dinput8.dll",
    "d3d11.dll",
    "dsound.dll",
];
pub const SM_ASI_FILENAME: &str = "SmoothMotion30.asi";
pub const SM_INI_FILENAME: &str = "nvsmooth30.ini";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmoothMotionConfig {
    pub source_fps_cap: String,
    pub toggle_key: String,
    pub logging: bool,
}

impl Default for SmoothMotionConfig {
    fn default() -> Self {
        Self {
            source_fps_cap: "auto".to_string(),
            toggle_key: "F11".to_string(),
            logging: false,
        }
    }
}

impl SmoothMotionConfig {
    pub fn normalized(&self) -> Result<Self, AppError> {
        let cap_raw = self.source_fps_cap.trim();
        let source_fps_cap = if cap_raw.is_empty() || cap_raw.eq_ignore_ascii_case("auto") {
            "auto".to_string()
        } else if cap_raw == "0" {
            "0".to_string()
        } else {
            let value = cap_raw.parse::<u32>().map_err(|_| {
                AppError::new(ErrorCode::InvalidArgument)
                    .with("sourceFpsCap", cap_raw.to_string())
                    .with("reason", "sourceFpsCap must be auto, 0, or 15..1000")
            })?;
            if !(15..=1000).contains(&value) {
                return Err(AppError::new(ErrorCode::InvalidArgument)
                    .with("sourceFpsCap", cap_raw.to_string())
                    .with("reason", "sourceFpsCap must be auto, 0, or 15..1000"));
            }
            value.to_string()
        };

        let toggle_key = normalize_toggle_key(&self.toggle_key)?;
        Ok(Self {
            source_fps_cap,
            toggle_key,
            logging: self.logging,
        })
    }

    pub fn to_ini_settings(&self) -> Vec<IniSetting> {
        vec![
            IniSetting {
                section: "SmoothMotion".to_string(),
                key: "Enabled".to_string(),
                value: "1".to_string(),
            },
            IniSetting {
                section: "SmoothMotion".to_string(),
                key: "SourceFpsCap".to_string(),
                value: self.source_fps_cap.clone(),
            },
            IniSetting {
                section: "SmoothMotion".to_string(),
                key: "ToggleKey".to_string(),
                value: self.toggle_key.clone(),
            },
            IniSetting {
                section: "SmoothMotion".to_string(),
                key: "EnableVulkan".to_string(),
                value: "1".to_string(),
            },
            IniSetting {
                section: "SmoothMotion".to_string(),
                key: "Logging".to_string(),
                value: if self.logging { "1" } else { "0" }.to_string(),
            },
        ]
    }

    pub fn write_to_options(&self, options: &mut BTreeMap<String, String>) {
        options.insert("sourceFpsCap".to_string(), self.source_fps_cap.clone());
        options.insert("toggleKey".to_string(), self.toggle_key.clone());
        options.insert(
            "logging".to_string(),
            if self.logging { "1" } else { "0" }.to_string(),
        );
    }
}

pub fn normalize_toggle_key(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("F11".to_string());
    }
    if trimmed == "0" || trimmed == "-1" {
        return Ok("0".to_string());
    }
    let upper = trimmed.to_ascii_uppercase();
    const NAMED: [&str; 17] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "INSERT",
        "HOME", "END", "PGUP", "PGDN",
    ];
    if NAMED.contains(&upper.as_str()) {
        return Ok(upper);
    }
    if let Some(hex) = upper.strip_prefix("0X")
        && let Ok(code) = u32::from_str_radix(hex, 16)
        && (1..=0xFE).contains(&code)
    {
        return Ok(format!("0x{code:02X}"));
    }
    Err(AppError::new(ErrorCode::InvalidArgument)
        .with("toggleKey", trimmed.to_string())
        .with("reason", "unsupported Smooth Motion toggleKey"))
}

/// Picks the first unoccupied Smooth Motion proxy slot. Prefers direct
/// `version.dll` (zero loader overhead), falling back to UAL slots when
/// `version.dll` is occupied by DLSS5 / ReShade / another mod.
pub fn recommend_sm_proxy(
    target_directory: &Path,
    backups_root: &Path,
    avoid_dinput8: bool,
) -> String {
    let entries = ProxyStatus::inspect(target_directory, backups_root).unwrap_or_default();
    for slot in SM_PROXY_SLOTS {
        if avoid_dinput8 && slot.eq_ignore_ascii_case("dinput8.dll") {
            continue;
        }
        let occupied = entries.iter().any(|entry| {
            entry.module.eq_ignore_ascii_case(slot) && entry.owner != ProxyOwner::SmoothMotion
        });
        if !occupied {
            return slot.to_string();
        }
    }
    "version.dll".to_string()
}

/// Adjusts a planned Smooth Motion deployment for direct `version.dll` vs UAL
/// carrier slots (`winmm.dll`, `dinput8.dll`, `d3d11.dll`, `dsound.dll`).
pub fn finalize_sm_plan(pack: &AssetPack, plan: &mut PackPlan, active_proxy: &str) {
    let has_asi_entry = pack
        .files
        .iter()
        .flatten()
        .any(|file| file.target.eq_ignore_ascii_case(SM_ASI_FILENAME));
    if !has_asi_entry {
        return;
    }
    if active_proxy.eq_ignore_ascii_case("version.dll") {
        // Direct mode: only `version.dll` + `nvsmooth30.ini` are needed.
        plan.files
            .retain(|file| !file.relative_path.eq_ignore_ascii_case(SM_ASI_FILENAME));
        return;
    }
    let Some(stem) = active_proxy
        .strip_suffix(".dll")
        .or_else(|| active_proxy.strip_suffix(".DLL"))
    else {
        return;
    };
    let loader_ini_name = format!("{stem}.ini");
    let content = ual_loader_ini_bytes();
    let sha256 = sha256_hex(&content);
    let size = content.len() as i64;
    plan.files.push(DeploymentFile {
        relative_path: loader_ini_name,
        source: None,
        content: Some(content),
        sha256,
        size,
        role: "config".to_string(),
    });
}

fn ual_loader_ini_bytes() -> Vec<u8> {
    concat!(
        "; Ultimate ASI Loader v9.7.4 (managed by FrameGen Manager-Next).\r\n",
        "; Load SmoothMotion30.asi explicitly without activating unrelated ASIs.\r\n",
        "[GlobalSets]\r\n",
        "LoadPlugins=1\r\n",
        "LoadFromScriptsOnly=1\r\n",
        "LoadRecursively=0\r\n",
        "DontLoadFromDllMain=1\r\n",
        "LoadFromAPI=\r\n",
        "LoadExtraPlugins=SmoothMotion30.asi\r\n",
        "DisableCrashDumps=1\r\n",
        "\r\n",
        "[FileLoader]\r\n",
        "OverloadFromFolder=\r\n",
    )
    .as_bytes()
    .to_vec()
}

/// Updates `nvsmooth30.ini` in-place for an already-deployed Smooth Motion game
/// without reinstalling DLLs. Backward-compatible with pre-INI Fix 40 installs
/// that only deployed `version.dll`.
pub fn update_sm_config(
    route: GpuRoute,
    target_directory: &Path,
    game_exe: Option<&Path>,
    config: &SmoothMotionConfig,
    paths: &AppPaths,
) -> Result<SmoothMotionConfig, AppError> {
    let normalized = config.normalized()?;
    if let Some(exe) = game_exe {
        if GameProcessProbe::is_running(exe) {
            return Err(AppError::new(ErrorCode::GameRunning)
                .with("path", exe.display().to_string())
                .with("reason", "the game is still running"));
        }
    } else if GameProcessProbe::is_directory_running(target_directory) {
        return Err(AppError::new(ErrorCode::GameRunning)
            .with("path", target_directory.display().to_string())
            .with("reason", "the game is still running"));
    }

    let store = BackupStore::new(paths.backups());
    let mut manifest = store
        .load_manifest(SmoothMotionComponents::FAMILY, target_directory)?
        .ok_or_else(|| {
            AppError::new(ErrorCode::ManifestMissing)
                .with("path", target_directory.display().to_string())
        })?;

    let ini_path = TargetPath::combine(target_directory, SM_INI_FILENAME)?;
    let raw = if ini_path.is_file() {
        std::fs::read_to_string(&ini_path).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", ini_path.display().to_string())
                .with("reason", error.to_string())
        })?
    } else {
        load_ini_template(route).unwrap_or_else(|| {
            "[SmoothMotion]\r\nEnabled=1\r\nSourceFpsCap=auto\r\nToggleKey=F11\r\nEnableVulkan=1\r\nLogging=0\r\n"
                .to_string()
        })
    };

    let mut doc = IniDocument::parse(&raw);
    for setting in normalized.to_ini_settings() {
        doc.set_value(&setting.section, &setting.key, &setting.value);
    }
    let updated_bytes = doc.to_text("\r\n").into_bytes();
    AtomicFile::write(&ini_path, &updated_bytes)?;
    let new_hash = FileHasher::sha256_file(&ini_path)?;

    if let Some(record) = manifest
        .files
        .iter_mut()
        .find(|item| item.relative_path.eq_ignore_ascii_case(SM_INI_FILENAME))
    {
        record.sha256 = new_hash;
        record.size = updated_bytes.len() as i64;
    } else {
        manifest.files.push(DeployedFileRecord {
            relative_path: SM_INI_FILENAME.to_string(),
            role: "config".to_string(),
            sha256: new_hash,
            size: updated_bytes.len() as i64,
            last_write_time_utc_ticks: None,
            existed_before: false,
            backup_relative_path: None,
        });
    }

    normalized.write_to_options(&mut manifest.options);
    store.save_manifest(&manifest)?;
    Ok(normalized)
}

fn load_ini_template(route: GpuRoute) -> Option<String> {
    let preferred = match route {
        GpuRoute::Sm75 => [LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID],
        _ => [LEGACY_SM_RTX30_PACK_ID, LEGACY_SM_RTX20_PACK_ID],
    };
    for pack_id in preferred {
        if let Some(dir) = PackLocator::find(pack_id)
            && let Ok(text) = std::fs::read_to_string(dir.join(SM_INI_FILENAME))
        {
            return Some(text);
        }
    }
    None
}

/// Syncs the recorded hash of a tool-created `nvsmooth30.ini` before restore
/// so harmless manual tweaks do not block clean uninstall, while preserving
/// strict SHA-256 verification on all binary DLL/ASI files and pre-existing INIs.
pub fn sync_created_ini_before_restore(target_directory: &Path, paths: &AppPaths) {
    let store = BackupStore::new(paths.backups());
    let Ok(Some(mut manifest)) =
        store.load_manifest(SmoothMotionComponents::FAMILY, target_directory)
    else {
        return;
    };
    let mut changed = false;
    for record in &mut manifest.files {
        if !record.relative_path.eq_ignore_ascii_case(SM_INI_FILENAME)
            || record.existed_before
            || record.backup_relative_path.is_some()
        {
            continue;
        }
        let Ok(path) = TargetPath::combine(target_directory, &record.relative_path) else {
            continue;
        };
        if path.is_file()
            && let Ok(hash) = FileHasher::sha256_file(&path)
            && !hash.eq_ignore_ascii_case(&record.sha256)
        {
            record.sha256 = hash;
            record.size = std::fs::metadata(&path)
                .map(|m| m.len() as i64)
                .unwrap_or(record.size);
            changed = true;
        }
    }
    if changed {
        let _ = store.save_manifest(&manifest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_configs_and_rejects_invalid_values() {
        let cfg = SmoothMotionConfig {
            source_fps_cap: " AUTO ".to_string(),
            toggle_key: "f10".to_string(),
            logging: true,
        }
        .normalized()
        .unwrap();
        assert_eq!(cfg.source_fps_cap, "auto");
        assert_eq!(cfg.toggle_key, "F10");
        assert!(cfg.logging);

        let hex = SmoothMotionConfig {
            source_fps_cap: "90".to_string(),
            toggle_key: "0x7a".to_string(),
            logging: false,
        }
        .normalized()
        .unwrap();
        assert_eq!(hex.source_fps_cap, "90");
        assert_eq!(hex.toggle_key, "0x7A");

        assert!(
            SmoothMotionConfig {
                source_fps_cap: "5".to_string(),
                ..Default::default()
            }
            .normalized()
            .is_err()
        );
        assert!(
            SmoothMotionConfig {
                toggle_key: "INVALID_KEY".to_string(),
                ..Default::default()
            }
            .normalized()
            .is_err()
        );
    }
}
