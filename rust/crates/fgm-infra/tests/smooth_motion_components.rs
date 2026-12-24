use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::ErrorCode;
use fgm_domain::gpu::GpuRoute;
use fgm_infra::deployment::{DeploymentEngine, DeploymentFile};
use fgm_infra::hashing::FileHasher;
use fgm_infra::paths::AppPaths;
use fgm_infra::smooth_motion::{
    LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID, SmoothMotionComponents, SmoothMotionConfig,
    SmoothMotionDeployOptions, recommend_sm_proxy,
};

#[test]
fn maps_every_nvidia_route_to_a_pack() {
    assert_eq!(
        SmoothMotionComponents::pack_id(GpuRoute::Sm86),
        LEGACY_SM_RTX30_PACK_ID
    );
    assert_eq!(
        SmoothMotionComponents::pack_id(GpuRoute::Sm75),
        LEGACY_SM_RTX20_PACK_ID
    );
    assert_eq!(
        SmoothMotionComponents::pack_id(GpuRoute::NotNeeded),
        LEGACY_SM_RTX30_PACK_ID
    );
    assert_eq!(
        SmoothMotionComponents::pack_id(GpuRoute::Pascal),
        LEGACY_SM_RTX30_PACK_ID
    );
}

#[test]
fn deploys_and_restores_components() {
    let fixture = Fixture::new("sm-components");
    let paths = fixture.paths();

    let report =
        SmoothMotionComponents::deploy_from(&fixture.pack, &fixture.target, None, "2.3.4", &paths)
            .unwrap();
    assert_eq!(report.files_written, 1);
    assert_eq!(
        fs::read_to_string(fixture.target.join("version.dll")).unwrap(),
        "runtime"
    );

    SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
    assert!(!fixture.target.join("version.dll").exists());
}

#[test]
fn refuses_when_frame_generation_is_installed() {
    let fixture = Fixture::new("sm-conflict");
    let paths = fixture.paths();
    fixture.install_framegen(&paths);

    let error =
        SmoothMotionComponents::deploy_from(&fixture.pack, &fixture.target, None, "2.3.4", &paths)
            .unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
}

#[test]
fn allows_smooth_motion_once_frame_generation_is_restored() {
    let fixture = Fixture::new("sm-after-restore");
    let paths = fixture.paths();
    fixture.install_framegen(&paths);
    DeploymentEngine::restore(
        "framegen.sm86",
        &fixture.target,
        &paths.backups(),
        &paths.state().join("locks"),
    )
    .unwrap();

    let report =
        SmoothMotionComponents::deploy_from(&fixture.pack, &fixture.target, None, "2.3.4", &paths)
            .unwrap();

    assert_eq!(report.files_written, 1);
    SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
}

#[test]
fn removes_orphaned_components_that_match_the_pack() {
    let fixture = Fixture::new("sm-orphaned");
    fs::write(fixture.target.join("version.dll"), b"runtime").unwrap();

    let removed =
        SmoothMotionComponents::restore_orphaned_from(&fixture.pack, &fixture.target).unwrap();

    assert_eq!(removed, 1);
    assert!(!fixture.target.join("version.dll").exists());
}

#[test]
fn keeps_a_component_the_user_replaced() {
    let fixture = Fixture::new("sm-orphaned-modified");
    fs::write(fixture.target.join("version.dll"), b"not ours").unwrap();

    let removed =
        SmoothMotionComponents::restore_orphaned_from(&fixture.pack, &fixture.target).unwrap();

    assert_eq!(removed, 0);
    assert!(fixture.target.join("version.dll").exists());
}

#[test]
fn chains_existing_third_party_proxy_and_restores_original_name() {
    let fixture = Fixture::new("sm-chain-proxy");
    let paths = fixture.paths();
    fs::write(fixture.target.join("version.dll"), b"third-party-mod").unwrap();

    // Without opt-in chaining, deployment refuses with Conflict.
    let err = SmoothMotionComponents::deploy_from_with_options(
        &fixture.pack,
        &fixture.target,
        None,
        &SmoothMotionDeployOptions::default(),
        "2.6.7",
        &paths,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Conflict);

    // With chain_existing=true, third-party DLL becomes version-original.dll.
    let opts = SmoothMotionDeployOptions {
        proxy_slot: Some("version.dll".to_string()),
        chain_existing: true,
        ini: Vec::new(),
        config: None,
    };
    SmoothMotionComponents::deploy_from_with_options(
        &fixture.pack,
        &fixture.target,
        None,
        &opts,
        "2.6.7",
        &paths,
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(fixture.target.join("version-original.dll")).unwrap(),
        "third-party-mod"
    );
    assert_eq!(
        fs::read_to_string(fixture.target.join("version.dll")).unwrap(),
        "runtime"
    );

    // Restoring removes Smooth Motion's version.dll and renames version-original.dll back.
    SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
    assert!(!fixture.target.join("version-original.dll").exists());
    assert_eq!(
        fs::read_to_string(fixture.target.join("version.dll")).unwrap(),
        "third-party-mod"
    );
}

#[test]
fn multi_proxy_ual_deploy_config_update_and_clean_restore() {
    let fixture = Fixture::new_unified("sm-ual-multi");
    let paths = fixture.paths();

    // Occupy version.dll with a third-party DLL (e.g. DLSS5/ReShade).
    fs::write(fixture.target.join("version.dll"), b"third-party-version").unwrap();

    // Recommendation skips occupied version.dll -> picks winmm.dll.
    assert_eq!(
        recommend_sm_proxy(&fixture.target, &paths.backups(), false),
        "winmm.dll"
    );
    fs::write(fixture.target.join("winmm.dll"), b"other-winmm").unwrap();
    assert_eq!(
        recommend_sm_proxy(&fixture.target, &paths.backups(), true),
        "d3d11.dll"
    );
    fs::remove_file(fixture.target.join("winmm.dll")).unwrap();

    let opts = SmoothMotionDeployOptions {
        proxy_slot: Some("winmm.dll".to_string()),
        chain_existing: false,
        ini: Vec::new(),
        config: Some(SmoothMotionConfig {
            source_fps_cap: "72".to_string(),
            toggle_key: "F10".to_string(),
            logging: true,
        }),
    };
    SmoothMotionComponents::deploy_from_with_options(
        &fixture.pack,
        &fixture.target,
        None,
        &opts,
        "2.7.4",
        &paths,
    )
    .unwrap();

    assert_eq!(
        fs::read_to_string(fixture.target.join("version.dll")).unwrap(),
        "third-party-version"
    );
    assert_eq!(
        fs::read_to_string(fixture.target.join("winmm.dll")).unwrap(),
        "ual-loader"
    );
    assert_eq!(
        fs::read_to_string(fixture.target.join("SmoothMotion30.asi")).unwrap(),
        "runtime"
    );
    let ual_ini = fs::read_to_string(fixture.target.join("winmm.ini")).unwrap();
    assert!(ual_ini.contains("LoadExtraPlugins=SmoothMotion30.asi"));
    let sm_ini = fs::read_to_string(fixture.target.join("nvsmooth30.ini")).unwrap();
    assert!(sm_ini.contains("SourceFpsCap=72"));
    assert!(sm_ini.contains("ToggleKey=F10"));
    assert!(sm_ini.contains("Logging=1"));

    // Live config update without reinstalling DLLs.
    let updated = SmoothMotionComponents::update_config(
        GpuRoute::Sm86,
        &fixture.target,
        None,
        &SmoothMotionConfig {
            source_fps_cap: "auto".to_string(),
            toggle_key: "0x7A".to_string(),
            logging: false,
        },
        &paths,
    )
    .unwrap();
    assert_eq!(updated.source_fps_cap, "auto");
    assert_eq!(updated.toggle_key, "0x7A");
    assert!(!updated.logging);
    let sm_ini_after = fs::read_to_string(fixture.target.join("nvsmooth30.ini")).unwrap();
    assert!(sm_ini_after.contains("SourceFpsCap=auto"));
    assert!(sm_ini_after.contains("ToggleKey=0x7A"));
    assert!(sm_ini_after.contains("Logging=0"));

    // Simulate runtime log produced when Logging=1.
    fs::write(fixture.target.join("nvsmooth30.log"), b"log line").unwrap();

    let report = SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
    assert!(report.conflicts.is_empty());
    assert!(!fixture.target.join("winmm.dll").exists());
    assert!(!fixture.target.join("winmm.ini").exists());
    assert!(!fixture.target.join("SmoothMotion30.asi").exists());
    assert!(!fixture.target.join("nvsmooth30.ini").exists());
    assert!(!fixture.target.join("nvsmooth30.log").exists());
    assert_eq!(
        fs::read_to_string(fixture.target.join("version.dll")).unwrap(),
        "third-party-version"
    );
}

#[test]
fn direct_version_deploy_omits_asi_and_loader_ini() {
    let fixture = Fixture::new_unified("sm-direct-version");
    let paths = fixture.paths();

    SmoothMotionComponents::deploy_from(&fixture.pack, &fixture.target, None, "2.7.4", &paths)
        .unwrap();

    assert!(fixture.target.join("version.dll").is_file());
    assert!(fixture.target.join("nvsmooth30.ini").is_file());
    assert!(!fixture.target.join("SmoothMotion30.asi").exists());
    assert!(!fixture.target.join("version.ini").exists());

    let report = SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
    assert!(report.conflicts.is_empty());
    assert!(!fixture.target.join("version.dll").exists());
    assert!(!fixture.target.join("nvsmooth30.ini").exists());
}

#[test]
fn update_config_upgrades_legacy_version_only_install_and_restores_cleanly() {
    let fixture = Fixture::new("sm-legacy-upgrade");
    let paths = fixture.paths();

    // Older Fix 40 install only wrote version.dll (no nvsmooth30.ini).
    SmoothMotionComponents::deploy_from(&fixture.pack, &fixture.target, None, "2.7.3", &paths)
        .unwrap();
    assert!(!fixture.target.join("nvsmooth30.ini").exists());

    SmoothMotionComponents::update_config(
        GpuRoute::Sm86,
        &fixture.target,
        None,
        &SmoothMotionConfig {
            source_fps_cap: "90".to_string(),
            toggle_key: "F9".to_string(),
            logging: true,
        },
        &paths,
    )
    .unwrap();
    assert!(fixture.target.join("nvsmooth30.ini").is_file());
    let ini = fs::read_to_string(fixture.target.join("nvsmooth30.ini")).unwrap();
    assert!(ini.contains("SourceFpsCap=90"));
    assert!(ini.contains("ToggleKey=F9"));
    assert!(ini.contains("Logging=1"));

    let report = SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
    assert!(report.conflicts.is_empty());
    assert!(!fixture.target.join("version.dll").exists());
    assert!(!fixture.target.join("nvsmooth30.ini").exists());
}

#[test]
fn orphan_cleanup_does_not_delete_unrelated_ual_without_asi() {
    let fixture = Fixture::new_unified("sm-orphan-ual-safe");
    fs::write(fixture.target.join("dinput8.dll"), b"ual-loader").unwrap();

    let removed =
        SmoothMotionComponents::restore_orphaned_from(&fixture.pack, &fixture.target).unwrap();
    assert_eq!(removed, 0);
    assert!(fixture.target.join("dinput8.dll").is_file());
}

struct Fixture {
    root: PathBuf,
    pack: PathBuf,
    target: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = unique_dir(name);
        let pack = root.join("pack");
        let target = root.join("game");
        fs::create_dir_all(&pack).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(pack.join("version.dll"), b"runtime").unwrap();
        let hash = FileHasher::sha256_file(&pack.join("version.dll")).unwrap();
        let size = fs::metadata(pack.join("version.dll")).unwrap().len();
        fs::write(
            pack.join("pack.json"),
            format!(
                r#"{{
  "schemaVersion": 1,
  "id": "smooth-motion.rtx30",
  "version": "1.0.0",
  "displayName": "SM Test",
  "minAppVersion": "1.0.0",
  "gpuRoutes": ["Sm86"],
  "files": [{{"source":"version.dll","target":"version.dll","role":"proxy","proxySlot":true,"sha256":"{hash}","size":{size}}}],
  "trust": "bundled"
}}"#
            ),
        )
        .unwrap();
        Self { root, pack, target }
    }

    fn new_unified(name: &str) -> Self {
        let root = unique_dir(name);
        let pack = root.join("pack");
        let target = root.join("game");
        fs::create_dir_all(&pack).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(pack.join("version.dll"), b"runtime").unwrap();
        fs::write(pack.join("ual_x64.dll"), b"ual-loader").unwrap();
        let ini_template = "[SmoothMotion]\r\nEnabled=1\r\nSourceFpsCap=auto\r\nToggleKey=F11\r\nEnableVulkan=1\r\nLogging=0\r\n";
        fs::write(pack.join("nvsmooth30.ini"), ini_template).unwrap();
        let rt_hash = FileHasher::sha256_file(&pack.join("version.dll")).unwrap();
        let rt_size = fs::metadata(pack.join("version.dll")).unwrap().len();
        let ual_hash = FileHasher::sha256_file(&pack.join("ual_x64.dll")).unwrap();
        let ual_size = fs::metadata(pack.join("ual_x64.dll")).unwrap().len();
        let ini_hash = FileHasher::sha256_file(&pack.join("nvsmooth30.ini")).unwrap();
        let ini_size = fs::metadata(pack.join("nvsmooth30.ini")).unwrap().len();
        fs::write(
            pack.join("pack.json"),
            format!(
                r#"{{
  "schemaVersion": 1,
  "id": "smooth-motion.rtx30",
  "version": "3.0.0-fix40",
  "displayName": "SM Unified Test",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "files": [
    {{"source":"version.dll","target":"version.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{rt_hash}","size":{rt_size}}},
    {{"source":"ual_x64.dll","target":"winmm.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{ual_hash}","size":{ual_size}}},
    {{"source":"ual_x64.dll","target":"dinput8.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{ual_hash}","size":{ual_size}}},
    {{"source":"ual_x64.dll","target":"d3d11.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{ual_hash}","size":{ual_size}}},
    {{"source":"ual_x64.dll","target":"dsound.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{ual_hash}","size":{ual_size}}},
    {{"source":"version.dll","target":"SmoothMotion30.asi","role":"runtime","required":false,"proxySlot":false,"sha256":"{rt_hash}","size":{rt_size}}}
  ],
  "ini": {{
    "target": "nvsmooth30.ini",
    "template": "nvsmooth30.ini",
    "mode": "merge",
    "templateSha256": "{ini_hash}",
    "templateSize": {ini_size},
    "stockValues": [
      {{"section":"SmoothMotion","key":"Enabled","value":"1"}},
      {{"section":"SmoothMotion","key":"SourceFpsCap","value":"auto"}},
      {{"section":"SmoothMotion","key":"ToggleKey","value":"F11"}},
      {{"section":"SmoothMotion","key":"EnableVulkan","value":"1"}},
      {{"section":"SmoothMotion","key":"Logging","value":"0"}}
    ]
  }},
  "steps": [{{"type":"copyFiles"}},{{"type":"writeIni"}}],
  "trust": "bundled"
}}"#
            ),
        )
        .unwrap();
        Self { root, pack, target }
    }

    fn paths(&self) -> AppPaths {
        let paths = AppPaths::new(self.root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();
        paths
    }

    fn install_framegen(&self, paths: &AppPaths) {
        let source = self.root.join("framegen.dll");
        fs::write(&source, b"framegen").unwrap();
        let file = DeploymentFile {
            relative_path: "framegen.dll".to_string(),
            source: Some(source.clone()),
            content: None,
            sha256: FileHasher::sha256_file(&source).unwrap(),
            size: 8,
            role: "runtime".to_string(),
        };
        DeploymentEngine::apply(
            &[file],
            &self.target,
            "framegen.sm86",
            "framegen.sm86",
            "0.4.2",
            &BTreeMap::new(),
            &[],
            None,
            &paths.backups(),
            &paths.state().join("locks"),
            &AtomicBool::new(false),
            None,
        )
        .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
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
