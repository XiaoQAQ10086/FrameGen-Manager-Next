pub mod fluxmotion_config;
pub mod fluxmotion_sync;
pub mod pe_arch;
pub mod sm_profile_record;
pub mod sm_profile_store;
pub mod sm_profile_target;
pub mod smooth_motion_change;
pub mod smooth_motion_components;
pub mod smooth_motion_facade;
pub mod smooth_motion_service;
pub mod smooth_motion_state;

pub use fluxmotion_config::{FluxMotionConfig, resolve_log_info};
pub use fluxmotion_sync::{FluxMotionSync, FluxMotionSyncItem, FluxMotionSyncReport};
pub use pe_arch::{PeArch, detect_pe_arch, ensure_x64_executable};
pub use sm_profile_record::SmProfileRecord;
pub use sm_profile_store::SmProfileStore;
pub use sm_profile_target::SmProfileTarget;
pub use smooth_motion_change::SmoothMotionChange;
pub use smooth_motion_components::{
    LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID, SmoothMotionComponents,
    SmoothMotionDeployOptions, SmoothMotionEngine,
};
pub use smooth_motion_facade::SmoothMotionFacade;
pub use smooth_motion_service::SmoothMotionService;
pub use smooth_motion_state::SmoothMotionState;
