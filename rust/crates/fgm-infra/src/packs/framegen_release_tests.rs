use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::ErrorCode;

use crate::hashing::FileHasher;
use crate::paths::AppPaths;

use super::framegen_github::ResolvedFramegenRelease;
use super::framegen_release::{FRAMEGEN_PACK_ID, FramegenReleaseService};

fn make_pe64(tag: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; 0x120];
    buf[0] = b'M';
    buf[1] = b'Z';
    buf[0x3C] = 0x80;
    buf[0x80..0x84].copy_from_slice(b"PE\0\0");
    buf[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
    buf[0x100..0x100 + tag.len()].copy_from_slice(tag);
    buf
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let name_bytes = name.as_bytes();
        let len = data.len() as u32;
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(&out).unwrap();
}

#[test]
fn stages_valid_upstream_zip_and_rejects_broken_layout() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-fg-release-{nanos}"));
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let zip_ok = root.join("dlssg-release-0.4.4-x64.zip");
    let proxy = make_pe64(b"proxy");
    let backend = make_pe64(b"backend");
    let sr = make_pe64(b"sr-new");
    let ini = b"[General]\r\nEnabled=1\r\n";
    write_stored_zip(
        &zip_ok,
        &[
            ("dlssg/version.dll", &proxy),
            ("dlssg/alternatives/dxgi.dll", &proxy),
            ("dlssg/dlssg_sm86/backend/sm86_backend.dll", &backend),
            ("dlssg/dlssg_sm86/sr/nvngx_dlss.dll", &sr),
            ("dlssg/dlssg_sm86.ini", ini),
        ],
    );

    let resolved = ResolvedFramegenRelease {
        release_title: "v0.4.4".to_string(),
        version: "0.4.4".to_string(),
        notes: "test".to_string(),
        archive_url: format!(
            "file:///{}",
            zip_ok.display().to_string().replace('\\', "/")
        ),
        archive_size: std::fs::metadata(&zip_ok).unwrap().len(),
        archive_sha256: Some(FileHasher::sha256_file(&zip_ok).unwrap()),
    };
    let cancel = AtomicBool::new(false);
    let report = FramegenReleaseService::install_resolved(
        &resolved,
        "2.6.13",
        &paths,
        Some(&[]),
        &cancel,
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(report.id, FRAMEGEN_PACK_ID);
    assert_eq!(report.version, "v0.4.4");
    assert!(
        paths
            .packs()
            .join("framegen.sm86/0.4.4/pack.json")
            .is_file()
    );

    let zip_bad = root.join("broken.zip");
    write_stored_zip(
        &zip_bad,
        &[("version.dll", &proxy), ("dlssg_sm86.ini", ini)],
    );
    let bad_resolved = ResolvedFramegenRelease {
        archive_url: format!(
            "file:///{}",
            zip_bad.display().to_string().replace('\\', "/")
        ),
        archive_size: std::fs::metadata(&zip_bad).unwrap().len(),
        archive_sha256: None,
        version: "0.4.5".to_string(),
        ..resolved
    };
    let err = FramegenReleaseService::install_resolved(
        &bad_resolved,
        "2.6.13",
        &paths,
        Some(&[]),
        &cancel,
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::PackInvalid);
    assert!(
        err.context
            .iter()
            .any(|(k, v)| k == "layoutChanged" && v == "true")
    );

    let _ = std::fs::remove_dir_all(&root);
}
