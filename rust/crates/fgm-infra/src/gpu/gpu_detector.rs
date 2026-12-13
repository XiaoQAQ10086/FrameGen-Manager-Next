use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fgm_domain::gpu::GpuRoute;
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::paths::AppPaths;
use crate::process::ProcessRunner;

use super::gpu_info::GpuInfo;
use super::hags::{HagsProbe, HagsState};
use super::live_adapter::{self, VENDOR_AMD, VENDOR_INTEL, VENDOR_NVIDIA};

const MEMORY_TTL: Duration = Duration::from_secs(60);
const DISK_TTL_SECONDS: u64 = 24 * 60 * 60;

struct MemoryEntry {
    at: Instant,
    fingerprint: Option<String>,
    info: GpuInfo,
}

#[derive(Deserialize, Serialize)]
struct DiskEntry {
    saved_at: u64,
    fingerprint: Option<String>,
    name: String,
    driver_version: String,
    route: GpuRoute,
    driver_supported: bool,
}

static CACHE: OnceLock<Mutex<Option<MemoryEntry>>> = OnceLock::new();

/// Detects NVIDIA GPU name, driver version and Smooth Motion route.
pub struct GpuDetector;

impl GpuDetector {
    /// Returns a cached result when it is still fresh, otherwise detects once.
    ///
    /// The cache is in memory for 60 seconds and on disk for 24 hours. Disk
    /// entries are ignored when the display driver version changed.
    pub fn detect_cached(paths: &AppPaths) -> Option<GpuInfo> {
        let cache = CACHE.get_or_init(|| Mutex::new(None));
        let mut guard = cache.lock().ok()?;
        let fingerprint = adapter_driver_fingerprint();
        if let Some(entry) = guard.as_ref()
            && entry.at.elapsed() < MEMORY_TTL
            && entry.fingerprint == fingerprint
        {
            return Some(fresh_hags(&entry.info));
        }
        if let Some(info) = load_disk(paths, fingerprint.as_deref()) {
            *guard = Some(MemoryEntry {
                at: Instant::now(),
                fingerprint,
                info: info.clone(),
            });
            return Some(fresh_hags(&info));
        }
        let info = Self::detect()?;
        save_disk(paths, &info, fingerprint.as_deref());
        *guard = Some(MemoryEntry {
            at: Instant::now(),
            fingerprint,
            info: info.clone(),
        });
        Some(info)
    }

    /// Drops both cache layers; used after registry GPU name changes.
    pub fn invalidate_cache(paths: &AppPaths) {
        if let Some(cache) = CACHE.get()
            && let Ok(mut guard) = cache.lock()
        {
            *guard = None;
        }
        let _ = std::fs::remove_file(disk_path(paths));
    }

    pub fn detect() -> Option<GpuInfo> {
        let live = live_adapter::detect_primary_adapter();
        if live
            .as_ref()
            .is_none_or(|adapter| adapter.vendor_id == VENDOR_NVIDIA)
            && let Some(nvidia) = query_nvidia_smi()
        {
            return Some(nvidia);
        }
        live.map(|adapter| {
            Self::classify_with_vendor(
                Some(adapter.vendor_id),
                &adapter.name,
                &adapter.driver_version,
            )
        })
    }

    pub fn classify(name: &str, driver_version: &str) -> GpuInfo {
        Self::classify_with_vendor(None, name, driver_version)
    }

    pub(crate) fn classify_with_vendor(
        vendor_id: Option<u32>,
        name: &str,
        driver_version: &str,
    ) -> GpuInfo {
        let upper = name.to_uppercase();
        let non_nvidia_vendor = matches!(vendor_id, Some(VENDOR_AMD | VENDOR_INTEL));
        let route = if non_nvidia_vendor
            || upper.contains("AMD")
            || upper.contains("RADEON")
            || upper.contains("INTEL")
            || upper.contains("ARC(")
            || upper.contains("ARC ")
        {
            GpuRoute::Unsupported
        } else if upper.contains("RTX 50") || upper.contains("RTX 40") {
            GpuRoute::NotNeeded
        } else if upper.contains("QUADRO RTX") {
            GpuRoute::Sm75
        } else if upper.contains("RTX A") || upper.contains("RTX 2050") || upper.contains("RTX 30")
        {
            GpuRoute::Sm86
        } else if upper.contains("GTX 16") {
            GpuRoute::Gtx16
        } else if upper.contains("RTX 20") || upper.contains("TITAN RTX") {
            GpuRoute::Sm75
        } else if upper.contains("GTX 10")
            || upper.contains("GTX 9")
            || upper.contains("GTX 7")
            || upper.contains("GT 10")
            || upper.contains("GT 9")
            || upper.contains("MX1")
            || upper.contains("QUADRO")
            || upper.contains("TESLA")
        {
            GpuRoute::Pascal
        } else {
            GpuRoute::Unsupported
        };

        GpuInfo {
            name: name.to_string(),
            driver_version: driver_version.to_string(),
            route,
            driver_supported: route == GpuRoute::Unsupported
                || driver_at_least(driver_version, 616, 64),
            hags: HagsProbe::read(),
        }
    }

    fn parse_line(line: &str) -> Option<GpuInfo> {
        let (name, driver) = line.split_once(',')?;
        let name = name.trim();
        let driver = driver.trim();
        if name.is_empty() || driver.is_empty() {
            return None;
        }
        Some(Self::classify(name, driver))
    }
}

fn fresh_hags(info: &GpuInfo) -> GpuInfo {
    let mut copy = info.clone();
    copy.hags = HagsProbe::read();
    copy
}

fn disk_path(paths: &AppPaths) -> std::path::PathBuf {
    paths.cache().join("gpu.json")
}

fn load_disk(paths: &AppPaths, fingerprint: Option<&str>) -> Option<GpuInfo> {
    let bytes = std::fs::read(disk_path(paths)).ok()?;
    let entry: DiskEntry = serde_json::from_slice(&bytes).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(entry.saved_at) >= DISK_TTL_SECONDS {
        return None;
    }
    if entry.fingerprint.as_deref() != fingerprint {
        return None;
    }
    Some(GpuInfo {
        name: entry.name,
        driver_version: entry.driver_version,
        route: entry.route,
        driver_supported: entry.driver_supported,
        hags: HagsState::Unknown,
    })
}

fn save_disk(paths: &AppPaths, info: &GpuInfo, fingerprint: Option<&str>) {
    let Ok(saved_at) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let entry = DiskEntry {
        saved_at: saved_at.as_secs(),
        fingerprint: fingerprint.map(str::to_string),
        name: info.name.clone(),
        driver_version: info.driver_version.clone(),
        route: info.route,
        driver_supported: info.driver_supported,
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&entry) {
        let _ = AtomicFile::write(&disk_path(paths), &bytes);
    }
}

fn query_nvidia_smi() -> Option<GpuInfo> {
    let exe = nvidia_smi_path();
    let result = ProcessRunner::run(
        &exe,
        &[
            "--query-gpu=name,driver_version".to_string(),
            "--format=csv,noheader".to_string(),
        ],
        None,
        Duration::from_secs(5),
        &AtomicBool::new(false),
    )
    .ok()?;
    if result.timed_out || result.exit_code != 0 {
        return None;
    }
    result
        .standard_output
        .lines()
        .find_map(GpuDetector::parse_line)
}

fn nvidia_smi_path() -> PathBuf {
    if let Ok(system_root) = std::env::var("SystemRoot") {
        let candidate = PathBuf::from(system_root)
            .join("System32")
            .join("nvidia-smi.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(program_files) = std::env::var("ProgramFiles") {
        let candidate = PathBuf::from(program_files)
            .join("NVIDIA Corporation")
            .join("NVSMI")
            .join("nvidia-smi.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("nvidia-smi.exe")
}

/// Cheap display-driver fingerprint from the live primary adapter without spawning nvidia-smi.
fn adapter_driver_fingerprint() -> Option<String> {
    live_adapter::detect_primary_adapter().map(|adapter| {
        format!(
            "{:04x}:{}|{}",
            adapter.vendor_id, adapter.name, adapter.driver_version
        )
    })
}

fn driver_at_least(value: &str, major: u32, minor: u32) -> bool {
    let mut parts = value.trim().split('.');
    let Some(major_value) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return false;
    };
    let minor_value = parts
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .unwrap_or(0);
    (major_value, minor_value) >= (major, minor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_known_routes() {
        assert_eq!(
            GpuDetector::classify("NVIDIA GeForce RTX 3070", "621.01").route,
            GpuRoute::Sm86
        );
        assert_eq!(
            GpuDetector::classify("NVIDIA GeForce RTX 2080", "621.01").route,
            GpuRoute::Sm75
        );
        assert_eq!(
            GpuDetector::classify("NVIDIA GeForce RTX 4090", "621.01").route,
            GpuRoute::NotNeeded
        );
        assert_eq!(
            GpuDetector::classify("NVIDIA GeForce GTX 1660", "621.01").route,
            GpuRoute::Gtx16
        );
        assert_eq!(
            GpuDetector::classify("NVIDIA GeForce RTX 2050", "621.01").route,
            GpuRoute::Sm86
        );
        assert_eq!(
            GpuDetector::classify("NVIDIA TITAN RTX", "621.01").route,
            GpuRoute::Sm75
        );
        assert_eq!(
            GpuDetector::classify("AMD Radeon RX 7900", "1.0").route,
            GpuRoute::Unsupported
        );
    }

    #[test]
    fn checks_driver_threshold() {
        assert!(!driver_at_least("616.63", 616, 64));
        assert!(driver_at_least("616.64", 616, 64));
        assert!(driver_at_least("621.01", 616, 64));
        assert!(!driver_at_least("unknown", 616, 64));
    }

    #[test]
    fn skips_virtual_adapters() {
        assert!(live_adapter::is_virtual_adapter(
            "GameViewer Virtual Display Adapter"
        ));
        assert!(live_adapter::is_virtual_adapter(
            "Microsoft Basic Display Adapter"
        ));
        assert!(!live_adapter::is_virtual_adapter("NVIDIA GeForce RTX 3070"));
        assert!(!live_adapter::is_virtual_adapter("AMD Radeon RX 7900 XTX"));
    }

    #[test]
    fn amd_and_intel_are_not_marked_driver_too_old() {
        let amd = GpuDetector::classify("AMD Radeon RX 5500 XT", "31.0.24033.1003");
        assert_eq!(amd.route, GpuRoute::Unsupported);
        assert!(amd.driver_supported);

        let intel = GpuDetector::classify("Intel(R) Arc(TM) A770", "31.0.101.5333");
        assert_eq!(intel.route, GpuRoute::Unsupported);
        assert!(intel.driver_supported);

        let arc_by_vendor = GpuDetector::classify_with_vendor(
            Some(VENDOR_INTEL),
            "Arc(TM) B580 Graphics",
            "32.0.101.6647",
        );
        assert_eq!(arc_by_vendor.route, GpuRoute::Unsupported);
        assert!(arc_by_vendor.driver_supported);
    }

    #[test]
    fn normalizes_registry_driver_versions() {
        assert_eq!(
            live_adapter::normalize_driver_version("32.0.16.2124"),
            "621.24"
        );
        assert_eq!(
            live_adapter::normalize_driver_version("32.0.15.6094"),
            "560.94"
        );
        assert_eq!(live_adapter::normalize_driver_version("unknown"), "unknown");
    }

    #[test]
    fn parses_nvidia_smi_line() {
        let info = GpuDetector::parse_line("NVIDIA GeForce RTX 3070, 621.01").unwrap();
        assert_eq!(info.name, "NVIDIA GeForce RTX 3070");
        assert_eq!(info.driver_version, "621.01");
        assert!(info.driver_supported);
    }
}
