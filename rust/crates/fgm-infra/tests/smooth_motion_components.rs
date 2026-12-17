use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::ErrorCode;
use fgm_domain::gpu::GpuRoute;
use fgm_infra::deployment::{DeploymentEngine, DeploymentFile};
use fgm_infra::hashing::FileHasher;
use fgm_infra::pack_json::PackJson;
use fgm_infra::paths::AppPaths;
use fgm_infra::smooth_motion::{
    FluxMotionSync, LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID, SmoothMotionComponents,
    SmoothMotionDeployOptions, SmoothMotionEngine,
};

#[test]
fn maps_every_nvidia_route_to_a_pack() {
    for route in [
        GpuRoute::Sm86,
        GpuRoute::Sm75,
        GpuRoute::NotNeeded,
        GpuRoute::Pascal,
    ] {
        assert_eq!(
            SmoothMotionComponents::pack_id(route),
            "smooth-motion.fluxmotion"
        );
    }
    assert_eq!(
        SmoothMotionComponents::pack_id_for_engine(SmoothMotionEngine::Legacy, GpuRoute::Sm86),
        LEGACY_SM_RTX30_PACK_ID
    );
    assert_eq!(
        SmoothMotionComponents::pack_id_for_engine(SmoothMotionEngine::Legacy, GpuRoute::Sm75),
        LEGACY_SM_RTX20_PACK_ID
    );
    assert_eq!(
        SmoothMotionComponents::pack_id_for_engine(SmoothMotionEngine::FluxMotion, GpuRoute::Sm75),
        "smooth-motion.fluxmotion"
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
        engine: SmoothMotionEngine::FluxMotion,
        proxy_slot: Some("version.dll".to_string()),
        chain_existing: true,
        ini: Vec::new(),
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

    // Restoring removes FluxMotion's version.dll and renames version-original.dll back.
    SmoothMotionComponents::restore(&fixture.target, &paths).unwrap();
    assert!(!fixture.target.join("version-original.dll").exists());
    assert_eq!(
        fs::read_to_string(fixture.target.join("version.dll")).unwrap(),
        "third-party-mod"
    );
}

#[test]
fn incremental_sync_updates_changed_binaries_and_preserves_user_ini() {
    let root = unique_dir("sm-sync-preserve");
    let pack_v1 = root.join("pack-v1");
    let pack_v2 = root.join("pack-v2");
    let target = root.join("game");
    fs::create_dir_all(pack_v1.join("fluxmotion")).unwrap();
    fs::create_dir_all(pack_v2.join("fluxmotion")).unwrap();
    fs::create_dir_all(&target).unwrap();

    let write_pack = |dir: &std::path::Path,
                      version: &str,
                      core: &[u8],
                      proxy: &[u8],
                      ini: &[u8]| {
        fs::write(dir.join("fluxmotion").join("fluxmotion_core.dll"), core).unwrap();
        fs::write(dir.join("version.dll"), proxy).unwrap();
        fs::write(dir.join("fluxmotion.ini"), ini).unwrap();
        let ch = FileHasher::sha256_file(&dir.join("fluxmotion/fluxmotion_core.dll")).unwrap();
        let ph = FileHasher::sha256_file(&dir.join("version.dll")).unwrap();
        let ih = FileHasher::sha256_file(&dir.join("fluxmotion.ini")).unwrap();
        fs::write(
            dir.join("pack.json"),
            format!(
                r#"{{
  "schemaVersion": 1,
  "id": "smooth-motion.fluxmotion",
  "version": "{version}",
  "displayName": "FluxMotion {version}",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86", "Sm75"],
  "ownedDirectories": ["fluxmotion"],
  "files": [
    {{"source":"version.dll","target":"version.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{ph}","size":{}}},
    {{"source":"fluxmotion/fluxmotion_core.dll","target":"fluxmotion/fluxmotion_core.dll","role":"runtime","required":true,"proxySlot":false,"sha256":"{ch}","size":{}}}
  ],
  "ini": {{
    "target": "fluxmotion.ini",
    "template": "fluxmotion.ini",
    "mode": "merge",
    "templateSha256": "{ih}",
    "templateSize": {},
    "stockValues": []
  }},
  "steps": [{{"type":"copyFiles"}},{{"type":"writeIni"}}],
  "trust": "bundled"
}}"#,
                proxy.len(),
                core.len(),
                ini.len()
            ),
        )
        .unwrap();
    };

    write_pack(
        &pack_v1,
        "0.1.0-preview",
        b"core-v1",
        b"proxy-same",
        b"[General]\r\nEnabled=1\r\n",
    );
    write_pack(
        &pack_v2,
        "0.1.1-preview",
        b"core-v2-updated",
        b"proxy-same",
        b"[General]\r\nEnabled=1\r\n; new default\r\n",
    );

    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    SmoothMotionComponents::deploy_from(&pack_v1, &target, None, "2.6.7", &paths).unwrap();

    // User customizes fluxmotion.ini
    let custom_ini = "[General]\r\nEnabled=1\r\n[Overlay]\r\nToggleKey=F12\r\nOpacity=150\r\n";
    fs::write(target.join("fluxmotion.ini"), custom_ini).unwrap();

    let pack2 = PackJson::load(&pack_v2.join("pack.json")).unwrap();
    let report = FluxMotionSync::sync_from(&pack_v2, &pack2, &paths, None).unwrap();
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].status, "updated");
    assert_eq!(report.items[0].updated_files, 1); // Only core changed; proxy unchanged
    assert!(report.items[0].preserved_config);
    assert_eq!(
        fs::read_to_string(target.join("fluxmotion/fluxmotion_core.dll")).unwrap(),
        "core-v2-updated"
    );
    assert_eq!(
        fs::read_to_string(target.join("fluxmotion.ini")).unwrap(),
        custom_ini
    );
    let _ = fs::remove_dir_all(&root);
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
