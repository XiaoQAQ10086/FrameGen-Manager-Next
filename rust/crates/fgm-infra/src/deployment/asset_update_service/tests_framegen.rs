use std::fs;
use std::path::Path;

use super::*;

fn write_framegen_pack(directory: &Path, version: &str, payload: &[u8]) {
    fs::create_dir_all(directory.join("dlssg_sm86/backend")).unwrap();
    fs::write(directory.join("version.dll"), payload).unwrap();
    fs::write(
        directory.join("dlssg_sm86/backend/sm86_backend.dll"),
        payload,
    )
    .unwrap();
    let manifest = format!(
        r#"{{
  "schemaVersion": 1,
  "id": "framegen.sm86",
  "version": "{version}",
  "displayName": "FrameGen SM86 test",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86", "Sm75", "NotNeeded"],
  "ownedDirectories": ["dlssg_sm86"],
  "files": [
    {{
      "source": "version.dll",
      "target": "version.dll",
      "role": "proxy",
      "required": true,
      "proxySlot": true,
      "sha256": "{hash}",
      "size": {size}
    }},
    {{
      "source": "dlssg_sm86/backend/sm86_backend.dll",
      "target": "dlssg_sm86/backend/sm86_backend.dll",
      "role": "runtime",
      "required": true,
      "proxySlot": false,
      "sha256": "{hash}",
      "size": {size}
    }}
  ],
  "trust": "bundled"
}}"#,
        hash = sha256(payload),
        size = payload.len()
    );
    fs::write(directory.join("pack.json"), manifest).unwrap();
}

#[test]
fn pack_version_ordering_treats_bugfix_as_newer_than_base_release() {
    assert!(is_newer_pack("0.4.3-bugfix", "0.4.3"));
    assert!(is_newer_pack("0.4.3-bugfix2", "0.4.3-bugfix"));
    assert!(is_newer_pack("0.4.3-bugfix2", "0.4.3"));
    assert!(is_newer_pack("0.4.3-bugfix10", "0.4.3-bugfix2"));
    assert!(is_newer_pack("0.4.3-bugfix", "0.4.2"));
    assert!(!is_newer_pack("0.4.3-bugfix2", "0.4.3-bugfix2"));
    assert!(!is_newer_pack("0.4.3-bugfix", "0.4.3-bugfix2"));
    assert!(!is_newer_pack("0.4.3", "0.4.3-bugfix"));
    assert!(is_newer_pack("0.4.4", "0.4.3-bugfix2"));
    assert!(!is_newer_pack("0.4.3-alpha", "0.4.3"));
}

#[test]
fn framegen_043_bugfix_deployment_with_jit_and_logs_clears_cleanly_for_bugfix2() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let paths = paths();
    paths.ensure_created().unwrap();
    let target = paths.root().join("game");
    fs::create_dir_all(target.join("dlssg_sm86/jit")).unwrap();
    fs::create_dir_all(target.join("dlssg_sm86/logs")).unwrap();
    fs::write(target.join("dlssg_sm86/jit/kernel.ptx"), b"jit-cache").unwrap();
    fs::write(target.join("dlssg_sm86/logs/dlssg.log"), b"log-line").unwrap();

    deploy_files(
        &target,
        &paths,
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3-bugfix",
        &[
            ("version.dll", b"fg-bugfix", "proxy"),
            (
                "dlssg_sm86/backend/sm86_backend.dll",
                b"be-bugfix",
                "runtime",
            ),
            ("dlssg_sm86.ini", b"[General]\nEnabled=1\n", "config"),
        ],
    );

    // Simulate cached fingerprint from 0.4.3-bugfix before app update ships 0.4.3-bugfix2.
    let packs = paths.root().join("packs");
    write_framegen_pack(&packs.join("framegen.sm86"), "0.4.3-bugfix", b"fg-bugfix");
    {
        let _env = PackRootEnv::set(&packs);
        let initial = AssetUpdateService::reconcile(&paths, "2.5.4");
        assert!(initial.cleared.is_empty());
        assert!(initial.failed.is_empty());
    }

    write_framegen_pack(&packs.join("framegen.sm86"), "0.4.3-bugfix2", b"fg-bugfix2");
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.5.4")
    };

    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "framegen.sm86");
    assert_eq!(report.cleared[0].old_version, "0.4.3-bugfix");
    assert_eq!(report.cleared[0].new_version, "0.4.3-bugfix2");
    assert!(report.failed.is_empty());
    assert!(!target.join("version.dll").exists());
    assert!(!target.join("dlssg_sm86.ini").exists());
    assert!(!target.join("dlssg_sm86").exists());

    // Subsequent launch with cached fingerprint must not re-run or clear anything.
    let second = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.5.4")
    };
    assert!(second.cleared.is_empty());
    assert!(second.failed.is_empty());
    let _ = fs::remove_dir_all(paths.root());
}

#[test]
fn csharp_legacy_framegen_manifest_clears_runtime_directories_without_owned_dirs() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let paths = paths();
    paths.ensure_created().unwrap();
    let target = paths.root().join("game");
    fs::create_dir_all(target.join("dlssg_sm86/jit")).unwrap();
    fs::create_dir_all(target.join("dlssg_sm86/logs")).unwrap();
    fs::write(target.join("version.dll"), b"fg-042").unwrap();
    fs::write(target.join("dlssg_sm86/jit/kernel.ptx"), b"jit").unwrap();
    fs::write(target.join("dlssg_sm86/logs/dlssg.log"), b"log").unwrap();

    write_csharp_manifest(
        &paths,
        "framegen",
        &target,
        serde_json::json!({
            "schemaVersion": 1,
            "familyId": "framegen",
            "packId": "framegen.sm86",
            "packVersion": "0.4.2",
            "targetDirectory": target.to_string_lossy(),
            "createdUtc": "2026-11-01T00:00:00+00:00",
            "state": "installed",
            "files": [{
                "relativePath": "version.dll",
                "sha256": sha256(b"fg-042"),
                "size": 6,
                "existedBefore": false,
                "backupRelativePath": null,
                "role": "proxy"
            }],
            "options": {}
        }),
    );

    let packs = paths.root().join("packs");
    write_framegen_pack(&packs.join("framegen.sm86"), "0.4.3-bugfix2", b"fg-bugfix2");
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.5.4")
    };

    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "framegen.sm86");
    assert!(report.failed.is_empty());
    assert!(!target.join("version.dll").exists());
    assert!(!target.join("dlssg_sm86").exists());
    let _ = fs::remove_dir_all(paths.root());
}
