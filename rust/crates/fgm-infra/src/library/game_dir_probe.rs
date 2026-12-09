use std::path::{Path, PathBuf};

use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};

use crate::fs::DeploymentKey;
use crate::pe::PeImports;

use super::graphics_api_detector::GraphicsApiDetector;

const IGNORED_PATH_SEGMENTS: [&str; 33] = [
    "\\windows\\",
    "\\$recycle.bin\\",
    "\\system volume information\\",
    "\\programdata\\",
    "\\downloads\\",
    "\\nvidia corporation\\",
    "\\amd\\",
    "\\intel\\",
    "\\microsoft\\",
    "\\google\\",
    "\\mozilla\\",
    "\\adobe\\",
    "\\jetbrains\\",
    "\\vscode\\",
    "\\microsoft vs code\\",
    "\\nodejs\\",
    "\\python\\",
    "\\node_modules\\",
    "\\target\\",
    "\\tencent\\qq",
    "\\tencent\\wechat",
    "\\wechat\\",
    "\\dingtalk\\",
    "\\obs-studio\\",
    "\\battle.net\\",
    "\\暴雪战网\\",
    "\\wallpaper_engine\\",
    "\\lossless scaling\\",
    "\\blender",
    "\\jianyingpro",
    "\\msi afterburner",
    "\\rivatuner",
    "\\antigravity",
];

const NON_GAME_EXE_STEMS: [&str; 44] = [
    "steam",
    "epicgameslauncher",
    "upc",
    "ubisoftconnect",
    "eadesktop",
    "origin",
    "battle.net",
    "battle.net launcher",
    "blizzardbrowser",
    "gog galaxy",
    "galaxyclient",
    "riotclientservices",
    "wegame",
    "tgp_daemon",
    "hyp",
    "chrome",
    "msedge",
    "firefox",
    "qq",
    "wechat",
    "weixin",
    "jianyingpro",
    "workbuddy",
    "antigravity",
    "gtwall",
    "todesk",
    "sunlogin",
    "parsec",
    "anydesk",
    "rustdesk",
    "teamviewer",
    "moonlight",
    "mpv",
    "vlc",
    "potplayer",
    "potplayermini64",
    "mpc-hc64",
    "obs64",
    "ffmpeg",
    "blender",
    "furmark",
    "losslessscaling",
    "wallpaper32",
    "wallpaper64",
];

const GAME_MARKERS: [&str; 17] = [
    "UnityPlayer.dll",
    "GameAssembly.dll",
    "nvngx_dlss.dll",
    "nvngx_dlssg.dll",
    "libxess.dll",
    "amd_fidelityfx_dx12.dll",
    "amd_fidelityfx_vk.dll",
    "steam_api64.dll",
    "steam_api.dll",
    "EOSSDK-Win64-Shipping.dll",
    "Galaxy64.dll",
    "uplay_r1_loader64.dll",
    "uplay_r2_loader64.dll",
    "crysystem.dll",
    "bink2w64.dll",
    "fmod.dll",
    "fmodstudio.dll",
];

/// Filters out desktop apps/launchers and resolves canonical game roots.
pub struct GameDirProbe;

impl GameDirProbe {
    /// Rejects Windows system folders, IDE/dev trees, and known desktop apps.
    pub fn is_ignored_path(path: &Path) -> bool {
        let lower = format!(
            "\\{}\\",
            path.to_string_lossy().replace('/', "\\").to_lowercase()
        );
        if IGNORED_PATH_SEGMENTS
            .iter()
            .any(|segment| lower.contains(segment))
        {
            return true;
        }
        let is_exe_non_game = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| {
                let s = stem.to_ascii_lowercase();
                NON_GAME_EXE_STEMS.iter().any(|blocked| s == *blocked)
            });
        is_exe_non_game || has_desktop_ui_framework(path)
    }

    /// True when `directory` + `render_exe` carry credible 3D game signals and
    /// are not Qt/Electron/CEF/browser desktop applications.
    pub fn has_game_evidence(directory: &Path, render_exe: &Path) -> bool {
        if Self::is_ignored_path(directory) || Self::is_ignored_path(render_exe) {
            return false;
        }
        let target_dir = render_exe.parent().unwrap_or(directory);
        if has_desktop_ui_framework(directory) || has_desktop_ui_framework(target_dir) {
            return false;
        }
        if has_structural_game_markers(directory, render_exe, target_dir) {
            return true;
        }
        let api = GraphicsApiDetector::detect(render_exe, directory);
        if api == GraphicsApi::Unknown {
            return false;
        }
        let size = std::fs::metadata(render_exe)
            .map(|meta| meta.len())
            .unwrap_or(0);
        size >= 8 * 1024 * 1024 && has_primary_graphics_and_game_runtime_imports(render_exe)
    }

    /// Walks upward from an inner rendering binary (`Binaries\Win64`, `bin\win64`)
    /// so shortcut/uninstall discovery converges on the game's true root folder.
    pub fn resolve_root_from_exe(executable: &Path) -> Option<PathBuf> {
        let mut dir = executable.parent()?.to_path_buf();
        if is_drive_root(&dir) {
            return None;
        }
        if let Some(root) = climb_known_layout(&dir) {
            dir = root;
        }
        (!is_drive_root(&dir)).then_some(dir)
    }

    pub fn has_launcher_stem(executable: &Path) -> bool {
        let Some(name) = executable.file_name().and_then(|value| value.to_str()) else {
            return false;
        };
        let lower = name.to_ascii_lowercase();
        [
            "launcher",
            "unins",
            "setup",
            "installer",
            "helper",
            "updater",
            "patcher",
            "bootstrap",
            "dowser",
            "start_protected_game",
            "crashhandler",
            "crashsender",
            "crashpad",
            "bugsplat",
            "touchup",
            "cleanup",
            "modengine",
        ]
        .iter()
        .any(|part| lower.contains(part))
    }

    pub fn build_entry(
        name: String,
        source: LibrarySource,
        install_directory: PathBuf,
        render_exe: PathBuf,
    ) -> Option<GameEntry> {
        let target_directory = render_exe
            .parent()
            .map_or_else(|| install_directory.clone(), Path::to_path_buf);
        let graphics_api = GraphicsApiDetector::detect(&render_exe, &install_directory);
        let key = DeploymentKey::for_path(&install_directory).ok()?;
        let prefix = if source == LibrarySource::WeGame {
            "wegame"
        } else {
            "loose"
        };
        Some(GameEntry {
            id: format!("{prefix}:{key}"),
            name,
            source,
            install_directory,
            render_exe: Some(render_exe),
            target_directory,
            graphics_api,
            app_id: None,
            is_manual: false,
        })
    }
}

fn has_desktop_ui_framework(dir: &Path) -> bool {
    let probe = if dir.is_file() {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let has_qt = probe.join("Qt5Core.dll").is_file()
        || probe.join("Qt6Core.dll").is_file()
        || probe.join("Qt").is_dir();
    let has_electron = probe.join("resources").join("app.asar").is_file();
    let has_cef_only = (probe.join("libcef.dll").is_file() || probe.join("cef").is_dir())
        && !probe.join("Engine").is_dir()
        && !GAME_MARKERS.iter().any(|m| probe.join(m).is_file());
    has_qt || has_electron || has_cef_only
}

fn has_structural_game_markers(directory: &Path, render_exe: &Path, target_dir: &Path) -> bool {
    let exe_name = render_exe
        .file_name()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if exe_name.ends_with("-win64-shipping.exe") || exe_name.ends_with("-win32-shipping.exe") {
        return true;
    }
    if directory.join("Engine").join("Binaries").is_dir() {
        return true;
    }
    if let Some(stem) = render_exe.file_stem().and_then(|s| s.to_str())
        && directory.join(format!("{stem}_Data")).is_dir()
    {
        return true;
    }
    let parent_name = target_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let grandparent_name = target_dir
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if parent_name.eq_ignore_ascii_case("win64")
        && grandparent_name.eq_ignore_ascii_case("binaries")
    {
        return true;
    }
    GAME_MARKERS
        .iter()
        .any(|marker| target_dir.join(marker).is_file() || directory.join(marker).is_file())
}

fn has_primary_graphics_and_game_runtime_imports(executable: &Path) -> bool {
    let Ok(imports) = PeImports::read_file(executable) else {
        return false;
    };
    let lower: Vec<String> = imports
        .into_iter()
        .map(|m| m.to_ascii_lowercase())
        .collect();
    if lower
        .iter()
        .any(|m| m.starts_with("avcodec") || m.starts_with("avformat") || m == "libvlc.dll")
    {
        return false;
    }
    let has_3d = lower.iter().any(|m| {
        matches!(
            m.as_str(),
            "d3d12.dll"
                | "d3d12core.dll"
                | "vulkan-1.dll"
                | "d3d11.dll"
                | "d3d10.dll"
                | "d3d10_1.dll"
                | "d3d9.dll"
                | "opengl32.dll"
        )
    });
    let has_game_support = lower.iter().any(|m| {
        m.starts_with("xinput")
            || m.starts_with("dinput")
            || m.starts_with("xaudio2")
            || m.starts_with("d3dcompiler")
            || m == "dsound.dll"
    });
    has_3d && has_game_support
}

fn climb_known_layout(dir: &Path) -> Option<PathBuf> {
    let name = dir.file_name()?.to_str()?;
    let parent = dir.parent()?;
    let parent_name = parent.file_name().and_then(|s| s.to_str())?;
    if (name.eq_ignore_ascii_case("win64") || name.eq_ignore_ascii_case("win32"))
        && parent_name.eq_ignore_ascii_case("binaries")
    {
        let project = parent.parent()?;
        if let Some(game) = project.parent()
            && !is_drive_root(game)
            && !is_container_folder_name(game)
            && (game.join("Engine").is_dir() || has_direct_exe(game))
        {
            return Some(game.to_path_buf());
        }
        if !is_drive_root(project) {
            return Some(project.to_path_buf());
        }
    }
    if (name.eq_ignore_ascii_case("win64") || name.eq_ignore_ascii_case("x64"))
        && parent_name.eq_ignore_ascii_case("bin")
    {
        let up2 = parent.parent()?;
        if up2
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("game"))
            && let Some(up3) = up2.parent()
            && !is_drive_root(up3)
            && !is_container_folder_name(up3)
        {
            return Some(up3.to_path_buf());
        }
        if !is_drive_root(up2) && !is_container_folder_name(up2) {
            return Some(up2.to_path_buf());
        }
    }
    None
}

fn has_direct_exe(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().take(64).any(|entry| {
        let p = entry.path();
        p.is_file()
            && p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    })
}

fn is_container_folder_name(dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "games"
            | "game"
            | "my games"
            | "steamlibrary"
            | "common"
            | "gog games"
            | "epic games"
            | "origin games"
            | "repacks"
            | "tencent games"
            | "riot games"
            | "program files"
            | "program files (x86)"
            | "游戏"
            | "单机游戏"
            | "游戏库"
    )
}

fn is_drive_root(path: &Path) -> bool {
    path.parent().is_none()
}
