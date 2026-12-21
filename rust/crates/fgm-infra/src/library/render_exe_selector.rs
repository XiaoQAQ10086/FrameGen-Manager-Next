use std::path::Path;

use crate::pe::PeImports;
use crate::smooth_motion::{PeArch, detect_pe_arch};

use super::render_exe::RenderExe;

const MAX_DEPTH: usize = 5;
const MAX_ENTRIES: usize = 30_000;
const MIN_EXE_SIZE: u64 = 64 * 1024;
const EXCLUDED_PARTS: [&str; 49] = [
    "unins",
    "vcredist",
    "dxsetup",
    "dxwebsetup",
    "crashreport",
    "crashhandler",
    "crashsender",
    "crashpad",
    "bugsplat",
    "unitycrashhandler",
    "unrealcefsubprocess",
    "epicwebhelper",
    "zfgamebrowser",
    "qtwebengineprocess",
    "cefsubprocess",
    "cefprocess",
    "webhelper",
    "eossdk",
    "easyanticheat",
    "eaclauncher",
    "start_protected_game",
    "eaanticheat",
    "beservice",
    "ace-service",
    "ace-setup",
    "battleye",
    "prereq",
    "installer",
    "subprocess",
    "helper",
    "launcher",
    "bootstrap",
    "dowser",
    "touchup",
    "cleanup",
    "modengine",
    "patcher",
    "updater",
    "vconsole",
    "playrdr2",
    "playgtav",
    "gtavlauncher",
    "rockstarlauncher",
    "socialclub",
    "configtool",
    "configurator",
    "diagnostics",
    "dedicatedserver",
    "overlay",
];

/// Scores a game directory's executables and picks the most likely render EXE.
pub struct RenderExeSelector;

impl RenderExeSelector {
    pub fn select(install_directory: &Path) -> Option<RenderExe> {
        if !install_directory.is_dir() {
            return None;
        }

        let install_name = install_directory
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
        let mut stack = vec![(install_directory.to_path_buf(), 0_usize)];
        let mut entries_seen = 0_usize;
        let mut best: Option<RenderExe> = None;

        while let Some((directory, depth)) = stack.pop() {
            let Ok(read_dir) = std::fs::read_dir(&directory) else {
                continue;
            };

            for entry in read_dir.flatten() {
                entries_seen += 1;
                if entries_seen > MAX_ENTRIES {
                    return best.filter(|candidate| candidate.score > 0);
                }

                let path = entry.path();
                let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if is_reparse_point(&metadata) {
                    continue;
                }

                if metadata.is_dir() {
                    if depth < MAX_DEPTH {
                        let name = path
                            .file_name()
                            .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
                        if !is_excluded_directory(&name) {
                            stack.push((path, depth + 1));
                        }
                    }
                    continue;
                }

                if !metadata.is_file() || metadata.len() < MIN_EXE_SIZE {
                    continue;
                }
                if path
                    .extension()
                    .is_none_or(|extension| !extension.eq_ignore_ascii_case("exe"))
                {
                    continue;
                }

                let file_name = path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
                if EXCLUDED_PARTS.iter().any(|part| file_name.contains(part)) {
                    continue;
                }

                let score = score_executable(&path, &install_name, metadata.len());
                let candidate = RenderExe {
                    path,
                    score,
                    size: metadata.len(),
                };
                if best.as_ref().is_none_or(|current| {
                    candidate.score > current.score
                        || (candidate.score == current.score && candidate.size > current.size)
                }) {
                    best = Some(candidate);
                }
            }
        }

        best.filter(|candidate| candidate.score > 0)
    }
}

fn score_executable(path: &Path, install_name: &str, size: u64) -> i32 {
    let file_name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
    let stem = path
        .file_stem()
        .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
    let parent = path
        .parent()
        .and_then(Path::file_name)
        .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
    let grandparent = path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
    let great_grandparent = path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());

    let mut score = 0;
    if file_name.ends_with("-win64-shipping.exe") {
        score += 50;
    } else if file_name.ends_with("-win32-shipping.exe") {
        score += 20;
    }

    if matches!(
        parent.as_str(),
        "win64" | "wingdk" | "x64" | "win_x64" | "x86_64"
    ) {
        score += 10;
        if matches!(grandparent.as_str(), "binaries" | "bin" | "retail") {
            score += 15;
            if great_grandparent == stem {
                score += 15;
            }
        }
    } else if matches!(parent.as_str(), "win32" | "x86")
        && matches!(grandparent.as_str(), "binaries" | "bin")
    {
        score += 8;
    }

    let norm_install = normalize_ident(install_name);
    let norm_stem = normalize_ident(&stem);
    if !norm_install.is_empty() && norm_install == norm_stem {
        score += 20;
    } else if norm_install.len() >= 4
        && norm_stem.len() >= 4
        && (norm_stem.contains(&norm_install) || norm_install.contains(&norm_stem))
    {
        score += 8;
    }

    if file_name.contains("dx12") || file_name.contains("d3d12") {
        score += 6;
    } else if file_name.contains("vulkan") || file_name.contains("_vk") || file_name.contains("-vk")
    {
        score += 4;
    }

    if size > 10 * 1024 * 1024 {
        score += 15;
    } else if size > 2 * 1024 * 1024 {
        score += 3;
    }

    score += pe_and_sibling_bonus(path, size);
    score
}

fn normalize_ident(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn pe_and_sibling_bonus(path: &Path, size: u64) -> i32 {
    let mut bonus = 0_i32;
    if let Some(dir) = path.parent() {
        if has_sibling_upscaler_or_directstorage(dir) {
            bonus += 25;
        } else if has_sibling_game_runtime(dir) {
            bonus += 15;
        }
    }
    if detect_pe_arch(path) == PeArch::X64 {
        bonus += 12;
    }
    let Ok(imports) = PeImports::read_file(path) else {
        return bonus;
    };
    let lower: Vec<String> = imports
        .into_iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let has_3d = lower.iter().any(|name| {
        matches!(
            name.as_str(),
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
    let has_gui_launcher = lower.iter().any(|name| {
        matches!(
            name.as_str(),
            "mscoree.dll"
                | "libcef.dll"
                | "chrome_elf.dll"
                | "webview2loader.dll"
                | "qt5core.dll"
                | "qt6core.dll"
                | "qt5gui.dll"
                | "qt6gui.dll"
                | "qt5widgets.dll"
                | "qt6widgets.dll"
                | "node.dll"
                | "wpfgfx_cor3.dll"
                | "presentationnative_cor3.dll"
        )
    });
    if has_3d {
        bonus += 25;
        if lower.iter().any(|name| {
            name == "dxgi.dll"
                || name.starts_with("xinput")
                || name.starts_with("xaudio2")
                || name.starts_with("dinput")
                || name.starts_with("d3dcompiler")
                || name == "dsound.dll"
        }) {
            bonus += 10;
        }
    } else if has_gui_launcher {
        bonus -= 40;
    } else if size >= 2 * 1024 * 1024 && lower.iter().any(|name| name == "dxgi.dll") {
        bonus += 8;
    } else if size < 2 * 1024 * 1024 {
        bonus -= 25;
    }
    bonus
}

fn has_sibling_upscaler_or_directstorage(dir: &Path) -> bool {
    const HIGH_CONFIDENCE: [&str; 11] = [
        "nvngx_dlss.dll",
        "nvngx_dlssg.dll",
        "nvngx_dlssd.dll",
        "sl.interposer.dll",
        "sl.dlss.dll",
        "sl.dlss_g.dll",
        "libxess.dll",
        "amd_fidelityfx_dx12.dll",
        "amd_fidelityfx_vk.dll",
        "dstorage.dll",
        "dstoragecore.dll",
    ];
    HIGH_CONFIDENCE.iter().any(|file| dir.join(file).is_file())
}

fn has_sibling_game_runtime(dir: &Path) -> bool {
    const RUNTIMES: [&str; 8] = [
        "UnityPlayer.dll",
        "GameAssembly.dll",
        "engine2.dll",
        "crysystem.dll",
        "bink2w64.dll",
        "fmodstudio.dll",
        "steam_api64.dll",
        "EOSSDK-Win64-Shipping.dll",
    ];
    RUNTIMES.iter().any(|file| dir.join(file).is_file())
}

fn is_excluded_directory(name: &str) -> bool {
    matches!(
        name,
        "_commonredist"
            | "__installer"
            | "installer"
            | "directx"
            | "vcredist"
            | "dotnet"
            | "_redist"
            | "easyanticheat"
            | "anticheatexpert"
            | "battleye"
            | "vanguard"
            | "xigncode"
            | "wellbia"
            | "gameguard"
            | "redist"
            | "redistributables"
            | "support"
            | "engine"
            | "launcher"
            | "launchers"
            | "redprelauncher"
            | "crashreporter"
            | "crashpad"
            | "bugsplat"
            | "cef"
            | "webhelper"
            | "browser"
            | "sdk"
            | "tools"
            | "dedicatedserver"
            | "platform"
            | "platforms"
            | "steam"
            | "eos"
            | "epic"
            | "uplay"
            | "ubisoft"
            | "origin"
            | "rockstar"
            | "socialclub"
            | "portal"
            | "extras"
            | "overlay"
            | "overlays"
            | "mods"
            | "plugins"
            | "thirdparty"
            | "third_party"
            | "dependencies"
            | "prereqs"
            | "diagnostics"
            | "benchmark"
            | "benchmarks"
            | "editor"
            | "modtools"
            | "modkit"
            | "devkit"
            | "docs"
            | "documentation"
            | "manual"
            | "soundtrack"
            | "artbook"
            | "bonus"
            | "logs"
            | "cache"
            | "saves"
            | "dumps"
    )
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}
