use serde::{Deserialize, Serialize};

use crate::updates::UpdateSource;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackIndex {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    #[serde(default)]
    pub packs: Vec<PackIndexEntry>,
}

fn default_schema_version() -> i32 {
    1
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackIndexEntry {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_min_app")]
    pub min_app_version: String,
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub requires_installer: bool,
    #[serde(default)]
    pub manifest_url: Option<String>,
    #[serde(default)]
    pub manifest_sha256: Option<String>,
    #[serde(default)]
    pub archive: Option<PackArchiveSource>,
    #[serde(default)]
    pub files: Vec<PackFileSource>,
}

fn default_min_app() -> String {
    "2.0.0".to_string()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackArchiveSource {
    pub size: u64,
    pub sha256: String,
    pub urls: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackFileSource {
    pub source: String,
    pub size: u64,
    pub sha256: String,
    pub urls: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdateCandidate {
    pub id: String,
    pub display_name: String,
    pub current_version: String,
    pub new_version: String,
    pub min_app_version: String,
    pub notes: String,
    pub download_bytes: u64,
    pub reused_bytes: u64,
    pub total_bytes: u64,
    pub reused_files: usize,
    pub download_files: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackAppUpgradeRequired {
    pub id: String,
    pub display_name: String,
    pub current_version: String,
    pub new_version: String,
    pub min_app_version: String,
    pub notes: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackCheckReport {
    pub updates: Vec<PackUpdateCandidate>,
    pub requires_app_update: Vec<PackAppUpgradeRequired>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackInstallReport {
    pub id: String,
    pub version: String,
    pub directory: String,
    pub reused_files: usize,
    pub reused_bytes: u64,
    pub downloaded_files: usize,
    pub downloaded_bytes: u64,
}

pub struct PackIndexSource;

impl PackIndexSource {
    pub fn index_urls() -> Vec<String> {
        if let Ok(override_url) = std::env::var("FGM_PACK_INDEX_URL")
            && !override_url.trim().is_empty()
        {
            return vec![override_url.trim().to_string()];
        }
        let direct = format!(
            "https://raw.githubusercontent.com/{}/main/packs.json",
            UpdateSource::REPOSITORY
        );
        let mut urls = vec![direct.clone()];
        urls.extend(
            UpdateSource::mirrors(&direct)
                .into_iter()
                .filter(|url| url != &direct),
        );
        urls
    }
}
