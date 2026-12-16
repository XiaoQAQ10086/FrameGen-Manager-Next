use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::ErrorCode;
use fgm_infra::hashing::sha256_hex;
use fgm_infra::packs::{PackFileSource, PackIndex, PackIndexEntry, PackLocator, PackUpdateService};
use fgm_infra::paths::AppPaths;

fn unique_root(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "fgm-pack-upd-{name}-{}-{nanos}",
        std::process::id()
    ))
}

fn file_url(path: &Path) -> String {
    format!("file:///{}", path.to_string_lossy().replace('\\', "/"))
}

fn write_pack_json(dir: &Path, id: &str, version: &str, min_app: &str, files: &[(&str, &[u8])]) {
    fs::create_dir_all(dir).unwrap();
    let entries: Vec<serde_json::Value> = files
        .iter()
        .map(|(rel, bytes)| {
            let full = dir.join(rel.replace('/', "\\"));
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&full, bytes).unwrap();
            serde_json::json!({
                "source": rel,
                "target": rel,
                "role": "runtime",
                "required": true,
                "proxySlot": false,
                "sha256": sha256_hex(bytes),
                "size": bytes.len()
            })
        })
        .collect();
    let doc = serde_json::json!({
        "schemaVersion": 1,
        "id": id,
        "version": version,
        "displayName": format!("Test {id} {version}"),
        "minAppVersion": min_app,
        "gpuRoutes": ["Any"],
        "files": entries,
        "steps": [{ "type": "copyFiles" }],
        "trust": "bundled"
    });
    fs::write(
        dir.join("pack.json"),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
}

#[test]
fn delta_update_reuses_unchanged_files_and_activates_new_version() {
    let root = unique_root("delta");
    let bundled = root.join("bundled");
    let remote = root.join("remote");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let shared_bytes = vec![0xABu8; 16 * 1024];
    let old_changed = b"old-kernel-v2";
    let new_changed = b"new-kernel-v3";

    write_pack_json(
        &bundled.join("framegen.sm86"),
        "framegen.sm86",
        "0.4.3-bugfix2",
        "2.0.0",
        &[("shared.dll", &shared_bytes), ("changed.dll", old_changed)],
    );

    let remote_dir = remote.join("0.4.3-bugfix3");
    write_pack_json(
        &remote_dir,
        "framegen.sm86",
        "0.4.3-bugfix3",
        "2.6.0",
        &[("shared.dll", &shared_bytes), ("changed.dll", new_changed)],
    );
    let manifest_bytes = fs::read(remote_dir.join("pack.json")).unwrap();

    // Point `shared.dll` to a missing path to prove it is reused locally, not downloaded.
    let entry = PackIndexEntry {
        id: "framegen.sm86".to_string(),
        version: "0.4.3-bugfix3".to_string(),
        display_name: "FrameGen SM86".to_string(),
        min_app_version: "2.6.0".to_string(),
        schema_version: 1,
        notes: "hotfix".to_string(),
        requires_installer: false,
        manifest_url: Some(file_url(&remote_dir.join("pack.json"))),
        manifest_sha256: Some(sha256_hex(&manifest_bytes)),
        archive: None,
        files: vec![
            PackFileSource {
                source: "shared.dll".to_string(),
                size: shared_bytes.len() as u64,
                sha256: sha256_hex(&shared_bytes),
                urls: vec![file_url(&root.join("must-not-download.dll"))],
            },
            PackFileSource {
                source: "changed.dll".to_string(),
                size: new_changed.len() as u64,
                sha256: sha256_hex(new_changed),
                urls: vec![file_url(&remote_dir.join("changed.dll"))],
            },
        ],
    };

    let index = PackIndex {
        schema_version: 1,
        packs: vec![entry.clone()],
    };
    let roots = vec![bundled.clone(), paths.packs()];
    let check = PackUpdateService::evaluate_index(&index, "2.6.1", Some(&roots));
    assert_eq!(check.updates.len(), 1);
    assert!(check.requires_app_update.is_empty());
    assert_eq!(check.updates[0].reused_files, 1);
    assert_eq!(check.updates[0].reused_bytes, shared_bytes.len() as u64);
    assert_eq!(check.updates[0].download_files, 1);
    assert_eq!(check.updates[0].download_bytes, new_changed.len() as u64);

    let report = PackUpdateService::install_entry(
        &entry,
        "2.6.1",
        &paths,
        Some(&roots),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(report.reused_files, 1);
    assert_eq!(report.downloaded_files, 1);
    assert_eq!(report.version, "0.4.3-bugfix3");

    let picked = paths.packs().join("framegen.sm86").join("0.4.3-bugfix3");
    assert_eq!(
        PackLocator::find_in_for_app(&roots, "framegen.sm86", "2.6.1"),
        Some(picked.clone())
    );
    assert!(picked.join("pack.json").is_file());
    assert_eq!(fs::read(picked.join("changed.dll")).unwrap(), new_changed);
    assert_eq!(fs::read(picked.join("shared.dll")).unwrap(), shared_bytes);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn major_update_requiring_newer_app_is_refused_without_downloading() {
    let root = unique_root("minapp");
    let bundled = root.join("bundled");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    write_pack_json(
        &bundled.join("framegen.sm86"),
        "framegen.sm86",
        "0.4.3-bugfix2",
        "2.0.0",
        &[("a.dll", b"old")],
    );

    let entry = PackIndexEntry {
        id: "framegen.sm86".to_string(),
        version: "0.5.0".to_string(),
        display_name: "FrameGen 0.5.0".to_string(),
        min_app_version: "2.7.0".to_string(),
        schema_version: 1,
        notes: "New options require app 2.7.0".to_string(),
        requires_installer: false,
        manifest_url: Some(file_url(&root.join("nonexistent-pack.json"))),
        manifest_sha256: None,
        archive: None,
        files: vec![],
    };
    let index = PackIndex {
        schema_version: 1,
        packs: vec![entry.clone()],
    };
    let roots = vec![bundled, paths.packs()];
    let check = PackUpdateService::evaluate_index(&index, "2.6.1", Some(&roots));
    assert!(check.updates.is_empty());
    assert_eq!(check.requires_app_update.len(), 1);
    assert_eq!(check.requires_app_update[0].min_app_version, "2.7.0");

    let error = PackUpdateService::install_entry(
        &entry,
        "2.6.1",
        &paths,
        Some(&roots),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::PackInvalid);
    assert!(!paths.packs().join("framegen.sm86").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn remote_pack_with_run_installer_or_hash_mismatch_is_rejected() {
    let root = unique_root("security");
    let remote_dir = root.join("remote");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    fs::create_dir_all(&remote_dir).unwrap();
    fs::write(remote_dir.join("a.dll"), b"payload").unwrap();
    let bad_pack = serde_json::json!({
        "schemaVersion": 1,
        "id": "dlss5.reshade-gitc",
        "version": "7.1.0",
        "displayName": "Bad Remote Installer",
        "minAppVersion": "2.0.0",
        "gpuRoutes": ["Any"],
        "files": [{
            "source": "a.dll",
            "target": "a.dll",
            "role": "runtime",
            "required": true,
            "proxySlot": false,
            "sha256": sha256_hex(b"payload"),
            "size": 7
        }],
        "steps": [
            { "type": "copyFiles" },
            { "type": "runInstaller", "arguments": { "source": "setup.exe", "sha256": "0000000000000000000000000000000000000000000000000000000000000000" } }
        ],
        "trust": "bundled"
    });
    fs::write(
        remote_dir.join("pack.json"),
        serde_json::to_vec_pretty(&bad_pack).unwrap(),
    )
    .unwrap();

    let entry = PackIndexEntry {
        id: "dlss5.reshade-gitc".to_string(),
        version: "7.1.0".to_string(),
        display_name: "DLSS5".to_string(),
        min_app_version: "2.0.0".to_string(),
        schema_version: 1,
        notes: String::new(),
        requires_installer: false,
        manifest_url: Some(file_url(&remote_dir.join("pack.json"))),
        manifest_sha256: None,
        archive: None,
        files: vec![PackFileSource {
            source: "a.dll".to_string(),
            size: 7,
            sha256: sha256_hex(b"payload"),
            urls: vec![file_url(&remote_dir.join("a.dll"))],
        }],
    };

    let err = PackUpdateService::install_entry(
        &entry,
        "2.6.1",
        &paths,
        Some(&[paths.packs()]),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::PackInvalid);
    assert!(!paths.packs().join("dlss5.reshade-gitc").exists());

    // Hash mismatch must also fail cleanly and leave no activated directory.
    let mut tampered = entry;
    tampered.id = "reframework".to_string();
    tampered.files[0].sha256 = "0".repeat(64);
    let err2 = PackUpdateService::install_entry(
        &tampered,
        "2.6.1",
        &paths,
        Some(&[paths.packs()]),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(err2.code, ErrorCode::PackHashMismatch);
    assert!(!paths.packs().join("reframework").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn delta_updated_pack_deploys_and_restores_cleanly_in_game_directory() {
    use fgm_infra::deployment::{DeploymentEngine, PackDeploymentPlanner};
    use fgm_infra::pack_json::PackJson;
    use std::collections::BTreeMap;

    let root = unique_root("delta-deploy-e2e");
    let bundled = root.join("bundled");
    let remote = root.join("remote");
    let game = root.join("game");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join("version.dll"), b"original-game-version-dll").unwrap();
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let shared = vec![0xCDu8; 8192];
    let v1 = b"proxy-v1";
    let v2 = b"proxy-v2-hotfix";

    write_pack_json(
        &bundled.join("framegen.sm86"),
        "framegen.sm86",
        "0.4.3-bugfix2",
        "2.0.0",
        &[("version.dll", v1), ("shared.bin", &shared)],
    );
    let remote_dir = remote.join("0.4.3-bugfix3");
    write_pack_json(
        &remote_dir,
        "framegen.sm86",
        "0.4.3-bugfix3",
        "2.6.0",
        &[("version.dll", v2), ("shared.bin", &shared)],
    );
    let manifest_bytes = fs::read(remote_dir.join("pack.json")).unwrap();
    let entry = PackIndexEntry {
        id: "framegen.sm86".to_string(),
        version: "0.4.3-bugfix3".to_string(),
        display_name: "FrameGen SM86".to_string(),
        min_app_version: "2.6.0".to_string(),
        schema_version: 1,
        notes: "e2e".to_string(),
        requires_installer: false,
        manifest_url: Some(file_url(&remote_dir.join("pack.json"))),
        manifest_sha256: Some(sha256_hex(&manifest_bytes)),
        archive: None,
        files: vec![
            PackFileSource {
                source: "shared.bin".to_string(),
                size: shared.len() as u64,
                sha256: sha256_hex(&shared),
                urls: vec![file_url(&root.join("never-downloaded.bin"))],
            },
            PackFileSource {
                source: "version.dll".to_string(),
                size: v2.len() as u64,
                sha256: sha256_hex(v2),
                urls: vec![file_url(&remote_dir.join("version.dll"))],
            },
        ],
    };

    let roots = vec![bundled, paths.packs()];
    PackUpdateService::install_entry(
        &entry,
        "2.6.8",
        &paths,
        Some(&roots),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap();

    let active_dir = PackLocator::find_in_for_app(&roots, "framegen.sm86", "2.6.8").unwrap();
    let pack = PackJson::load(&active_dir.join("pack.json")).unwrap();
    assert_eq!(pack.version, "0.4.3-bugfix3");

    let plan = PackDeploymentPlanner::plan(
        &pack,
        &active_dir,
        &game,
        &BTreeMap::new(),
        &[],
        Some("2.6.8"),
    )
    .unwrap();
    DeploymentEngine::apply(
        &plan.files,
        &game,
        "framegen.sm86",
        &pack.id,
        &pack.version,
        &BTreeMap::new(),
        &pack.owned_directories,
        None,
        &paths.backups(),
        &paths.state().join("locks"),
        &AtomicBool::new(false),
        None,
    )
    .unwrap();
    assert_eq!(fs::read(game.join("version.dll")).unwrap(), v2);
    assert_eq!(fs::read(game.join("shared.bin")).unwrap(), shared);

    let restore = DeploymentEngine::restore(
        "framegen.sm86",
        &game,
        &paths.backups(),
        &paths.state().join("locks"),
    )
    .unwrap();
    assert!(restore.conflicts.is_empty());
    assert_eq!(
        fs::read(game.join("version.dll")).unwrap(),
        b"original-game-version-dll"
    );
    assert!(!game.join("shared.bin").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn layout_guards_reject_breaking_upstream_schema_and_missing_core_or_invalid_pe() {
    use fgm_infra::packs::fluxmotion_manifest::{FluxMotionManifest, build_asset_pack};
    use fgm_infra::packs::stable_game_key_for_exe;
    use fgm_infra::pe::PeImports;

    let schema2 = br#"{"schema_version":2,"version":"1.0.0","files":[{"path":"a.dll","size":1,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"}]}"#;
    let err = FluxMotionManifest::parse(schema2).unwrap_err();
    assert_eq!(err.code, ErrorCode::PackInvalid);
    assert!(
        err.context
            .iter()
            .any(|(k, v)| k == "layoutChanged" && v == "true")
    );

    let missing_core = br#"{
        "schema_version": 1,
        "version": "1.0.0",
        "files": [{
            "path": "version.dll",
            "role": "proxy_default",
            "size": 100,
            "sha256": "16cf787bf438951748302208983c3a3c7672eabd3accc54b4cd8c0e36b66668c"
        }]
    }"#;
    let parsed = FluxMotionManifest::parse(missing_core).unwrap();
    let err2 = build_asset_pack(&parsed).unwrap_err();
    assert_eq!(err2.code, ErrorCode::PackInvalid);
    assert!(
        err2.context
            .iter()
            .any(|(k, v)| k == "layoutChanged" && v == "true")
    );

    let root = unique_root("pe64-guard");
    fs::create_dir_all(&root).unwrap();
    let junk = root.join("bad.dll");
    fs::write(&junk, b"<html>404 Not Found</html>").unwrap();
    assert!(!PeImports::is_valid_pe64(&junk));

    // Minimal valid PE64 header (MZ + e_lfanew=0x40 + PE\0\0 + AMD64 0x8664).
    let mut pe64 = vec![0u8; 0x80];
    pe64[0..2].copy_from_slice(b"MZ");
    pe64[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    pe64[0x40..0x44].copy_from_slice(b"PE\0\0");
    pe64[0x44..0x46].copy_from_slice(&0x8664u16.to_le_bytes());
    let good = root.join("good.dll");
    fs::write(&good, &pe64).unwrap();
    assert!(PeImports::is_valid_pe64(&good));

    assert_eq!(
        stable_game_key_for_exe(Path::new(r"D:\Games\re4.exe")),
        Some("RE4")
    );
    assert_eq!(
        stable_game_key_for_exe(Path::new(r"D:\Games\MonsterHunterWilds.exe")),
        Some("MHWILDS")
    );
    assert_eq!(
        stable_game_key_for_exe(Path::new(r"D:\Games\FutureREEngineGame.exe")),
        None
    );

    let _ = fs::remove_dir_all(&root);
}
