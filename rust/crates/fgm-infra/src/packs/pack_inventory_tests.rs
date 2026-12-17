use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn write_pack(dir: &Path, id: &str, version: &str, files: &[(&str, &[u8])]) {
    std::fs::create_dir_all(dir).unwrap();
    let mut entries = Vec::new();
    for (name, bytes) in files {
        let file_path = dir.join(name);
        if let Some(parent) = file_path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&file_path, bytes).unwrap();
        entries.push(serde_json::json!({
            "source": name,
            "target": name,
            "role": "runtime",
            "required": true,
            "proxySlot": false,
            "sha256": "0".repeat(64),
            "size": bytes.len(),
        }));
    }
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "id": id,
        "version": version,
        "displayName": format!("{id} {version}"),
        "minAppVersion": "2.0.0",
        "gpuRoutes": ["Any"],
        "files": entries,
        "trust": "bundled",
    });
    std::fs::write(
        dir.join("pack.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn inspects_bundled_and_downloaded_packs_and_reverts_override_safely() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-pack-inv-{nanos}"));
    let bundled = root.join("bundled");
    let data = root.join("data");
    let paths = AppPaths::new(data, false).unwrap();
    paths.ensure_created().unwrap();

    write_pack(
        &bundled.join("framegen.sm86"),
        "framegen.sm86",
        "0.4.3-bugfix2",
        &[("version.dll", b"v1"), ("dlssg_sm86/core.dll", b"12345")],
    );
    write_pack(
        &paths.packs().join("framegen.sm86").join("0.4.4"),
        "framegen.sm86",
        "0.4.4",
        &[
            ("version.dll", b"v2-new"),
            ("dlssg_sm86/core.dll", b"1234567890"),
        ],
    );

    let roots = vec![bundled.clone(), paths.packs()];
    let before = PackInventoryService::inspect_with_roots("2.6.8", &paths, &roots);
    let fg = before
        .packs
        .iter()
        .find(|item| item.id == "framegen.sm86")
        .unwrap();
    assert_eq!(fg.active_version.as_deref(), Some("0.4.4"));
    assert_eq!(fg.bundled_version.as_deref(), Some("0.4.3-bugfix2"));
    assert_eq!(fg.source, "downloaded");
    assert!(fg.can_revert);
    assert_eq!(fg.file_count, 2);
    assert_eq!(fg.total_bytes, 16);

    let reverted = PackInventoryService::revert_downloaded_pack_with_roots(
        "framegen.sm86",
        "2.6.8",
        &paths,
        &roots,
    )
    .unwrap();
    assert_eq!(reverted, "0.4.3-bugfix2");

    let after = PackInventoryService::inspect_with_roots("2.6.8", &paths, &roots);
    let fg_after = after
        .packs
        .iter()
        .find(|item| item.id == "framegen.sm86")
        .unwrap();
    assert_eq!(fg_after.active_version.as_deref(), Some("0.4.3-bugfix2"));
    assert_eq!(fg_after.source, "bundled");
    assert!(!fg_after.can_revert);
    assert!(bundled.join("framegen.sm86").join("pack.json").is_file());

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn refuses_revert_for_unknown_or_unbundled_pack() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-pack-inv-err-{nanos}"));
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let invalid = PackInventoryService::revert_downloaded_pack_with_roots(
        "../escape",
        "2.6.8",
        &paths,
        &[paths.packs()],
    )
    .unwrap_err();
    assert!(matches!(
        invalid.code,
        ErrorCode::UnsafePath | ErrorCode::InvalidArgument
    ));

    let missing_baseline = PackInventoryService::revert_downloaded_pack_with_roots(
        "framegen.sm86",
        "2.6.8",
        &paths,
        &[paths.packs()],
    )
    .unwrap_err();
    assert_eq!(missing_baseline.code, ErrorCode::PackNotFound);

    // Bundled-only legacy SM packs never support online update or revert.
    let bundled = root.join("bundled");
    write_pack(
        &bundled.join(LEGACY_SM_RTX30_PACK_ID),
        LEGACY_SM_RTX30_PACK_ID,
        "1.0.0",
        &[("version.dll", b"rtx30")],
    );
    let inv =
        PackInventoryService::inspect_with_roots("2.6.10", &paths, std::slice::from_ref(&bundled));
    let rtx30 = inv
        .packs
        .iter()
        .find(|p| p.id == LEGACY_SM_RTX30_PACK_ID)
        .unwrap();
    assert!(!rtx30.supports_online_update);
    assert!(!rtx30.can_revert);
    assert_eq!(rtx30.source, "bundled");
    let refused = PackInventoryService::revert_downloaded_pack_with_roots(
        LEGACY_SM_RTX30_PACK_ID,
        "2.6.10",
        &paths,
        &[bundled],
    )
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidArgument);

    let _ = std::fs::remove_dir_all(root);
}
