mod fluxmotion_github;
pub mod fluxmotion_manifest;
pub mod fluxmotion_release;
mod pack_download;
pub mod pack_index;
pub mod pack_locator;
pub mod pack_update_service;
pub mod pack_version;

pub use fluxmotion_manifest::FLUXMOTION_PACK_ID;
pub use fluxmotion_release::FluxMotionReleaseService;
pub use pack_index::{
    PackAppUpgradeRequired, PackArchiveSource, PackCheckReport, PackFileSource, PackIndex,
    PackIndexEntry, PackIndexSource, PackInstallReport, PackUpdateCandidate,
};
pub use pack_locator::PackLocator;
pub use pack_update_service::PackUpdateService;
pub use pack_version::{app_satisfies_min, compare_pack_version, is_newer_pack};
