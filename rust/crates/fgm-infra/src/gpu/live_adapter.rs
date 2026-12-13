use crate::platform::registry::{HKEY_LOCAL_MACHINE, read_dword, read_string, subkeys};

use super::dxgi_probe::{DxgiAdapter, enumerate_dxgi_adapters};

pub(crate) const VENDOR_NVIDIA: u32 = 0x10DE;
pub(crate) const VENDOR_AMD: u32 = 0x1002;
pub(crate) const VENDOR_INTEL: u32 = 0x8086;

const ENUM_PCI_ROOT: &str = r"SYSTEM\CurrentControlSet\Enum\PCI";
const CLASS_DISPLAY_ROOT: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const DISPLAY_CLASS_GUID: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
const DEVICEMAP_VIDEO_KEY: &str = r"HARDWARE\DEVICEMAP\VIDEO";
const REG_MACHINE_PREFIX: &str = r"\Registry\Machine\";

const CR_SUCCESS: u32 = 0;
const CM_LOCATE_DEVNODE_NORMAL: u32 = 0;
const DN_STARTED: u32 = 0x0000_0008;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedAdapter {
    pub vendor_id: u32,
    pub device_id: u32,
    pub subsys_id: u32,
    pub revision: u32,
    pub name: String,
    pub driver_version: String,
    pub dedicated_vram: u64,
}

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Locate_DevNodeW(dev_inst: *mut u32, device_id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_Status(
        status: *mut u32,
        problem_number: *mut u32,
        dev_inst: u32,
        flags: u32,
    ) -> u32;
}

/// Probes the active primary physical GPU from live DXGI + PnP DevNode state.
/// Leftover/uninstalled drivers lingering in `Control\Class` are excluded.
pub(crate) fn detect_primary_adapter() -> Option<DetectedAdapter> {
    let dxgi = enumerate_dxgi_adapters();
    let pci = enumerate_active_pci_adapters();
    select_primary_adapter(&dxgi, &pci).or_else(fallback_active_video_adapter)
}

/// Returns `true` only when the PCI device node is present and started.
pub(crate) fn is_pci_instance_active(registry_or_instance_id: &str) -> bool {
    let instance_id = registry_or_instance_id
        .strip_prefix(r"SYSTEM\CurrentControlSet\Enum\")
        .or_else(|| registry_or_instance_id.strip_prefix(r"System\CurrentControlSet\Enum\"))
        .unwrap_or(registry_or_instance_id);
    if instance_id.is_empty() {
        return false;
    }
    let wide: Vec<u16> = instance_id
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut dev_inst = 0_u32;
    let locate =
        unsafe { CM_Locate_DevNodeW(&mut dev_inst, wide.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    if locate != CR_SUCCESS || dev_inst == 0 {
        return false;
    }
    let mut status = 0_u32;
    let mut problem = 0_u32;
    let query = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, dev_inst, 0) };
    query == CR_SUCCESS && problem == 0 && (status & DN_STARTED) != 0
}

pub(crate) fn is_virtual_adapter(name: &str) -> bool {
    let upper = name.to_uppercase();
    [
        "MICROSOFT BASIC",
        "VIRTUAL",
        "REMOTE",
        "PARSEC",
        "GAMEVIEWER",
        "SUNSHINE",
        "SPACEDESK",
    ]
    .iter()
    .any(|marker| upper.contains(marker))
}

/// Converts NVIDIA's Windows registry form `32.0.16.2124` to `621.24`.
pub(crate) fn normalize_driver_version(raw: &str) -> String {
    let parts = raw
        .split('.')
        .filter_map(|part| part.parse::<u32>().ok())
        .collect::<Vec<_>>();
    if parts.len() != 4 {
        return raw.to_string();
    }
    let major = parts[2].saturating_sub(10);
    let build = parts[3];
    format!("{}.{:02}", major * 100 + build / 100, build % 100)
}

fn format_driver_version(vendor_id: u32, name: &str, raw: &str) -> String {
    if vendor_id == VENDOR_NVIDIA || name.to_uppercase().contains("NVIDIA") {
        normalize_driver_version(raw)
    } else {
        raw.trim().to_string()
    }
}

fn enumerate_active_pci_adapters() -> Vec<DetectedAdapter> {
    let mut adapters = Vec::new();
    for vendor_key in subkeys(HKEY_LOCAL_MACHINE, ENUM_PCI_ROOT) {
        let Some((vendor_id, device_id, subsys_id, revision)) = parse_pci_ids(&vendor_key) else {
            continue;
        };
        for instance in subkeys(
            HKEY_LOCAL_MACHINE,
            &format!(r"{ENUM_PCI_ROOT}\{vendor_key}"),
        ) {
            let instance_path = format!(r"{ENUM_PCI_ROOT}\{vendor_key}\{instance}");
            let Some(class_guid) = read_string(HKEY_LOCAL_MACHINE, &instance_path, "ClassGUID")
            else {
                continue;
            };
            if !class_guid.eq_ignore_ascii_case(DISPLAY_CLASS_GUID) {
                continue;
            }
            if read_dword(HKEY_LOCAL_MACHINE, &instance_path, "CSConfigFlags") == Some(1) {
                continue;
            }
            let dev_id = format!(r"PCI\{vendor_key}\{instance}");
            if !is_pci_instance_active(&dev_id) {
                continue;
            }
            let driver_rel =
                read_string(HKEY_LOCAL_MACHINE, &instance_path, "Driver").unwrap_or_default();
            let class_key = (!driver_rel.is_empty())
                .then(|| format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver_rel}"));
            let class_desc = class_key
                .as_deref()
                .and_then(|key| read_string(HKEY_LOCAL_MACHINE, key, "DriverDesc"));
            let device_desc = read_string(HKEY_LOCAL_MACHINE, &instance_path, "DeviceDesc")
                .map(|raw| strip_inf_prefix(&raw));
            let Some(name) = class_desc.or(device_desc).filter(|n| !n.trim().is_empty()) else {
                continue;
            };
            if is_virtual_adapter(&name) {
                continue;
            }
            let Some(raw_driver) = class_key
                .as_deref()
                .and_then(|key| read_string(HKEY_LOCAL_MACHINE, key, "DriverVersion"))
                .filter(|v| !v.trim().is_empty())
            else {
                continue;
            };
            adapters.push(DetectedAdapter {
                vendor_id,
                device_id,
                subsys_id,
                revision,
                driver_version: format_driver_version(vendor_id, &name, &raw_driver),
                name: name.trim().to_string(),
                dedicated_vram: 0,
            });
        }
    }
    adapters
}

/// Active boot display devices mapped in kernel volatile `DEVICEMAP\VIDEO`.
fn fallback_active_video_adapter() -> Option<DetectedAdapter> {
    let mut best: Option<DetectedAdapter> = None;
    for index in 0..16 {
        let value_name = format!(r"\Device\Video{index}");
        let Some(target) = read_string(HKEY_LOCAL_MACHINE, DEVICEMAP_VIDEO_KEY, &value_name) else {
            continue;
        };
        let subkey = strip_reg_machine_prefix(&target);
        if !subkey.to_ascii_lowercase().contains(r"control\video\") {
            continue;
        }
        let Some(name) = read_string(HKEY_LOCAL_MACHINE, subkey, "DriverDesc")
            .filter(|n| !n.trim().is_empty() && !is_virtual_adapter(n))
        else {
            continue;
        };
        let Some(raw_driver) = read_string(HKEY_LOCAL_MACHINE, subkey, "DriverVersion")
            .filter(|v| !v.trim().is_empty())
        else {
            continue;
        };
        let matching = read_string(HKEY_LOCAL_MACHINE, subkey, "MatchingDeviceId")
            .and_then(|id| parse_pci_ids(&id))
            .unwrap_or_else(|| (infer_vendor_from_name(&name), 0, 0, 0));
        let candidate = DetectedAdapter {
            vendor_id: matching.0,
            device_id: matching.1,
            subsys_id: matching.2,
            revision: matching.3,
            driver_version: format_driver_version(matching.0, &name, &raw_driver),
            name: name.trim().to_string(),
            dedicated_vram: 0,
        };
        if best
            .as_ref()
            .is_none_or(|current| adapter_rank(&candidate) > adapter_rank(current))
        {
            best = Some(candidate);
        }
    }
    if best.is_some() {
        return best;
    }
    None
}

fn find_class_match(card: &DxgiAdapter) -> Option<DetectedAdapter> {
    let prefix = format!("pci\\ven_{:04x}&dev_{:04x}", card.vendor_id, card.device_id);
    for index in 0..32 {
        let key = format!(r"{CLASS_DISPLAY_ROOT}\{index:04}");
        let Some(matching) = read_string(HKEY_LOCAL_MACHINE, &key, "MatchingDeviceId") else {
            continue;
        };
        if !matching.to_ascii_lowercase().starts_with(&prefix) {
            continue;
        }
        let name = read_string(HKEY_LOCAL_MACHINE, &key, "DriverDesc")
            .unwrap_or_else(|| card.name.clone());
        let Some(raw_driver) =
            read_string(HKEY_LOCAL_MACHINE, &key, "DriverVersion").filter(|v| !v.trim().is_empty())
        else {
            continue;
        };
        return Some(DetectedAdapter {
            vendor_id: card.vendor_id,
            device_id: card.device_id,
            subsys_id: card.subsys_id,
            revision: card.revision,
            driver_version: format_driver_version(card.vendor_id, &name, &raw_driver),
            name: name.trim().to_string(),
            dedicated_vram: card.dedicated_vram,
        });
    }
    None
}

fn strip_reg_machine_prefix(path: &str) -> &str {
    if path.len() >= REG_MACHINE_PREFIX.len()
        && path[..REG_MACHINE_PREFIX.len()].eq_ignore_ascii_case(REG_MACHINE_PREFIX)
    {
        &path[REG_MACHINE_PREFIX.len()..]
    } else {
        path
    }
}

fn strip_inf_prefix(value: &str) -> String {
    value.rsplit_once(';').map_or_else(
        || value.trim().to_string(),
        |(_, name)| name.trim().to_string(),
    )
}

pub(crate) fn select_primary_adapter(
    dxgi: &[DxgiAdapter],
    pci: &[DetectedAdapter],
) -> Option<DetectedAdapter> {
    if !dxgi.is_empty() {
        let mut combined: Vec<DetectedAdapter> = dxgi
            .iter()
            .filter_map(|card| {
                let matched = find_pci_match(card, pci)
                    .cloned()
                    .or_else(|| find_video_match(card))
                    .or_else(|| find_class_match(card));
                matched.map(|pci_card| DetectedAdapter {
                    vendor_id: card.vendor_id,
                    device_id: card.device_id,
                    subsys_id: card.subsys_id,
                    revision: card.revision,
                    name: if pci_card.name.is_empty() {
                        card.name.clone()
                    } else {
                        pci_card.name.clone()
                    },
                    driver_version: pci_card.driver_version.clone(),
                    dedicated_vram: card.dedicated_vram,
                })
            })
            .collect();
        if !combined.is_empty() {
            combined.sort_by_key(|adapter| std::cmp::Reverse(adapter_rank(adapter)));
            return combined.into_iter().next();
        }
    }
    let mut live_pci = pci.to_vec();
    live_pci.sort_by_key(|adapter| std::cmp::Reverse(adapter_rank(adapter)));
    live_pci.into_iter().next()
}

fn find_pci_match<'a>(
    card: &DxgiAdapter,
    pci: &'a [DetectedAdapter],
) -> Option<&'a DetectedAdapter> {
    pci.iter()
        .find(|entry| {
            entry.vendor_id == card.vendor_id
                && entry.device_id == card.device_id
                && entry.subsys_id == card.subsys_id
                && entry.revision == card.revision
        })
        .or_else(|| {
            pci.iter().find(|entry| {
                entry.vendor_id == card.vendor_id
                    && entry.device_id == card.device_id
                    && entry.subsys_id == card.subsys_id
            })
        })
        .or_else(|| {
            pci.iter().find(|entry| {
                entry.vendor_id == card.vendor_id && entry.device_id == card.device_id
            })
        })
        .or_else(|| {
            let same_vendor: Vec<_> = pci
                .iter()
                .filter(|entry| entry.vendor_id == card.vendor_id)
                .collect();
            (same_vendor.len() == 1).then(|| same_vendor[0])
        })
}

fn find_video_match(card: &DxgiAdapter) -> Option<DetectedAdapter> {
    let prefix = format!("pci\\ven_{:04x}&dev_{:04x}", card.vendor_id, card.device_id);
    for index in 0..16 {
        let value_name = format!(r"\Device\Video{index}");
        let Some(target) = read_string(HKEY_LOCAL_MACHINE, DEVICEMAP_VIDEO_KEY, &value_name) else {
            continue;
        };
        let subkey = strip_reg_machine_prefix(&target);
        let Some(matching) = read_string(HKEY_LOCAL_MACHINE, subkey, "MatchingDeviceId") else {
            continue;
        };
        if !matching.to_ascii_lowercase().starts_with(&prefix) {
            continue;
        }
        let name = read_string(HKEY_LOCAL_MACHINE, subkey, "DriverDesc")
            .unwrap_or_else(|| card.name.clone());
        let Some(raw_driver) = read_string(HKEY_LOCAL_MACHINE, subkey, "DriverVersion")
            .filter(|v| !v.trim().is_empty())
        else {
            continue;
        };
        return Some(DetectedAdapter {
            vendor_id: card.vendor_id,
            device_id: card.device_id,
            subsys_id: card.subsys_id,
            revision: card.revision,
            driver_version: format_driver_version(card.vendor_id, &name, &raw_driver),
            name: name.trim().to_string(),
            dedicated_vram: card.dedicated_vram,
        });
    }
    None
}

fn adapter_rank(adapter: &DetectedAdapter) -> (u64, u8) {
    (adapter.dedicated_vram, vendor_priority(adapter.vendor_id))
}

fn vendor_priority(vendor_id: u32) -> u8 {
    match vendor_id {
        VENDOR_NVIDIA => 4,
        VENDOR_AMD => 3,
        VENDOR_INTEL => 2,
        _ => 1,
    }
}

fn infer_vendor_from_name(name: &str) -> u32 {
    let upper = name.to_uppercase();
    if upper.contains("NVIDIA") {
        VENDOR_NVIDIA
    } else if upper.contains("AMD") || upper.contains("RADEON") {
        VENDOR_AMD
    } else if upper.contains("INTEL") {
        VENDOR_INTEL
    } else {
        0
    }
}

pub(crate) fn parse_pci_ids(input: &str) -> Option<(u32, u32, u32, u32)> {
    let upper = input.to_ascii_uppercase();
    let tail = upper.strip_prefix(r"PCI\").unwrap_or(&upper);
    let mut vendor = None;
    let mut device = None;
    let mut subsys = 0_u32;
    let mut rev = 0_u32;
    for token in tail.split('&') {
        if let Some(hex) = token.strip_prefix("VEN_") {
            vendor = u32::from_str_radix(hex, 16).ok();
        } else if let Some(hex) = token.strip_prefix("DEV_") {
            device = u32::from_str_radix(hex, 16).ok();
        } else if let Some(hex) = token.strip_prefix("SUBSYS_") {
            subsys = u32::from_str_radix(hex, 16).unwrap_or(0);
        } else if let Some(hex) = token.strip_prefix("REV_") {
            rev = u32::from_str_radix(hex, 16).unwrap_or(0);
        }
    }
    Some((vendor?, device?, subsys, rev))
}

#[cfg(test)]
#[path = "live_adapter_tests.rs"]
mod tests;
