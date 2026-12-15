use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::ini::IniDocument;
use fgm_domain::pack::IniSetting;
use fgm_domain::safety::SafePath;
use serde::{Deserialize, Serialize};

use crate::deployment::BackupStore;
use crate::fs::AtomicFile;
use crate::hashing::sha256_hex;
use crate::packs::{FLUXMOTION_PACK_ID, PackLocator};
use crate::paths::{AppPaths, TargetPath};

use super::smooth_motion_components::SmoothMotionComponents;

const INI_FILE: &str = "fluxmotion.ini";
const DEFAULT_LOG_DIR: &str = r"fluxmotion\logs";
const DEFAULT_TEMPLATE: &str = "[General]\r\nEnabled=1\r\n\r\n[Overlay]\r\nEnabled=1\r\nToggleKey=F10\r\nPosX=16\r\nPosY=16\r\nOpacity=215\r\n\r\n[Logging]\r\nLevel=2\r\nDirectory=fluxmotion\\logs\r\nPeriodicStatsSeconds=10\r\n";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FluxMotionConfig {
    pub enabled: bool,
    pub overlay_enabled: bool,
    pub toggle_key: String,
    pub pos_x: u32,
    pub pos_y: u32,
    pub opacity: u8,
    pub log_level: u8,
    pub log_directory: String,
    pub periodic_stats_seconds: u32,
}

impl Default for FluxMotionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            overlay_enabled: true,
            toggle_key: "F10".to_string(),
            pos_x: 16,
            pos_y: 16,
            opacity: 215,
            log_level: 2,
            log_directory: DEFAULT_LOG_DIR.to_string(),
            periodic_stats_seconds: 10,
        }
    }
}

impl FluxMotionConfig {
    pub fn load(target_dir: &Path) -> Self {
        let path = target_dir.join(INI_FILE);
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        let text = String::from_utf8_lossy(&bytes);
        Self::parse_ini(&text)
    }

    pub fn parse_ini(text: &str) -> Self {
        let doc = IniDocument::parse(text);
        let mut cfg = Self::default();
        if let Some(val) = doc.get_value("General", "Enabled") {
            cfg.enabled = val.trim() != "0";
        }
        if let Some(val) = doc.get_value("Overlay", "Enabled") {
            cfg.overlay_enabled = val.trim() != "0";
        }
        if let Some(val) = doc.get_value("Overlay", "ToggleKey")
            && is_valid_toggle_key(val.trim())
        {
            cfg.toggle_key = normalize_toggle_key(val.trim());
        }
        if let Some(val) = doc.get_value("Overlay", "PosX")
            && let Ok(n) = val.trim().parse::<u32>()
        {
            cfg.pos_x = n.min(7680);
        }
        if let Some(val) = doc.get_value("Overlay", "PosY")
            && let Ok(n) = val.trim().parse::<u32>()
        {
            cfg.pos_y = n.min(4320);
        }
        if let Some(val) = doc.get_value("Overlay", "Opacity")
            && let Ok(n) = val.trim().parse::<u8>()
        {
            cfg.opacity = n.clamp(64, 255);
        }
        if let Some(val) = doc.get_value("Logging", "Level")
            && let Ok(n) = val.trim().parse::<u8>()
        {
            cfg.log_level = n.min(3);
        }
        if let Some(val) = doc.get_value("Logging", "Directory")
            && !val.trim().is_empty()
        {
            cfg.log_directory = val.trim().to_string();
        }
        if let Some(val) = doc.get_value("Logging", "PeriodicStatsSeconds")
            && let Ok(n) = val.trim().parse::<u32>()
        {
            cfg.periodic_stats_seconds = n.min(3600);
        }
        cfg
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if !is_valid_toggle_key(&self.toggle_key) {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", "Overlay.ToggleKey")
                .with("value", self.toggle_key.clone())
                .with("reason", "unsupported overlay toggle key"));
        }
        if self.pos_x > 7680 || self.pos_y > 4320 {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", "Overlay.Pos")
                .with("reason", "overlay coordinates out of range"));
        }
        if self.opacity < 64 {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", "Overlay.Opacity")
                .with("reason", "overlay opacity must be between 64 and 255"));
        }
        if self.log_level > 3 {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", "Logging.Level")
                .with("reason", "logging level must be between 0 and 3"));
        }
        if self.periodic_stats_seconds > 3600 {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", "Logging.PeriodicStatsSeconds")
                .with("reason", "periodic stats interval must be 0..=3600"));
        }
        let dir = self.log_directory.trim();
        if dir.is_empty() || SafePath::normalize_relative(dir).is_err() {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", "Logging.Directory")
                .with("reason", "logging directory must be a safe relative path"));
        }
        Ok(())
    }

    pub fn to_ini_settings(&self) -> Vec<IniSetting> {
        vec![
            setting("General", "Enabled", if self.enabled { "1" } else { "0" }),
            setting(
                "Overlay",
                "Enabled",
                if self.overlay_enabled { "1" } else { "0" },
            ),
            setting(
                "Overlay",
                "ToggleKey",
                &normalize_toggle_key(&self.toggle_key),
            ),
            setting("Overlay", "PosX", &self.pos_x.to_string()),
            setting("Overlay", "PosY", &self.pos_y.to_string()),
            setting("Overlay", "Opacity", &self.opacity.to_string()),
            setting("Logging", "Level", &self.log_level.to_string()),
            setting("Logging", "Directory", self.log_directory.trim()),
            setting(
                "Logging",
                "PeriodicStatsSeconds",
                &self.periodic_stats_seconds.to_string(),
            ),
        ]
    }

    /// Saves `fluxmotion.ini` while preserving comments and updates the active
    /// smooth-motion deployment manifest hash so later restore does not false-conflict.
    pub fn save(&self, target_dir: &Path, paths: &AppPaths) -> Result<(), AppError> {
        self.validate()?;
        let ini_path = target_dir.join(INI_FILE);
        let base_text = if ini_path.is_file() {
            let bytes = std::fs::read(&ini_path).map_err(|error| {
                AppError::new(ErrorCode::Internal)
                    .with("path", ini_path.display().to_string())
                    .with("reason", error.to_string())
            })?;
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            load_bundled_template()
        };
        let mut doc = IniDocument::parse(&base_text);
        for item in self.to_ini_settings() {
            doc.set_value(&item.section, &item.key, &item.value);
        }
        let bytes = doc.to_text("\r\n").into_bytes();
        AtomicFile::write(&ini_path, &bytes)?;

        let store = BackupStore::new(paths.backups());
        if let Ok(Some(mut manifest)) =
            store.load_manifest(SmoothMotionComponents::FAMILY, target_dir)
            && let Some(record) = manifest
                .files
                .iter_mut()
                .find(|file| file.relative_path.eq_ignore_ascii_case(INI_FILE))
        {
            record.sha256 = sha256_hex(&bytes);
            record.size = bytes.len() as i64;
            let _ = store.save_manifest(&manifest);
        }
        Ok(())
    }
}

pub fn resolve_log_info(
    target_dir: &Path,
    config: &FluxMotionConfig,
) -> (PathBuf, bool, Option<PathBuf>) {
    let dir = TargetPath::combine(target_dir, config.log_directory.trim())
        .unwrap_or_else(|_| target_dir.join("fluxmotion").join("logs"));
    if !dir.is_dir() {
        return (dir, false, None);
    }
    let newest = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let name = entry.file_name().to_str()?.to_ascii_lowercase();
            if !name.ends_with(".log") {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, path))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path);
    (dir, true, newest)
}

fn load_bundled_template() -> String {
    if let Some(dir) = PackLocator::find(FLUXMOTION_PACK_ID)
        && let Ok(bytes) = std::fs::read(dir.join(INI_FILE))
    {
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    DEFAULT_TEMPLATE.to_string()
}

fn setting(section: &str, key: &str, value: &str) -> IniSetting {
    IniSetting {
        section: section.to_string(),
        key: key.to_string(),
        value: value.to_string(),
    }
}

pub fn is_valid_toggle_key(value: &str) -> bool {
    let upper = value.trim().to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "HOME" | "END" | "INSERT" | "PAUSE" | "SCROLLLOCK" | "NONE"
    ) {
        return true;
    }
    if let Some(rest) = upper.strip_prefix('F')
        && let Ok(num) = rest.parse::<u8>()
    {
        return (1..=24).contains(&num);
    }
    false
}

fn normalize_toggle_key(value: &str) -> String {
    let upper = value.trim().to_ascii_uppercase();
    match upper.as_str() {
        "HOME" => "Home".to_string(),
        "END" => "End".to_string(),
        "INSERT" => "Insert".to_string(),
        "PAUSE" => "Pause".to_string(),
        "SCROLLLOCK" => "ScrollLock".to_string(),
        "NONE" => "None".to_string(),
        _ => upper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates_fluxmotion_ini() {
        let cfg = FluxMotionConfig::parse_ini(
            "[General]\nEnabled=0\n[Overlay]\nEnabled=1\nToggleKey=home\nPosX=32\nPosY=48\nOpacity=180\n[Logging]\nLevel=3\nDirectory=fluxmotion\\logs\nPeriodicStatsSeconds=30\n",
        );
        assert!(!cfg.enabled);
        assert_eq!(cfg.toggle_key, "Home");
        assert_eq!(cfg.pos_x, 32);
        assert_eq!(cfg.opacity, 180);
        assert_eq!(cfg.log_level, 3);
        assert!(cfg.validate().is_ok());

        let mut bad = cfg.clone();
        bad.toggle_key = "InvalidKey".to_string();
        assert!(bad.validate().is_err());

        let mut bad_dir = cfg;
        bad_dir.log_directory = "../escape".to_string();
        assert!(bad_dir.validate().is_err());
    }
}
