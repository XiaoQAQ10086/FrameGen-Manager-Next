use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::ErrorCode;

use super::*;
use crate::paths::AppPaths;

fn fixture(name: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!("fgm-anr-{name}-{stamp}"));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

fn temp_paths(root: &Path) -> AppPaths {
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    paths
}

#[test]
fn honours_an_explicit_free_proxy_slot() {
    let root = fixture("free");
    let target = root.join("game");
    std::fs::create_dir_all(&target).unwrap();
    let paths = temp_paths(&root);
    let proxy =
        AnrDeploymentService::resolve_proxy_for_deploy(&target, None, &paths, Some("winmm.dll"))
            .unwrap();
    assert_eq!(proxy, "winmm.dll");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rejects_an_occupied_proxy_slot() {
    let root = fixture("occupied");
    let target = root.join("game");
    std::fs::create_dir_all(&target).unwrap();
    let paths = temp_paths(&root);
    std::fs::write(target.join("dxgi.dll"), b"original").unwrap();
    let error =
        AnrDeploymentService::resolve_proxy_for_deploy(&target, None, &paths, Some("dxgi.dll"))
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rejects_an_unknown_proxy_slot() {
    let root = fixture("unknown");
    let target = root.join("game");
    std::fs::create_dir_all(&target).unwrap();
    let paths = temp_paths(&root);
    let error =
        AnrDeploymentService::resolve_proxy_for_deploy(&target, None, &paths, Some("d3d12.dll"))
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn selects_the_first_free_slot() {
    let directory = fixture("auto");
    std::fs::write(directory.join("dxgi.dll"), b"original").unwrap();
    let proxy = AnrDeploymentService::select_proxy(&directory).unwrap();
    assert_eq!(proxy, "winmm.dll");
    let _ = std::fs::remove_dir_all(directory);
}

#[cfg(windows)]
#[test]
fn allows_slot_containing_microsoft_dll() {
    let root = fixture("ms-allowed");
    let target = root.join("game");
    std::fs::create_dir_all(&target).unwrap();
    let paths = temp_paths(&root);
    let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    std::fs::copy(system32.join("version.dll"), target.join("dxgi.dll")).unwrap();

    let proxy =
        AnrDeploymentService::resolve_proxy_for_deploy(&target, None, &paths, Some("dxgi.dll"))
            .unwrap();
    assert_eq!(proxy, "dxgi.dll");
    let _ = std::fs::remove_dir_all(root);
}
