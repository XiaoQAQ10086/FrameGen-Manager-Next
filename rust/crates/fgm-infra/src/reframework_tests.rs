use super::*;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn write_pack_files(directory: &Path, version: &str, files: &[(&str, &[u8])]) {
    std::fs::create_dir_all(directory).unwrap();
    let entries = files
        .iter()
        .map(|(name, bytes)| {
            std::fs::write(directory.join(name), bytes).unwrap();
            format!(
                r#"{{
      "source": "{name}",
      "target": "{name}",
      "role": "runtime",
      "required": true,
      "proxySlot": false,
      "sha256": "{}",
      "size": {}
    }}"#,
                sha256(bytes),
                bytes.len()
            )
        })
        .collect::<Vec<_>>()
        .join(",\n    ");
    let manifest = format!(
        r#"{{
  "schemaVersion": 1,
  "id": "reframework",
  "version": "{version}",
  "displayName": "REFramework test",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Any"],
  "files": [
    {entries}
  ],
  "trust": "bundled"
}}"#
    );
    std::fs::write(directory.join("pack.json"), manifest).unwrap();
}

fn write_pack(directory: &Path, version: &str, payload: &[u8]) {
    write_pack_files(directory, version, &[("dinput8.dll", payload)]);
}

#[test]
fn upgrade_replaces_files_and_keeps_the_original_backup() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-ref-upgrade-{stamp}"));
    let target = root.join("game");
    let pack = root.join("pack");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    let original = b"game-original";
    std::fs::write(target.join("dinput8.dll"), original).unwrap();

    write_pack(&pack, "1.0.0", b"ref-old");
    let old = PackJson::load(&pack.join("pack.json")).unwrap();
    let options = BTreeMap::new();
    let plan =
        PackDeploymentPlanner::plan(&old, &pack, &target, &options, &[], Some("2.3.6")).unwrap();
    DeploymentEngine::apply(
        &plan.files,
        &target,
        ReframeworkService::FAMILY,
        &old.id,
        &old.version,
        &options,
        &old.owned_directories,
        None,
        &paths.backups(),
        &paths.state().join("locks"),
        &AtomicBool::new(false),
        None,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-old"
    );

    write_pack(&pack, "1.1.0", b"ref-new");
    let upgraded = ReframeworkService::upgrade_from(&pack, &target, "2.3.6", &paths).unwrap();

    assert!(upgraded);
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-new"
    );
    let store = BackupStore::new(paths.backups());
    let manifest = store
        .load_manifest(ReframeworkService::FAMILY, &target)
        .unwrap()
        .unwrap();
    assert_eq!(manifest.pack_version, "1.1.0");
    let record = &manifest.files[0];
    let backup = store
        .backup_file_path(
            &store
                .directory(ReframeworkService::FAMILY, &target)
                .unwrap(),
            record.backup_relative_path.as_deref().unwrap(),
        )
        .unwrap();
    assert_eq!(std::fs::read(backup).unwrap(), original);

    ReframeworkService::uninstall(&target, &paths).unwrap();
    assert_eq!(std::fs::read(target.join("dinput8.dll")).unwrap(), original);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn upgrade_removes_files_that_are_not_in_the_new_pack() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-ref-stale-{stamp}"));
    let target = root.join("game");
    let pack = root.join("pack");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    let original = b"game-original";
    std::fs::write(target.join("dinput8.dll"), original).unwrap();

    write_pack_files(
        &pack,
        "1.0.0",
        &[("dinput8.dll", b"ref-old"), ("legacy.bin", b"old-extra")],
    );
    let old = PackJson::load(&pack.join("pack.json")).unwrap();
    let options = BTreeMap::new();
    let plan =
        PackDeploymentPlanner::plan(&old, &pack, &target, &options, &[], Some("2.4.0")).unwrap();
    DeploymentEngine::apply(
        &plan.files,
        &target,
        ReframeworkService::FAMILY,
        &old.id,
        &old.version,
        &options,
        &old.owned_directories,
        None,
        &paths.backups(),
        &paths.state().join("locks"),
        &AtomicBool::new(false),
        None,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(target.join("legacy.bin")).unwrap(),
        b"old-extra"
    );

    write_pack(&pack, "2.0.0", b"ref-new");
    assert!(ReframeworkService::upgrade_from(&pack, &target, "2.4.0", &paths).unwrap());

    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-new"
    );
    assert!(!target.join("legacy.bin").exists());
    let store = BackupStore::new(paths.backups());
    let manifest = store
        .load_manifest(ReframeworkService::FAMILY, &target)
        .unwrap()
        .unwrap();
    assert_eq!(manifest.pack_version, "2.0.0");
    let record = &manifest.files[0];
    let backup = store
        .backup_file_path(
            &store
                .directory(ReframeworkService::FAMILY, &target)
                .unwrap(),
            record.backup_relative_path.as_deref().unwrap(),
        )
        .unwrap();
    assert_eq!(std::fs::read(backup).unwrap(), original);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn reinstalls_after_manual_dinput8_deletion_or_game_redownload() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-ref-reinstall-{stamp}"));
    let target = root.join("game");
    let pack = root.join("pack");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();
    let executable = target.join("dd2.exe");
    std::fs::write(&executable, b"not-a-pe").unwrap();
    std::fs::write(target.join("re_chunk_000.pak"), b"pak").unwrap();

    write_pack_files(
        &pack,
        "1.2.0",
        &[
            ("dinput8.dll", b"ref-dll"),
            ("reframework_revision.txt", b"rev-120"),
        ],
    );

    // Initial install writes both files and creates the backup manifest.
    assert!(
        ReframeworkService::install_before_deploy_from(
            &pack,
            &executable,
            &target,
            "2.6.2",
            &paths
        )
        .unwrap()
    );
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-dll"
    );

    // While dinput8.dll is still present, a repeat deploy skips cleanly.
    assert!(
        !ReframeworkService::install_before_deploy_from(
            &pack,
            &executable,
            &target,
            "2.6.2",
            &paths
        )
        .unwrap()
    );

    // Case 1: User manually deletes dinput8.dll, leaving reframework_revision.txt
    // and the backup manifest behind.
    std::fs::remove_file(target.join("dinput8.dll")).unwrap();
    assert!(target.join("reframework_revision.txt").is_file());
    assert!(
        ReframeworkService::install_before_deploy_from(
            &pack,
            &executable,
            &target,
            "2.6.2",
            &paths
        )
        .unwrap()
    );
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-dll"
    );

    // Case 2: Game is deleted and redownloaded (both files gone, manifest remains).
    std::fs::remove_file(target.join("dinput8.dll")).unwrap();
    std::fs::remove_file(target.join("reframework_revision.txt")).unwrap();
    assert!(
        ReframeworkService::install_before_deploy_from(
            &pack,
            &executable,
            &target,
            "2.6.2",
            &paths
        )
        .unwrap()
    );
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-dll"
    );
    assert_eq!(
        std::fs::read(target.join("reframework_revision.txt")).unwrap(),
        b"rev-120"
    );

    // Case 3: Third-party dinput8.dll already on disk is never overwritten.
    std::fs::write(target.join("dinput8.dll"), b"custom-mod").unwrap();
    assert!(
        !ReframeworkService::install_before_deploy_from(
            &pack,
            &executable,
            &target,
            "2.6.2",
            &paths
        )
        .unwrap()
    );
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"custom-mod"
    );

    let _ = std::fs::remove_dir_all(root);
}
