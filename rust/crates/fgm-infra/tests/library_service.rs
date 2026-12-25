use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};
use fgm_infra::deployment::{DeploymentEngine, DeploymentFile};
use fgm_infra::hashing::FileHasher;
use fgm_infra::library::{LibraryCache, LibraryService, LibraryStore};
use fgm_infra::paths::AppPaths;

#[test]
fn add_manual_keeps_scanned_games_and_puts_the_manual_entry_first() {
    let root = unique_dir("library-manual");
    fs::create_dir_all(root.join("game")).unwrap();
    let executable = root.join("game").join("demo.exe");
    fs::write(&executable, b"not-a-pe").unwrap();

    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let store = LibraryStore::new(paths.library().join("library.json"));
    let scanned = GameEntry {
        id: "steam-1".to_string(),
        name: "Scanned".to_string(),
        source: LibrarySource::Steam,
        install_directory: root.join("steam"),
        render_exe: None,
        target_directory: root.join("steam"),
        graphics_api: GraphicsApi::Dx12,
        app_id: Some("42".to_string()),
        is_manual: false,
    };
    let mut cache = LibraryCache::default();
    cache.games.push(scanned.clone());
    store.save(&cache).unwrap();

    let entry = LibraryService::add_manual(&paths, &executable).unwrap();

    assert_eq!(entry.source, LibrarySource::Manual);
    assert!(entry.is_manual);
    assert_eq!(entry.install_directory, root.join("game"));
    assert_eq!(entry.target_directory, root.join("game"));
    assert_eq!(entry.render_exe, Some(executable));
    assert_eq!(entry.name, "demo");

    let games = LibraryService::list(&paths);
    assert_eq!(games.len(), 2);
    assert_eq!(games[0], entry);
    assert_eq!(games[1], scanned);
}

#[test]
fn add_manual_replaces_an_existing_entry_for_the_same_directory() {
    let root = unique_dir("library-manual-replace");
    fs::create_dir_all(root.join("game")).unwrap();
    let executable = root.join("game").join("demo.exe");
    fs::write(&executable, b"not-a-pe").unwrap();

    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    LibraryService::add_manual(&paths, &executable).unwrap();
    LibraryService::add_manual(&paths, &executable).unwrap();

    assert_eq!(LibraryService::list(&paths).len(), 1);
}

#[test]
fn target_override_updates_the_cached_game() {
    let root = unique_dir("library-override");
    fs::create_dir_all(root.join("game")).unwrap();
    fs::create_dir_all(root.join("game").join("bin")).unwrap();
    let executable = root.join("game").join("demo.exe");
    let actual = root.join("game").join("bin").join("real.exe");
    fs::write(&executable, b"not-a-pe").unwrap();
    fs::write(&actual, b"not-a-pe").unwrap();
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let entry = LibraryService::add_manual(&paths, &executable).unwrap();

    let updated = LibraryService::set_target_override(&paths, &entry.id, &actual).unwrap();

    assert_eq!(updated.render_exe, Some(actual.clone()));
    assert_eq!(updated.target_directory, actual.parent().unwrap());
    let cached = LibraryService::list(&paths);
    assert_eq!(cached[0].render_exe, Some(actual));
}

#[test]
fn removed_games_can_be_restored_or_forgotten() {
    let root = unique_dir("library-removed");
    fs::create_dir_all(root.join("game")).unwrap();
    let executable = root.join("game").join("demo.exe");
    fs::write(&executable, b"not-a-pe").unwrap();
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let entry = LibraryService::add_manual(&paths, &executable).unwrap();

    LibraryService::remove(&paths, &entry.id).unwrap();
    assert!(LibraryService::list(&paths).is_empty());
    assert_eq!(LibraryService::removed(&paths).len(), 1);

    LibraryService::restore_removed(&paths, &entry.id).unwrap();
    assert_eq!(LibraryService::list(&paths).len(), 1);
    assert!(LibraryService::removed(&paths).is_empty());

    LibraryService::remove(&paths, &entry.id).unwrap();
    LibraryService::forget(&paths, &entry.id).unwrap();
    assert!(LibraryService::removed(&paths).is_empty());
    assert!(LibraryService::list(&paths).is_empty());
}

#[test]
fn add_manual_rejects_a_missing_file() {
    let root = unique_dir("library-manual-missing");
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();

    let error = LibraryService::add_manual(&paths, &root.join("missing.exe")).unwrap_err();

    assert_eq!(error.code, fgm_domain::error::ErrorCode::FileNotFound);
}

#[test]
fn target_override_refuses_to_orphan_an_existing_deployment() {
    let root = unique_dir("library-override-deployed");
    fs::create_dir_all(root.join("game").join("bin")).unwrap();
    let executable = root.join("game").join("demo.exe");
    let actual = root.join("game").join("bin").join("real.exe");
    let source = root.join("source.dll");
    fs::write(&executable, b"not-a-pe").unwrap();
    fs::write(&actual, b"not-a-pe").unwrap();
    fs::write(&source, b"proxy").unwrap();
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let entry = LibraryService::add_manual(&paths, &executable).unwrap();
    let sha256 = FileHasher::sha256_file(&source).unwrap();
    let file = DeploymentFile {
        relative_path: "version.dll".to_string(),
        source: Some(source),
        content: None,
        sha256,
        size: 5,
        role: "proxy".to_string(),
    };
    DeploymentEngine::apply(
        &[file],
        &entry.target_directory,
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

    let error = LibraryService::set_target_override(&paths, &entry.id, &actual).unwrap_err();

    assert_eq!(error.code, fgm_domain::error::ErrorCode::Conflict);
    assert_eq!(
        LibraryService::list(&paths)[0].target_directory,
        entry.target_directory
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn target_override_refuses_to_orphan_frayxel_deployment() {
    let root = unique_dir("library-override-frayxel");
    fs::create_dir_all(root.join("game").join("bin")).unwrap();
    let executable = root.join("game").join("demo.exe");
    let actual = root.join("game").join("bin").join("real.exe");
    let source = root.join("source.dll");
    fs::write(&executable, b"not-a-pe").unwrap();
    fs::write(&actual, b"not-a-pe").unwrap();
    fs::write(&source, b"proxy").unwrap();
    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let entry = LibraryService::add_manual(&paths, &executable).unwrap();
    let sha256 = FileHasher::sha256_file(&source).unwrap();
    let file = DeploymentFile {
        relative_path: "dxgi.dll".to_string(),
        source: Some(source),
        content: None,
        sha256,
        size: 5,
        role: "proxy".to_string(),
    };
    DeploymentEngine::apply(
        &[file],
        &entry.target_directory,
        "frayxel",
        "frayxel.optiscaler",
        "0.8.3",
        &BTreeMap::new(),
        &[],
        None,
        &paths.backups(),
        &paths.state().join("locks"),
        &AtomicBool::new(false),
        None,
    )
    .unwrap();

    let error = LibraryService::set_target_override(&paths, &entry.id, &actual).unwrap_err();

    assert_eq!(error.code, fgm_domain::error::ErrorCode::Conflict);
    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[test]
fn list_self_heals_cached_paths_with_mixed_slashes_and_wrong_casing() {
    let root = unique_dir("library-path-heal");
    let game_dir = root
        .join("Steam")
        .join("steamapps")
        .join("common")
        .join("Dragons Dogma 2");
    let exe = game_dir.join("DD2.exe");
    fs::create_dir_all(&game_dir).unwrap();
    fs::write(&exe, b"not-a-pe").unwrap();

    let mangled_dir = game_dir
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    let mangled_exe = format!("{mangled_dir}\\dd2.exe");

    let paths = AppPaths::new(root.join("data"), false).unwrap();
    paths.ensure_created().unwrap();
    let store = LibraryStore::new(paths.library().join("library.json"));
    let mut cache = LibraryCache::default();
    cache.games.push(GameEntry {
        id: "steam:2054970".to_string(),
        name: "Dragon's Dogma 2".to_string(),
        source: LibrarySource::Steam,
        install_directory: PathBuf::from(&mangled_dir),
        render_exe: Some(PathBuf::from(&mangled_exe)),
        target_directory: PathBuf::from(&mangled_dir),
        graphics_api: GraphicsApi::Dx12,
        app_id: Some("2054970".to_string()),
        is_manual: false,
    });
    store.save(&cache).unwrap();

    let games = LibraryService::list(&paths);
    assert_eq!(games.len(), 1);
    let target = games[0].target_directory.to_string_lossy();
    let render = games[0].render_exe.as_ref().unwrap().to_string_lossy();
    assert!(
        !target.contains('/'),
        "unexpected forward slash in {target}"
    );
    assert!(
        target.ends_with(r"\Steam\steamapps\common\Dragons Dogma 2"),
        "expected exact on-disk casing, got {target}"
    );
    assert!(
        render.ends_with(r"\Steam\steamapps\common\Dragons Dogma 2\DD2.exe"),
        "expected exact exe casing, got {render}"
    );
    assert!(target.chars().next().unwrap().is_ascii_uppercase());

    // Self-healed paths are persisted back to library.json.
    let reloaded = store.load().unwrap();
    assert_eq!(
        reloaded.games[0].target_directory,
        games[0].target_directory
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn resolve_launch_target_prefers_kuro_launcher_for_wuthering_waves() {
    let root = unique_dir("kuro-launch");
    let win64 = root
        .join("Wuthering Waves Game")
        .join("Client")
        .join("Binaries")
        .join("Win64");
    fs::create_dir_all(&win64).unwrap();
    let shipping = win64.join("Client-Win64-Shipping.exe");
    let launcher = root.join("launcher.exe");
    fs::write(&shipping, b"stub").unwrap();
    fs::write(&launcher, b"launcher").unwrap();

    assert_eq!(
        fgm_infra::library::library_service::resolve_launch_target(&shipping),
        launcher
    );

    let _ = fs::remove_file(&launcher);
    assert_eq!(
        fgm_infra::library::library_service::resolve_launch_target(&shipping),
        shipping
    );
    let _ = fs::remove_dir_all(root);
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
