use std::cmp::Reverse;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::gpu::dxgi_probe::{DxgiAdapter, enumerate_dxgi_adapters};
use crate::gpu::live_adapter::{VENDOR_NVIDIA, parse_pci_ids};
use crate::paths::AppPaths;

use super::display_adapter::DisplayAdapter;
use super::gpu_registry::{
    display_name, is_admin, read_dword, read_string, sub_keys, write_string, write_string_audited,
};
use super::gpu_spoof_legacy::restore_legacy_auxiliary_keys;
use super::gpu_spoof_manifest::{
    GpuSpoofManifest, GpuSpoofOutcome, manifest_path, reconcile_manifest, rollback_manifest,
    save_manifest, verify_backup,
};

const CLASS_ROOT: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const ENUM_ROOT: &str = r"SYSTEM\CurrentControlSet\Enum\PCI";
const DISPLAY_CLASS_GUID: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

/// Whitelisted adapter names; only these may be written.
pub const PRESETS: [&str; 2] = ["NVIDIA GeForce RTX 5090", "NVIDIA GeForce RTX 5060"];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GpuRestoreMode {
    Driver,
    Backup,
}

/// Inspected adapters, presets and the current backup state.
#[derive(Clone, Debug)]
pub struct GpuSpoofInspection {
    pub elevated: bool,
    pub adapters: Vec<DisplayAdapter>,
    pub presets: Vec<String>,
    pub applied: Option<GpuSpoofManifest>,
    /// Populated when a stale manifest for a removed/re-enumerated adapter was cleared.
    pub stale_cleared_instance: Option<String>,
    /// Name reported by the running driver, not the (possibly stale) registry.
    pub live_name: Option<String>,
}

/// Registry-backed GPU name spoofing. Every write is backed up first.
pub struct GpuSpoofService;

impl GpuSpoofService {
    pub fn inspect(paths: &AppPaths) -> Result<GpuSpoofInspection, AppError> {
        let adapters = enumerate()?;
        let (applied, stale_cleared_instance) = reconcile_manifest(paths, &adapters)?;
        if stale_cleared_instance.is_some() {
            crate::gpu::GpuDetector::invalidate_cache(paths);
        }
        Ok(GpuSpoofInspection {
            elevated: is_admin(),
            adapters,
            presets: PRESETS.iter().map(|name| (*name).to_string()).collect(),
            applied,
            stale_cleared_instance,
            live_name: crate::gpu::GpuDetector::detect_cached(paths).map(|gpu| gpu.name),
        })
    }

    pub fn apply(
        paths: &AppPaths,
        adapter_index: usize,
        preset: &str,
    ) -> Result<DisplayAdapter, AppError> {
        Self::apply_audited(paths, adapter_index, preset).map(|outcome| outcome.adapter)
    }

    pub fn apply_audited(
        paths: &AppPaths,
        adapter_index: usize,
        preset: &str,
    ) -> Result<GpuSpoofOutcome, AppError> {
        Self::apply_audited_for(paths, adapter_index, None, preset)
    }

    pub fn apply_audited_for(
        paths: &AppPaths,
        adapter_index: usize,
        instance_path: Option<&str>,
        preset: &str,
    ) -> Result<GpuSpoofOutcome, AppError> {
        require_admin()?;
        let preset = PRESETS
            .iter()
            .find(|name| name.eq_ignore_ascii_case(preset))
            .copied()
            .ok_or_else(|| {
                AppError::new(ErrorCode::InvalidArgument)
                    .with("reason", "the adapter name is not whitelisted")
            })?;
        let adapters = enumerate()?;
        let (_, adapter) = resolve_adapter(&adapters, adapter_index, instance_path)?;

        let (previous_manifest, _) = reconcile_manifest(paths, &adapters)?;
        let from_value = adapter.device_desc.clone();
        let manifest = match previous_manifest.clone() {
            Some(mut existing)
                if existing
                    .instance_path
                    .eq_ignore_ascii_case(&adapter.instance_path) =>
            {
                existing.instance_path = adapter.instance_path.clone();
                existing.applied_name = preset.to_string();
                existing.applied_at_unix_ms = now_unix_ms();
                existing
            }
            Some(_) => {
                return Err(AppError::new(ErrorCode::Conflict).with(
                    "reason",
                    "another display adapter already has an active GPU name spoof; restore it first",
                ));
            }
            None => GpuSpoofManifest::new(
                &adapter.instance_path,
                &adapter.device_desc,
                &adapter.driver_name,
                preset,
                now_unix_ms(),
            ),
        };
        save_manifest(paths, &manifest)?;
        verify_backup(paths, &manifest)?;

        // SPOOF-015: modify ONLY `Enum\PCI\...\DeviceDesc`. Never mutate
        // `Control\Class` or `Control\Video` WDDM driver trees on apply, as
        // doing so risks Code 43 / DWM black screens on reboot.
        let audit = match write_string_audited(&adapter.instance_path, "DeviceDesc", preset) {
            Ok(audit) => audit,
            Err(reason) => {
                rollback_manifest(paths, previous_manifest.as_ref());
                return Err(write_error(reason));
            }
        };
        let current = read_string(&adapter.instance_path, "DeviceDesc").unwrap_or_default();
        if current != preset {
            let _ = write_string(&adapter.instance_path, "DeviceDesc", &from_value);
            rollback_manifest(paths, previous_manifest.as_ref());
            return Err(AppError::new(ErrorCode::Internal)
                .with("reason", "the adapter name could not be verified"));
        }
        crate::gpu::GpuDetector::invalidate_cache(paths);
        let mut updated = adapter.clone();
        updated.device_desc = preset.to_string();
        updated.display_name = preset.to_string();
        Ok(GpuSpoofOutcome {
            adapter: updated,
            from_value,
            to_value: preset.to_string(),
            acl_used: audit.acl_used,
            acl_restore_error: audit.acl_restore_error,
            legacy_values_restored: 0,
            legacy_warnings: Vec::new(),
        })
    }

    pub fn restore(
        paths: &AppPaths,
        adapter_index: usize,
        mode: GpuRestoreMode,
    ) -> Result<DisplayAdapter, AppError> {
        Self::restore_audited(paths, adapter_index, mode).map(|outcome| outcome.adapter)
    }

    pub fn restore_audited(
        paths: &AppPaths,
        adapter_index: usize,
        mode: GpuRestoreMode,
    ) -> Result<GpuSpoofOutcome, AppError> {
        Self::restore_audited_for(paths, adapter_index, None, mode)
    }

    pub fn restore_audited_for(
        paths: &AppPaths,
        adapter_index: usize,
        instance_path: Option<&str>,
        mode: GpuRestoreMode,
    ) -> Result<GpuSpoofOutcome, AppError> {
        require_admin()?;
        let adapters = enumerate()?;
        let (_, adapter) = resolve_adapter(&adapters, adapter_index, instance_path)?;
        let (manifest_opt, stale_cleared) = reconcile_manifest(paths, &adapters)?;
        let manifest = match manifest_opt {
            Some(manifest) => manifest,
            None => {
                if let Some(stale_instance) = stale_cleared {
                    crate::gpu::GpuDetector::invalidate_cache(paths);
                    return Ok(GpuSpoofOutcome {
                        adapter: adapter.clone(),
                        from_value: adapter.device_desc.clone(),
                        to_value: adapter.device_desc.clone(),
                        acl_used: false,
                        acl_restore_error: None,
                        legacy_values_restored: 0,
                        legacy_warnings: vec![format!(
                            "cleared stale GPU spoof manifest for missing adapter {stale_instance}"
                        )],
                    });
                }
                return Err(
                    AppError::new(ErrorCode::ManifestMissing).with("reason", "no GPU name backup")
                );
            }
        };
        if !manifest
            .instance_path
            .eq_ignore_ascii_case(&adapter.instance_path)
        {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("reason", "the backup belongs to another adapter"));
        }
        let from_value = adapter.device_desc.clone();
        let driver_fallback = if !manifest.driver_name.trim().is_empty() {
            manifest.driver_name.clone()
        } else {
            display_name(&manifest.original_device_desc)
        };
        let target = match mode {
            GpuRestoreMode::Driver => {
                if !driver_fallback.trim().is_empty() {
                    driver_fallback.clone()
                } else {
                    manifest.original_device_desc.clone()
                }
            }
            GpuRestoreMode::Backup => manifest.original_device_desc.clone(),
        };
        if target.trim().is_empty() {
            return Err(AppError::new(ErrorCode::Internal)
                .with("reason", "the GPU backup has an empty adapter name"));
        }
        let audit = write_string_audited(&adapter.instance_path, "DeviceDesc", &target)
            .map_err(write_error)?;
        let current = read_string(&adapter.instance_path, "DeviceDesc").unwrap_or_default();
        if current != target {
            return Err(AppError::new(ErrorCode::Internal)
                .with("reason", "the adapter name could not be restored"));
        }
        // Legacy v2.5.3–v2.6.7 cleanup: restore `Control\Class` / `Control\Video`
        // values ONLY if their current content still matches `manifest.applied_name`.
        let (legacy_values_restored, legacy_warnings) = restore_legacy_auxiliary_keys(
            &adapter.instance_path,
            &manifest.applied_name,
            &driver_fallback,
        );
        if mode == GpuRestoreMode::Backup {
            let _ = std::fs::remove_file(manifest_path(paths));
        }
        crate::gpu::GpuDetector::invalidate_cache(paths);
        let mut updated = adapter.clone();
        updated.device_desc = target.clone();
        updated.display_name = display_name(&target);
        Ok(GpuSpoofOutcome {
            adapter: updated,
            from_value,
            to_value: target,
            acl_used: audit.acl_used,
            acl_restore_error: audit.acl_restore_error,
            legacy_values_restored,
            legacy_warnings,
        })
    }
}

pub(crate) fn enumerate() -> Result<Vec<DisplayAdapter>, AppError> {
    let mut adapters = Vec::new();
    for vendor in sub_keys(ENUM_ROOT) {
        if !vendor.to_uppercase().starts_with("VEN_10DE") {
            continue;
        }
        for instance in sub_keys(&format!(r"{ENUM_ROOT}\{vendor}")) {
            let instance_path = format!(r"{ENUM_ROOT}\{vendor}\{instance}");
            let class_guid = read_string(&instance_path, "ClassGUID").unwrap_or_default();
            let service = read_string(&instance_path, "Service").unwrap_or_default();
            if !class_guid.eq_ignore_ascii_case(DISPLAY_CLASS_GUID)
                || !service.eq_ignore_ascii_case("nvlddmkm")
            {
                continue;
            }
            // `CSConfigFlags = 1` or a missing DevNode marks a phantom adapter
            // left behind by an old driver or a device that is no longer present.
            if read_dword(&instance_path, "CSConfigFlags") == Some(1)
                || !crate::gpu::live_adapter::is_pci_instance_active(&instance_path)
            {
                continue;
            }
            let Some(device_desc) = read_string(&instance_path, "DeviceDesc") else {
                continue;
            };
            let driver = read_string(&instance_path, "Driver").unwrap_or_default();
            let driver_index = driver
                .rsplit_once('\\')
                .map_or("", |(_, index)| index)
                .to_string();
            let driver_name = if driver_index.is_empty() {
                String::new()
            } else {
                read_string(&format!(r"{CLASS_ROOT}\{driver_index}"), "DriverDesc")
                    .unwrap_or_default()
            };
            let display = if driver_name.is_empty() {
                display_name(&device_desc)
            } else {
                driver_name.clone()
            };
            adapters.push(DisplayAdapter {
                instance_path,
                driver_index,
                driver_name,
                device_desc,
                display_name: display,
                dedicated_vram: 0,
            });
        }
    }
    let dxgi = enumerate_dxgi_adapters();
    sort_adapters_by_dxgi(&mut adapters, &dxgi);
    Ok(adapters)
}

pub(crate) fn resolve_adapter<'a>(
    adapters: &'a [DisplayAdapter],
    adapter_index: usize,
    instance_path: Option<&str>,
) -> Result<(usize, &'a DisplayAdapter), AppError> {
    if let Some(target) = instance_path
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return adapters
            .iter()
            .enumerate()
            .find(|(_, adapter)| adapter.instance_path.eq_ignore_ascii_case(target))
            .ok_or_else(|| {
                AppError::new(ErrorCode::InvalidArgument).with("reason", "no such display adapter")
            });
    }
    adapters
        .get(adapter_index)
        .map(|adapter| (adapter_index, adapter))
        .ok_or_else(|| {
            AppError::new(ErrorCode::InvalidArgument).with("reason", "no such display adapter")
        })
}

/// Orders NVIDIA adapters so the primary gaming GPU comes first instead of
/// relying on arbitrary PCI registry key lexicographical order.
/// Priority: larger dedicated VRAM first, then earlier DXGI output order,
/// then deterministic PCI instance path order.
pub(crate) fn sort_adapters_by_dxgi(adapters: &mut [DisplayAdapter], dxgi: &[DxgiAdapter]) {
    adapters.sort_by(|left, right| left.instance_path.cmp(&right.instance_path));
    let nvidia_dxgi: Vec<(usize, &DxgiAdapter)> = dxgi
        .iter()
        .enumerate()
        .filter(|(_, card)| card.vendor_id == VENDOR_NVIDIA)
        .collect();
    let mut used = vec![false; nvidia_dxgi.len()];
    let mut ranks = vec![usize::MAX; adapters.len()];
    let parsed: Vec<Option<(u32, u32, u32, u32)>> = adapters
        .iter()
        .map(|adapter| parse_instance_pci_ids(&adapter.instance_path))
        .collect();

    for pass in 0..3 {
        for (idx, adapter) in adapters.iter_mut().enumerate() {
            if ranks[idx] != usize::MAX {
                continue;
            }
            let Some((ven, dev, subsys, rev)) = parsed[idx] else {
                continue;
            };
            let matched = nvidia_dxgi.iter().enumerate().find(|(pos, (_, card))| {
                !used[*pos]
                    && card.vendor_id == ven
                    && card.device_id == dev
                    && match pass {
                        0 => card.subsys_id == subsys && card.revision == rev,
                        1 => card.subsys_id == subsys,
                        _ => true,
                    }
            });
            if let Some((pos, (dxgi_index, card))) = matched {
                used[pos] = true;
                ranks[idx] = *dxgi_index;
                adapter.dedicated_vram = card.dedicated_vram;
            }
        }
    }

    let mut indexed: Vec<(usize, DisplayAdapter)> = adapters.iter().cloned().enumerate().collect();
    indexed.sort_by(|(li, left), (ri, right)| {
        Reverse(left.dedicated_vram)
            .cmp(&Reverse(right.dedicated_vram))
            .then_with(|| ranks[*li].cmp(&ranks[*ri]))
            .then_with(|| left.instance_path.cmp(&right.instance_path))
    });
    for (slot, (_, adapter)) in adapters.iter_mut().zip(indexed) {
        *slot = adapter;
    }
}

fn parse_instance_pci_ids(instance_path: &str) -> Option<(u32, u32, u32, u32)> {
    let prefix = r"SYSTEM\CurrentControlSet\Enum\PCI\";
    let tail = if instance_path.len() >= prefix.len()
        && instance_path[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        &instance_path[prefix.len()..]
    } else {
        instance_path
    };
    let hardware_segment = tail.split_once('\\').map_or(tail, |(segment, _)| segment);
    parse_pci_ids(hardware_segment)
}

fn require_admin() -> Result<(), AppError> {
    if is_admin() {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::AccessDenied).with(
        "reason",
        "administrator rights are required to change the adapter name",
    ))
}

fn write_error(reason: String) -> AppError {
    AppError::new(ErrorCode::AccessDenied).with("reason", reason)
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}
