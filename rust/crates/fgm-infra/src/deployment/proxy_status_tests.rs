use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest, DeploymentManifestState};

use super::*;
use crate::anr::{AnrPackageInfo, AnrPackageKind};

fn unique_dir(label: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fgm-proxy-{label}-{stamp}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn recognizes_dlss5_proxy_from_manifest_files_and_proxy_slot_option() {
    let dir = unique_dir("dlss5");
    std::fs::write(dir.join("d3d12.dll"), b"reshade").unwrap();

    let mut options = BTreeMap::new();
    options.insert("proxySlot".to_string(), "d3d12.dll".to_string());
    let manifest = DeploymentManifest {
        family_id: "dlss5".to_string(),
        state: DeploymentManifestState::Installed,
        options,
        files: vec![DeployedFileRecord {
            relative_path: "./d3d12.dll".to_string(),
            ..DeployedFileRecord::default()
        }],
        ..DeploymentManifest::default()
    };

    let proxies = ProxyStatus::inspect_loaded(&dir, &[("dlss5", &manifest)]);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(proxies.len(), 1);
    assert_eq!(proxies[0].module, "d3d12.dll");
    assert_eq!(proxies[0].owner, ProxyOwner::Dlss5);
    assert!(!proxies[0].owned_by_framegen);
}

#[test]
fn ignores_restored_manifest_when_attributing_proxy_owner() {
    let dir = unique_dir("restored");
    std::fs::write(dir.join("dxgi.dll"), b"thirdparty").unwrap();

    let manifest = DeploymentManifest {
        family_id: "dlss5".to_string(),
        state: DeploymentManifestState::Restored,
        files: vec![DeployedFileRecord {
            relative_path: "dxgi.dll".to_string(),
            ..DeployedFileRecord::default()
        }],
        ..DeploymentManifest::default()
    };

    let proxies = ProxyStatus::inspect_loaded(&dir, &[("dlss5", &manifest)]);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(proxies.len(), 1);
    assert_eq!(proxies[0].owner, ProxyOwner::Other);
}

#[test]
fn recognizes_anr_proxy_without_manifest_using_data_root_payload() {
    let root = unique_dir("anr-unmanaged");
    let game = root.join("game");
    let data = root.join("data");
    let backups = data.join("backups");
    let payload = data.join("packs/anr-fg/1.0/payload");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::create_dir_all(&backups).unwrap();
    std::fs::create_dir_all(&payload).unwrap();

    let anr_bytes = b"anr-optiscaler-proxy";
    std::fs::write(payload.join("dxgi.dll"), anr_bytes).unwrap();
    let info = AnrPackageInfo {
        kind: AnrPackageKind::Full,
        version: "1.0".to_string(),
        payload_directory: payload,
    };
    std::fs::write(
        data.join("packs/anr-fg/current.json"),
        serde_json::to_vec(&info).unwrap(),
    )
    .unwrap();
    std::fs::write(game.join("winmm.dll"), anr_bytes).unwrap();

    let proxies = ProxyStatus::inspect(&game, &backups).unwrap();
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(proxies.len(), 1);
    assert_eq!(proxies[0].module, "winmm.dll");
    assert_eq!(proxies[0].owner, ProxyOwner::Anr);
}

#[cfg(windows)]
#[test]
fn skips_microsoft_system_dlls_in_proxy_candidates() {
    let dir = unique_dir("ms-skip");
    let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    std::fs::copy(system32.join("version.dll"), dir.join("version.dll")).unwrap();

    let proxies = ProxyStatus::inspect_loaded(&dir, &[]);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        proxies.is_empty(),
        "Microsoft DLL should not be flagged as occupied"
    );
}
