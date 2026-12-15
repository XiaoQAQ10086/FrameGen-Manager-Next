use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use fgm_domain::deployment::DeploymentManifest;
use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};

use crate::deployment::{BackupStore, DeploymentEngine, DeploymentFile, DeploymentProgress};
use crate::hashing::FileHasher;
use crate::library::{LibraryCache, LibraryStore};
use crate::paths::AppPaths;
use crate::smooth_motion::{SmProfileRecord, SmProfileStore, SmProfileTarget};

use super::{BatchRestoreService, BatchRestoreTarget};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TestEnv {
    root: PathBuf,
    paths: AppPaths,
}

impl TestEnv {
    fn new(name: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "fgm-batch-restore-{name}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();
        Self { root, paths }
    }

    fn game_dir(&self, name: &str) -> PathBuf {
        let dir = self.root.join("games").join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn deploy_file(
        &self,
        family: &str,
        pack_id: &str,
        version: &str,
        target: &Path,
        rel: &str,
        bytes: &[u8],
    ) {
        let src = self.root.join("src").join(format!("{family}_{rel}"));
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(&src, bytes).unwrap();
        let sha256 = FileHasher::sha256_file(&src).unwrap();
        let files = vec![DeploymentFile {
            relative_path: rel.to_string(),
            source: Some(src),
            content: None,
            sha256,
            size: bytes.len() as i64,
            role: "payload".to_string(),
        }];
        DeploymentEngine::apply(
            &files,
            target,
            family,
            pack_id,
            version,
            &BTreeMap::new(),
            &[],
            None,
            &self.paths.backups(),
            &self.paths.state().join("locks"),
            &AtomicBool::new(false),
            None,
        )
        .unwrap();
    }

    fn write_library(&self, mut games: Vec<GameEntry>, removed: Vec<GameEntry>) {
        let ignored_ids = removed.iter().map(|game| game.id.clone()).collect();
        games.extend(removed);
        let cache = LibraryCache {
            games,
            ignored_ids,
            ..Default::default()
        };
        LibraryStore::new(self.paths.library().join("library.json"))
            .save(&cache)
            .unwrap();
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn game_entry(id: &str, name: &str, dir: &Path) -> GameEntry {
    GameEntry {
        id: id.to_string(),
        name: name.to_string(),
        source: LibrarySource::Manual,
        install_directory: dir.to_path_buf(),
        target_directory: dir.to_path_buf(),
        render_exe: Some(dir.join("game.exe")),
        graphics_api: GraphicsApi::Dx12,
        app_id: None,
        is_manual: true,
    }
}

#[test]
fn inspect_discovers_library_removed_orphaned_legacy_sm_and_offline_games() {
    let env = TestEnv::new("inspect");
    let lib_game = env.game_dir("CyberGame");
    let removed_game = env.game_dir("RemovedGame");
    let orphan_game = env.game_dir("OrphanGame");
    let offline_game = env.root.join("games").join("OfflineDriveGame");

    env.write_library(
        vec![
            game_entry("lib-1", "CyberGame", &lib_game),
            game_entry("off-1", "OfflineDriveGame", &offline_game),
        ],
        vec![game_entry("rem-1", "RemovedGame", &removed_game)],
    );

    env.deploy_file(
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3",
        &lib_game,
        "version.dll",
        b"fg",
    );
    env.deploy_file(
        "dlss5",
        "dlss5.reshade-gitc",
        "1.0.0",
        &lib_game,
        "dlss5.dll",
        b"d5",
    );
    env.deploy_file("anr", "anr", "2.0.0", &removed_game, "anr.dll", b"anr");
    env.deploy_file(
        "reframework",
        "reframework",
        "0.9.0",
        &orphan_game,
        "dinput8.dll",
        b"ref",
    );

    // Legacy C# 2.x `backups/framegen` manifest for an offline drive.
    let store = BackupStore::new(env.paths.backups());
    let legacy_manifest = DeploymentManifest {
        family_id: "framegen".to_string(),
        pack_id: "framegen.sm86".to_string(),
        pack_version: "0.3.0".to_string(),
        target_directory: offline_game.to_string_lossy().into_owned(),
        state: fgm_domain::deployment::DeploymentManifestState::Installed,
        ..Default::default()
    };
    store.save_manifest(&legacy_manifest).unwrap();

    // Smooth Motion NVAPI profile backup without component files.
    let sm_store = SmProfileStore::new(env.paths.backups().join("sm-profiles"));
    sm_store
        .save(&SmProfileRecord::new(
            "CyberGame",
            lib_game.join("game.exe").to_string_lossy(),
            lib_game.to_string_lossy(),
            vec![SmProfileTarget {
                profile: "CyberGame".to_string(),
                ours: true,
                had: false,
                value: None,
            }],
        ))
        .unwrap();

    let inventory = BatchRestoreService::inspect(&env.paths).unwrap();
    assert_eq!(inventory.games.len(), 4);

    let cyber = inventory
        .games
        .iter()
        .find(|g| g.name == "CyberGame")
        .unwrap();
    assert_eq!(cyber.origin, "library");
    assert!(cyber.reachable);
    let categories: Vec<&str> = cyber.items.iter().map(|i| i.category.as_str()).collect();
    assert_eq!(categories, vec!["framegen", "smooth-motion", "dlss5"]);

    let removed = inventory
        .games
        .iter()
        .find(|g| g.name == "RemovedGame")
        .unwrap();
    assert_eq!(removed.origin, "removed");
    assert_eq!(removed.items[0].category, "anr");

    let orphan = inventory
        .games
        .iter()
        .find(|g| g.name == "OrphanGame")
        .unwrap();
    assert_eq!(orphan.origin, "orphaned");
    assert_eq!(orphan.items[0].category, "reframework");

    let offline = inventory
        .games
        .iter()
        .find(|g| g.name == "OfflineDriveGame")
        .unwrap();
    assert!(!offline.reachable);
    assert_eq!(offline.items[0].category, "framegen");
    assert!(offline.items[0].legacy);
}

#[test]
fn execute_restores_selected_cleans_runtime_and_preserves_conflicts_and_offline() {
    let env = TestEnv::new("execute");
    let clean_game = env.game_dir("CleanGame");
    let conflict_game = env.game_dir("ConflictGame");
    let offline_game = env.root.join("games").join("OfflineGame");

    env.deploy_file(
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3",
        &clean_game,
        "version.dll",
        b"fg",
    );
    fs::create_dir_all(clean_game.join("dlssg_sm86").join("logs")).unwrap();
    fs::write(
        clean_game.join("dlssg_sm86").join("logs").join("run.log"),
        b"log",
    )
    .unwrap();
    env.deploy_file(
        "reframework",
        "reframework",
        "0.9.0",
        &clean_game,
        "dinput8.dll",
        b"ref",
    );

    env.deploy_file(
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3",
        &conflict_game,
        "version.dll",
        b"fg",
    );
    // Simulate user modifying the deployed file.
    fs::write(conflict_game.join("version.dll"), b"user-modified").unwrap();

    let store = BackupStore::new(env.paths.backups());
    store
        .save_manifest(&DeploymentManifest {
            family_id: "framegen.sm86".to_string(),
            pack_id: "framegen.sm86".to_string(),
            pack_version: "0.4.3".to_string(),
            target_directory: offline_game.to_string_lossy().into_owned(),
            ..Default::default()
        })
        .unwrap();

    struct CounterProgress {
        total: AtomicUsize,
        done: AtomicUsize,
    }
    impl DeploymentProgress for CounterProgress {
        fn start(&self, total: usize) {
            self.total.store(total, Ordering::Relaxed);
        }
        fn advance(&self) {
            self.done.fetch_add(1, Ordering::Relaxed);
        }
    }
    let progress = CounterProgress {
        total: AtomicUsize::new(0),
        done: AtomicUsize::new(0),
    };

    let report = BatchRestoreService::execute(
        &[
            BatchRestoreTarget {
                category: "framegen".to_string(),
                game_name: Some("CleanGame".to_string()),
                target_dir: Some(clean_game.to_string_lossy().into_owned()),
                exe_path: None,
                adapter_index: None,
            },
            BatchRestoreTarget {
                category: "framegen".to_string(),
                game_name: Some("ConflictGame".to_string()),
                target_dir: Some(conflict_game.to_string_lossy().into_owned()),
                exe_path: None,
                adapter_index: None,
            },
            BatchRestoreTarget {
                category: "framegen".to_string(),
                game_name: Some("OfflineGame".to_string()),
                target_dir: Some(offline_game.to_string_lossy().into_owned()),
                exe_path: None,
                adapter_index: None,
            },
        ],
        &env.paths,
        &AtomicBool::new(false),
        Some(&progress),
    );

    assert!(!report.cancelled);
    assert_eq!(progress.total.load(Ordering::Relaxed), 3);
    assert_eq!(progress.done.load(Ordering::Relaxed), 3);

    assert_eq!(report.results[0].status, "restored");
    assert!(!clean_game.join("version.dll").exists());
    assert!(!clean_game.join("dlssg_sm86").exists());
    // Unselected REFramework on CleanGame must remain untouched.
    assert!(clean_game.join("dinput8.dll").exists());

    assert_eq!(report.results[1].status, "conflict");
    assert_eq!(report.results[1].conflicts, vec!["version.dll"]);
    assert_eq!(
        fs::read(conflict_game.join("version.dll")).unwrap(),
        b"user-modified"
    );

    assert_eq!(report.results[2].status, "skipped");
    assert_eq!(
        report.results[2].error_code.as_deref(),
        Some("TargetUnreachable")
    );
    // Offline manifest must still exist so drive reconnection can still restore it.
    assert!(
        store
            .load_manifest("framegen.sm86", &offline_game)
            .unwrap()
            .is_some()
    );
}

#[test]
fn execute_honours_cancellation_before_starting_next_item() {
    let env = TestEnv::new("cancel");
    let game = env.game_dir("CancelGame");
    env.deploy_file(
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3",
        &game,
        "version.dll",
        b"fg",
    );

    let cancelled = AtomicBool::new(true);
    let report = BatchRestoreService::execute(
        &[BatchRestoreTarget {
            category: "framegen".to_string(),
            game_name: Some("CancelGame".to_string()),
            target_dir: Some(game.to_string_lossy().into_owned()),
            exe_path: None,
            adapter_index: None,
        }],
        &env.paths,
        &cancelled,
        None,
    );

    assert!(report.cancelled);
    assert_eq!(report.results.len(), 1);
    assert_eq!(report.results[0].status, "cancelled");
    assert!(game.join("version.dll").exists());
}

#[test]
fn inspect_skips_rolled_back_and_execute_rejects_relative_paths() {
    let env = TestEnv::new("rolled-back");
    let game = env.game_dir("RolledBackGame");
    let store = BackupStore::new(env.paths.backups());
    store
        .save_manifest(&DeploymentManifest {
            family_id: "framegen.sm86".to_string(),
            pack_id: "framegen.sm86".to_string(),
            pack_version: "0.4.3".to_string(),
            target_directory: game.to_string_lossy().into_owned(),
            state: fgm_domain::deployment::DeploymentManifestState::RolledBack,
            ..Default::default()
        })
        .unwrap();

    let inventory = BatchRestoreService::inspect(&env.paths).unwrap();
    assert!(inventory.games.is_empty());

    let report = BatchRestoreService::execute(
        &[BatchRestoreTarget {
            category: "framegen".to_string(),
            game_name: Some("RelGame".to_string()),
            target_dir: Some("relative\\game".to_string()),
            exe_path: None,
            adapter_index: None,
        }],
        &env.paths,
        &AtomicBool::new(false),
        None,
    );
    assert_eq!(report.results[0].status, "failed");
    assert_eq!(
        report.results[0].error_code.as_deref(),
        Some("InvalidArgument")
    );
}

#[test]
fn restore_keeps_unbacked_original_file_and_cleans_backup_files_dir() {
    let env = TestEnv::new("restore-safety");
    let game = env.game_dir("SafetyGame");
    // Pre-existing original game DLL.
    fs::write(game.join("dxgi.dll"), b"original-game-dll").unwrap();
    env.deploy_file(
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3",
        &game,
        "dxgi.dll",
        b"deployed-dll",
    );

    // Simulate missing backup file: normal restore must NOT delete the file!
    let store = BackupStore::new(env.paths.backups());
    let backup_dir = store.directory("framegen.sm86", &game).unwrap();
    fs::remove_dir_all(backup_dir.join("files")).unwrap();

    let report = DeploymentEngine::restore(
        "framegen.sm86",
        &game,
        &env.paths.backups(),
        &env.paths.state().join("locks"),
    )
    .unwrap();
    assert_eq!(report.conflicts, vec!["dxgi.dll"]);
    assert!(game.join("dxgi.dll").is_file());

    // Now test clean restore removes `files/` + backup directory completely.
    let clean_game = env.game_dir("CleanBackupDir");
    fs::write(clean_game.join("version.dll"), b"orig").unwrap();
    env.deploy_file(
        "framegen.sm86",
        "framegen.sm86",
        "0.4.3",
        &clean_game,
        "version.dll",
        b"fg",
    );
    let clean_backup_dir = store.directory("framegen.sm86", &clean_game).unwrap();
    assert!(clean_backup_dir.join("files").is_dir());

    let clean_report = DeploymentEngine::restore(
        "framegen.sm86",
        &clean_game,
        &env.paths.backups(),
        &env.paths.state().join("locks"),
    )
    .unwrap();
    assert!(clean_report.conflicts.is_empty());
    assert_eq!(fs::read(clean_game.join("version.dll")).unwrap(), b"orig");
    assert!(!clean_backup_dir.exists());
}
