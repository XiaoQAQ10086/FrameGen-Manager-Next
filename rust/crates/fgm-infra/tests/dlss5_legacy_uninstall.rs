use std::fs;
use std::path::Path;

use fgm_domain::deployment::{DeployedFileRecord, DeploymentManifest, DeploymentManifestState};
use fgm_infra::deployment::BackupStore;
use fgm_infra::dlss5::{Dlss5Service, ReShadeInstaller};
use fgm_infra::hashing::FileHasher;
use fgm_infra::paths::AppPaths;

#[test]
fn csharp_uninstall_removes_untracked_reshade_proxy_and_ini() {
    let packs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("packs");
    let setup = packs
        .join("dlss5.reshade-gitc")
        .join("ReShade_Setup_6.8.0_Addon.exe");
    if !setup.is_file() {
        return;
    }
    let previous = std::env::var_os("FGM_PACKS_DIR");
    unsafe { std::env::set_var("FGM_PACKS_DIR", &packs) };

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-csharp-uninstall-{stamp}"));
    let target = root.join("game");
    fs::create_dir_all(&target).unwrap();
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let module =
        ReShadeInstaller::extract_module(&setup, &std::env::current_exe().unwrap()).unwrap();
    fs::write(target.join("dxgi.dll"), &module).unwrap();
    fs::write(target.join("ReShade.ini"), b"[GENERAL]\r\n").unwrap();
    let addon = b"old-addon";
    fs::write(target.join("gitc-uplift.addon64"), addon).unwrap();

    let record = DeployedFileRecord {
        relative_path: "gitc-uplift.addon64".to_string(),
        sha256: FileHasher::sha256_file(&target.join("gitc-uplift.addon64")).unwrap(),
        size: addon.len() as i64,
        role: "addon".to_string(),
        ..Default::default()
    };
    let manifest = DeploymentManifest {
        family_id: "dlss5".to_string(),
        pack_id: "dlss5.reshade-gitc".to_string(),
        pack_version: "6.8.9".to_string(),
        target_directory: target.display().to_string(),
        state: DeploymentManifestState::Installed,
        files: vec![record],
        options: [
            ("api".to_string(), "Direct3D12".to_string()),
            (
                "gameExe".to_string(),
                std::env::current_exe().unwrap().display().to_string(),
            ),
        ]
        .into_iter()
        .collect(),
        ..Default::default()
    };
    BackupStore::new(paths.backups())
        .save_manifest(&manifest)
        .unwrap();

    let report = Dlss5Service::uninstall(&target, &paths).unwrap();

    assert!(report.conflicts.is_empty());
    assert!(!target.join("gitc-uplift.addon64").exists());
    assert!(!target.join("dxgi.dll").exists());
    assert!(!target.join("ReShade.ini").exists());
    assert!(
        fs::read_dir(paths.state().join("legacy-dlss5"))
            .unwrap()
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "ini"))
    );

    let _ = fs::remove_dir_all(root);
    unsafe {
        match previous {
            Some(value) => std::env::set_var("FGM_PACKS_DIR", value),
            None => std::env::remove_var("FGM_PACKS_DIR"),
        }
    }
}
