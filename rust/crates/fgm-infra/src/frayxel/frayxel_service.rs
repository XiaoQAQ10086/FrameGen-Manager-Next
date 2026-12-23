use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use fgm_domain::deployment::DeploymentState;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::ini::IniDocument;
use fgm_domain::pack::IniSetting;
use serde::{Deserialize, Serialize};

use crate::deployment::{
    BackupStore, DeploymentEngine, DeploymentInspector, DeploymentProgress, DeploymentReport,
    PackDeploymentPlanner, ProxyOwner, ProxyStatus, RestoreReport,
};
use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::AppPaths;
use crate::process::GameProcessProbe;
use crate::smooth_motion::ensure_x64_executable;

pub const FRAYXEL_FAMILY: &str = "frayxel";
pub const FRAYXEL_PACK_ID: &str = "frayxel.optiscaler";
pub const FRAYXEL_PROXY_SLOTS: [&str; 5] = [
    "dxgi.dll",
    "version.dll",
    "winmm.dll",
    "dbghelp.dll",
    "d3d12.dll",
];

const CONFLICTING_FAMILIES: [&str; 3] = ["framegen.sm86", "smooth-motion", "anr"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrayxelConfig {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_multiplier")]
    pub multiplier: u8,
    #[serde(default = "default_shortcut_key")]
    pub shortcut_key: String,
    #[serde(default)]
    pub proxy_slot: Option<String>,
}

impl Default for FrayxelConfig {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            multiplier: default_multiplier(),
            shortcut_key: default_shortcut_key(),
            proxy_slot: None,
        }
    }
}

fn default_mode() -> String {
    "standard".to_string()
}

const fn default_multiplier() -> u8 {
    2
}

fn default_shortcut_key() -> String {
    "0x2D".to_string()
}

impl FrayxelConfig {
    pub fn normalized(&self) -> Result<Self, AppError> {
        let mode = match self.mode.trim().to_ascii_lowercase().as_str() {
            "" | "standard" => "standard".to_string(),
            "performance" => "performance".to_string(),
            other => {
                return Err(AppError::new(ErrorCode::InvalidArgument)
                    .with("mode", other.to_string())
                    .with("reason", "Frayxel mode must be standard or performance"));
            }
        };
        if !(2..=6).contains(&self.multiplier) {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("multiplier", self.multiplier.to_string())
                .with("reason", "Frayxel multiplier must be between 2 and 6"));
        }
        let shortcut_key = normalize_shortcut_key(&self.shortcut_key)?;
        let proxy_slot = match self
            .proxy_slot
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(raw) => {
                let matched = FRAYXEL_PROXY_SLOTS
                    .iter()
                    .find(|slot| slot.eq_ignore_ascii_case(raw))
                    .ok_or_else(|| {
                        AppError::new(ErrorCode::InvalidArgument)
                            .with("proxySlot", raw.to_string())
                            .with("reason", "unsupported Frayxel proxy slot")
                    })?;
                Some((*matched).to_string())
            }
            None => None,
        };
        Ok(Self {
            mode,
            multiplier: self.multiplier,
            shortcut_key,
            proxy_slot,
        })
    }
}

fn normalize_shortcut_key(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return Ok("0x2D".to_string());
    }
    if trimmed == "-1" {
        return Ok("-1".to_string());
    }
    let parsed = if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        trimmed.parse::<u32>().ok()
    };
    let Some(vk) = parsed.filter(|value| (1..=0xFE).contains(value)) else {
        return Err(AppError::new(ErrorCode::InvalidArgument)
            .with("shortcutKey", trimmed.to_string())
            .with("reason", "invalid OptiScaler shortcut virtual key code"));
    };
    Ok(format!("0x{vk:02X}"))
}

pub struct FrayxelService;

impl FrayxelService {
    pub const FAMILY: &'static str = FRAYXEL_FAMILY;
    pub const PACK_ID: &'static str = FRAYXEL_PACK_ID;

    pub fn recommend_proxy(target_directory: &Path, backups_root: &Path) -> String {
        let entries = ProxyStatus::inspect(target_directory, backups_root).unwrap_or_default();
        for slot in FRAYXEL_PROXY_SLOTS {
            let occupied = entries.iter().any(|entry| {
                entry.module.eq_ignore_ascii_case(slot) && entry.owner != ProxyOwner::Frayxel
            });
            if !occupied {
                return slot.to_string();
            }
        }
        FRAYXEL_PROXY_SLOTS[0].to_string()
    }

    pub fn deploy(
        target_directory: &Path,
        game_exe: Option<&Path>,
        config: &FrayxelConfig,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
    ) -> Result<DeploymentReport, AppError> {
        let normalized = config.normalized()?;
        ensure_not_running(target_directory, game_exe)?;
        if let Some(exe) = game_exe {
            ensure_x64_executable(exe)?;
        }
        ensure_no_conflicting_family(target_directory, paths)?;

        let mut roots = PackLocator::roots();
        let data_packs = paths.packs();
        if !roots.iter().any(|root| {
            root.to_string_lossy()
                .eq_ignore_ascii_case(&data_packs.to_string_lossy())
        }) {
            roots.push(data_packs);
        }
        let pack_directory = PackLocator::find_in_for_app(&roots, Self::PACK_ID, app_version)
            .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("packId", Self::PACK_ID))?;

        Self::deploy_from(
            &pack_directory,
            target_directory,
            game_exe,
            &normalized,
            app_version,
            paths,
            cancelled,
            progress,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn deploy_from(
        pack_directory: &Path,
        target_directory: &Path,
        game_exe: Option<&Path>,
        config: &FrayxelConfig,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
    ) -> Result<DeploymentReport, AppError> {
        let normalized = config.normalized()?;
        ensure_not_running(target_directory, game_exe)?;
        if let Some(exe) = game_exe {
            ensure_x64_executable(exe)?;
        }
        ensure_no_conflicting_family(target_directory, paths)?;

        let proxy_slot = normalized
            .proxy_slot
            .clone()
            .unwrap_or_else(|| Self::recommend_proxy(target_directory, &paths.backups()));

        let entries = ProxyStatus::inspect(target_directory, &paths.backups())?;
        if let Some(existing) = entries.iter().find(|entry| {
            entry.module.eq_ignore_ascii_case(&proxy_slot) && entry.owner != ProxyOwner::Frayxel
        }) {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", existing.module.clone())
                .with("owner", existing.owner.key().to_string())
                .with("reason", "the selected proxy slot is already in use"));
        }

        let pack = PackJson::load(&pack_directory.join("pack.json"))?;
        let mut options = BTreeMap::new();
        options.insert("proxySlot".to_string(), proxy_slot);
        options.insert("mode".to_string(), normalized.mode.clone());
        options.insert("multiplier".to_string(), normalized.multiplier.to_string());
        options.insert("shortcutKey".to_string(), normalized.shortcut_key.clone());
        if let Some(exe) = game_exe {
            options.insert("gameExe".to_string(), exe.display().to_string());
        }

        let ini_overrides = vec![
            IniSetting {
                section: "FrameGen".to_string(),
                key: "Enabled".to_string(),
                value: "true".to_string(),
            },
            IniSetting {
                section: "FrameGen".to_string(),
                key: "FGOutput".to_string(),
                value: "FXFG".to_string(),
            },
            IniSetting {
                section: "FXFG".to_string(),
                key: "Multiplier".to_string(),
                value: normalized.multiplier.to_string(),
            },
            IniSetting {
                section: "FXFG".to_string(),
                key: "Mode".to_string(),
                value: normalized.mode.clone(),
            },
            IniSetting {
                section: "Menu".to_string(),
                key: "ShortcutKey".to_string(),
                value: normalized.shortcut_key.clone(),
            },
        ];

        let plan = PackDeploymentPlanner::plan(
            &pack,
            pack_directory,
            target_directory,
            &options,
            &ini_overrides,
            Some(app_version),
        )?;

        DeploymentEngine::apply(
            &plan.files,
            target_directory,
            Self::FAMILY,
            &pack.id,
            &pack.version,
            &options,
            &pack.owned_directories,
            game_exe,
            &paths.backups(),
            &paths.state().join("locks"),
            cancelled,
            progress,
        )
    }

    pub fn update_config(
        target_directory: &Path,
        game_exe: Option<&Path>,
        config: &FrayxelConfig,
        paths: &AppPaths,
    ) -> Result<FrayxelConfig, AppError> {
        let normalized = config.normalized()?;
        ensure_not_running(target_directory, game_exe)?;

        let store = BackupStore::new(paths.backups());
        let mut manifest = store
            .load_manifest(Self::FAMILY, target_directory)?
            .ok_or_else(|| {
                AppError::new(ErrorCode::ManifestMissing)
                    .with("path", target_directory.display().to_string())
            })?;

        let ini_path = target_directory.join("OptiScaler.ini");
        if !ini_path.is_file() {
            return Err(
                AppError::new(ErrorCode::FileNotFound).with("path", ini_path.display().to_string())
            );
        }
        let raw = std::fs::read_to_string(&ini_path).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", ini_path.display().to_string())
                .with("reason", error.to_string())
        })?;
        let mut doc = IniDocument::parse(&raw);
        doc.set_value("FrameGen", "Enabled", "true");
        doc.set_value("FrameGen", "FGOutput", "FXFG");
        doc.set_value("FXFG", "Multiplier", &normalized.multiplier.to_string());
        doc.set_value("FXFG", "Mode", &normalized.mode);
        doc.set_value("Menu", "ShortcutKey", &normalized.shortcut_key);
        let updated_bytes = doc.to_text("\r\n").into_bytes();
        AtomicFile::write(&ini_path, &updated_bytes)?;

        if let Some(record) = manifest
            .files
            .iter_mut()
            .find(|item| item.relative_path.eq_ignore_ascii_case("OptiScaler.ini"))
        {
            record.sha256 = FileHasher::sha256_file(&ini_path)?;
            record.size = updated_bytes.len() as i64;
        }
        manifest
            .options
            .insert("mode".to_string(), normalized.mode.clone());
        manifest
            .options
            .insert("multiplier".to_string(), normalized.multiplier.to_string());
        manifest
            .options
            .insert("shortcutKey".to_string(), normalized.shortcut_key.clone());
        store.save_manifest(&manifest)?;

        Ok(FrayxelConfig {
            mode: normalized.mode,
            multiplier: normalized.multiplier,
            shortcut_key: normalized.shortcut_key,
            proxy_slot: manifest.options.get("proxySlot").cloned(),
        })
    }

    pub fn restore(
        target_directory: &Path,
        game_exe: Option<&Path>,
        paths: &AppPaths,
    ) -> Result<RestoreReport, AppError> {
        ensure_not_running(target_directory, game_exe)?;

        // OptiScaler writes user menu changes back into OptiScaler.ini in-game.
        // If we created OptiScaler.ini fresh (no pre-existing user backup), allow
        // clean removal without false-positive hash conflicts while still keeping
        // strict SHA-256 verification on every binary DLL.
        let store = BackupStore::new(paths.backups());
        if let Ok(Some(mut manifest)) = store.load_manifest(Self::FAMILY, target_directory) {
            let mut changed = false;
            for record in &mut manifest.files {
                if record.relative_path.eq_ignore_ascii_case("OptiScaler.ini")
                    && !record.existed_before
                    && record.backup_relative_path.is_none()
                {
                    let ini_path = target_directory.join("OptiScaler.ini");
                    if ini_path.is_file()
                        && let Ok(actual_hash) = FileHasher::sha256_file(&ini_path)
                        && !actual_hash.eq_ignore_ascii_case(&record.sha256)
                    {
                        record.sha256 = actual_hash;
                        changed = true;
                    }
                }
            }
            if changed {
                let _ = store.save_manifest(&manifest);
            }
        }

        let report = DeploymentEngine::restore(
            Self::FAMILY,
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
        )?;

        if report.conflicts.is_empty() {
            cleanup_runtime_artifacts(target_directory);
        }
        Ok(report)
    }
}

pub fn cleanup_runtime_artifacts(target_directory: &Path) {
    let _ = std::fs::remove_file(target_directory.join("OptiScaler.log"));
    let d3d12_dir = target_directory.join("OptiScaler").join("D3D12_OptiScaler");
    let _ = std::fs::remove_dir(&d3d12_dir);
    let _ = std::fs::remove_dir(target_directory.join("OptiScaler"));
}

fn ensure_not_running(target_directory: &Path, game_exe: Option<&Path>) -> Result<(), AppError> {
    let running = match game_exe {
        Some(exe) => GameProcessProbe::is_running(exe),
        None => GameProcessProbe::is_directory_running(target_directory),
    };
    if running {
        let path = game_exe.unwrap_or(target_directory).display().to_string();
        return Err(AppError::new(ErrorCode::GameRunning)
            .with("path", path)
            .with("reason", "the game is still running"));
    }
    Ok(())
}

fn ensure_no_conflicting_family(target_directory: &Path, paths: &AppPaths) -> Result<(), AppError> {
    for family in CONFLICTING_FAMILIES {
        let Ok(inspection) =
            DeploymentInspector::inspect(family, target_directory, &paths.backups(), None)
        else {
            continue;
        };
        if inspection.has_manifest && inspection.state != DeploymentState::NotDeployed {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("owner", family)
                .with(
                    "reason",
                    "another frame generation mode is already deployed to this directory",
                ));
        }
    }
    Ok(())
}
