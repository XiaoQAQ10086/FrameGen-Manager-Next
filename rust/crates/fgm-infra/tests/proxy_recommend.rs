use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_infra::deployment::{
    GameImportProfile, ProxyEntry, ProxyOwner, recommend_anr_proxy, recommend_framegen_proxy,
    recommend_frayxel_proxy, recommend_sm_proxy_for_entries,
};

#[test]
fn inspects_one_hop_local_sibling_dlls_and_ignores_existing_proxy_dlls() {
    let dir = unique_dir("proxy-1hop");
    let exe = dir.join("Game.exe");
    // Main EXE eagerly imports GameCore.dll and only delay-loads dbghelp.dll.
    fs::write(&exe, build_pe(&["GameCore.dll"], &["dbghelp.dll"])).unwrap();
    // GameCore.dll eagerly imports winmm.dll.
    fs::write(dir.join("GameCore.dll"), build_pe(&["winmm.dll"], &[])).unwrap();
    // An unrelated third-party dxgi.dll in the folder imports version.dll; it must
    // NOT be scanned as a local engine sibling and must NOT cause version.dll to win.
    fs::write(dir.join("dxgi.dll"), build_pe(&["version.dll"], &[])).unwrap();

    let profile = GameImportProfile::inspect(&dir, Some(&exe));
    assert!(profile.eager.contains("winmm.dll"));
    assert!(profile.delayed.contains("dbghelp.dll"));
    assert!(!profile.eager.contains("version.dll"));

    let occupied = vec![ProxyEntry {
        module: "dxgi.dll".to_string(),
        owner: ProxyOwner::Other,
        owned_by_framegen: false,
        is_reshade: false,
    }];

    assert_eq!(
        recommend_framegen_proxy(&dir, Some(&exe), &occupied, false)
            .recommended_proxy
            .as_deref(),
        Some("winmm.dll")
    );
    assert_eq!(
        recommend_frayxel_proxy(&dir, Some(&exe), &occupied).as_deref(),
        Some("winmm.dll")
    );
    assert_eq!(
        recommend_sm_proxy_for_entries(&dir, Some(&exe), &occupied, false).as_deref(),
        Some("winmm.dll")
    );
    assert_eq!(
        recommend_anr_proxy(&dir, Some(&exe), &occupied).as_deref(),
        Some("winmm.dll")
    );

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn d3d12_exe_auto_picks_dxgi_for_frayxel_and_anr_then_falls_back_when_occupied() {
    let dir = unique_dir("proxy-d3d12");
    let exe = dir.join("GameDX12.exe");
    fs::write(&exe, build_pe(&["d3d12.dll", "version.dll"], &[])).unwrap();

    assert_eq!(
        recommend_frayxel_proxy(&dir, Some(&exe), &[]).as_deref(),
        Some("dxgi.dll")
    );
    assert_eq!(
        recommend_anr_proxy(&dir, Some(&exe), &[]).as_deref(),
        Some("dxgi.dll")
    );

    let reshade_on_dxgi = vec![ProxyEntry {
        module: "dxgi.dll".to_string(),
        owner: ProxyOwner::Dlss5,
        owned_by_framegen: false,
        is_reshade: true,
    }];
    assert_eq!(
        recommend_frayxel_proxy(&dir, Some(&exe), &reshade_on_dxgi).as_deref(),
        Some("version.dll")
    );
    assert_eq!(
        recommend_anr_proxy(&dir, Some(&exe), &reshade_on_dxgi).as_deref(),
        Some("version.dll")
    );

    let _ = fs::remove_dir_all(dir);
}

fn build_pe(eager: &[&str], delayed: &[&str]) -> Vec<u8> {
    let mut bytes = vec![0_u8; 0x1000];
    bytes[0..2].copy_from_slice(b"MZ");
    put_u32(&mut bytes, 0x3c, 0x40);
    bytes[0x40..0x44].copy_from_slice(b"PE\0\0");

    put_u16(&mut bytes, 0x44, 0x8664); // AMD64
    put_u16(&mut bytes, 0x46, 1);
    put_u16(&mut bytes, 0x54, 0xf0);
    put_u16(&mut bytes, 0x58, 0x20b); // PE32+

    let directory_offset = 0x58 + 112;
    let section_offset = 0x58 + 0xf0;
    bytes[section_offset..section_offset + 8].copy_from_slice(b".idata\0\0");
    put_u32(&mut bytes, section_offset + 8, 0xc00);
    put_u32(&mut bytes, section_offset + 12, 0x1000);
    put_u32(&mut bytes, section_offset + 16, 0xc00);
    put_u32(&mut bytes, section_offset + 20, 0x200);

    let mut string_cursor = 0x800_usize;

    if !eager.is_empty() {
        let table_raw = 0x200_usize;
        put_u32(&mut bytes, directory_offset + 8, 0x1000);
        put_u32(
            &mut bytes,
            directory_offset + 12,
            ((eager.len() + 1) * 20) as u32,
        );
        for (idx, name) in eager.iter().enumerate() {
            let rva = 0x1000 + (string_cursor - 0x200) as u32;
            bytes[string_cursor..string_cursor + name.len()].copy_from_slice(name.as_bytes());
            string_cursor += name.len() + 1;
            put_u32(&mut bytes, table_raw + idx * 20 + 12, rva);
        }
    }

    if !delayed.is_empty() {
        let table_raw = 0x500_usize;
        put_u32(
            &mut bytes,
            directory_offset + 13 * 8,
            0x1000 + (table_raw - 0x200) as u32,
        );
        put_u32(
            &mut bytes,
            directory_offset + 13 * 8 + 4,
            ((delayed.len() + 1) * 32) as u32,
        );
        for (idx, name) in delayed.iter().enumerate() {
            let rva = 0x1000 + (string_cursor - 0x200) as u32;
            bytes[string_cursor..string_cursor + name.len()].copy_from_slice(name.as_bytes());
            string_cursor += name.len() + 1;
            put_u32(&mut bytes, table_raw + idx * 32 + 4, rva);
        }
    }

    bytes
}

fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn unique_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("fgm-{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    path
}
