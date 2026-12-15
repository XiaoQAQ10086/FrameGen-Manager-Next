use serde::Deserialize;

use crate::platform::registry::{HKEY_LOCAL_MACHINE, read_multi_string};

use super::gpu_registry::{read_string, restore_matching_values, sub_keys};
use super::gpu_spoof_manifest::GpuSpoofManifest;

/// Cleans up `Control\Class` and `Control\Video` values that were modified by
/// legacy `v2.5.3`–`v2.6.7` builds, ONLY touching values whose current string
/// still matches `applied_name`. Never touches unrelated adapters or
/// `TrustedInstaller`-owned keys.
pub(super) fn restore_legacy_auxiliary_keys(
    instance_path: &str,
    applied_name: &str,
    driver_fallback: &str,
) -> (usize, Vec<String>) {
    let mut restored = 0_usize;
    let mut warnings = Vec::new();
    if driver_fallback.trim().is_empty() || applied_name.trim().is_empty() {
        return (restored, warnings);
    }
    if let Some(class_key) = driver_class_key(instance_path) {
        match restore_matching_values(&class_key, &["DriverDesc"], applied_name, driver_fallback) {
            Ok((count, audit)) => {
                restored += count;
                if let Some(code) = audit.acl_restore_error {
                    warnings.push(format!("{class_key}: acl restore code {code}"));
                }
            }
            Err(reason) => warnings.push(format!("{class_key}: {reason}")),
        }
    }
    for video_key in display_video_keys(instance_path) {
        match restore_matching_values(
            &video_key,
            &[
                "DriverDesc",
                "HardwareInformation.AdapterString",
                "HardwareInformation.ChipType",
            ],
            applied_name,
            driver_fallback,
        ) {
            Ok((count, audit)) => {
                restored += count;
                if let Some(code) = audit.acl_restore_error {
                    warnings.push(format!("{video_key}: acl restore code {code}"));
                }
            }
            Err(reason) => warnings.push(format!("{video_key}: {reason}")),
        }
    }
    (restored, warnings)
}

fn driver_class_key(instance_path: &str) -> Option<String> {
    let driver = read_string(instance_path, "Driver")?;
    (!driver.is_empty()).then(|| format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}"))
}

fn display_video_keys(instance_path: &str) -> Vec<String> {
    const VIDEO_ROOT: &str = r"SYSTEM\CurrentControlSet\Control\Video";
    let hardware_ids: Vec<String> =
        read_multi_string(HKEY_LOCAL_MACHINE, instance_path, "HardwareID")
            .into_iter()
            .map(|value| value.to_ascii_lowercase())
            .collect();
    if hardware_ids.is_empty() {
        return Vec::new();
    }
    let mut keys = Vec::new();
    for guid in sub_keys(VIDEO_ROOT) {
        let key = format!(r"{VIDEO_ROOT}\{guid}\0000");
        let Some(matching) = read_string(&key, "MatchingDeviceId") else {
            continue;
        };
        let matching = matching.trim().to_ascii_lowercase();
        if matching.is_empty() {
            continue;
        }
        if hardware_ids
            .iter()
            .any(|hardware| hardware.starts_with(&matching))
        {
            keys.push(key);
        }
    }
    keys
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacySpoofBackup {
    #[serde(default)]
    entries: Vec<LegacySpoofEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacySpoofEntry {
    #[serde(default)]
    enum_key: String,
    #[serde(default)]
    original: Option<String>,
    #[serde(default)]
    applied: String,
    #[serde(default)]
    driver_name: String,
}

pub(super) fn parse_legacy_backup(bytes: &[u8]) -> Option<GpuSpoofManifest> {
    let backup: LegacySpoofBackup = serde_json::from_slice(bytes).ok()?;
    let entry = backup
        .entries
        .into_iter()
        .filter(|entry| !entry.enum_key.is_empty())
        .max_by_key(|entry| {
            read_string(&entry.enum_key, "DeviceDesc").as_deref() == Some(entry.applied.as_str())
        })?;
    let original = entry
        .original
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| entry.driver_name.clone());
    Some(GpuSpoofManifest::new(
        &entry.enum_key,
        &original,
        &entry.driver_name,
        &entry.applied,
        0,
    ))
}
