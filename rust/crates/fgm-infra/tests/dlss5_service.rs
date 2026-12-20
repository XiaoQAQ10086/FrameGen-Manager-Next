use std::fs;
use std::path::Path;
use std::sync::Mutex;

use fgm_domain::deployment::{
    DeployedFileRecord, DeploymentManifest, DeploymentManifestState, DeploymentState,
};
use fgm_domain::error::ErrorCode;
use fgm_infra::deployment::BackupStore;
use fgm_infra::dlss5::{Dlss5Service, HotkeyOutcome, HotkeyQueue, ReShadeInstaller};
use fgm_infra::hashing::FileHasher;
use fgm_infra::pack_json::PackJson;
use fgm_infra::paths::AppPaths;

mod support;
use support::Fixture;

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn deploys_pack_and_installs_the_reshade_proxy() {
    let fixture = Fixture::new("dlss5-install");

    let report = fixture.install().unwrap();

    assert_eq!(report.proxy_module, "dxgi.dll");
    assert_eq!(
        fs::read_to_string(fixture.target.join("shader.fx")).unwrap(),
        "shader"
    );
    assert_eq!(
        fs::read(fixture.target.join("dxgi.dll")).unwrap(),
        b"module"
    );
    assert!(fixture.target.join("ReShade.ini").is_file());
}

#[test]
fn refuses_a_foreign_proxy_and_rolls_back_pack_files() {
    let fixture = Fixture::new("dlss5-conflict");
    fs::write(fixture.target.join("dxgi.dll"), b"foreign").unwrap();

    let error = fixture.install().unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(
        error
            .context
            .iter()
            .any(|(key, value)| key == "module" && value == "dxgi.dll")
    );
    assert_eq!(
        fs::read(fixture.target.join("dxgi.dll")).unwrap(),
        b"foreign"
    );
    assert!(!fixture.target.join("shader.fx").exists());
}

#[test]
fn uninstall_removes_the_pack_the_proxy_and_the_default_ini() {
    let fixture = Fixture::new("dlss5-uninstall");
    fixture.install().unwrap();
    assert!(
        fixture
            .target
            .join("GITC-Uplift")
            .join("nvngx_dlssnr.dll")
            .is_file()
    );

    let report = fixture.uninstall().unwrap();

    assert_eq!(report.conflicts, Vec::<String>::new());
    assert!(!fixture.target.join("shader.fx").exists());
    assert!(!fixture.target.join("nested").exists());
    assert!(!fixture.target.join("dxgi.dll").exists());
    assert!(!fixture.target.join("ReShade.ini").exists());
    assert!(!fixture.target.join("GITC-Uplift").exists());
}

#[test]
fn install_requires_an_imported_model() {
    let fixture = Fixture::new("dlss5-install-no-model");
    let paths = fixture.paths();
    let error = Dlss5Service::install(
        &fixture.pack,
        &fixture.target.join("game.exe"),
        &fixture.target,
        fgm_domain::library::GraphicsApi::Dx12,
        "2.4.14",
        &paths,
        &std::sync::atomic::AtomicBool::new(false),
        None,
        None,
    )
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::FileNotFound);
}

#[test]
fn restore_keeping_reshade_removes_pack_files_only() {
    let fixture = Fixture::new("dlss5-restore-keep-reshade");
    fixture.install().unwrap();
    let paths = fixture.paths();

    let report = Dlss5Service::restore_keeping_reshade(&fixture.target, &paths).unwrap();

    assert!(report.conflicts.is_empty());
    assert!(!fixture.target.join("shader.fx").exists());
    assert!(!fixture.target.join("nested").exists());
    assert!(fixture.target.join("dxgi.dll").is_file());
    assert!(fixture.target.join("ReShade.ini").is_file());
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();
    let inspection = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(inspection.state, DeploymentState::NotDeployed);
    assert!(inspection.re_shade_present);

    fixture.install().unwrap();
    fixture.uninstall().unwrap();
    assert!(!fixture.target.join("dxgi.dll").exists());
    assert!(!fixture.target.join("ReShade.ini").exists());
}

#[test]
fn uninstall_keeps_a_pack_file_the_user_changed() {
    let fixture = Fixture::new("dlss5-uninstall-conflict");
    fixture.install().unwrap();
    fs::write(fixture.target.join("shader.fx"), b"edited").unwrap();

    let report = fixture.uninstall().unwrap();

    assert_eq!(report.conflicts, vec!["shader.fx".to_string()]);
    assert_eq!(
        fs::read_to_string(fixture.target.join("shader.fx")).unwrap(),
        "edited"
    );
    assert!(!fixture.target.join("dxgi.dll").exists());
}

#[test]
fn uninstall_keeps_a_reshade_ini_that_predates_the_install() {
    let fixture = Fixture::new("dlss5-uninstall-preexisting-ini");
    fs::write(fixture.target.join("ReShade.ini"), b"[GENERAL]\r\n").unwrap();

    fixture.install().unwrap();
    fixture.uninstall().unwrap();

    assert_eq!(
        fs::read_to_string(fixture.target.join("ReShade.ini")).unwrap(),
        "[GENERAL]\r\n"
    );
    assert!(!fixture.target.join("dxgi.dll").exists());
}

#[test]
fn install_refuses_while_legacy_files_exist() {
    let fixture = Fixture::new("dlss5-legacy-refuse");
    fs::write(fixture.target.join("renodx-dlss-SF-1.addon64"), b"legacy").unwrap();

    let error = fixture.install().unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(!fixture.target.join("shader.fx").exists());
    assert!(fixture.target.join("renodx-dlss-SF-1.addon64").exists());
}

#[test]
fn clean_legacy_removes_only_known_residue() {
    let fixture = Fixture::new("dlss5-legacy-clean");
    fs::write(fixture.target.join("renodx-dlss-SF-1.addon64"), b"legacy").unwrap();
    fs::write(fixture.target.join("nvngx_dlssnr.dll"), b"legacy").unwrap();
    fs::write(fixture.target.join("keep.dll"), b"keep").unwrap();

    let removed = Dlss5Service::clean_legacy(&fixture.target).unwrap();

    assert_eq!(removed, 2);
    assert!(!fixture.target.join("renodx-dlss-SF-1.addon64").exists());
    assert!(!fixture.target.join("nvngx_dlssnr.dll").exists());
    assert!(fixture.target.join("keep.dll").exists());
}

#[test]
fn applying_a_hotkey_drops_an_older_queued_value() {
    let fixture = Fixture::new("dlss5-hotkey-replaces-queue");
    fixture.install().unwrap();
    let paths = fixture.paths();
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();
    HotkeyQueue::enqueue(&paths, &fixture.target, None, 0x70).unwrap();

    let outcome = Dlss5Service::set_hotkey(&fixture.target, 0x71, None, &paths).unwrap();

    assert_eq!(outcome, HotkeyOutcome::Applied);
    assert_eq!(HotkeyQueue::pending(&paths, &fixture.target), None);
    let inspection = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(inspection.hotkey_vk, Some(0x71));
}

#[test]
fn inspect_prefers_a_queued_hotkey_over_the_ini_default() {
    let fixture = Fixture::new("dlss5-hotkey-pending");
    let paths = fixture.paths();
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();
    fs::write(
        fixture.target.join("ReShade.ini"),
        "[INPUT]\r\nKeyOverlay=36,0,0,0\r\n",
    )
    .unwrap();
    HotkeyQueue::enqueue(&paths, &fixture.target, None, 0x70).unwrap();

    let inspection = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();

    assert_eq!(inspection.hotkey_vk, Some(0x70));
}

#[test]
fn inspect_reports_state_proxy_and_legacy_residue() {
    let fixture = Fixture::new("dlss5-inspect");
    let paths = fixture.paths();
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();

    let before = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(before.state, DeploymentState::NotDeployed);
    assert!(!before.re_shade_present);
    assert!(before.legacy_files.is_empty());

    fs::write(fixture.target.join("renodx-dlss-SF-1.addon64"), b"legacy").unwrap();
    let legacy = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(legacy.legacy_files, vec!["renodx-dlss-SF-1.addon64"]);
    assert_eq!(Dlss5Service::clean_legacy(&fixture.target).unwrap(), 1);

    fixture.install().unwrap();
    let after = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(after.state, DeploymentState::Installed);
    assert_eq!(after.proxy_module.as_deref(), Some("dxgi.dll"));
    assert!(after.re_shade_present);
    assert!(after.legacy_files.is_empty());

    fixture.uninstall().unwrap();
    let removed = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(removed.state, DeploymentState::NotDeployed);
    assert!(!removed.re_shade_present);
}

#[test]
fn install_merges_search_paths_and_preserves_user_settings() {
    let fixture = Fixture::new("dlss5-ini-merge");
    let ini = fixture.target.join("ReShade.ini");
    let original = "[GENERAL]\r\nEffectSearchPaths=.\\custom\\**\r\n\r\n[UPLIFT]\r\nStartEnabled=1\r\n\r\n[INPUT]\r\nKeyOverlay=20,0,0,0\r\n";
    fs::write(&ini, original).unwrap();

    fixture.install().unwrap();

    let text = fs::read_to_string(&ini).unwrap();
    assert!(text.contains("StartEnabled=1"));
    assert!(text.contains(".\\custom\\**"));
    assert!(text.contains(".\\reshade-shaders\\Shaders\\**"));
    assert!(text.contains(".\\reshade-shaders\\Textures\\**"));
    assert!(text.contains("KeyOverlay=20,0,0,0"));

    fixture.uninstall().unwrap();
    assert_eq!(fs::read_to_string(&ini).unwrap(), original);
}

#[test]
fn set_hotkey_keeps_the_deployment_installed() {
    let fixture = Fixture::new("dlss5-hotkey");
    fixture.install().unwrap();
    let paths = fixture.paths();

    let outcome = Dlss5Service::set_hotkey(&fixture.target, 118, None, &paths).unwrap();
    assert_eq!(outcome, fgm_infra::dlss5::HotkeyOutcome::Applied);

    let text = fs::read_to_string(fixture.target.join("ReShade.ini")).unwrap();
    assert!(text.contains("KeyOverlay=118,0,0,0"));
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();
    let inspection = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(inspection.state, DeploymentState::Installed);
    assert!(Dlss5Service::set_hotkey(&fixture.target, 0, None, &paths).is_err());
}

#[test]
fn hotkey_queue_deduplicates_and_applies_later() {
    let fixture = Fixture::new("dlss5-hotkey-queue");
    fixture.install().unwrap();
    let paths = fixture.paths();
    HotkeyQueue::enqueue(&paths, &fixture.target, None, 117).unwrap();
    HotkeyQueue::enqueue(&paths, &fixture.target, None, 118).unwrap();

    let entries = HotkeyQueue::load(&paths).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].virtual_key, 118);

    assert_eq!(Dlss5Service::process_hotkey_queue(&paths).unwrap(), 1);
    assert!(HotkeyQueue::load(&paths).unwrap().is_empty());
    let text = fs::read_to_string(fixture.target.join("ReShade.ini")).unwrap();
    assert!(text.contains("KeyOverlay=118,0,0,0"));
}

#[test]
fn hotkey_queue_drops_entries_without_a_deployment() {
    let fixture = Fixture::new("dlss5-hotkey-queue-missing");
    let paths = fixture.paths();
    HotkeyQueue::enqueue(&paths, &fixture.target, None, 118).unwrap();

    assert_eq!(Dlss5Service::process_hotkey_queue(&paths).unwrap(), 0);
    assert!(HotkeyQueue::load(&paths).unwrap().is_empty());
}

#[cfg(windows)]
#[test]
fn locked_ini_is_queued_and_retried_after_unlock() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = Fixture::new("dlss5-hotkey-locked");
    fixture.install().unwrap();
    let paths = fixture.paths();
    let ini = fixture.target.join("ReShade.ini");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&ini)
        .unwrap();

    let outcome = Dlss5Service::set_hotkey(&fixture.target, 119, None, &paths).unwrap();

    assert_eq!(outcome, HotkeyOutcome::Queued);
    drop(lock);
    assert_eq!(Dlss5Service::process_hotkey_queue(&paths).unwrap(), 1);
    let text = fs::read_to_string(&ini).unwrap();
    assert!(text.contains("KeyOverlay=119,0,0,0"));
}

#[test]
fn set_hotkey_before_deployment_is_applied_on_install() {
    let fixture = Fixture::new("dlss5-hotkey-missing");
    let paths = fixture.paths();

    let outcome = Dlss5Service::set_hotkey(&fixture.target, 118, None, &paths).unwrap();
    assert_eq!(outcome, fgm_infra::dlss5::HotkeyOutcome::Deferred);
    assert!(!fixture.target.join("ReShade.ini").exists());

    fixture.install().unwrap();
    let text = fs::read_to_string(fixture.target.join("ReShade.ini")).unwrap();
    assert!(text.contains("KeyOverlay=118,0,0,0"));
}

#[test]
fn clearing_a_csharp_dlss5_deployment_removes_untracked_reshade_files() {
    let _lock = ENV_LOCK.lock().unwrap();
    let packs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("packs");
    let setup = packs
        .join("dlss5.reshade-gitc")
        .join("ReShade_Setup_6.9.0_Addon.exe");
    if !setup.is_file() {
        return;
    }
    let previous = std::env::var_os("FGM_PACKS_DIR");
    unsafe { std::env::set_var("FGM_PACKS_DIR", &packs) };

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-csharp-dlss5-{stamp}"));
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

    let report = Dlss5Service::clear_for_update(&target, &paths).unwrap();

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

#[test]
fn inspect_recognizes_pack_files_without_a_manifest() {
    let fixture = Fixture::new("dlss5-unmanaged-recognize");
    fs::write(fixture.target.join("shader.fx"), b"old-version").unwrap();
    let paths = fixture.paths();
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();

    let inspection = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();

    assert_eq!(inspection.state, DeploymentState::InstalledWithoutManifest);
    assert!(!inspection.has_manifest);
}

#[test]
fn uninstall_without_a_manifest_removes_matching_pack_files() {
    let _lock = ENV_LOCK.lock().unwrap();
    let fixture = Fixture::new("dlss5-unmanaged-uninstall");
    let packs = fixture.root.join("packs");
    let staged = packs.join("dlss5.reshade-gitc");
    fs::create_dir_all(&staged).unwrap();
    for name in ["shader.fx", "nested", "setup.exe", "pack.json"] {
        let source = fixture.pack.join(name);
        let destination = staged.join(name);
        if source.is_dir() {
            fs::create_dir_all(&destination).unwrap();
            for entry in fs::read_dir(&source).unwrap().flatten() {
                fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
            }
        } else {
            fs::copy(source, destination).unwrap();
        }
    }
    let mut staged_pack: serde_json::Value =
        serde_json::from_slice(&fs::read(staged.join("pack.json")).unwrap()).unwrap();
    staged_pack["version"] = serde_json::Value::String("99.0.0".to_string());
    fs::write(
        staged.join("pack.json"),
        serde_json::to_vec_pretty(&staged_pack).unwrap(),
    )
    .unwrap();
    let previous = std::env::var_os("FGM_PACKS_DIR");
    unsafe { std::env::set_var("FGM_PACKS_DIR", &packs) };
    fs::write(fixture.target.join("shader.fx"), b"shader").unwrap();
    fs::create_dir_all(fixture.target.join("nested")).unwrap();
    fs::write(fixture.target.join("nested").join("data.bin"), b"nested").unwrap();
    let paths = fixture.paths();

    let report = Dlss5Service::uninstall(&fixture.target, &paths).unwrap();

    assert!(report.conflicts.is_empty());
    assert_eq!(report.removed_files, 2);
    assert!(!fixture.target.join("shader.fx").exists());
    assert!(!fixture.target.join("nested").exists());
    unsafe {
        match previous {
            Some(value) => std::env::set_var("FGM_PACKS_DIR", value),
            None => std::env::remove_var("FGM_PACKS_DIR"),
        }
    }
}

#[test]
fn uninstall_succeeds_cleanly_when_created_reshade_ini_was_modified_at_runtime() {
    let fixture = Fixture::new("dlss5-runtime-ini");
    fixture.install().unwrap();
    let paths = fixture.paths();
    let pack = PackJson::load(&fixture.pack.join("pack.json")).unwrap();

    // ReShade modifies a newly created ReShade.ini during gameplay.
    fs::write(
        fixture.target.join("ReShade.ini"),
        "[GENERAL]\r\nTutorialProgress=4\r\n",
    )
    .unwrap();

    let report = fixture.uninstall().unwrap();

    assert!(report.conflicts.is_empty());
    assert!(!fixture.target.join("ReShade.ini").exists());
    assert!(!fixture.target.join("dxgi.dll").exists());
    let inspection = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(inspection.state, DeploymentState::NotDeployed);
    assert!(!inspection.has_manifest);
}

#[test]
fn unmanaged_uninstall_removes_older_gitc_addon_and_clears_state_despite_custom_shader() {
    let _lock = ENV_LOCK.lock().unwrap();
    let fixture = Fixture::new("dlss5-unmanaged-gitc-old");
    let packs = fixture.root.join("packs");
    let staged = packs.join("dlss5.reshade-gitc");
    fs::create_dir_all(staged.join("reshade-shaders/Shaders")).unwrap();
    fs::copy(fixture.pack.join("setup.exe"), staged.join("setup.exe")).unwrap();
    fs::write(staged.join("gitc-uplift.addon64"), b"addon-7.0.0").unwrap();
    fs::write(
        staged.join("reshade-shaders/Shaders/Deband.fx"),
        b"stock-deband",
    )
    .unwrap();
    let addon_hash = FileHasher::sha256_file(&staged.join("gitc-uplift.addon64")).unwrap();
    let shader_hash =
        FileHasher::sha256_file(&staged.join("reshade-shaders/Shaders/Deband.fx")).unwrap();
    let manifest_json = serde_json::json!({
        "schemaVersion": 1,
        "id": "dlss5.reshade-gitc",
        "version": "7.0.0",
        "displayName": "DLSS5 GITC test",
        "minAppVersion": "2.0.0",
        "gpuRoutes": ["Sm86"],
        "files": [
            {
                "source": "gitc-uplift.addon64",
                "target": "gitc-uplift.addon64",
                "role": "addon",
                "required": true,
                "proxySlot": false,
                "sha256": addon_hash,
                "size": 11
            },
            {
                "source": "reshade-shaders/Shaders/Deband.fx",
                "target": "reshade-shaders/Shaders/Deband.fx",
                "role": "shader",
                "required": true,
                "proxySlot": false,
                "sha256": shader_hash,
                "size": 12
            }
        ],
        "trust": "bundled"
    });
    fs::write(
        staged.join("pack.json"),
        serde_json::to_vec_pretty(&manifest_json).unwrap(),
    )
    .unwrap();

    let previous = std::env::var_os("FGM_PACKS_DIR");
    unsafe { std::env::set_var("FGM_PACKS_DIR", &packs) };
    let paths = fixture.paths();
    let pack = PackJson::load(&staged.join("pack.json")).unwrap();

    // Simulate older GITC addon (different hash) + user-customized ReShade shader.
    fs::write(fixture.target.join("gitc-uplift.addon64"), b"old-addon-2.0").unwrap();
    fs::create_dir_all(fixture.target.join("reshade-shaders/Shaders")).unwrap();
    fs::write(
        fixture.target.join("reshade-shaders/Shaders/Deband.fx"),
        b"user-custom-deband",
    )
    .unwrap();

    let before = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(before.state, DeploymentState::InstalledWithoutManifest);

    let report = Dlss5Service::uninstall(&fixture.target, &paths).unwrap();
    assert_eq!(report.removed_files, 1);
    assert_eq!(
        report.conflicts,
        vec!["reshade-shaders/Shaders/Deband.fx".to_string()]
    );
    assert!(!fixture.target.join("gitc-uplift.addon64").exists());
    assert!(
        fixture
            .target
            .join("reshade-shaders/Shaders/Deband.fx")
            .is_file()
    );

    // Remaining customized generic ReShade shader must not lock DLSS5 as deployed.
    let after = Dlss5Service::inspect(&fixture.target, Some(&pack), &paths).unwrap();
    assert_eq!(after.state, DeploymentState::NotDeployed);

    unsafe {
        match previous {
            Some(value) => std::env::set_var("FGM_PACKS_DIR", value),
            None => std::env::remove_var("FGM_PACKS_DIR"),
        }
    }
}

#[test]
fn rejects_incompatible_proxy_with_api_and_proxy_context() {
    let fixture = Fixture::new("dlss5-invalid-proxy");
    let error = fixture
        .install_with(fgm_domain::library::GraphicsApi::Dx12, Some("d3d11.dll"))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(
        error
            .context
            .iter()
            .any(|(key, value)| key == "api" && value == "dx12")
    );
    assert!(
        error
            .context
            .iter()
            .any(|(key, value)| key == "proxy" && value == "d3d11.dll")
    );
    assert!(!fixture.target.join("d3d11.dll").exists());
}

#[test]
fn installs_explicit_compatible_proxy_and_canonicalizes_case() {
    let fixture = Fixture::new("dlss5-explicit-d3d12");
    let report = fixture
        .install_with(fgm_domain::library::GraphicsApi::Dx12, Some("D3D12.DLL"))
        .unwrap();

    assert_eq!(report.proxy_module, "d3d12.dll");
    assert_eq!(
        fs::read(fixture.target.join("d3d12.dll")).unwrap(),
        b"module"
    );
    assert!(!fixture.target.join("dxgi.dll").exists());
}

#[test]
fn refuses_second_reshade_proxy_when_leftover_reshade_exists() {
    let fixture = Fixture::new("dlss5-dual-reshade-guard");
    // Simulate a leftover ReShade dxgi.dll sitting in the game directory with
    // no active DLSS5 manifest (for example restored from an older backup).
    fs::write(fixture.target.join("dxgi.dll"), b"module").unwrap();

    let error = fixture
        .install_with(fgm_domain::library::GraphicsApi::Dx12, Some("d3d12.dll"))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(
        error
            .context
            .iter()
            .any(|(key, value)| key == "existingModule" && value == "dxgi.dll")
    );
    assert!(
        error
            .context
            .iter()
            .any(|(key, value)| key == "module" && value == "d3d12.dll")
    );
    assert!(!fixture.target.join("d3d12.dll").exists());

    // Reusing the existing dxgi.dll slot succeeds without writing a second DLL.
    let report = fixture
        .install_with(fgm_domain::library::GraphicsApi::Dx12, Some("dxgi.dll"))
        .unwrap();
    assert_eq!(report.proxy_module, "dxgi.dll");
    assert!(!fixture.target.join("d3d12.dll").exists());
}

#[test]
fn switching_app_owned_dlss5_proxy_slot_removes_old_proxy() {
    let fixture = Fixture::new("dlss5-switch-owned-proxy");
    fixture
        .install_with(fgm_domain::library::GraphicsApi::Dx12, Some("dxgi.dll"))
        .unwrap();
    assert!(fixture.target.join("dxgi.dll").is_file());

    let report = fixture
        .install_with(fgm_domain::library::GraphicsApi::Dx12, Some("d3d12.dll"))
        .unwrap();
    assert_eq!(report.proxy_module, "d3d12.dll");
    assert!(fixture.target.join("d3d12.dll").is_file());
    assert!(!fixture.target.join("dxgi.dll").exists());
}

#[test]
fn redeploying_after_runtime_ini_mutation_still_deletes_ini_on_uninstall() {
    let fixture = Fixture::new("dlss5-redeploy-runtime-ini");
    fixture.install().unwrap();

    // Gameplay causes ReShade to rewrite our newly-created ReShade.ini.
    fs::write(
        fixture.target.join("ReShade.ini"),
        "[GENERAL]\r\nTutorialProgress=4\r\n",
    )
    .unwrap();

    // Redeploying must keep ReShade.ini owned by the app rather than backing it
    // up as a pre-existing user file.
    fixture.install().unwrap();

    let report = fixture.uninstall().unwrap();
    assert!(report.conflicts.is_empty());
    assert_eq!(report.restored_files, 0);
    assert!(!fixture.target.join("ReShade.ini").exists());
    assert!(!fixture.target.join("dxgi.dll").exists());
}
