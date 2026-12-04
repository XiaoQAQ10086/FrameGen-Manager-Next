use super::*;
use fgm_infra::hashing::FileHasher;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn deploy_inspect_restore_round_trip() {
    let root = unique_dir("ffi-deploy");
    let pack_dir = root.join("pack");
    let target = root.join("game");
    let data = root.join("data");
    fs::create_dir_all(&pack_dir).unwrap();
    fs::create_dir_all(&target).unwrap();
    fs::write(pack_dir.join("version.dll"), b"runtime").unwrap();
    let hash = FileHasher::sha256_file(&pack_dir.join("version.dll")).unwrap();
    let size = fs::metadata(pack_dir.join("version.dll")).unwrap().len();
    fs::write(
        pack_dir.join("pack.json"),
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "test.pack",
  "version": "1.0.0",
  "displayName": "Test",
  "minAppVersion": "1.0.0",
  "gpuRoutes": ["Any"],
  "files": [{{"source":"version.dll","target":"version.dll","role":"runtime","sha256":"{hash}","size":{size}}}],
  "trust": "bundled"
}}"#
        ),
    )
    .unwrap();

    let deploy_request = json!({
        "packDir": pack_dir,
        "targetDir": target,
        "family": "test.pack",
        "appVersion": "2.4.0",
        "dataDir": data,
    })
    .to_string();
    let deployed = deploy(&deploy_request).unwrap();
    assert_eq!(deployed["ok"], true);
    assert_eq!(deployed["state"], "installed");
    assert_eq!(
        fs::read_to_string(target.join("version.dll")).unwrap(),
        "runtime"
    );

    let inspect_request = json!({
        "packDir": pack_dir,
        "targetDir": target,
        "family": "test.pack",
        "dataDir": data,
    })
    .to_string();
    let inspected = inspect(&inspect_request).unwrap();
    assert_eq!(inspected["state"], "installed");

    let restore_request = json!({
        "targetDir": target,
        "family": "test.pack",
        "dataDir": data,
    })
    .to_string();
    let restored = restore(&restore_request).unwrap();
    assert_eq!(restored["removedFiles"], 1);
    assert!(!target.join("version.dll").exists());

    let _ = fs::remove_dir_all(root);
}

fn frames_option(engine: &str, frames: &str) -> Vec<IniSetting> {
    vec![
        IniSetting {
            section: "FrameGeneration".to_string(),
            key: "Engine".to_string(),
            value: engine.to_string(),
        },
        IniSetting {
            section: "FrameGeneration".to_string(),
            key: "MaxGeneratedFrames".to_string(),
            value: frames.to_string(),
        },
    ]
}

#[test]
fn keeps_6x_for_dlss_and_clamps_xess() {
    let mut dlss = frames_option("DLSS", "5");
    normalise_framegen_options(&mut dlss).unwrap();
    assert_eq!(dlss[1].value, "5");

    let mut xess = frames_option("XeSS", "5");
    normalise_framegen_options(&mut xess).unwrap();
    assert_eq!(xess[1].value, "3");
}

#[test]
fn rejects_values_removed_or_never_supported_upstream() {
    for (section, key, value) in [
        ("DLSSG", "Preset", "Auto"),
        ("SuperResolution", "Mode", "On"),
        ("XeSSFG", "FlowResolution", "Ultra"),
        ("XeSSFG", "UseHudless", "2"),
        ("DLSSG", "Mode", "Fast"),
        ("XeSSFG", "Mode", "Ultra"),
        ("RayReconstruction", "Mode", "INT8"),
        ("FrameGeneration", "Engine", "FSR"),
    ] {
        let mut ini = vec![IniSetting {
            section: section.to_string(),
            key: key.to_string(),
            value: value.to_string(),
        }];
        let error = normalise_framegen_options(&mut ini).unwrap_err();
        assert_eq!(
            error.code,
            ErrorCode::InvalidArgument,
            "{section}.{key}={value}"
        );
    }
}

#[test]
fn accepts_5x_for_dlss_and_clamps_to_4x_for_xess() {
    let mut dlss_ini = frames_option("DLSS", "4");
    normalise_framegen_options(&mut dlss_ini).unwrap();
    assert_eq!(dlss_ini[1].value, "4");

    let mut xess_ini = frames_option("XeSS", "4");
    normalise_framegen_options(&mut xess_ini).unwrap();
    assert_eq!(xess_ini[1].value, "3");
}

#[test]
fn accepts_043_tier_and_ray_reconstruction_options() {
    let mut ini = vec![
        IniSetting {
            section: "DLSSG".to_string(),
            key: "Mode".to_string(),
            value: "Performance".to_string(),
        },
        IniSetting {
            section: "XeSSFG".to_string(),
            key: "Mode".to_string(),
            value: "Performance".to_string(),
        },
        IniSetting {
            section: "SuperResolution".to_string(),
            key: "Mode".to_string(),
            value: "Auto-PERF".to_string(),
        },
        IniSetting {
            section: "RayReconstruction".to_string(),
            key: "Mode".to_string(),
            value: "Mixed".to_string(),
        },
    ];
    normalise_framegen_options(&mut ini).unwrap();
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
