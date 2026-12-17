use serde::{Deserialize, Serialize};

use super::app_language::AppLanguage;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub language: AppLanguage,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub auto_scan_on_startup: bool,
    #[serde(default = "default_true")]
    pub show_covers: bool,
    #[serde(default = "default_true")]
    pub auto_install_reframework: bool,
    #[serde(default)]
    pub local_covers_only: bool,
    /// Last announcement id acknowledged by the user. Empty means none yet.
    #[serde(default)]
    pub announcement_seen: String,
    /// Opt-in CPU software rendering for GPUs whose driver overrides (e.g. global FXAA/sharpening) corrupt GPU compositing.
    #[serde(default)]
    pub software_rendering: bool,
    /// Opt-in to FluxMotion GitHub pre-release (preview) incremental updates.
    #[serde(default = "default_true")]
    pub fluxmotion_prerelease: bool,
    /// REFramework update & deployment channel: "nightly" (universal) or "stable" (per-game).
    #[serde(default = "default_reframework_channel")]
    pub reframework_channel: String,
    /// Selected Smooth Motion engine: "legacy" (bundled RTX 30/20) or "fluxmotion" (incremental online).
    #[serde(default = "default_smooth_motion_engine")]
    pub smooth_motion_engine: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            language: AppLanguage::System,
            theme: default_theme(),
            auto_scan_on_startup: false,
            show_covers: true,
            auto_install_reframework: true,
            local_covers_only: false,
            announcement_seen: String::new(),
            software_rendering: false,
            fluxmotion_prerelease: true,
            reframework_channel: default_reframework_channel(),
            smooth_motion_engine: default_smooth_motion_engine(),
        }
    }
}

const fn default_schema_version() -> u32 {
    4
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_reframework_channel() -> String {
    "nightly".to_string()
}

fn default_smooth_motion_engine() -> String {
    "legacy".to_string()
}

const fn default_true() -> bool {
    true
}
