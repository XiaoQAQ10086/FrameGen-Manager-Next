use std::path::Path;

use fgm_domain::library::GraphicsApi;

use crate::pe::PeImports;

const WRAPPER_DLLS: [&str; 4] = ["dxgi.dll", "d3d12.dll", "d3d11.dll", "d3d9.dll"];
const ENGINE_SUBDIRS: [&str; 4] = ["", "Plugins", "bin", "Binaries/Win64"];
const ENGINE_DLLS: [&str; 4] = [
    "unityplayer.dll",
    "engine2.dll",
    "engine.dll",
    "crysystem.dll",
];

/// Detects the graphics API from wrapper DLLs, ReShade logs, filename tokens,
/// PE imports (including delay-load), and colocated runtime/engine DLLs.
pub struct GraphicsApiDetector;

impl GraphicsApiDetector {
    pub fn detect(executable: &Path, install_directory: &Path) -> GraphicsApi {
        let mut dirs: Vec<&Path> = Vec::with_capacity(2);
        if let Some(exe_dir) = executable.parent() {
            dirs.push(exe_dir);
        }
        if !dirs.contains(&install_directory) {
            dirs.push(install_directory);
        }

        for dir in &dirs {
            if let Some(api) = api_from_reshade_log(dir) {
                return api;
            }
        }

        for dir in &dirs {
            if wrapper_is_vulkan(dir) {
                return GraphicsApi::Vulkan;
            }
        }

        if let Some(api) = api_from_tokens(executable) {
            return api;
        }

        if let Some(api) = api_from_imports(executable) {
            return api;
        }

        for dir in &dirs {
            if let Some(api) = api_from_runtime_dlls(dir) {
                return api;
            }
        }

        for dir in &dirs {
            for subdir in ENGINE_SUBDIRS {
                let base = if subdir.is_empty() {
                    dir.to_path_buf()
                } else {
                    dir.join(subdir)
                };
                for dll in ENGINE_DLLS {
                    let path = base.join(dll);
                    if !path.is_file() {
                        continue;
                    }
                    if let Some(api) = api_from_tokens(&path).or_else(|| api_from_imports(&path)) {
                        return api;
                    }
                }
            }
        }

        GraphicsApi::Unknown
    }
}

fn api_from_reshade_log(install_directory: &Path) -> Option<GraphicsApi> {
    let log_path = install_directory.join("ReShade.log");
    let mut file = std::fs::File::open(log_path).ok()?;
    let mut buf = [0_u8; 8192];
    let n = std::io::Read::read(&mut file, &mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]).to_lowercase();
    if !text.contains("reshade") {
        return None;
    }
    if text.contains("direct3d 12") || text.contains("d3d12") {
        return Some(GraphicsApi::Dx12);
    }
    if text.contains("vulkan") {
        return Some(GraphicsApi::Vulkan);
    }
    if text.contains("direct3d 11") || text.contains("d3d11") {
        return Some(GraphicsApi::Dx11);
    }
    if text.contains("direct3d 10") || text.contains("d3d10") {
        return Some(GraphicsApi::Dx10);
    }
    if text.contains("direct3d 9") || text.contains("d3d9") {
        return Some(GraphicsApi::Dx9);
    }
    if text.contains("opengl") {
        return Some(GraphicsApi::OpenGl);
    }
    None
}

fn wrapper_is_vulkan(install_directory: &Path) -> bool {
    WRAPPER_DLLS.iter().any(|dll| {
        imports(&install_directory.join(dll))
            .iter()
            .any(|name| name == "vulkan-1.dll")
    })
}

fn api_from_tokens(path: &Path) -> Option<GraphicsApi> {
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    let tokens: Vec<&str> = stem
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();

    if tokens
        .iter()
        .any(|token| matches!(*token, "d3d12" | "dx12"))
    {
        return Some(GraphicsApi::Dx12);
    }
    if tokens.iter().any(|token| matches!(*token, "vulkan" | "vk")) {
        return Some(GraphicsApi::Vulkan);
    }
    if tokens
        .iter()
        .any(|token| matches!(*token, "d3d11" | "dx11"))
    {
        return Some(GraphicsApi::Dx11);
    }
    if tokens
        .iter()
        .any(|token| matches!(*token, "d3d10" | "dx10"))
    {
        return Some(GraphicsApi::Dx10);
    }
    if tokens.iter().any(|token| matches!(*token, "d3d9" | "dx9")) {
        return Some(GraphicsApi::Dx9);
    }
    if tokens.iter().any(|token| matches!(*token, "opengl" | "gl")) {
        return Some(GraphicsApi::OpenGl);
    }
    None
}

fn api_from_imports(path: &Path) -> Option<GraphicsApi> {
    let imports = imports(path);
    if imports
        .iter()
        .any(|name| name == "d3d12.dll" || name == "d3d12core.dll")
    {
        return Some(GraphicsApi::Dx12);
    }
    if imports.iter().any(|name| name == "vulkan-1.dll") {
        return Some(GraphicsApi::Vulkan);
    }
    if imports.iter().any(|name| name == "d3d11.dll") {
        return Some(GraphicsApi::Dx11);
    }
    if imports
        .iter()
        .any(|name| name == "d3d10.dll" || name == "d3d10_1.dll")
    {
        return Some(GraphicsApi::Dx10);
    }
    if imports.iter().any(|name| name == "d3d9.dll") {
        return Some(GraphicsApi::Dx9);
    }
    if imports.iter().any(|name| name == "opengl32.dll") {
        return Some(GraphicsApi::OpenGl);
    }
    None
}

fn api_from_runtime_dlls(install_directory: &Path) -> Option<GraphicsApi> {
    if install_directory.join("vulkan-1.dll").is_file() {
        return Some(GraphicsApi::Vulkan);
    }
    if install_directory.join("d3d12.dll").is_file()
        || install_directory.join("D3D12Core.dll").is_file()
        || install_directory
            .join("D3D12")
            .join("D3D12Core.dll")
            .is_file()
    {
        return Some(GraphicsApi::Dx12);
    }
    None
}

fn imports(path: &Path) -> Vec<String> {
    if !path.is_file() {
        return Vec::new();
    }
    PeImports::read_file(path)
        .unwrap_or_default()
        .into_iter()
        .map(|name| name.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fgm-api-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_api_from_reshade_log() {
        let dir = unique_dir("reshade-log");
        let exe = dir.join("Game.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        std::fs::write(
            dir.join("ReShade.log"),
            "Initializing crosire's ReShade...\nHooking Direct3D 11 device\n",
        )
        .unwrap();

        assert_eq!(GraphicsApiDetector::detect(&exe, &dir), GraphicsApi::Dx11);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn detects_dx12_from_agility_sdk_core_dll() {
        let dir = unique_dir("agility");
        let exe = dir.join("Game.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        std::fs::create_dir_all(dir.join("D3D12")).unwrap();
        std::fs::write(dir.join("D3D12").join("D3D12Core.dll"), b"MZ").unwrap();

        assert_eq!(GraphicsApiDetector::detect(&exe, &dir), GraphicsApi::Dx12);
        let _ = std::fs::remove_dir_all(dir);
    }
}
