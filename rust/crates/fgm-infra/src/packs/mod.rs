mod dlss5_inventory;
pub mod dlss5_release;
mod dlss5_revert;
mod dlss5_stage;
mod dlss5_stage_sources;
mod dlss5_upstream;
mod framegen_github;
pub mod framegen_release;
#[cfg(test)]
mod framegen_release_tests;
mod framegen_stage_helpers;
mod pack_download;
pub mod pack_index;
pub mod pack_inventory;
mod pack_inventory_files;
pub mod pack_locator;
pub mod pack_update_service;
mod pack_update_stage;
pub mod pack_version;
mod reframework_github;
pub mod reframework_release;
mod reframework_stable;
mod reframework_stage;

pub use dlss5_release::{
    DLSS5_GITC_ID, DLSS5_PACK_ID, DLSS5_RESHADE_ID, Dlss5ReleaseMeta, Dlss5ReleaseService,
    RESHADE_DLL_32_REL, RESHADE_DLL_64_REL,
};
pub use framegen_release::{FRAMEGEN_PACK_ID, FramegenReleaseService};
pub use pack_index::{
    PackAppUpgradeRequired, PackArchiveSource, PackCheckReport, PackFileSource, PackIndex,
    PackIndexEntry, PackIndexSource, PackInstallReport, PackUpdateCandidate,
};
pub use pack_inventory::{
    AnrAssetInventory, AssetFileEntry, AssetInventoryReport, Dlss5ModelAssetEntry,
    Dlss5ModelInventory, MANAGED_PACK_IDS, ManagedPackInventory, PackInventoryService,
};
pub use pack_locator::PackLocator;
pub use pack_update_service::PackUpdateService;
pub use pack_version::{app_satisfies_min, compare_pack_version, is_newer_pack};
pub use reframework_github::{STABLE_GAME_KEYS, matched_stable_games, stable_game_key_for_exe};
pub use reframework_release::{
    REFRAMEWORK_PACK_ID, ReframeworkReleaseService, ReframeworkStableInventory,
};
