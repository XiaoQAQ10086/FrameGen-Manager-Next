use std::collections::HashSet;
use std::path::Path;

use fgm_domain::library::GraphicsApi;

use crate::library::GraphicsApiDetector;
use crate::pe::PeImports;

use super::proxy_status::{ProxyEntry, ProxyOwner};

/// FrameGen proxy slots in preferred fallback order.
/// `version.dll` / `winmm.dll` / `dbghelp.dll` are preferred ahead of graphics
/// and input hooks (`dxgi.dll`, `d3d12.dll`, `dinput8.dll`) to minimize overlap
/// with ReShade and REFramework.
pub const FRAMEGEN_PROXY_SLOTS: [&str; 6] = [
    "version.dll",
    "winmm.dll",
    "dbghelp.dll",
    "dxgi.dll",
    "d3d12.dll",
    "dinput8.dll",
];

const ENGINE_MODULES: [&str; 4] = [
    "UnityPlayer.dll",
    "engine2.dll",
    "engine.dll",
    "crysystem.dll",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyRecommendation {
    pub recommended_proxy: Option<String>,
    pub imported_proxies: Vec<String>,
    pub detected_api: &'static str,
}

/// Recommends the best available FrameGen proxy DLL and detects the game's
/// graphics API by inspecting PE imports (main EXE + colocated engine DLLs)
/// against currently occupied proxy slots.
pub fn recommend_framegen_proxy(
    target_directory: &Path,
    game_exe: Option<&Path>,
    occupied: &[ProxyEntry],
    avoid_dinput8: bool,
) -> ProxyRecommendation {
    let mut imported_set = HashSet::new();
    if let Some(exe) = game_exe {
        collect_imports(exe, &mut imported_set);
    }
    for engine_dll in ENGINE_MODULES {
        let candidate = target_directory.join(engine_dll);
        if candidate.is_file() {
            collect_imports(&candidate, &mut imported_set);
        }
    }

    let imported_proxies: Vec<String> = FRAMEGEN_PROXY_SLOTS
        .iter()
        .filter(|slot| imported_set.contains(**slot))
        .map(|slot| (*slot).to_string())
        .collect();

    let blocked: HashSet<String> = occupied
        .iter()
        .filter(|entry| entry.owner != ProxyOwner::Framegen)
        .map(|entry| entry.module.to_ascii_lowercase())
        .collect();

    let is_free = |slot: &str| {
        !blocked.contains(slot) && !(avoid_dinput8 && slot.eq_ignore_ascii_case("dinput8.dll"))
    };

    let recommended_proxy = FRAMEGEN_PROXY_SLOTS
        .iter()
        .copied()
        .find(|slot| is_free(slot) && imported_set.contains(*slot))
        .or_else(|| {
            FRAMEGEN_PROXY_SLOTS
                .iter()
                .copied()
                .find(|slot| is_free(slot))
        })
        .map(ToString::to_string);

    let detected_api = game_exe
        .map(|exe| GraphicsApiDetector::detect(exe, target_directory))
        .map_or("unknown", api_wire_name);

    ProxyRecommendation {
        recommended_proxy,
        imported_proxies,
        detected_api,
    }
}

fn collect_imports(path: &Path, into: &mut HashSet<String>) {
    if let Ok(names) = PeImports::read_file(path) {
        for name in names {
            into.insert(name.to_ascii_lowercase());
        }
    }
}

fn api_wire_name(api: GraphicsApi) -> &'static str {
    match api {
        GraphicsApi::Dx12 => "dx12",
        GraphicsApi::Dx11 => "dx11",
        GraphicsApi::Dx10 => "dx10",
        GraphicsApi::Dx9 => "dx9",
        GraphicsApi::Vulkan => "vulkan",
        GraphicsApi::OpenGl => "opengl",
        GraphicsApi::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn entry(module: &str, owner: ProxyOwner) -> ProxyEntry {
        ProxyEntry {
            module: module.to_string(),
            owner,
            owned_by_framegen: owner == ProxyOwner::Framegen,
            is_reshade: owner == ProxyOwner::Dlss5,
        }
    }

    #[test]
    fn prefers_first_free_fallback_when_no_pe_imports_are_available() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fgm-proxy-rec-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();

        let rec = recommend_framegen_proxy(&dir, None, &[], false);
        assert_eq!(rec.recommended_proxy.as_deref(), Some("version.dll"));
        assert_eq!(rec.detected_api, "unknown");

        let occupied = vec![
            entry("version.dll", ProxyOwner::Other),
            entry("dxgi.dll", ProxyOwner::Dlss5),
        ];
        let rec2 = recommend_framegen_proxy(&dir, None, &occupied, true);
        assert_eq!(rec2.recommended_proxy.as_deref(), Some("winmm.dll"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skips_dinput8_when_reframework_auto_install_is_requested() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fgm-proxy-rec-ref-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();

        let occupied = vec![
            entry("version.dll", ProxyOwner::Other),
            entry("winmm.dll", ProxyOwner::Other),
            entry("dbghelp.dll", ProxyOwner::Other),
            entry("dxgi.dll", ProxyOwner::Dlss5),
            entry("d3d12.dll", ProxyOwner::Other),
        ];
        let rec_avoid = recommend_framegen_proxy(&dir, None, &occupied, true);
        assert_eq!(rec_avoid.recommended_proxy, None);
        let rec_allow = recommend_framegen_proxy(&dir, None, &occupied, false);
        assert_eq!(rec_allow.recommended_proxy.as_deref(), Some("dinput8.dll"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
