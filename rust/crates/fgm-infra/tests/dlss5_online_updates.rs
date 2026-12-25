use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::ErrorCode;
use fgm_domain::library::GraphicsApi;
use fgm_domain::pack::PackTrust;
use fgm_infra::dlss5::{Dlss5ModelStore, Dlss5Service};
use fgm_infra::hashing::sha256_hex;
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::{
    DLSS5_GITC_ID, DLSS5_PACK_ID, DLSS5_RESHADE_ID, Dlss5ReleaseService, PackInventoryService,
    PackLocator, RESHADE_DLL_32_REL, RESHADE_DLL_64_REL,
};
use fgm_infra::paths::AppPaths;

fn unique_root(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fgm-dlss5-online-{name}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn file_url(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    if normalized.starts_with('/') {
        format!("file://{normalized}")
    } else {
        format!("file:///{normalized}")
    }
}

fn fake_pe(machine: u16, tag: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; 256];
    bytes[0] = b'M';
    bytes[1] = b'Z';
    bytes[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    bytes[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
    bytes.extend_from_slice(tag);
    bytes
}

fn build_stored_zip(entries: &[(&str, &[u8])], prefix_len: usize) -> Vec<u8> {
    let mut data = vec![0u8; prefix_len];
    let mut central = Vec::new();
    for (name, content) in entries {
        let mut crc = flate2::Crc::new();
        crc.update(content);
        let crc_val = crc.sum();
        let local_offset = (data.len() - prefix_len) as u32;
        data.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        data.extend_from_slice(&20u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&crc_val.to_le_bytes());
        data.extend_from_slice(&(content.len() as u32).to_le_bytes());
        data.extend_from_slice(&(content.len() as u32).to_le_bytes());
        data.extend_from_slice(&(name.len() as u16).to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(name.as_bytes());
        data.extend_from_slice(content);

        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc_val.to_le_bytes());
        central.extend_from_slice(&(content.len() as u32).to_le_bytes());
        central.extend_from_slice(&(content.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = (data.len() - prefix_len) as u32;
    let central_size = central.len() as u32;
    data.extend_from_slice(&central);
    data.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    data.extend_from_slice(&central_size.to_le_bytes());
    data.extend_from_slice(&central_offset.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

fn write_bundled_dlss5_pack(dir: &Path, reshade64: &[u8], reshade32: &[u8]) {
    fs::create_dir_all(dir).unwrap();
    let setup_bytes = build_stored_zip(
        &[("ReShade64.dll", reshade64), ("ReShade32.dll", reshade32)],
        512,
    );
    let setup_name = "ReShade_Setup_6.8.0_Addon.exe";
    fs::write(dir.join(setup_name), &setup_bytes).unwrap();
    let setup_sha = sha256_hex(&setup_bytes);

    let files: Vec<(&str, &str, &str, Vec<u8>)> = vec![
        (
            "Addons/gitc-uplift.addon64",
            "gitc-uplift.addon64",
            "addon",
            fake_pe(0x8664, b"gitc64-v2.1.0"),
        ),
        (
            "Addons/gitc-uplift.addon32",
            "gitc-uplift.addon32",
            "addon",
            fake_pe(0x014C, b"gitc32-v2.1.0"),
        ),
        (
            "Addons/gitc-uplift-helper64.exe",
            "gitc-uplift-helper64.exe",
            "other",
            fake_pe(0x8664, b"helper64-v2.1.0"),
        ),
        (
            "Shaders/Uplift.fx",
            "reshade-shaders/Shaders/GITC-Uplift/Uplift.fx",
            "shader",
            b"// uplift v2.1.0".to_vec(),
        ),
        (
            "Shaders/UpliftMask.fx",
            "reshade-shaders/Shaders/GITC-Uplift/UpliftMask.fx",
            "shader",
            b"// mask v2.1.0".to_vec(),
        ),
        (
            "effects/Shaders/ReShade.fxh",
            "reshade-shaders/Shaders/ReShade.fxh",
            "shader",
            b"// shared shader".to_vec(),
        ),
    ];

    let mut json_files = Vec::new();
    for (src, tgt, role, bytes) in &files {
        let p = dir.join(src);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        json_files.push(serde_json::json!({
            "source": src,
            "target": tgt,
            "role": role,
            "required": true,
            "proxySlot": false,
            "sha256": sha256_hex(bytes),
            "size": bytes.len(),
        }));
    }

    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "id": DLSS5_PACK_ID,
        "version": "7.0.0",
        "displayName": "DLSS5 ReShade 6.8.0 + GITC Uplift 2.1.0",
        "minAppVersion": "2.0.0",
        "gpuRoutes": ["Sm86", "Sm75"],
        "ownedDirectories": ["GITC-Uplift"],
        "files": json_files,
        "steps": [
            { "type": "copyFiles" },
            {
                "type": "runInstaller",
                "arguments": {
                    "source": setup_name,
                    "sha256": setup_sha,
                    "arguments": "--headless --api {api}"
                }
            }
        ],
        "trust": "bundled"
    });
    fs::write(
        dir.join("pack.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn reshade_only_update_reuses_gitc_and_shaders_and_deploys_new_pure_dll() {
    let root = unique_root("reshade-only");
    let bundled = root.join("bundled");
    let remote = root.join("remote");
    let game_dir = root.join("game");
    fs::create_dir_all(&remote).unwrap();
    fs::create_dir_all(&game_dir).unwrap();

    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let model_src = root.join("nvngx_dlssnr.dll");
    let mut model_bytes = fake_pe(0x8664, b"mock-render-model");
    model_bytes.resize(2048, 0);
    fs::write(&model_src, &model_bytes).unwrap();
    Dlss5ModelStore::import(&paths, &model_src).unwrap();

    let game_exe = game_dir.join("Game.exe");
    fs::write(&game_exe, fake_pe(0x8664, b"game64")).unwrap();

    let r68_64 = fake_pe(0x8664, b"reshade-6.8.0-x64");
    let r68_32 = fake_pe(0x014C, b"reshade-6.8.0-x86");
    let r69_64 = fake_pe(0x8664, b"reshade-6.9.0-x64");
    let r69_32 = fake_pe(0x014C, b"reshade-6.9.0-x86");

    let bundled_pack = bundled.join(DLSS5_PACK_ID);
    write_bundled_dlss5_pack(&bundled_pack, &r68_64, &r68_32);

    // 1. Deploy bundled 6.8.0 + 2.1.0 to game directory and customize ReShade.ini.
    Dlss5Service::install(
        &bundled_pack,
        &game_exe,
        &game_dir,
        GraphicsApi::Dx12,
        "2.6.9",
        &paths,
        &AtomicBool::new(false),
        None,
        None,
    )
    .unwrap();
    assert_eq!(fs::read(game_dir.join("dxgi.dll")).unwrap(), r68_64);
    let ini_path = game_dir.join("ReShade.ini");
    let mut ini_text = fs::read_to_string(&ini_path).unwrap();
    ini_text.push_str("\r\n[Uplift]\r\nStartEnabled=1\r\n");
    fs::write(&ini_path, &ini_text).unwrap();

    // 2. Publish ReShade 6.9.0 upstream HTML + unchanged GITC 2.1.0 JSON.
    let setup69 = remote.join("ReShade_Setup_6.9.0_Addon.exe");
    fs::write(
        &setup69,
        build_stored_zip(
            &[("ReShade64.dll", &r69_64), ("ReShade32.dll", &r69_32)],
            512,
        ),
    )
    .unwrap();
    let reshade_html = remote.join("reshade.html");
    fs::write(
        &reshade_html,
        format!(
            r#"<a href="{}">Download 6.9.0 Addon</a>"#,
            file_url(&setup69)
        ),
    )
    .unwrap();
    let gitc_json = remote.join("gitc.json");
    fs::write(
        &gitc_json,
        r#"[{"tag_name":"v2.1.0","draft":false,"prerelease":false,"assets":[]}]"#,
    )
    .unwrap();

    let roots = vec![bundled.clone(), paths.packs()];
    let r_url = file_url(&reshade_html);
    let g_url = file_url(&gitc_json);

    let candidates = Dlss5ReleaseService::check_components_with_options(
        "2.6.9",
        &paths,
        Some(&roots),
        Some(&r_url),
        Some(&g_url),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(candidates.len(), 1);
    let candidate = &candidates[0];
    assert_eq!(candidate.id, DLSS5_RESHADE_ID);
    assert_eq!(candidate.current_version, "6.8.0");
    assert_eq!(candidate.new_version, "6.9.0");
    assert_eq!(candidate.download_files, 1);

    let installed = Dlss5ReleaseService::install_component_with_options(
        DLSS5_RESHADE_ID,
        "2.6.9",
        &paths,
        Some(&roots),
        Some(&r_url),
        Some(&g_url),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(installed.id, DLSS5_RESHADE_ID);
    assert_eq!(installed.version, "6.9.0");
    assert_eq!(installed.downloaded_files, 1);
    assert_eq!(installed.reused_files, 6);

    let active_dir = PackLocator::find_in_for_app(&roots, DLSS5_PACK_ID, "2.6.9").unwrap();
    let active_pack = PackJson::load(&active_dir.join("pack.json")).unwrap();
    assert_eq!(active_pack.trust, PackTrust::Verified);
    assert_eq!(active_pack.version, "7.60900.20100");
    assert!(
        active_pack
            .steps
            .iter()
            .flatten()
            .all(|s| !s.kind.eq_ignore_ascii_case("runInstaller"))
    );
    assert!(active_dir.join(RESHADE_DLL_64_REL).is_file());
    assert!(active_dir.join(RESHADE_DLL_32_REL).is_file());

    // Inventory splits DLSS5 into independent ReShade (downloaded 6.9.0) and
    // GITC Uplift (still bundled 2.1.0) cards.
    let inv = PackInventoryService::inspect_with_roots("2.6.9", &paths, &roots);
    let reshade_inv = inv.packs.iter().find(|p| p.id == DLSS5_RESHADE_ID).unwrap();
    let gitc_inv = inv.packs.iter().find(|p| p.id == DLSS5_GITC_ID).unwrap();
    assert!(reshade_inv.supports_online_update);
    assert!(reshade_inv.can_revert);
    assert_eq!(reshade_inv.source, "downloaded");
    assert_eq!(reshade_inv.active_version.as_deref(), Some("6.9.0"));
    assert_eq!(reshade_inv.bundled_version.as_deref(), Some("6.8.0"));
    assert!(gitc_inv.supports_online_update);
    assert!(!gitc_inv.can_revert);
    assert_eq!(gitc_inv.source, "bundled");
    assert_eq!(gitc_inv.active_version.as_deref(), Some("2.1.0"));
    assert_eq!(gitc_inv.file_count, 5);

    // 3. Clear old deployment (like assets.reconcile does) and redeploy 6.9.0.
    // Managed old 6.8.0 proxy is removed cleanly while user ReShade.ini survives.
    let cleared = Dlss5Service::clear_for_update(&game_dir, &paths).unwrap();
    assert!(cleared.conflicts.is_empty());
    assert!(!game_dir.join("gitc-uplift.addon64").exists());
    assert!(!game_dir.join("dxgi.dll").exists());
    assert!(ini_path.is_file());

    Dlss5Service::install(
        &active_dir,
        &game_exe,
        &game_dir,
        GraphicsApi::Dx12,
        "2.6.9",
        &paths,
        &AtomicBool::new(false),
        None,
        None,
    )
    .unwrap();
    assert_eq!(fs::read(game_dir.join("dxgi.dll")).unwrap(), r69_64);
    assert!(
        fs::read_to_string(&ini_path)
            .unwrap()
            .contains("StartEnabled=1")
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn upgrade_from_bundled_680_to_690_clears_old_proxy_and_protects_modified_proxy() {
    let root = unique_root("upgrade-680-to-690");
    let bundled_old = root.join("bundled-old");
    let bundled_new = root.join("bundled-new");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let model_src = root.join("nvngx_dlssnr.dll");
    let mut model_bytes = fake_pe(0x8664, b"mock-render-model");
    model_bytes.resize(2048, 0);
    fs::write(&model_src, &model_bytes).unwrap();
    Dlss5ModelStore::import(&paths, &model_src).unwrap();

    let r68_64 = fake_pe(0x8664, b"reshade-6.8.0-x64");
    let r68_32 = fake_pe(0x014C, b"reshade-6.8.0-x86");
    let r69_64 = fake_pe(0x8664, b"reshade-6.9.0-x64");
    let r69_32 = fake_pe(0x014C, b"reshade-6.9.0-x86");
    let old_pack_dir = bundled_old.join(DLSS5_PACK_ID);
    write_bundled_dlss5_pack(&old_pack_dir, &r68_64, &r68_32);

    // Build a bundled 6.9.0 + 2.1.0 pack with version 7.60900.20100.
    let new_pack_dir = bundled_new.join(DLSS5_PACK_ID);
    write_bundled_dlss5_pack(&new_pack_dir, &r69_64, &r69_32);
    let new_pack_json = fs::read_to_string(new_pack_dir.join("pack.json"))
        .unwrap()
        .replace("\"version\": \"7.0.0\"", "\"version\": \"7.60900.20100\"")
        .replace(
            "DLSS5 ReShade 6.8.0 + GITC Uplift 2.1.0",
            "DLSS5 ReShade 6.9.0 + GITC Uplift 2.1.0",
        );
    fs::write(new_pack_dir.join("pack.json"), new_pack_json).unwrap();

    // Game A: unmodified 6.8.0 deployment with custom ReShade.ini.
    let game_a = root.join("game-a");
    let exe_a = game_a.join("GameA.exe");
    fs::create_dir_all(&game_a).unwrap();
    fs::write(&exe_a, fake_pe(0x8664, b"game-a")).unwrap();
    Dlss5Service::install(
        &old_pack_dir,
        &exe_a,
        &game_a,
        GraphicsApi::Dx12,
        "2.6.9",
        &paths,
        &AtomicBool::new(false),
        None,
        None,
    )
    .unwrap();
    let ini_a = game_a.join("ReShade.ini");
    let mut ini_text = fs::read_to_string(&ini_a).unwrap();
    ini_text.push_str("\r\n[Uplift]\r\nStartEnabled=1\r\n");
    fs::write(&ini_a, &ini_text).unwrap();

    // Game B: user manually replaced dxgi.dll after 6.8.0 deployment.
    let game_b = root.join("game-b");
    let exe_b = game_b.join("GameB.exe");
    fs::create_dir_all(&game_b).unwrap();
    fs::write(&exe_b, fake_pe(0x8664, b"game-b")).unwrap();
    Dlss5Service::install(
        &old_pack_dir,
        &exe_b,
        &game_b,
        GraphicsApi::Dx12,
        "2.6.9",
        &paths,
        &AtomicBool::new(false),
        None,
        None,
    )
    .unwrap();
    fs::write(game_b.join("dxgi.dll"), b"user-custom-dxgi").unwrap();

    // Game A clears cleanly: old 6.8.0 proxy + GITC removed, ReShade.ini preserved.
    let report_a = Dlss5Service::clear_for_update(&game_a, &paths).unwrap();
    assert!(report_a.conflicts.is_empty());
    assert!(!game_a.join("dxgi.dll").exists());
    assert!(!game_a.join("gitc-uplift.addon64").exists());
    assert!(ini_a.is_file());

    // Redeploying Game A with bundled 6.9.0 succeeds and preserves custom ReShade.ini.
    Dlss5Service::install(
        &new_pack_dir,
        &exe_a,
        &game_a,
        GraphicsApi::Dx12,
        "2.6.10",
        &paths,
        &AtomicBool::new(false),
        None,
        None,
    )
    .unwrap();
    assert_eq!(fs::read(game_a.join("dxgi.dll")).unwrap(), r69_64);
    assert!(
        fs::read_to_string(&ini_a)
            .unwrap()
            .contains("StartEnabled=1")
    );

    // Game B protects user's modified dxgi.dll and reports a conflict.
    let report_b = Dlss5Service::clear_for_update(&game_b, &paths).unwrap();
    assert_eq!(report_b.conflicts, vec!["dxgi.dll".to_string()]);
    assert_eq!(
        fs::read(game_b.join("dxgi.dll")).unwrap(),
        b"user-custom-dxgi"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gitc_only_update_verifies_checksums_and_rejects_broken_layout() {
    let root = unique_root("gitc-only");
    let bundled = root.join("bundled");
    let remote = root.join("remote");
    fs::create_dir_all(&remote).unwrap();

    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let r68_64 = fake_pe(0x8664, b"reshade-6.8.0-x64");
    let r68_32 = fake_pe(0x014C, b"reshade-6.8.0-x86");
    write_bundled_dlss5_pack(&bundled.join(DLSS5_PACK_ID), &r68_64, &r68_32);

    // Unchanged ReShade 6.8.0 HTML.
    let reshade_html = remote.join("reshade.html");
    fs::write(
        &reshade_html,
        r#"<a href="downloads/ReShade_Setup_6.8.0_Addon.exe">6.8.0</a>"#,
    )
    .unwrap();

    // Build valid GITC Uplift 2.2.0 zip + SHA256SUMS.txt.
    let a64 = fake_pe(0x8664, b"gitc64-v2.2.0");
    let a32 = fake_pe(0x014C, b"gitc32-v2.2.0");
    let helper = fake_pe(0x8664, b"helper64-v2.2.0");
    let fx1 = b"// uplift v2.2.0";
    let fx2 = b"// mask v2.2.0";
    let gitc_zip_bytes = build_stored_zip(
        &[
            ("Addons/gitc-uplift.addon64", &a64),
            ("Addons/gitc-uplift.addon32", &a32),
            ("Addons/gitc-uplift-helper64.exe", &helper),
            ("Shaders/Uplift.fx", fx1),
            ("Shaders/UpliftMask.fx", fx2),
        ],
        0,
    );
    let zip_path = remote.join("GITC-Uplift-2.2.0.zip");
    fs::write(&zip_path, &gitc_zip_bytes).unwrap();
    let sums_path = remote.join("SHA256SUMS.txt");
    let sums = format!(
        "{} *Addons/gitc-uplift.addon64\n{} *Addons/gitc-uplift.addon32\n{} *Addons/gitc-uplift-helper64.exe\n{} *Shaders/Uplift.fx\n{} *Shaders/UpliftMask.fx\n{} *GITC-Uplift-2.2.0.zip\n",
        sha256_hex(&a64),
        sha256_hex(&a32),
        sha256_hex(&helper),
        sha256_hex(fx1),
        sha256_hex(fx2),
        sha256_hex(&gitc_zip_bytes),
    );
    fs::write(&sums_path, sums).unwrap();

    let gitc_json = remote.join("gitc.json");
    fs::write(
        &gitc_json,
        serde_json::to_vec(&serde_json::json!([{
            "tag_name": "v2.2.0",
            "draft": false,
            "prerelease": false,
            "assets": [
                { "name": "GITC-Uplift-2.2.0.zip", "size": gitc_zip_bytes.len(), "browser_download_url": file_url(&zip_path) },
                { "name": "SHA256SUMS.txt", "size": 100, "browser_download_url": file_url(&sums_path) }
            ]
        }]))
        .unwrap(),
    )
    .unwrap();

    let roots = vec![bundled.clone(), paths.packs()];
    let report = Dlss5ReleaseService::install_component_with_options(
        DLSS5_GITC_ID,
        "2.6.9",
        &paths,
        Some(&roots),
        Some(&file_url(&reshade_html)),
        Some(&file_url(&gitc_json)),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(report.id, DLSS5_GITC_ID);
    assert_eq!(report.version, "2.2.0");
    assert_eq!(report.downloaded_files, 1);
    assert_eq!(report.reused_files, 3); // 1 shared shader + 2 local ReShade DLLs

    // Now simulate a broken upstream 2.3.0 zip missing required addon64.
    let broken_zip = remote.join("GITC-Uplift-2.3.0.zip");
    fs::write(
        &broken_zip,
        build_stored_zip(&[("Shaders/Uplift.fx", fx1)], 0),
    )
    .unwrap();
    let broken_json = remote.join("gitc-broken.json");
    fs::write(
        &broken_json,
        serde_json::to_vec(&serde_json::json!([{
            "tag_name": "v2.3.0",
            "draft": false,
            "prerelease": false,
            "assets": [
                { "name": "GITC-Uplift-2.3.0.zip", "size": 100, "browser_download_url": file_url(&broken_zip) }
            ]
        }]))
        .unwrap(),
    )
    .unwrap();

    let err = Dlss5ReleaseService::install_component_with_options(
        DLSS5_GITC_ID,
        "2.6.9",
        &paths,
        Some(&roots),
        Some(&file_url(&reshade_html)),
        Some(&file_url(&broken_json)),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::PackInvalid);
    assert!(
        err.context
            .iter()
            .any(|(k, v)| k == "layoutChanged" && v == "true")
    );
    // Previous working 2.2.0 pack remains active and intact.
    let active = PackLocator::find_in_for_app(&roots, DLSS5_PACK_ID, "2.6.9").unwrap();
    assert_eq!(
        Dlss5ReleaseService::local_version_label(&active, ""),
        "ReShade 6.8.0 + GITC 2.2.0"
    );

    // Reverting GITC back to bundled baseline cleans up the downloaded override.
    let reverted = PackInventoryService::revert_downloaded_pack_with_roots(
        DLSS5_GITC_ID,
        "2.6.9",
        &paths,
        &roots,
    )
    .unwrap();
    assert_eq!(reverted, "2.1.0");
    assert!(!paths.packs().join(DLSS5_PACK_ID).exists());

    let _ = fs::remove_dir_all(&root);
}
