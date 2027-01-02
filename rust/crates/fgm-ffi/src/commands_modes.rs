use std::collections::HashMap;
use std::path::Path;

use fgm_domain::deployment::DeploymentFamily;
use fgm_domain::error::AppError;
use fgm_infra::anr::AnrPackageService;
use fgm_infra::deployment::{DeploymentSnapshot, KnownProxyCache, ProxyStatus};
use fgm_infra::library::{EngineDetector, LibraryService};
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::PackLocator;
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, parse};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModesRequest {
    #[serde(default)]
    data_dir: Option<String>,
}

/// Manifest-only deployment badges for every library game.
pub(crate) fn game_modes(request: &str) -> Result<Value, AppError> {
    let request: ModesRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let pack_roots = PackLocator::roots();
    let framegen_pack_version = pack_version_in(&pack_roots, "framegen.sm86");
    let smooth_rtx30_version = pack_version_in(
        &pack_roots,
        fgm_infra::smooth_motion::LEGACY_SM_RTX30_PACK_ID,
    );
    let smooth_rtx20_version = pack_version_in(
        &pack_roots,
        fgm_infra::smooth_motion::LEGACY_SM_RTX20_PACK_ID,
    );
    let dlss5_version = pack_version_in(&pack_roots, "dlss5.reshade-gitc");
    let frayxel_pack_version = pack_version_in(&pack_roots, fgm_infra::frayxel::FRAYXEL_PACK_ID);
    let anr_pack_version =
        AnrPackageService::load_current(paths.root()).map(|package| package.version);

    let games = LibraryService::list(&paths);
    let executables: Vec<std::path::PathBuf> = games
        .iter()
        .filter_map(|game| game.render_exe.clone())
        .collect();
    let smooth_motion = fgm_infra::smooth_motion::SmoothMotionService::inspect_many(&executables);
    let mut smooth_index = 0_usize;
    let last_framegen_prefs = fgm_infra::deployment::DeployPrefs::load_all(&paths);
    let proxy_cache = KnownProxyCache::load(Some(paths.root()));
    let mut engine_dir_cache: HashMap<String, bool> = HashMap::new();

    let modes: Vec<Value> = games
        .into_iter()
        .map(|game| {
            let smooth_state = if game.render_exe.is_some() {
                let state = smooth_motion.get(smooth_index);
                smooth_index += 1;
                state
            } else {
                None
            };
            let smooth = smooth_state
                .and_then(|state| state.enabled)
                .map(|enabled| if enabled { "on" } else { "off" });
            let smooth_profiles = smooth_state
                .map(|state| state.profile_names.clone())
                .unwrap_or_default();
            let smooth_ours = smooth_state.is_some_and(|state| state.ours);
            let smooth_detail = smooth_state.and_then(|state| state.detail.clone());
            let target = &game.target_directory;
            let engine = game
                .render_exe
                .as_deref()
                .map(|exe| {
                    EngineDetector::detect_with_roots_cached(
                        exe,
                        &[target.as_path(), game.install_directory.as_path()],
                        &mut engine_dir_cache,
                    )
                })
                .unwrap_or_default();
            let engine = match engine {
                fgm_infra::library::GameEngine::ReEngine => "reEngine",
                fgm_infra::library::GameEngine::MtFramework => "mtFramework",
                fgm_infra::library::GameEngine::Unknown => "unknown",
            };
            let snapshot = DeploymentSnapshot::new(target, &paths.backups());
            let fg_id = DeploymentFamily::Framegen.family_id();
            let sm_id = DeploymentFamily::SmoothMotion.family_id();
            let dlss5_id = DeploymentFamily::Dlss5.family_id();
            let anr_id = DeploymentFamily::Anr.family_id();
            let frayxel_id = DeploymentFamily::Frayxel.family_id();
            let framegen = Some(snapshot.state(fg_id, framegen_pack_version.as_deref()));
            let dlss5 = Some(snapshot.state(dlss5_id, dlss5_version.as_deref()));
            let anr = Some(snapshot.state(anr_id, anr_pack_version.as_deref()));
            let anr_version = snapshot.version(anr_id);
            let anr_options = snapshot.options(anr_id).unwrap_or_default();
            let frayxel = Some(snapshot.state(frayxel_id, frayxel_pack_version.as_deref()));
            let frayxel_version = snapshot.version(frayxel_id);
            let frayxel_options = snapshot.options(frayxel_id).unwrap_or_default();
            let proxies = snapshot
                .proxies_with_cache(target, &proxy_cache)
                .into_iter()
                .map(|entry| {
                    json!({
                        "module": entry.module,
                        "owner": entry.owner.key(),
                        "ownedByFramegen": entry.owned_by_framegen,
                    })
                })
                .collect::<Vec<Value>>();
            let smooth_pack_id = snapshot.pack_id(sm_id);
            let smooth_expected_version = match smooth_pack_id.as_deref() {
                Some(id)
                    if id.eq_ignore_ascii_case(
                        fgm_infra::smooth_motion::LEGACY_SM_RTX20_PACK_ID,
                    ) =>
                {
                    smooth_rtx20_version.as_deref()
                }
                _ => smooth_rtx30_version.as_deref(),
            };
            let smooth_component = Some(snapshot.state(sm_id, smooth_expected_version));
            let smooth_files_ok = snapshot.files_present(sm_id, target).unwrap_or(true);
            let smooth_installed_version = snapshot.version(sm_id);
            let smooth_options = snapshot.options(sm_id).unwrap_or_default();
            let framegen_installed_version = snapshot.version(fg_id);
            let framegen_options = snapshot
                .options(fg_id)
                .filter(|opts| !opts.is_empty())
                .or_else(|| fgm_infra::deployment::DeployPrefs::get(&last_framegen_prefs, target))
                .unwrap_or_default();
            json!({
                "gameId": game.id,
                "engine": engine,
                "framegen": framegen,
                "framegenVersion": framegen_installed_version,
                "framegenPackVersion": framegen_pack_version,
                "framegenOptions": framegen_options,
                "dlss5": dlss5,
                "anr": anr,
                "anrVersion": anr_version,
                "anrPackVersion": anr_pack_version,
                "anrOptions": anr_options,
                "frayxel": frayxel,
                "frayxelVersion": frayxel_version,
                "frayxelPackVersion": frayxel_pack_version,
                "frayxelOptions": frayxel_options,
                "proxies": proxies,
                "smoothMotion": smooth,
                "smoothMotionProfiles": smooth_profiles,
                "smoothMotionOurs": smooth_ours,
                "smoothMotionDetail": smooth_detail,
                "smoothMotionComponent": smooth_component,
                "smoothMotionFilesOk": smooth_files_ok,
                "smoothMotionVersion": smooth_installed_version,
                "smoothMotionPackVersion": smooth_expected_version,
                "smoothMotionPackId": smooth_pack_id,
                "smoothMotionOptions": smooth_options,
            })
        })
        .collect();
    Ok(json!({ "ok": true, "modes": modes }))
}

fn pack_version_in(roots: &[std::path::PathBuf], pack_id: &str) -> Option<String> {
    let directory = PackLocator::find_in(roots, pack_id)?;
    PackJson::load(&directory.join("pack.json"))
        .ok()
        .map(|pack| pack.version)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProxyStatusRequest {
    target_dir: String,
    #[serde(default)]
    game_exe: Option<String>,
    #[serde(default)]
    avoid_dinput8: bool,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn proxy_status(request: &str) -> Result<Value, AppError> {
    let request: ProxyStatusRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let entries = ProxyStatus::inspect(&target, &paths.backups())?;
    let exe = request
        .game_exe
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new)
        .and_then(|path| absolute(path).ok())
        .or_else(|| fgm_infra::library::render_exe_for_target(&paths, &target));
    let profile = fgm_infra::deployment::GameImportProfile::inspect(&target, exe.as_deref());
    let rec = fgm_infra::deployment::recommend_framegen_proxy_with_profile(
        &profile,
        &target,
        exe.as_deref(),
        &entries,
        request.avoid_dinput8,
    );
    let recommended_frayxel = profile.recommend_slot(
        &fgm_infra::deployment::FRAYXEL_PROXY_SLOTS_ORDER,
        &entries,
        fgm_infra::deployment::ProxyOwner::Frayxel,
        false,
    );
    let recommended_sm = profile.recommend_slot(
        &fgm_infra::deployment::SM_PROXY_SLOTS_ORDER,
        &entries,
        fgm_infra::deployment::ProxyOwner::SmoothMotion,
        request.avoid_dinput8,
    );
    let recommended_anr = profile.recommend_slot(
        &fgm_infra::deployment::ANR_PROXY_SLOTS,
        &entries,
        fgm_infra::deployment::ProxyOwner::Anr,
        false,
    );
    Ok(json!({
        "ok": true,
        "proxies": entries.iter().map(|entry| json!({
            "module": entry.module,
            "owner": entry.owner.key(),
            "ownedByFramegen": entry.owned_by_framegen,
            "isReShade": entry.is_reshade,
        })).collect::<Vec<Value>>(),
        "recommendedProxy": rec.recommended_proxy,
        "recommendedFrayxelProxy": recommended_frayxel,
        "recommendedSmProxy": recommended_sm,
        "recommendedAnrProxy": recommended_anr,
        "importedProxies": rec.imported_proxies,
        "detectedApi": rec.detected_api,
    }))
}
