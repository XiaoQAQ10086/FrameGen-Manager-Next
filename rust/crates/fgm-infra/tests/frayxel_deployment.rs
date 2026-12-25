use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::deployment::DeploymentState;
use fgm_domain::error::ErrorCode;
use fgm_infra::deployment::{
    BatchRestoreService, BatchRestoreTarget, DeploymentEngine, DeploymentFile, DeploymentSnapshot,
};
use fgm_infra::frayxel::{FRAYXEL_PACK_ID, FrayxelConfig, FrayxelService};
use fgm_infra::hashing::FileHasher;
use fgm_infra::paths::AppPaths;

#[test]
fn deploys_updates_config_and_restores_cleanly_even_after_ingame_ini_edit() {
    let fx = Fixture::new("frayxel-roundtrip");
    let paths = fx.paths();
    let cfg = FrayxelConfig {
        mode: "performance".to_string(),
        multiplier: 4,
        shortcut_key: "0x79".to_string(),
        proxy_slot: Some("version.dll".to_string()),
    };

    let report = FrayxelService::deploy_from(
        &fx.pack,
        &fx.target,
        Some(&fx.exe),
        &cfg,
        "2.6.14",
        &paths,
        &AtomicBool::new(false),
        None,
    )
    .unwrap();
    assert_eq!(report.files_written, 4);
    assert!(fx.target.join("version.dll").is_file());
    assert!(fx.target.join("OptiScaler/frayxel_d3d12.dll").is_file());
    let snap = DeploymentSnapshot::new(&fx.target, &paths.backups());
    assert_eq!(
        snap.state("frayxel", Some("0.7.5")),
        DeploymentState::Installed
    );
    assert_eq!(
        snap.options("frayxel")
            .and_then(|o| o.get("proxySlot").cloned())
            .as_deref(),
        Some("version.dll")
    );

    let ini = fs::read_to_string(fx.target.join("OptiScaler.ini")).unwrap();
    assert!(ini.contains("Enabled=true"));
    assert!(ini.contains("FGOutput=FXFG"));
    assert!(ini.contains("Multiplier=4"));
    assert!(ini.contains("Mode=performance"));
    assert!(ini.contains("ShortcutKey=0x79"));

    // Live config update without reinstalling (including v0.8.3 balanced mode).
    let updated = FrayxelService::update_config(
        &fx.target,
        Some(&fx.exe),
        &FrayxelConfig {
            mode: "balanced".to_string(),
            multiplier: 3,
            shortcut_key: "0x24".to_string(),
            proxy_slot: None,
        },
        &paths,
    )
    .unwrap();
    assert_eq!(updated.mode, "balanced");
    assert_eq!(updated.multiplier, 3);
    assert_eq!(updated.shortcut_key, "0x24");
    let ini2 = fs::read_to_string(fx.target.join("OptiScaler.ini")).unwrap();
    assert!(ini2.contains("Multiplier=3"));
    assert!(ini2.contains("Mode=balanced"));
    assert!(ini2.contains("ShortcutKey=0x24"));

    // Simulate in-game OptiScaler menu modifying OptiScaler.ini + creating OptiScaler.log.
    fs::write(
        fx.target.join("OptiScaler.ini"),
        format!("{ini2}\n; modified in game\n"),
    )
    .unwrap();
    fs::write(fx.target.join("OptiScaler.log"), b"optiscaler runtime log").unwrap();

    // Restore must clean everything with zero conflicts and zero leftovers.
    let restore = FrayxelService::restore(&fx.target, Some(&fx.exe), &paths).unwrap();
    assert!(restore.conflicts.is_empty());
    assert!(!fx.target.join("version.dll").exists());
    assert!(!fx.target.join("OptiScaler.ini").exists());
    assert!(!fx.target.join("OptiScaler.log").exists());
    assert!(!fx.target.join("OptiScaler").exists());
}

#[test]
fn preserves_modified_binary_dll_as_conflict_and_restores_preexisting_ini_backup() {
    let fx = Fixture::new("frayxel-backup-conflict");
    let paths = fx.paths();
    fs::write(fx.target.join("OptiScaler.ini"), b"[Menu]\r\nUserOld=1\r\n").unwrap();

    FrayxelService::deploy_from(
        &fx.pack,
        &fx.target,
        Some(&fx.exe),
        &FrayxelConfig::default(),
        "2.6.14",
        &paths,
        &AtomicBool::new(false),
        None,
    )
    .unwrap();

    // Replace deployed binary DLL to verify strict SHA-256 protection.
    fs::write(fx.target.join("dxgi.dll"), b"user-replaced-dll").unwrap();
    let restore = FrayxelService::restore(&fx.target, Some(&fx.exe), &paths).unwrap();
    assert!(
        restore
            .conflicts
            .iter()
            .any(|name| name.eq_ignore_ascii_case("dxgi.dll"))
    );
    assert_eq!(
        fs::read(fx.target.join("dxgi.dll")).unwrap(),
        b"user-replaced-dll"
    );
    // Pre-existing OptiScaler.ini was backed up and restored.
    assert_eq!(
        fs::read_to_string(fx.target.join("OptiScaler.ini")).unwrap(),
        "[Menu]\r\nUserOld=1\r\n"
    );
}

#[test]
fn rejects_when_framegen_is_deployed_and_integrates_with_batch_restore() {
    let fx = Fixture::new("frayxel-batch");
    let paths = fx.paths();

    // FrameGen installed -> Frayxel deploy must return Conflict.
    let dummy = fx.root.join("fg.dll");
    fs::write(&dummy, b"fg").unwrap();
    let file = DeploymentFile {
        relative_path: "version.dll".to_string(),
        source: Some(dummy.clone()),
        content: None,
        sha256: FileHasher::sha256_file(&dummy).unwrap(),
        size: 2,
        role: "proxy".to_string(),
    };
    DeploymentEngine::apply(
        &[file],
        &fx.target,
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3-bugfix2",
        &BTreeMap::new(),
        &[],
        None,
        &paths.backups(),
        &paths.state().join("locks"),
        &AtomicBool::new(false),
        None,
    )
    .unwrap();

    let err = FrayxelService::deploy_from(
        &fx.pack,
        &fx.target,
        Some(&fx.exe),
        &FrayxelConfig::default(),
        "2.6.14",
        &paths,
        &AtomicBool::new(false),
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Conflict);

    // Restore FrameGen, deploy Frayxel, then inspect & execute via BatchRestoreService.
    DeploymentEngine::restore(
        "framegen.sm86",
        &fx.target,
        &paths.backups(),
        &paths.state().join("locks"),
    )
    .unwrap();
    FrayxelService::deploy_from(
        &fx.pack,
        &fx.target,
        Some(&fx.exe),
        &FrayxelConfig::default(),
        "2.6.14",
        &paths,
        &AtomicBool::new(false),
        None,
    )
    .unwrap();

    let inv = BatchRestoreService::inspect(&paths).unwrap();
    assert_eq!(inv.games.len(), 1);
    assert_eq!(inv.games[0].items.len(), 1);
    assert_eq!(inv.games[0].items[0].category, "frayxel");

    let exec = BatchRestoreService::execute(
        &[BatchRestoreTarget {
            category: "frayxel".to_string(),
            game_name: Some("TestGame".to_string()),
            target_dir: Some(fx.target.display().to_string()),
            exe_path: Some(fx.exe.display().to_string()),
            adapter_index: None,
        }],
        &paths,
        &AtomicBool::new(false),
        None,
    );
    assert_eq!(exec.results[0].status, "restored");
    assert!(!fx.target.join("dxgi.dll").exists());
    assert!(!fx.target.join("OptiScaler").exists());
}

struct Fixture {
    root: PathBuf,
    pack: PathBuf,
    target: PathBuf,
    exe: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-{name}-{}-{nanos}", std::process::id()));
        let pack = root.join("pack");
        let target = root.join("game");
        fs::create_dir_all(pack.join("OptiScaler/D3D12_OptiScaler")).unwrap();
        fs::create_dir_all(&target).unwrap();

        // Create dummy 64-bit PE EXE.
        let exe = target.join("Game.exe");
        let mut pe = vec![0u8; 0x100];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3c] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        fs::write(&exe, &pe).unwrap();

        fs::write(pack.join("OptiScaler.dll"), b"opti-proxy").unwrap();
        fs::write(pack.join("OptiScaler/frayxel_d3d12.dll"), b"fx-d3d12").unwrap();
        fs::write(
            pack.join("OptiScaler/D3D12_OptiScaler/D3D12Core.dll"),
            b"d3d12-core",
        )
        .unwrap();
        let ini_tpl = "[FrameGen]\r\nEnabled=true\r\nFGOutput=FXFG\r\n[FXFG]\r\nMultiplier=2\r\nMode=standard\r\n[Menu]\r\nShortcutKey=0x2D\r\n";
        fs::write(pack.join("OptiScaler.ini"), ini_tpl).unwrap();

        let h_opti = FileHasher::sha256_file(&pack.join("OptiScaler.dll")).unwrap();
        let h_fx = FileHasher::sha256_file(&pack.join("OptiScaler/frayxel_d3d12.dll")).unwrap();
        let h_d3d =
            FileHasher::sha256_file(&pack.join("OptiScaler/D3D12_OptiScaler/D3D12Core.dll"))
                .unwrap();
        let h_ini = FileHasher::sha256_file(&pack.join("OptiScaler.ini")).unwrap();
        let pack_json = format!(
            r#"{{
  "schemaVersion": 1,
  "id": "{FRAYXEL_PACK_ID}",
  "version": "0.7.5",
  "displayName": "Frayxel 0.7.5",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86", "Sm75", "NotNeeded"],
  "ownedDirectories": ["OptiScaler"],
  "files": [
    {{"source":"OptiScaler.dll","target":"dxgi.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{h_opti}","size":10}},
    {{"source":"OptiScaler.dll","target":"version.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{h_opti}","size":10}},
    {{"source":"OptiScaler/frayxel_d3d12.dll","target":"OptiScaler/frayxel_d3d12.dll","role":"runtime","required":true,"proxySlot":false,"sha256":"{h_fx}","size":8}},
    {{"source":"OptiScaler/D3D12_OptiScaler/D3D12Core.dll","target":"OptiScaler/D3D12_OptiScaler/D3D12Core.dll","role":"runtime","required":true,"proxySlot":false,"sha256":"{h_d3d}","size":10}}
  ],
  "ini": {{
    "target": "OptiScaler.ini",
    "template": "OptiScaler.ini",
    "mode": "merge",
    "templateSha256": "{h_ini}",
    "templateSize": {},
    "stockValues": [
      {{"section":"FrameGen","key":"Enabled","value":"true"}},
      {{"section":"FrameGen","key":"FGOutput","value":"FXFG"}},
      {{"section":"FXFG","key":"Multiplier","value":"2"}},
      {{"section":"FXFG","key":"Mode","value":"standard"}},
      {{"section":"Menu","key":"ShortcutKey","value":"0x2D"}}
    ]
  }},
  "steps": [{{"type":"copyFiles"}},{{"type":"writeIni"}}],
  "trust": "bundled"
}}"#,
            ini_tpl.len()
        );
        fs::write(pack.join("pack.json"), pack_json).unwrap();
        Self {
            root,
            pack,
            target,
            exe,
        }
    }

    fn paths(&self) -> AppPaths {
        let paths = AppPaths::new(self.root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();
        paths
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
