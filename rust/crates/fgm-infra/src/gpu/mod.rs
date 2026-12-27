pub(crate) mod dxgi_probe;
pub mod gpu_detector;
pub mod gpu_info;
pub mod hags;
pub(crate) mod live_adapter;

pub use gpu_detector::GpuDetector;
pub use gpu_info::GpuInfo;
pub use hags::{HagsProbe, HagsState};

/// Fast filesystem probe for NVIDIA's `NvPresent64.dll`, which powers
/// Smooth Motion's Driver Neural path on RTX 20/30 series cards.
pub fn nv_present_available() -> bool {
    let Some(system_root) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let system32 = std::path::PathBuf::from(system_root).join("System32");
    if system32.join("NvPresent64.dll").is_file() {
        return true;
    }
    let repo = system32.join("DriverStore").join("FileRepository");
    let Ok(entries) = std::fs::read_dir(&repo) else {
        return false;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        if name.starts_with("nv") && entry.path().join("NvPresent64.dll").is_file() {
            return true;
        }
    }
    false
}
