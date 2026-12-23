mod execute;
mod inspect;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

/// Batch inspection & execution across all deployed game features and system
/// modifications managed by this app.
pub struct BatchRestoreService;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreInventory {
    pub games: Vec<BatchRestoreGame>,
    pub system_items: Vec<BatchRestoreSystemItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreGame {
    pub id: String,
    pub name: String,
    pub target_directory: String,
    pub exe_path: Option<String>,
    /// `"library"`, `"removed"`, or `"orphaned"`.
    pub origin: String,
    pub reachable: bool,
    pub items: Vec<BatchRestoreItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreItem {
    /// `"framegen"`, `"smooth-motion"`, `"dlss5"`, `"anr"`, or `"reframework"`.
    pub category: String,
    pub version: Option<String>,
    pub legacy: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreSystemItem {
    /// `"gpu-spoof"`.
    pub category: String,
    pub applied_name: String,
    pub driver_name: String,
    pub adapter_index: usize,
    pub elevated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreTarget {
    pub category: String,
    #[serde(default)]
    pub game_name: Option<String>,
    #[serde(default)]
    pub target_dir: Option<String>,
    #[serde(default)]
    pub exe_path: Option<String>,
    #[serde(default)]
    pub adapter_index: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreReport {
    pub results: Vec<BatchRestoreItemResult>,
    pub reboot_required: bool,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRestoreItemResult {
    pub category: String,
    pub game_name: String,
    pub target_dir: Option<String>,
    /// `"restored"`, `"conflict"`, `"failed"`, `"skipped"`, or `"cancelled"`.
    pub status: String,
    pub restored_files: usize,
    pub removed_files: usize,
    pub conflicts: Vec<String>,
    pub warnings: Vec<String>,
    pub error_code: Option<String>,
    pub error_context: Vec<(String, String)>,
}

pub(super) fn category_order(category: &str) -> u8 {
    match category {
        "framegen" => 0,
        "smooth-motion" => 1,
        "dlss5" => 2,
        "anr" => 3,
        "frayxel" => 4,
        "reframework" => 5,
        "gpu-spoof" => 6,
        _ => 9,
    }
}
