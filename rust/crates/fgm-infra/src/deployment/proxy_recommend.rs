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

/// Frayxel (OptiScaler FXFG) proxy slots in preferred order.
pub const FRAYXEL_PROXY_SLOTS_ORDER: [&str; 5] = [
    "dxgi.dll",
    "version.dll",
    "winmm.dll",
    "dbghelp.dll",
    "d3d12.dll",
];

/// Smooth Motion proxy slots in preferred order (`version.dll` is direct; rest use UAL).
pub const SM_PROXY_SLOTS_ORDER: [&str; 5] = [
    "version.dll",
    "winmm.dll",
    "dinput8.dll",
    "d3d11.dll",
    "dsound.dll",
];

/// ANR proxy slots in preferred order.
pub const ANR_PROXY_SLOTS: [&str; 3] = ["dxgi.dll", "winmm.dll", "version.dll"];

const ENGINE_MODULES: [&str; 4] = [
    "UnityPlayer.dll",
    "engine2.dll",
    "engine.dll",
    "crysystem.dll",
];

const KNOWN_PROXY_FILENAMES: [&str; 11] = [
    "version.dll",
    "winmm.dll",
    "dbghelp.dll",
    "dinput8.dll",
    "dxgi.dll",
    "d3d9.dll",
    "d3d10.dll",
    "d3d11.dll",
    "d3d12.dll",
    "dsound.dll",
    "opengl32.dll",
];

const MAX_SIBLING_DLLS: usize = 24;

/// Eager and delay-loaded DLLs resolved for a game executable and its 1-hop
/// local sibling DLLs, enriched with Windows loader transitive rules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameImportProfile {
    pub eager: HashSet<String>,
    pub delayed: HashSet<String>,
}

impl GameImportProfile {
    pub fn inspect(target_directory: &Path, game_exe: Option<&Path>) -> Self {
        let mut profile = Self::default();
        let mut sibling_candidates = Vec::new();
        let mut seen_siblings = HashSet::new();

        if let Some(exe) = game_exe
            && let Ok(groups) = PeImports::read_file_grouped(exe)
        {
            for name in &groups.eager {
                let lower = name.to_ascii_lowercase();
                if is_local_sibling_candidate(&lower) && seen_siblings.insert(lower.clone()) {
                    sibling_candidates.push(name.clone());
                }
            }
            profile.merge(groups.eager, groups.delayed);
        }

        for engine_dll in ENGINE_MODULES {
            let lower = engine_dll.to_ascii_lowercase();
            if seen_siblings.insert(lower) {
                sibling_candidates.push(engine_dll.to_string());
            }
        }

        let mut inspected = 0_usize;
        for name in sibling_candidates {
            if inspected >= MAX_SIBLING_DLLS {
                break;
            }
            let candidate = target_directory.join(&name);
            if !candidate.is_file() {
                continue;
            }
            inspected += 1;
            if let Ok(groups) = PeImports::read_file_grouped(&candidate) {
                profile.merge(groups.eager, groups.delayed);
            }
        }

        profile.expand_windows_chains();
        profile
    }

    pub fn from_sets<I, J, S1, S2>(eager: I, delayed: J) -> Self
    where
        I: IntoIterator<Item = S1>,
        J: IntoIterator<Item = S2>,
        S1: AsRef<str>,
        S2: AsRef<str>,
    {
        let mut profile = Self::default();
        profile.merge(
            eager.into_iter().map(|s| s.as_ref().to_string()),
            delayed.into_iter().map(|s| s.as_ref().to_string()),
        );
        profile.expand_windows_chains();
        profile
    }

    fn merge(
        &mut self,
        eager: impl IntoIterator<Item = String>,
        delayed: impl IntoIterator<Item = String>,
    ) {
        for name in eager {
            let lower = name.to_ascii_lowercase();
            self.delayed.remove(&lower);
            self.eager.insert(lower);
        }
        for name in delayed {
            let lower = name.to_ascii_lowercase();
            if !self.eager.contains(&lower) {
                self.delayed.insert(lower);
            }
        }
    }

    /// On Windows, `d3d11.dll`, `d3d12.dll`, `d3d10.dll`, and `d3d12core.dll`
    /// unconditionally load `dxgi.dll` (and `d3d12core.dll` pairs with `d3d12.dll`).
    /// Since none of them are in `KnownDLLs`, Windows resolves them from the
    /// game directory first.
    fn expand_windows_chains(&mut self) {
        if self.eager.contains("d3d12core.dll") {
            self.eager.insert("d3d12.dll".to_string());
            self.delayed.remove("d3d12.dll");
        }
        if [
            "d3d12.dll",
            "d3d12core.dll",
            "d3d11.dll",
            "d3d10.dll",
            "d3d10_1.dll",
        ]
        .iter()
        .any(|name| self.eager.contains(*name))
        {
            self.eager.insert("dxgi.dll".to_string());
            self.delayed.remove("dxgi.dll");
        } else if [
            "d3d12.dll",
            "d3d12core.dll",
            "d3d11.dll",
            "d3d10.dll",
            "d3d10_1.dll",
        ]
        .iter()
        .any(|name| self.delayed.contains(*name))
            && !self.eager.contains("dxgi.dll")
        {
            self.delayed.insert("dxgi.dll".to_string());
        }
    }

    /// Picks the highest-priority unoccupied slot across 3 tiers:
    /// 1. Eagerly loaded by the game (guaranteed loaded at process startup).
    /// 2. Delay-loaded (preferring non-crash-only slots ahead of `dbghelp.dll`).
    /// 3. Priority-order fallback (for packed/DRM EXEs with obscured imports).
    ///
    /// Returns `None` when every candidate slot is blocked.
    pub fn recommend_slot(
        &self,
        slots: &[&str],
        occupied: &[ProxyEntry],
        own_owner: ProxyOwner,
        avoid_dinput8: bool,
    ) -> Option<String> {
        let blocked: HashSet<String> = occupied
            .iter()
            .filter(|entry| entry.owner != own_owner)
            .map(|entry| entry.module.to_ascii_lowercase())
            .collect();

        let is_free = |slot: &str| {
            let lower = slot.to_ascii_lowercase();
            !blocked.contains(&lower) && !(avoid_dinput8 && lower == "dinput8.dll")
        };

        // Tier 1: eagerly imported (or guaranteed loaded via system graphics chain).
        if let Some(slot) = slots
            .iter()
            .copied()
            .find(|slot| is_free(slot) && self.eager.contains(&slot.to_ascii_lowercase()))
        {
            return Some(slot.to_string());
        }

        // Tier 2a: delay-loaded non-crash-dump slots.
        if let Some(slot) = slots.iter().copied().find(|slot| {
            let lower = slot.to_ascii_lowercase();
            is_free(slot) && lower != "dbghelp.dll" && self.delayed.contains(&lower)
        }) {
            return Some(slot.to_string());
        }

        // Tier 2b: delay-loaded `dbghelp.dll`.
        if let Some(slot) = slots
            .iter()
            .copied()
            .find(|slot| is_free(slot) && self.delayed.contains(&slot.to_ascii_lowercase()))
        {
            return Some(slot.to_string());
        }

        // Tier 3: first unoccupied slot in priority order (packed/obfuscated EXE fallback).
        slots
            .iter()
            .copied()
            .find(|slot| is_free(slot))
            .map(ToString::to_string)
    }

    pub fn imported_in_order(&self, slots: &[&str]) -> Vec<String> {
        slots
            .iter()
            .filter(|slot| {
                let lower = slot.to_ascii_lowercase();
                self.eager.contains(&lower) || self.delayed.contains(&lower)
            })
            .map(|slot| (*slot).to_string())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyRecommendation {
    pub recommended_proxy: Option<String>,
    pub imported_proxies: Vec<String>,
    pub detected_api: &'static str,
}

/// Recommends the best available FrameGen proxy DLL and detects the game's
/// graphics API by inspecting grouped PE imports against occupied slots.
pub fn recommend_framegen_proxy(
    target_directory: &Path,
    game_exe: Option<&Path>,
    occupied: &[ProxyEntry],
    avoid_dinput8: bool,
) -> ProxyRecommendation {
    let profile = GameImportProfile::inspect(target_directory, game_exe);
    recommend_framegen_proxy_with_profile(
        &profile,
        target_directory,
        game_exe,
        occupied,
        avoid_dinput8,
    )
}

pub fn recommend_framegen_proxy_with_profile(
    profile: &GameImportProfile,
    target_directory: &Path,
    game_exe: Option<&Path>,
    occupied: &[ProxyEntry],
    avoid_dinput8: bool,
) -> ProxyRecommendation {
    let recommended_proxy = profile.recommend_slot(
        &FRAMEGEN_PROXY_SLOTS,
        occupied,
        ProxyOwner::Framegen,
        avoid_dinput8,
    );
    let imported_proxies = profile.imported_in_order(&FRAMEGEN_PROXY_SLOTS);
    let detected_api = game_exe
        .map(|exe| GraphicsApiDetector::detect(exe, target_directory))
        .map_or("unknown", api_wire_name);

    ProxyRecommendation {
        recommended_proxy,
        imported_proxies,
        detected_api,
    }
}

pub fn recommend_frayxel_proxy(
    target_directory: &Path,
    game_exe: Option<&Path>,
    occupied: &[ProxyEntry],
) -> Option<String> {
    let profile = GameImportProfile::inspect(target_directory, game_exe);
    profile.recommend_slot(
        &FRAYXEL_PROXY_SLOTS_ORDER,
        occupied,
        ProxyOwner::Frayxel,
        false,
    )
}

pub fn recommend_sm_proxy_for_entries(
    target_directory: &Path,
    game_exe: Option<&Path>,
    occupied: &[ProxyEntry],
    avoid_dinput8: bool,
) -> Option<String> {
    let profile = GameImportProfile::inspect(target_directory, game_exe);
    profile.recommend_slot(
        &SM_PROXY_SLOTS_ORDER,
        occupied,
        ProxyOwner::SmoothMotion,
        avoid_dinput8,
    )
}

pub fn recommend_anr_proxy(
    target_directory: &Path,
    game_exe: Option<&Path>,
    occupied: &[ProxyEntry],
) -> Option<String> {
    let profile = GameImportProfile::inspect(target_directory, game_exe);
    profile.recommend_slot(&ANR_PROXY_SLOTS, occupied, ProxyOwner::Anr, false)
}

fn is_local_sibling_candidate(lower: &str) -> bool {
    lower.ends_with(".dll")
        && !lower.contains('\\')
        && !lower.contains('/')
        && !KNOWN_PROXY_FILENAMES.contains(&lower)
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
#[path = "proxy_recommend_tests.rs"]
mod tests;
