use super::*;

#[test]
fn parses_pci_device_tokens() {
    assert_eq!(
        parse_pci_ids("VEN_1002&DEV_7340&SUBSYS_5700148C&REV_C5"),
        Some((0x1002, 0x7340, 0x5700_148C, 0xC5))
    );
    assert_eq!(
        parse_pci_ids(r"PCI\ven_8086&dev_56a0"),
        Some((0x8086, 0x56A0, 0, 0))
    );
    assert_eq!(parse_pci_ids("Root\\MttVDD"), None);
}

#[test]
fn picks_live_amd_gpu_over_stale_or_absent_nvidia_and_prefers_dgpu_over_igpu() {
    let amd_dxgi = DxgiAdapter {
        vendor_id: VENDOR_AMD,
        device_id: 0x7340,
        subsys_id: 0x5700_148C,
        revision: 0xC5,
        name: "AMD Radeon RX 5500 XT".to_string(),
        dedicated_vram: 8 * 1024 * 1024 * 1024,
    };
    let intel_igpu_dxgi = DxgiAdapter {
        vendor_id: VENDOR_INTEL,
        device_id: 0x4680,
        subsys_id: 0,
        revision: 0,
        name: "Intel(R) UHD Graphics 770".to_string(),
        dedicated_vram: 128 * 1024 * 1024,
    };
    let amd_pci = DetectedAdapter {
        vendor_id: VENDOR_AMD,
        device_id: 0x7340,
        subsys_id: 0x5700_148C,
        revision: 0xC5,
        name: "AMD Radeon RX 5500 XT".to_string(),
        driver_version: "31.0.24033.1003".to_string(),
        dedicated_vram: 0,
    };
    let intel_pci = DetectedAdapter {
        vendor_id: VENDOR_INTEL,
        device_id: 0x4680,
        subsys_id: 0,
        revision: 0,
        name: "Intel(R) UHD Graphics 770".to_string(),
        driver_version: "31.0.101.5333".to_string(),
        dedicated_vram: 0,
    };

    let selected =
        select_primary_adapter(&[intel_igpu_dxgi, amd_dxgi], &[intel_pci, amd_pci]).unwrap();
    assert_eq!(selected.name, "AMD Radeon RX 5500 XT");
    assert_eq!(selected.driver_version, "31.0.24033.1003");
    assert_eq!(selected.vendor_id, VENDOR_AMD);
}

#[test]
fn selects_intel_arc_dgpu_over_intel_uhd_igpu() {
    let uhd_dxgi = DxgiAdapter {
        vendor_id: VENDOR_INTEL,
        device_id: 0x4680,
        subsys_id: 0,
        revision: 0,
        name: "Intel(R) UHD Graphics 770".to_string(),
        dedicated_vram: 128 * 1024 * 1024,
    };
    let arc_dxgi = DxgiAdapter {
        vendor_id: VENDOR_INTEL,
        device_id: 0x56A0,
        subsys_id: 0x1029_8086,
        revision: 0x08,
        name: "Intel(R) Arc(TM) A770 Graphics".to_string(),
        dedicated_vram: 16 * 1024 * 1024 * 1024,
    };
    let arc_pci = DetectedAdapter {
        vendor_id: VENDOR_INTEL,
        device_id: 0x56A0,
        subsys_id: 0x1029_8086,
        revision: 0x08,
        name: "Intel(R) Arc(TM) A770 Graphics".to_string(),
        driver_version: "32.0.101.6647".to_string(),
        dedicated_vram: 0,
    };

    let selected = select_primary_adapter(&[uhd_dxgi, arc_dxgi], &[arc_pci]).unwrap();
    assert_eq!(selected.name, "Intel(R) Arc(TM) A770 Graphics");
    assert_eq!(selected.driver_version, "32.0.101.6647");
}

#[test]
fn formats_driver_version_by_vendor() {
    assert_eq!(
        format_driver_version(VENDOR_NVIDIA, "NVIDIA GeForce RTX 3070", "32.0.16.2124"),
        "621.24"
    );
    assert_eq!(
        format_driver_version(VENDOR_AMD, "AMD Radeon RX 5500 XT", "31.0.24033.1003"),
        "31.0.24033.1003"
    );
    assert_eq!(
        format_driver_version(
            VENDOR_INTEL,
            "Intel(R) Arc(TM) A770 Graphics",
            "32.0.101.6647"
        ),
        "32.0.101.6647"
    );
}

#[test]
fn detects_live_host_adapter_with_dxgi() {
    let adapters = enumerate_dxgi_adapters();
    assert!(
        adapters
            .iter()
            .all(|adapter| !adapter.name.is_empty() && adapter.vendor_id != 0x1414)
    );
}
