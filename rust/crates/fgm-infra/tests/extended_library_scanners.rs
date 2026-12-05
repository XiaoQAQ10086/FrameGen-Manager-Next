use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::library::LibrarySource;
use fgm_infra::library::{
    GameDirProbe, LauncherCandidate, LauncherRegistryScanner, LnkParser, LooseGameScanner,
    NvidiaAppScanner, RenderExeSelector, ShortcutGameScanner, UninstallGameScanner,
    UninstallRecord,
};

#[test]
fn render_exe_prefers_inner_binaries_win64_even_when_project_differs_from_stem() {
    let dir = TestDir::new("ue-project-name");
    let root = dir.path().join("HogwartsLegacy");
    write_sparse(&root.join("HogwartsLegacy.exe"), 300 * 1024);
    let inner = root
        .join("Phoenix")
        .join("Binaries")
        .join("Win64")
        .join("HogwartsLegacy.exe");
    write_sparse(&inner, 15 * 1024 * 1024);

    let selected = RenderExeSelector::select(&root).unwrap();
    assert_eq!(selected.path, inner);
}

#[test]
fn resolve_root_handles_ue_project_and_avoids_climbing_into_games_container() {
    let dir = TestDir::new("resolve-root");
    let ue_game = dir.path().join("Games").join("BlackMyth");
    fs::create_dir_all(ue_game.join("Engine")).unwrap();
    let ue_exe = ue_game
        .join("b1")
        .join("Binaries")
        .join("Win64")
        .join("b1-Win64-Shipping.exe");
    write_sparse(&ue_exe, 1024 * 1024);
    assert_eq!(GameDirProbe::resolve_root_from_exe(&ue_exe), Some(ue_game));

    let flat_game = dir.path().join("Games").join("FlatGame");
    let flat_exe = flat_game
        .join("Binaries")
        .join("Win64")
        .join("FlatGame.exe");
    write_sparse(&flat_exe, 1024 * 1024);
    assert_eq!(
        GameDirProbe::resolve_root_from_exe(&flat_exe),
        Some(flat_game)
    );
}

#[test]
fn game_dir_probe_rejects_electron_and_qt_while_accepting_dlss_game() {
    let dir = TestDir::new("probe-filter");

    let qt_app = dir.path().join("VideoTool");
    let qt_exe = qt_app.join("VideoTool.exe");
    write_sparse(&qt_exe, 5 * 1024 * 1024);
    write_sparse(&qt_app.join("Qt5Core.dll"), 1024);
    assert!(!GameDirProbe::has_game_evidence(&qt_app, &qt_exe));

    let electron_app = dir.path().join("ChatApp");
    let electron_exe = electron_app.join("ChatApp.exe");
    write_sparse(&electron_exe, 5 * 1024 * 1024);
    write_sparse(&electron_app.join("resources").join("app.asar"), 1024);
    assert!(!GameDirProbe::has_game_evidence(
        &electron_app,
        &electron_exe
    ));

    let dlss_game = dir.path().join("SpaceGame");
    let game_exe = dlss_game.join("SpaceGame.exe");
    write_sparse(&game_exe, 12 * 1024 * 1024);
    write_sparse(&dlss_game.join("nvngx_dlss.dll"), 1024);
    assert!(GameDirProbe::has_game_evidence(&dlss_game, &game_exe));
}

#[test]
fn nvidia_scanner_filters_creative_and_launchers_and_picks_inner_shipping_exe() {
    let dir = TestDir::new("nvidia-json");
    let creative_dir = dir.path().join("EditorPro");
    write_sparse(&creative_dir.join("EditorPro.exe"), 5 * 1024 * 1024);

    let steam_dir = dir.path().join("Steam");
    write_sparse(&steam_dir.join("steam.exe"), 5 * 1024 * 1024);

    let game_dir = dir.path().join("VALORANT");
    let outer_exe = game_dir.join("live").join("VALORANT.exe");
    let inner_exe = game_dir
        .join("live")
        .join("ShooterGame")
        .join("Binaries")
        .join("Win64")
        .join("VALORANT-Win64-Shipping.exe");
    write_sparse(&outer_exe, 210 * 1024);
    write_sparse(&inner_exe, 20 * 1024 * 1024);

    let json = serde_json::json!({
        "Applications": [
            {
                "Application": {
                    "DisplayName": "Editor Pro",
                    "InstallDirectory": creative_dir.display().to_string(),
                    "DriverProfile": creative_dir.join("EditorPro.exe").display().to_string(),
                    "IsCreativeApplication": true
                }
            },
            {
                "Application": {
                    "DisplayName": "Steam",
                    "InstallDirectory": steam_dir.display().to_string(),
                    "DriverProfile": steam_dir.join("steam.exe").display().to_string(),
                    "IsCreativeApplication": false
                }
            },
            {
                "Application": {
                    "DisplayName": "Valorant",
                    "Version": "Wegame",
                    "Distributor": "TGP",
                    "InstallDirectory": game_dir.display().to_string(),
                    "DriverProfile": outer_exe.display().to_string(),
                    "ImageFiles": [outer_exe.display().to_string(), inner_exe.display().to_string()],
                    "IsCreativeApplication": false
                }
            }
        ]
    });

    let found = NvidiaAppScanner::scan_json(&json.to_string());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Valorant");
    assert_eq!(found[0].source, LibrarySource::WeGame);
    assert_eq!(found[0].render_exe.as_ref(), Some(&inner_exe));
    assert_eq!(found[0].target_directory, inner_exe.parent().unwrap());
}

#[test]
fn lnk_parser_and_shortcut_scanner_discover_valid_games_only() {
    let dir = TestDir::new("shortcut-scan");
    let game_dir = dir.path().join("IndieHit");
    let game_exe = game_dir
        .join("Binaries")
        .join("Win64")
        .join("IndieHit-Win64-Shipping.exe");
    write_sparse(&game_exe, 15 * 1024 * 1024);

    let non_game_dir = dir.path().join("PlainTool");
    let non_game_exe = non_game_dir.join("PlainTool.exe");
    write_sparse(&non_game_exe, 4 * 1024 * 1024);

    let desktop = dir.path().join("Desktop");
    fs::create_dir_all(&desktop).unwrap();
    fs::write(desktop.join("Indie Hit.lnk"), build_unicode_lnk(&game_exe)).unwrap();
    fs::write(
        desktop.join("Plain Tool.lnk"),
        build_unicode_lnk(&non_game_exe),
    )
    .unwrap();

    let parsed = LnkParser::parse_file(&desktop.join("Indie Hit.lnk")).unwrap();
    assert_eq!(parsed.target, Some(game_exe.clone()));

    let games = ShortcutGameScanner::scan_roots(&[desktop]);
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Indie Hit");
    assert_eq!(games[0].install_directory, game_dir);
    assert_eq!(games[0].render_exe, Some(game_exe));
}

#[test]
fn uninstall_scanner_strips_icon_index_and_filters_non_games() {
    let dir = TestDir::new("uninstall-record");
    let game_dir = dir.path().join("Stellar");
    let exe = game_dir
        .join("Binaries")
        .join("Win64")
        .join("Stellar-Win64-Shipping.exe");
    write_sparse(&exe, 18 * 1024 * 1024);

    let valid = UninstallGameScanner::entry_from_record(&UninstallRecord {
        display_name: "Stellar Demo".to_string(),
        publisher: Some("Indie Studio".to_string()),
        install_location: None,
        display_icon: Some(format!("\"{}\",0", exe.display())),
        uninstall_string: None,
    })
    .unwrap();
    assert_eq!(valid.install_directory, game_dir);
    assert_eq!(valid.render_exe, Some(exe));

    let ms_runtime = UninstallGameScanner::entry_from_record(&UninstallRecord {
        display_name: "Microsoft Visual C++ Redistributable".to_string(),
        publisher: Some("Microsoft Corporation".to_string()),
        install_location: Some(game_dir.display().to_string()),
        display_icon: None,
        uninstall_string: None,
    });
    assert!(ms_runtime.is_none());
}

#[test]
fn launcher_registry_resolves_riot_json_and_nested_loose_scan_finds_rpg_subdir() {
    let dir = TestDir::new("nested-loose");
    let riot_game = dir.path().join("RiotVal");
    let riot_exe = riot_game
        .join("ShooterGame")
        .join("Binaries")
        .join("Win64")
        .join("RiotVal-Win64-Shipping.exe");
    write_sparse(&riot_exe, 25 * 1024 * 1024);

    let riot_json = serde_json::json!({
        "associated_client": {
            (riot_game.display().to_string()): "RiotClient.exe"
        }
    });
    let riot_candidates = LauncherRegistryScanner::parse_riot_installs_json(&riot_json.to_string());
    let riot_games = LauncherRegistryScanner::resolve_candidates(riot_candidates);
    assert_eq!(riot_games.len(), 1);
    assert_eq!(riot_games[0].render_exe, Some(riot_exe));

    // Loose nested category: <root>/Games/RPG/NestedGame
    let nested_game = dir.path().join("Games").join("RPG").join("NestedGame");
    let nested_exe = nested_game.join("NestedGame.exe");
    write_sparse(&nested_exe, 14 * 1024 * 1024);
    write_sparse(&nested_game.join("nvngx_dlss.dll"), 1024);

    let loose = LooseGameScanner::scan(&[dir.path().to_path_buf()]);
    assert!(loose.iter().any(|g| g.install_directory == nested_game));

    // Non-empty explicit helper call ensures LauncherCandidate re-export builds cleanly.
    let _candidate = LauncherCandidate {
        name: "Test".to_string(),
        install_directory: dir.path().to_path_buf(),
        hint_executable: None,
        source: LibrarySource::Loose,
    };
}

fn build_unicode_lnk(target: &Path) -> Vec<u8> {
    let mut header = vec![0_u8; 0x4C];
    header[0..4].copy_from_slice(&0x4C_u32.to_le_bytes());
    header[4..20].copy_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ]);
    // HasLinkInfo (0x02) | IsUnicode (0x80)
    header[20..24].copy_from_slice(&0x82_u32.to_le_bytes());

    let mut path_utf16: Vec<u8> = target
        .to_string_lossy()
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    path_utf16.extend_from_slice(&[0, 0]);

    let info_header_size = 0x24_u32;
    let info_size = info_header_size + path_utf16.len() as u32;
    let mut info = vec![0_u8; info_header_size as usize];
    info[0..4].copy_from_slice(&info_size.to_le_bytes());
    info[4..8].copy_from_slice(&info_header_size.to_le_bytes());
    info[8..12].copy_from_slice(&1_u32.to_le_bytes()); // VolumeIDAndLocalBasePath
    info[0x1C..0x20].copy_from_slice(&info_header_size.to_le_bytes());
    info.extend_from_slice(&path_utf16);

    header.extend_from_slice(&info);
    header
}

fn write_sparse(path: &Path, size: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = File::create(path).unwrap();
    file.set_len(size).unwrap();
}

struct TestDir(PathBuf);

impl TestDir {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fgm-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
