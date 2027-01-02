use super::*;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

#[path = "tests_framegen.rs"]
mod framegen;

static PACK_ENV_LOCK: Mutex<()> = Mutex::new(());

fn paths() -> AppPaths {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    AppPaths::new(
        std::env::temp_dir().join(format!("fgm-assets-{stamp}")),
        false,
    )
    .unwrap()
}

#[test]
fn fingerprint_tracks_manifest_changes() {
    let paths = paths();
    assert_eq!(backup_fingerprint(&paths).manifests, 0);
    let directory = paths.backups().join("framegen.sm86").join("key");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("manifest.json"), b"{}").unwrap();
    let fingerprint = backup_fingerprint(&paths);
    assert_eq!(fingerprint.manifests, 1);
    assert!(fingerprint.bytes >= 2);
    save_fingerprint(&paths, &fingerprint);
    assert_eq!(load_fingerprint(&paths), Some(fingerprint));
    let _ = std::fs::remove_dir_all(paths.root());
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn write_reframework_pack(directory: &Path, version: &str, payload: &[u8]) {
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(directory.join("dinput8.dll"), payload).unwrap();
    let manifest = format!(
        r#"{{
  "schemaVersion": 1,
  "id": "reframework",
  "version": "{version}",
  "displayName": "REFramework test",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Any"],
  "files": [
    {{
      "source": "dinput8.dll",
      "target": "dinput8.dll",
      "role": "runtime",
      "required": true,
      "proxySlot": false,
      "sha256": "{}",
      "size": {}
    }}
  ],
  "trust": "bundled"
}}"#,
        sha256(payload),
        payload.len()
    );
    std::fs::write(directory.join("pack.json"), manifest).unwrap();
}

fn write_dlss5_pack(directory: &Path, version: &str) {
    std::fs::create_dir_all(directory).unwrap();
    let manifest = format!(
        r#"{{
  "schemaVersion": 1,
  "id": "dlss5.reshade-gitc",
  "version": "{version}",
  "displayName": "DLSS5 test",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Any"],
  "files": [],
  "trust": "bundled"
}}"#
    );
    std::fs::write(directory.join("pack.json"), manifest).unwrap();
}

fn write_csharp_manifest(
    paths: &AppPaths,
    family: &str,
    target: &Path,
    manifest: serde_json::Value,
) {
    let directory = paths
        .backups()
        .join(family)
        .join(crate::fs::DeploymentKey::for_path(target).unwrap());
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

fn deploy_files(
    target: &Path,
    paths: &AppPaths,
    family: &str,
    pack_id: &str,
    version: &str,
    files: &[(&str, &[u8], &str)],
) {
    let files: Vec<crate::deployment::DeploymentFile> = files
        .iter()
        .map(
            |(relative, content, role)| crate::deployment::DeploymentFile {
                relative_path: (*relative).to_string(),
                source: None,
                content: Some(content.to_vec()),
                sha256: sha256(content),
                size: content.len() as i64,
                role: (*role).to_string(),
            },
        )
        .collect();
    crate::deployment::DeploymentEngine::apply(
        &files,
        target,
        family,
        pack_id,
        version,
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

fn deploy_reframework(pack_directory: &Path, target: &Path, paths: &AppPaths) {
    let pack = crate::pack_json::PackJson::load(&pack_directory.join("pack.json")).unwrap();
    let options = BTreeMap::new();
    let plan = crate::deployment::PackDeploymentPlanner::plan(
        &pack,
        pack_directory,
        target,
        &options,
        &[],
        Some("2.4.0"),
    )
    .unwrap();
    crate::deployment::DeploymentEngine::apply(
        &plan.files,
        target,
        "reframework",
        &pack.id,
        &pack.version,
        &options,
        &pack.owned_directories,
        None,
        &paths.backups(),
        &paths.state().join("locks"),
        &AtomicBool::new(false),
        None,
    )
    .unwrap();
}

struct PackRootEnv {
    previous: Option<OsString>,
}

impl PackRootEnv {
    fn set(root: &Path) -> Self {
        let previous = std::env::var_os("FGM_PACKS_DIR");
        unsafe { std::env::set_var("FGM_PACKS_DIR", root) };
        Self { previous }
    }
}

impl Drop for PackRootEnv {
    fn drop(&mut self) {
        unsafe {
            match self.previous.take() {
                Some(value) => std::env::set_var("FGM_PACKS_DIR", value),
                None => std::env::remove_var("FGM_PACKS_DIR"),
            }
        }
    }
}

#[test]
fn reconcile_upgrades_reframework_automatically() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-upgrade-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();

    let old_pack = root.join("old-pack");
    write_reframework_pack(&old_pack, "1.0.0", b"ref-old");
    deploy_reframework(&old_pack, &target, &paths);

    let packs = root.join("packs");
    write_reframework_pack(&packs.join("reframework"), "2.0.0", b"ref-new");
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.4.0")
    };

    assert_eq!(report.upgraded.len(), 1);
    assert!(report.cleared.is_empty());
    assert!(report.failed.is_empty());
    assert_eq!(report.upgraded[0].family, "reframework");
    assert_eq!(report.upgraded[0].old_version, "1.0.0");
    assert_eq!(report.upgraded[0].new_version, "2.0.0");
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-new"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn clearing_dlss5_keeps_reshade_and_an_upgraded_reframework() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-dlss5-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();

    deploy_files(
        &target,
        &paths,
        "dlss5",
        "dlss5.reshade-gitc",
        "1.0.0",
        &[
            ("gitc-uplift.addon64", b"old-addon", "addon"),
            ("dxgi.dll", b"reshade-proxy", "proxy"),
            ("ReShade.ini", b"[INPUT]\n", "config"),
        ],
    );
    let old_pack = root.join("old-ref");
    write_reframework_pack(&old_pack, "1.0.0", b"ref-old");
    deploy_reframework(&old_pack, &target, &paths);

    let packs = root.join("packs");
    write_reframework_pack(&packs.join("reframework"), "2.0.0", b"ref-new");
    write_dlss5_pack(&packs.join("dlss5.reshade-gitc"), "2.0.0");
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.4.6")
    };

    assert_eq!(report.upgraded.len(), 1);
    assert_eq!(report.upgraded[0].family, "reframework");
    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "dlss5");
    assert!(report.failed.is_empty());
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-new"
    );
    assert!(!target.join("gitc-uplift.addon64").exists());
    assert!(!target.join("dxgi.dll").exists());
    assert_eq!(
        std::fs::read(target.join("ReShade.ini")).unwrap(),
        b"[INPUT]\n"
    );
    assert!(load_fingerprint(&paths).is_some());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn csharp_reframework_manifest_upgrades_and_uninstalls_cleanly() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-csharp-ref-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("dinput8.dll"), b"ref-old").unwrap();
    write_csharp_manifest(
        &paths,
        "reframework",
        &target,
        serde_json::json!({
            "schemaVersion": 1,
            "familyId": "reframework",
            "packId": "reframework",
            "packVersion": "1.0.0",
            "targetDirectory": target.to_string_lossy(),
            "createdUtc": "2026-11-01T00:00:00+00:00",
            "state": "installed",
            "files": [{
                "relativePath": "dinput8.dll",
                "sha256": sha256(b"ref-old"),
                "size": 7,
                "existedBefore": false,
                "backupRelativePath": null,
                "role": "runtime"
            }],
            "options": {}
        }),
    );

    let packs = root.join("packs");
    write_reframework_pack(&packs.join("reframework"), "2.0.0", b"ref-new");
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.4.6")
    };

    assert_eq!(report.upgraded.len(), 1);
    assert!(report.failed.is_empty());
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-new"
    );

    ReframeworkService::uninstall(&target, &paths).unwrap();
    assert!(!target.join("dinput8.dll").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn csharp_dlss5_manifest_clears_without_touching_untracked_reshade() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-csharp-dlss5-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("gitc-uplift.addon64"), b"old-addon").unwrap();
    std::fs::write(target.join("dxgi.dll"), b"reshade-proxy").unwrap();
    write_csharp_manifest(
        &paths,
        "dlss5",
        &target,
        serde_json::json!({
            "schemaVersion": 1,
            "familyId": "dlss5",
            "packId": "dlss5.reshade-gitc",
            "packVersion": "6.8.2",
            "targetDirectory": target.to_string_lossy(),
            "createdUtc": "2026-11-01T00:00:00+00:00",
            "state": "installed",
            "files": [{
                "relativePath": "gitc-uplift.addon64",
                "sha256": sha256(b"old-addon"),
                "size": 9,
                "existedBefore": false,
                "backupRelativePath": null,
                "role": "addon"
            }],
            "options": {}
        }),
    );

    let packs = root.join("packs");
    write_dlss5_pack(&packs.join("dlss5.reshade-gitc"), "6.9.0");
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.4.6")
    };

    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "dlss5");
    assert!(report.failed.is_empty());
    assert!(!target.join("gitc-uplift.addon64").exists());
    assert_eq!(
        std::fs::read(target.join("dxgi.dll")).unwrap(),
        b"reshade-proxy"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn failed_reframework_upgrade_is_reported_and_retried_next_start() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-failed-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();

    let old_pack = root.join("old-pack");
    write_reframework_pack(&old_pack, "1.0.0", b"ref-old");
    deploy_reframework(&old_pack, &target, &paths);

    let packs = root.join("packs");
    let new_pack = packs.join("reframework");
    write_reframework_pack(&new_pack, "2.0.0", b"ref-new");
    // Corrupt the payload so the manifest hash no longer matches.
    std::fs::write(new_pack.join("dinput8.dll"), b"corrupted").unwrap();
    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.4.0")
    };

    assert_eq!(report.failed.len(), 1);
    assert!(report.upgraded.is_empty());
    assert_eq!(report.failed[0].family, "reframework");
    assert!(load_fingerprint(&paths).is_none());
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"ref-old"
    );
    let _ = std::fs::remove_dir_all(root);
}

fn write_library_game(paths: &AppPaths, id: &str, install: &Path, target: &Path) {
    use crate::library::{LibraryCache, LibraryStore};
    use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};
    let cache = LibraryCache {
        games: vec![GameEntry {
            id: id.to_string(),
            name: id.to_string(),
            source: LibrarySource::Manual,
            install_directory: install.to_path_buf(),
            render_exe: Some(install.join("game.exe")),
            target_directory: target.to_path_buf(),
            graphics_api: GraphicsApi::Unknown,
            app_id: None,
            is_manual: true,
        }],
        ..LibraryCache::default()
    };
    LibraryStore::new(paths.library().join("library.json"))
        .save(&cache)
        .unwrap();
}

#[test]
fn prunes_manifests_for_games_that_are_no_longer_in_the_library() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let paths = paths();
    paths.ensure_created().unwrap();
    let live = paths.root().join("live-game");
    std::fs::create_dir_all(&live).unwrap();
    write_library_game(&paths, "live", &live, &live);

    let missing = paths.root().join("uninstalled-game");
    let manifest_directory = paths
        .backups()
        .join("framegen")
        .join(crate::fs::DeploymentKey::for_path(&missing).unwrap());
    write_csharp_manifest(
        &paths,
        "framegen",
        &missing,
        serde_json::json!({
            "schemaVersion": 1,
            "familyId": "framegen",
            "packId": "framegen.sm86",
            "packVersion": "0.1.0",
            "targetDirectory": missing.to_string_lossy(),
            "state": "installed",
            "files": [],
            "options": {}
        }),
    );

    let report = AssetUpdateService::reconcile(&paths, "2.4.14");
    assert!(report.failed.is_empty());
    assert!(!manifest_directory.exists());
    assert!(load_fingerprint(&paths).is_some());
    let _ = std::fs::remove_dir_all(paths.root());
}

#[test]
fn keeps_backups_for_library_games_whose_directory_is_temporarily_missing() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let paths = paths();
    paths.ensure_created().unwrap();
    let missing = paths.root().join("offline-drive-game");
    write_library_game(&paths, "offline", &missing, &missing);
    let manifest_directory = paths
        .backups()
        .join("framegen")
        .join(crate::fs::DeploymentKey::for_path(&missing).unwrap());
    write_csharp_manifest(
        &paths,
        "framegen",
        &missing,
        serde_json::json!({
            "schemaVersion": 1,
            "familyId": "framegen",
            "packId": "framegen.sm86",
            "packVersion": "0.1.0",
            "targetDirectory": missing.to_string_lossy(),
            "state": "installed",
            "files": [],
            "options": {}
        }),
    );

    let report = AssetUpdateService::reconcile(&paths, "2.4.14");
    assert!(report.failed.is_empty());
    assert!(manifest_directory.exists());
    assert!(load_fingerprint(&paths).is_none());
    let _ = std::fs::remove_dir_all(paths.root());
}

#[test]
fn preserves_current_bundled_sm_while_clearing_older_and_retired_fluxmotion() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-legacy-sm-{stamp}"));
    let current_legacy_game = root.join("current-legacy-game");
    let outdated_legacy_game = root.join("outdated-legacy-game");
    let flux_game = root.join("flux-game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&current_legacy_game).unwrap();
    std::fs::create_dir_all(&outdated_legacy_game).unwrap();
    std::fs::create_dir_all(&flux_game).unwrap();

    // 1. Current bundled smooth-motion.rtx30@3.0.0-fix40 must be preserved untouched.
    deploy_files(
        &current_legacy_game,
        &paths,
        "smooth-motion",
        "smooth-motion.rtx30",
        "3.0.0-fix40",
        &[("version.dll", b"legacy-rtx30-cur", "runtime")],
    );

    // 2. Older smooth-motion.rtx30@1.0.0 must be cleared when 3.0.0-fix40 ships.
    deploy_files(
        &outdated_legacy_game,
        &paths,
        "smooth-motion",
        "smooth-motion.rtx30",
        "1.0.0",
        &[("version.dll", b"legacy-rtx30-old", "runtime")],
    );
    std::fs::create_dir_all(outdated_legacy_game.join("RTXMFG")).unwrap();
    std::fs::write(outdated_legacy_game.join("RTXMFG").join("sm.log"), b"old").unwrap();

    // 3. Retired FluxMotion deployment and stale overlay must be cleanly removed on upgrade.
    deploy_files(
        &flux_game,
        &paths,
        "smooth-motion",
        RETIRED_FLUXMOTION_PACK_ID,
        "0.1.5-preview",
        &[("version.dll", b"flux-proxy", "proxy")],
    );
    std::fs::create_dir_all(flux_game.join("fluxmotion").join("logs")).unwrap();
    std::fs::write(
        flux_game.join("fluxmotion").join("logs").join("run.log"),
        b"log",
    )
    .unwrap();
    let stale_overlay = paths.packs().join(RETIRED_FLUXMOTION_PACK_ID);
    std::fs::create_dir_all(&stale_overlay).unwrap();
    std::fs::write(stale_overlay.join("pack.json"), b"{}").unwrap();

    // Prepare bundled smooth-motion.rtx30@3.0.0-fix40.
    let packs = root.join("packs");
    let legacy_pack = packs.join("smooth-motion.rtx30");
    std::fs::create_dir_all(&legacy_pack).unwrap();
    std::fs::write(legacy_pack.join("version.dll"), b"legacy-new").unwrap();
    let legacy_hash =
        crate::hashing::FileHasher::sha256_file(&legacy_pack.join("version.dll")).unwrap();
    std::fs::write(
        legacy_pack.join("pack.json"),
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "smooth-motion.rtx30",
  "version": "3.0.0-fix40",
  "displayName": "SmoothMotion 3.0.0 Fix 40 (RTX 30+)",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "files": [{{"source":"version.dll","target":"version.dll","role":"runtime","required":true,"proxySlot":false,"sha256":"{legacy_hash}","size":10}}],
  "trust": "bundled"
}}"#
        ),
    )
    .unwrap();

    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.6.15")
    };

    assert!(report.failed.is_empty());
    assert_eq!(report.cleared.len(), 2);
    assert!(report.cleared.iter().all(|c| c.family == "smooth-motion"));
    assert!(!outdated_legacy_game.join("version.dll").exists());
    assert!(!outdated_legacy_game.join("RTXMFG").exists());
    assert!(!flux_game.join("version.dll").exists());
    assert!(!flux_game.join("fluxmotion").exists());
    assert!(!stale_overlay.exists());
    // Current bundled SM 3.0.0-fix40 is preserved intact.
    assert_eq!(
        std::fs::read(current_legacy_game.join("version.dll")).unwrap(),
        b"legacy-rtx30-cur"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn frayxel_0_7_5_clears_cleanly_on_upgrade_to_0_8_1_even_after_ingame_ini_edit() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-frayxel-upgrade-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();

    deploy_files(
        &target,
        &paths,
        "frayxel",
        "frayxel.optiscaler",
        "0.7.5",
        &[
            ("dxgi.dll", b"optiscaler-bin", "proxy"),
            ("OptiScaler/frayxel_d3d12.dll", b"fx-075-d3d12", "runtime"),
            ("OptiScaler.ini", b"[FXFG]\r\nMultiplier=2\r\n", "config"),
        ],
    );
    // Simulate in-game OptiScaler menu edit + runtime log written during play.
    std::fs::write(
        target.join("OptiScaler.ini"),
        b"[FXFG]\r\nMultiplier=4\r\nMode=performance\r\n",
    )
    .unwrap();
    std::fs::write(target.join("OptiScaler.log"), b"opti log").unwrap();

    // Prepare bundled frayxel.optiscaler@0.8.1.
    let packs = root.join("packs");
    let pack_dir = packs.join("frayxel.optiscaler");
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(pack_dir.join("OptiScaler.dll"), b"optiscaler-bin").unwrap();
    let hash = crate::hashing::FileHasher::sha256_file(&pack_dir.join("OptiScaler.dll")).unwrap();
    std::fs::write(
        pack_dir.join("pack.json"),
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "frayxel.optiscaler",
  "version": "0.8.1",
  "displayName": "Frayxel 0.8.1 (OptiScaler FXFG)",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "ownedDirectories": ["OptiScaler"],
  "files": [{{"source":"OptiScaler.dll","target":"dxgi.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{hash}","size":14}}],
  "trust": "bundled"
}}"#
        ),
    )
    .unwrap();

    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.7.4")
    };

    assert!(report.failed.is_empty());
    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "frayxel");
    assert_eq!(report.cleared[0].old_version, "0.7.5");
    assert_eq!(report.cleared[0].new_version, "0.8.1");
    assert!(!target.join("dxgi.dll").exists());
    assert!(!target.join("OptiScaler.ini").exists());
    assert!(!target.join("OptiScaler.log").exists());
    assert!(!target.join("OptiScaler").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn frayxel_0_8_3_full_layout_clears_cleanly_on_upgrade_to_0_9_0_with_ingame_ini_edit() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-frayxel-090-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();

    deploy_files(
        &target,
        &paths,
        "frayxel",
        "frayxel.optiscaler",
        "0.8.3",
        &[
            ("version.dll", b"optiscaler-083", "proxy"),
            ("OptiScaler/frayxel_d3d12.dll", b"fx-083-d3d12", "runtime"),
            ("OptiScaler/frayxel_gpu.dll", b"fx-083-gpu", "runtime"),
            ("OptiScaler/frayxel_vk.dll", b"fx-083-vk", "runtime"),
            (
                "OptiScaler/D3D12_OptiScaler/D3D12Core.dll",
                b"d3d12core",
                "runtime",
            ),
            (
                "OptiScaler.ini",
                b"[FXFG]\r\nMode=balanced\r\nMultiplier=3\r\n",
                "config",
            ),
        ],
    );
    // Simulate user tweaking settings in-game + runtime log generated by OptiScaler.
    std::fs::write(
        target.join("OptiScaler.ini"),
        b"[FXFG]\r\nMode=performance\r\nMultiplier=4\r\n[Menu]\r\nShortcutKey=0x75\r\n",
    )
    .unwrap();
    std::fs::write(target.join("OptiScaler.log"), b"runtime log").unwrap();

    // Prepare bundled frayxel.optiscaler@0.9.0.
    let packs = root.join("packs");
    let pack_dir = packs.join("frayxel.optiscaler");
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(pack_dir.join("OptiScaler.dll"), b"optiscaler-090").unwrap();
    let hash = crate::hashing::FileHasher::sha256_file(&pack_dir.join("OptiScaler.dll")).unwrap();
    std::fs::write(
        pack_dir.join("pack.json"),
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "frayxel.optiscaler",
  "version": "0.9.0",
  "displayName": "Frayxel 0.9.0 (OptiScaler FXFG)",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "ownedDirectories": ["OptiScaler"],
  "files": [{{"source":"OptiScaler.dll","target":"dxgi.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{hash}","size":14}}],
  "trust": "bundled"
}}"#
        ),
    )
    .unwrap();

    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.7.7")
    };

    assert!(report.failed.is_empty());
    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "frayxel");
    assert_eq!(report.cleared[0].old_version, "0.8.3");
    assert_eq!(report.cleared[0].new_version, "0.9.0");
    assert!(!target.join("version.dll").exists());
    assert!(!target.join("OptiScaler.ini").exists());
    assert!(!target.join("OptiScaler.log").exists());
    assert!(!target.join("OptiScaler").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn frayxel_0_9_0_clears_cleanly_and_preserves_user_modified_dll_on_upgrade_to_0_9_2() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-frayxel-092-{stamp}"));
    let clean_game = root.join("clean-game");
    let modified_game = root.join("modified-game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&clean_game).unwrap();
    std::fs::create_dir_all(&modified_game).unwrap();

    // Game A: standard 0.9.0 deployment with in-game INI tweak + OptiScaler.log.
    deploy_files(
        &clean_game,
        &paths,
        "frayxel",
        "frayxel.optiscaler",
        "0.9.0",
        &[
            ("dxgi.dll", b"optiscaler-20261228", "proxy"),
            ("OptiScaler/frayxel_d3d12.dll", b"fx-090-d3d12", "runtime"),
            ("OptiScaler/frayxel_gpu.dll", b"fx-090-gpu", "runtime"),
            ("OptiScaler/frayxel_vk.dll", b"fx-090-vk", "runtime"),
            (
                "OptiScaler/D3D12_OptiScaler/D3D12Core.dll",
                b"d3d12core",
                "runtime",
            ),
            (
                "OptiScaler.ini",
                b"[FXFG]\r\nMode=standard\r\nMultiplier=2\r\n",
                "config",
            ),
        ],
    );
    std::fs::write(
        clean_game.join("OptiScaler.ini"),
        b"[FXFG]\r\nMode=balanced\r\nMultiplier=4\r\n",
    )
    .unwrap();
    std::fs::write(clean_game.join("OptiScaler.log"), b"log").unwrap();

    // Game B: 0.9.0 deployment where the user manually swapped frayxel_gpu.dll.
    deploy_files(
        &modified_game,
        &paths,
        "frayxel",
        "frayxel.optiscaler",
        "0.9.0",
        &[
            ("dxgi.dll", b"optiscaler-20261228", "proxy"),
            ("OptiScaler/frayxel_gpu.dll", b"fx-090-gpu", "runtime"),
            ("OptiScaler.ini", b"[FXFG]\r\nMode=standard\r\n", "config"),
        ],
    );
    std::fs::write(
        modified_game.join("OptiScaler/frayxel_gpu.dll"),
        b"user-custom-dll",
    )
    .unwrap();

    // Prepare bundled frayxel.optiscaler@0.9.2.
    let packs = root.join("packs");
    let pack_dir = packs.join("frayxel.optiscaler");
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(pack_dir.join("OptiScaler.dll"), b"optiscaler-20261228").unwrap();
    let hash = crate::hashing::FileHasher::sha256_file(&pack_dir.join("OptiScaler.dll")).unwrap();
    std::fs::write(
        pack_dir.join("pack.json"),
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "frayxel.optiscaler",
  "version": "0.9.2",
  "displayName": "Frayxel 0.9.2 (OptiScaler FXFG)",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "ownedDirectories": ["OptiScaler"],
  "files": [{{"source":"OptiScaler.dll","target":"dxgi.dll","role":"proxy","required":true,"proxySlot":true,"sha256":"{hash}","size":19}}],
  "trust": "bundled"
}}"#
        ),
    )
    .unwrap();

    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.8.2")
    };

    assert_eq!(report.cleared.len(), 1);
    assert_eq!(report.cleared[0].family, "frayxel");
    assert_eq!(report.cleared[0].old_version, "0.9.0");
    assert_eq!(report.cleared[0].new_version, "0.9.2");
    assert!(!clean_game.join("dxgi.dll").exists());
    assert!(!clean_game.join("OptiScaler.ini").exists());
    assert!(!clean_game.join("OptiScaler.log").exists());
    assert!(!clean_game.join("OptiScaler").exists());

    // Modified game must NOT silently delete the user-swapped DLL.
    assert_eq!(report.failed.len(), 1);
    assert_eq!(
        std::fs::read(modified_game.join("OptiScaler/frayxel_gpu.dll")).unwrap(),
        b"user-custom-dll"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn reframework_stable_channel_is_not_overwritten_by_bundled_nightly() {
    let _lock = PACK_ENV_LOCK.lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fgm-assets-reframework-stable-{stamp}"));
    let target = root.join("game");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    std::fs::create_dir_all(&target).unwrap();

    // User selected Stable channel in app settings.
    let store = crate::settings::SettingsStore::new(paths.config().join("app.json"));
    let mut settings = store.load().unwrap();
    settings.reframework_channel = "stable".to_string();
    store.save(&settings).unwrap();

    // Existing deployed REFramework at older version 1.3.0.
    deploy_files(
        &target,
        &paths,
        "reframework",
        "reframework",
        "1.3.0",
        &[("dinput8.dll", b"stable-dinput8", "runtime")],
    );

    // Bundled Nightly REFramework pack at newer version 1.4.1482.
    let packs = root.join("packs");
    let pack_dir = packs.join("reframework");
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(pack_dir.join("dinput8.dll"), b"nightly-dinput8").unwrap();
    let hash = crate::hashing::FileHasher::sha256_file(&pack_dir.join("dinput8.dll")).unwrap();
    std::fs::write(
        pack_dir.join("pack.json"),
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "reframework",
  "version": "1.4.1482",
  "displayName": "REFramework Nightly",
  "minAppVersion": "2.0.0",
  "gpuRoutes": ["Sm86"],
  "files": [{{"source":"dinput8.dll","target":"dinput8.dll","role":"runtime","required":true,"proxySlot":false,"sha256":"{hash}","size":15}}],
  "trust": "bundled"
}}"#
        ),
    )
    .unwrap();

    let report = {
        let _env = PackRootEnv::set(&packs);
        AssetUpdateService::reconcile(&paths, "2.7.5")
    };

    assert!(report.failed.is_empty());
    assert!(report.upgraded.is_empty());
    assert!(report.cleared.is_empty());
    assert_eq!(
        std::fs::read(target.join("dinput8.dll")).unwrap(),
        b"stable-dinput8"
    );
    let _ = std::fs::remove_dir_all(root);
}
