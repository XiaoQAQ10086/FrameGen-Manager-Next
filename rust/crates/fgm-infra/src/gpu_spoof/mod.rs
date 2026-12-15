pub mod display_adapter;
pub mod gpu_registry;
mod gpu_spoof_legacy;
pub mod gpu_spoof_manifest;
pub mod gpu_spoof_service;
#[cfg(test)]
mod gpu_spoof_tests;
mod registry_acl;
mod registry_acl_win32;

pub use display_adapter::DisplayAdapter;
pub use gpu_spoof_manifest::{GpuSpoofManifest, GpuSpoofOutcome};
pub use gpu_spoof_service::{GpuRestoreMode, GpuSpoofInspection, GpuSpoofService, PRESETS};
