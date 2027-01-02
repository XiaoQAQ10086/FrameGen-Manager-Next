use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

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

#[test]
fn eager_imports_beat_delay_loaded_dbghelp_and_d3d_chains_imply_dxgi() {
    let profile = GameImportProfile::from_sets(["d3d12.dll"], ["dbghelp.dll", "winmm.dll"]);
    assert!(profile.eager.contains("dxgi.dll"));

    // FrameGen: version/winmm/dbghelp not eager; dxgi is eager via d3d12 chain -> picks dxgi!
    let fg = profile.recommend_slot(&FRAMEGEN_PROXY_SLOTS, &[], ProxyOwner::Framegen, false);
    assert_eq!(fg.as_deref(), Some("dxgi.dll"));

    // If dxgi and d3d12 are occupied, non-crash delay-loaded winmm beats delay-loaded dbghelp.
    let occupied = vec![
        entry("dxgi.dll", ProxyOwner::Dlss5),
        entry("d3d12.dll", ProxyOwner::Other),
    ];
    let fg2 = profile.recommend_slot(
        &FRAMEGEN_PROXY_SLOTS,
        &occupied,
        ProxyOwner::Framegen,
        false,
    );
    assert_eq!(fg2.as_deref(), Some("winmm.dll"));
}

#[test]
fn pure_vulkan_game_skips_unimported_dxgi_for_frayxel_and_anr() {
    let profile = GameImportProfile::from_sets(["vulkan-1.dll", "winmm.dll"], Vec::<&str>::new());
    let fx = profile.recommend_slot(&FRAYXEL_PROXY_SLOTS_ORDER, &[], ProxyOwner::Frayxel, false);
    let anr = profile.recommend_slot(&ANR_PROXY_SLOTS, &[], ProxyOwner::Anr, false);
    assert_eq!(fx.as_deref(), Some("winmm.dll"));
    assert_eq!(anr.as_deref(), Some("winmm.dll"));
}

#[test]
fn smooth_motion_skips_unimported_d3d11_on_dx12_game_and_picks_eager_dsound() {
    let profile = GameImportProfile::from_sets(["d3d12.dll", "dsound.dll"], Vec::<&str>::new());
    let occupied = vec![
        entry("version.dll", ProxyOwner::Other),
        entry("winmm.dll", ProxyOwner::Other),
        entry("dinput8.dll", ProxyOwner::Reframework),
    ];
    let sm = profile.recommend_slot(
        &SM_PROXY_SLOTS_ORDER,
        &occupied,
        ProxyOwner::SmoothMotion,
        true,
    );
    assert_eq!(sm.as_deref(), Some("dsound.dll"));
}

#[test]
fn returns_none_when_all_slots_are_occupied_and_ignores_own_owner() {
    let profile = GameImportProfile::from_sets(["dxgi.dll", "version.dll"], Vec::<&str>::new());
    let all_taken = vec![
        entry("dxgi.dll", ProxyOwner::Dlss5),
        entry("winmm.dll", ProxyOwner::Other),
        entry("version.dll", ProxyOwner::Other),
    ];
    assert_eq!(
        profile.recommend_slot(&ANR_PROXY_SLOTS, &all_taken, ProxyOwner::Anr, false),
        None
    );

    let own_slot = vec![
        entry("dxgi.dll", ProxyOwner::Anr),
        entry("winmm.dll", ProxyOwner::Other),
        entry("version.dll", ProxyOwner::Other),
    ];
    assert_eq!(
        profile
            .recommend_slot(&ANR_PROXY_SLOTS, &own_slot, ProxyOwner::Anr, false)
            .as_deref(),
        Some("dxgi.dll")
    );
}
