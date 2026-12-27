use std::path::PathBuf;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::paths::AppPaths;

use super::display_adapter::DisplayAdapter;
use super::gpu_registry::read_string;
use super::gpu_spoof_legacy::parse_legacy_backup;

/// Structured audit record returned by GPU spoof apply/restore so callers
/// always persist full registry & ACL trace details to `fgm.log`.
#[derive(Clone, Debug)]
pub struct GpuSpoofOutcome {
    pub adapter: DisplayAdapter,
    pub from_value: String,
    pub to_value: String,
    pub acl_used: bool,
    pub acl_restore_error: Option<i32>,
    pub legacy_values_restored: usize,
    pub legacy_warnings: Vec<String>,
}

/// Backup written before the first spoof; kept until the original is restored.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GpuSpoofManifest {
    pub schema_version: u32,
    pub instance_path: String,
    pub original_device_desc: String,
    pub driver_name: String,
    pub applied_name: String,
    pub applied_at_unix_ms: i64,
}

impl GpuSpoofManifest {
    pub fn new(
        instance_path: &str,
        original_device_desc: &str,
        driver_name: &str,
        applied_name: &str,
        applied_at_unix_ms: i64,
    ) -> Self {
        Self {
            schema_version: 1,
            instance_path: instance_path.to_string(),
            original_device_desc: original_device_desc.to_string(),
            driver_name: driver_name.to_string(),
            applied_name: applied_name.to_string(),
            applied_at_unix_ms,
        }
    }
}

pub(crate) fn manifest_path(paths: &AppPaths) -> PathBuf {
    paths.state().join("gpu-name").join("manifest.json")
}

pub(crate) fn load_manifest(paths: &AppPaths) -> Result<Option<GpuSpoofManifest>, AppError> {
    let path = manifest_path(paths);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("path", path.display().to_string())
                .with("reason", error.to_string()));
        }
    };
    if let Ok(manifest) = serde_json::from_slice::<GpuSpoofManifest>(&bytes) {
        return Ok(Some(manifest));
    }
    if let Some(manifest) = parse_legacy_backup(&bytes) {
        let _ = save_manifest(paths, &manifest);
        return Ok(Some(manifest));
    }
    let bad = path.with_extension("json.bad");
    let _ = std::fs::remove_file(&bad);
    let _ = std::fs::rename(&path, &bad);
    Ok(None)
}

/// Reconciles `state/gpu-name/manifest.json` against currently active adapters.
/// If the recorded PCI instance no longer exists in the registry or is no longer
/// among the active NVIDIA adapters (e.g. after a driver update or PCI re-enumeration),
/// the stale manifest is archived to `manifest.stale.json` and cleared so neither
/// `apply` nor `restore` can enter a deadlock.
pub(crate) fn reconcile_manifest(
    paths: &AppPaths,
    adapters: &[DisplayAdapter],
) -> Result<(Option<GpuSpoofManifest>, Option<String>), AppError> {
    reconcile_manifest_with(paths, adapters, |instance_path| {
        read_string(instance_path, "DeviceDesc")
    })
}

fn reconcile_manifest_with<F>(
    paths: &AppPaths,
    adapters: &[DisplayAdapter],
    read_device_desc: F,
) -> Result<(Option<GpuSpoofManifest>, Option<String>), AppError>
where
    F: Fn(&str) -> Option<String>,
{
    let Some(manifest) = load_manifest(paths)? else {
        return Ok((None, None));
    };
    let matches_active = adapters.iter().any(|adapter| {
        adapter
            .instance_path
            .eq_ignore_ascii_case(&manifest.instance_path)
    });
    if matches_active {
        return Ok((Some(manifest), None));
    }
    let current_desc = read_device_desc(&manifest.instance_path);
    // Preserve the backup when:
    // 1. The recorded PCI registry key still carries our applied spoof name
    //    (for example a temporarily disabled GPU or unplugged eGPU on a multi-GPU system), OR
    // 2. No live NVIDIA adapter is enumerated yet and the key still exists (Safe Mode).
    let still_spoofed_in_registry = current_desc
        .as_deref()
        .is_some_and(|desc| desc.eq_ignore_ascii_case(&manifest.applied_name));
    if still_spoofed_in_registry || (adapters.is_empty() && current_desc.is_some()) {
        return Ok((Some(manifest), None));
    }
    let stale_instance = manifest.instance_path.clone();
    archive_stale_manifest(paths);
    Ok((None, Some(stale_instance)))
}

fn archive_stale_manifest(paths: &AppPaths) {
    let path = manifest_path(paths);
    let stale_path = path.with_file_name("manifest.stale.json");
    if let Ok(bytes) = std::fs::read(&path) {
        let _ = AtomicFile::write(&stale_path, &bytes);
    }
    let _ = std::fs::remove_file(&path);
}

pub(crate) fn save_manifest(paths: &AppPaths, manifest: &GpuSpoofManifest) -> Result<(), AppError> {
    let directory = paths.state().join("gpu-name");
    std::fs::create_dir_all(&directory).map_err(|error| {
        AppError::new(ErrorCode::Internal)
            .with("path", directory.display().to_string())
            .with("reason", error.to_string())
    })?;
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?;
    AtomicFile::write(&directory.join("manifest.json"), &bytes)
}

pub(crate) fn verify_backup(paths: &AppPaths, expected: &GpuSpoofManifest) -> Result<(), AppError> {
    let stored = load_manifest(paths)?;
    if stored.as_ref() == Some(expected) {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::Internal)
        .with("reason", "the GPU name backup could not be read back"))
}

pub(crate) fn rollback_manifest(paths: &AppPaths, previous: Option<&GpuSpoofManifest>) {
    match previous {
        Some(manifest) => {
            let _ = save_manifest(paths, manifest);
        }
        None => {
            let _ = std::fs::remove_file(manifest_path(paths));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

    fn test_paths() -> AppPaths {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        AppPaths::new(
            std::env::temp_dir().join(format!("fgm-spoof-{nanos}-{seq}")),
            false,
        )
        .unwrap()
    }

    fn adapter(instance_path: &str) -> DisplayAdapter {
        DisplayAdapter {
            instance_path: instance_path.to_string(),
            driver_index: "0001".to_string(),
            driver_name: "NVIDIA GeForce RTX 3070".to_string(),
            device_desc: "@oem23.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070".to_string(),
            display_name: "NVIDIA GeForce RTX 3070".to_string(),
            dedicated_vram: 0,
        }
    }

    #[test]
    fn migrates_the_csharp_backup_format() {
        let paths = test_paths();
        let directory = paths.state().join("gpu-name");
        std::fs::create_dir_all(&directory).unwrap();
        let legacy = serde_json::json!({
            "schemaVersion": 1,
            "savedAt": "2026-11-20T10:00:00.0000000+00:00",
            "entries": [{
                "enumKey": r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_140A7377&REV_A1\4&1babdf5b&0&0009",
                "existedBefore": true,
                "original": "@nvlddmkm.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070",
                "applied": "NVIDIA GeForce RTX 5060",
                "driverName": "NVIDIA GeForce RTX 3070",
                "savedAt": "2026-11-20T10:00:00.0000000+00:00"
            }]
        });
        std::fs::write(directory.join("manifest.json"), legacy.to_string()).unwrap();

        let manifest = load_manifest(&paths).unwrap().unwrap();

        assert_eq!(manifest.applied_name, "NVIDIA GeForce RTX 5060");
        assert_eq!(
            manifest.original_device_desc,
            "@nvlddmkm.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070"
        );
        assert!(manifest.instance_path.contains("VEN_10DE"));
        let stored: GpuSpoofManifest =
            serde_json::from_slice(&std::fs::read(directory.join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(stored, manifest);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn quarantines_an_unreadable_manifest_without_failing_the_page() {
        let paths = test_paths();
        let directory = paths.state().join("gpu-name");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("manifest.json"), b"{not json").unwrap();

        assert_eq!(load_manifest(&paths).unwrap(), None);

        assert!(directory.join("manifest.json.bad").is_file());
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn clears_stale_manifest_when_adapter_instance_path_changed() {
        let paths = test_paths();
        let old_path = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_261719DA&REV_A1\4&2d2193f2&0&0008";
        let new_path = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_261719DA&REV_A1\4&19bdc405&0&0008";
        let manifest = GpuSpoofManifest::new(
            old_path,
            "@oem23.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 5090",
            1_797_427_737_481,
        );
        save_manifest(&paths, &manifest).unwrap();

        let (active, cleared) =
            reconcile_manifest_with(&paths, &[adapter(new_path)], |_| None).unwrap();

        assert_eq!(active, None);
        assert_eq!(cleared.as_deref(), Some(old_path));
        assert!(!manifest_path(&paths).exists());
        assert!(
            paths
                .state()
                .join("gpu-name")
                .join("manifest.stale.json")
                .is_file()
        );
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn preserves_manifest_when_active_adapter_matches_case_insensitively() {
        let paths = test_paths();
        let stored_path = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484\4&19BDC405&0&0008";
        let live_path = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484\4&19bdc405&0&0008";
        let manifest = GpuSpoofManifest::new(
            stored_path,
            "@oem23.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 5090",
            1_797_427_737_481,
        );
        save_manifest(&paths, &manifest).unwrap();

        let (active, cleared) = reconcile_manifest_with(&paths, &[adapter(live_path)], |_| {
            Some("NVIDIA GeForce RTX 5090".to_string())
        })
        .unwrap();

        assert_eq!(active, Some(manifest));
        assert_eq!(cleared, None);
        assert!(manifest_path(&paths).is_file());
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn preserves_manifest_when_second_active_gpu_still_owns_it() {
        let paths = test_paths();
        let gpu0 = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484\4&aaaa&0&0008";
        let gpu1 = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2684\4&bbbb&0&0009";
        let manifest = GpuSpoofManifest::new(
            gpu0,
            "RTX 3070",
            "NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 5090",
            1_797_427_737_481,
        );
        save_manifest(&paths, &manifest).unwrap();

        let (active, cleared) =
            reconcile_manifest_with(&paths, &[adapter(gpu0), adapter(gpu1)], |_| {
                Some("NVIDIA GeForce RTX 5090".to_string())
            })
            .unwrap();

        assert_eq!(active, Some(manifest));
        assert_eq!(cleared, None);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn preserves_manifest_on_multi_gpu_when_spoofed_gpu_is_disabled_but_still_spoofed() {
        let paths = test_paths();
        let gpu0 = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484\4&aaaa&0&0008";
        let gpu1 = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2684\4&bbbb&0&0009";
        let manifest = GpuSpoofManifest::new(
            gpu0,
            "RTX 3070",
            "NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 5090",
            1_797_427_737_481,
        );
        save_manifest(&paths, &manifest).unwrap();

        let (active, cleared) = reconcile_manifest_with(&paths, &[adapter(gpu1)], |_| {
            Some("NVIDIA GeForce RTX 5090".to_string())
        })
        .unwrap();

        assert_eq!(active, Some(manifest));
        assert_eq!(cleared, None);
        assert!(manifest_path(&paths).is_file());
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn preserves_manifest_when_no_adapters_enumerated_but_registry_key_still_exists() {
        let paths = test_paths();
        let gpu0 = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484\4&aaaa&0&0008";
        let manifest = GpuSpoofManifest::new(
            gpu0,
            "RTX 3070",
            "NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 5090",
            1_797_427_737_481,
        );
        save_manifest(&paths, &manifest).unwrap();

        let (active, cleared) =
            reconcile_manifest_with(&paths, &[], |_| Some("RTX 3070".to_string())).unwrap();

        assert_eq!(active, Some(manifest));
        assert_eq!(cleared, None);
        assert!(manifest_path(&paths).is_file());
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn clears_manifest_when_registry_key_is_gone_even_without_active_adapters() {
        let paths = test_paths();
        let gpu0 = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484\4&aaaa&0&0008";
        let manifest = GpuSpoofManifest::new(
            gpu0,
            "RTX 3070",
            "NVIDIA GeForce RTX 3070",
            "NVIDIA GeForce RTX 5090",
            1_797_427_737_481,
        );
        save_manifest(&paths, &manifest).unwrap();

        let (active, cleared) = reconcile_manifest_with(&paths, &[], |_| None).unwrap();

        assert_eq!(active, None);
        assert_eq!(cleared.as_deref(), Some(gpu0));
        assert!(!manifest_path(&paths).exists());
        assert!(
            paths
                .state()
                .join("gpu-name")
                .join("manifest.stale.json")
                .is_file()
        );
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn migrates_legacy_csharp_backup_and_clears_if_instance_is_stale() {
        let paths = test_paths();
        let directory = paths.state().join("gpu-name");
        std::fs::create_dir_all(&directory).unwrap();
        let old_path = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_140A7377&REV_A1\4&1babdf5b&0&0009";
        let new_path = r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_140A7377&REV_A1\4&99999999&0&0009";
        let legacy = serde_json::json!({
            "schemaVersion": 1,
            "savedAt": "2026-11-20T10:00:00.0000000+00:00",
            "entries": [{
                "enumKey": old_path,
                "existedBefore": true,
                "original": "@nvlddmkm.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070",
                "applied": "NVIDIA GeForce RTX 5060",
                "driverName": "NVIDIA GeForce RTX 3070",
                "savedAt": "2026-11-20T10:00:00.0000000+00:00"
            }]
        });
        std::fs::write(directory.join("manifest.json"), legacy.to_string()).unwrap();

        let (active, cleared) =
            reconcile_manifest_with(&paths, &[adapter(new_path)], |_| None).unwrap();

        assert_eq!(active, None);
        assert_eq!(cleared.as_deref(), Some(old_path));
        assert!(!manifest_path(&paths).exists());
        assert!(directory.join("manifest.stale.json").is_file());
        let _ = std::fs::remove_dir_all(paths.root());
    }
}
