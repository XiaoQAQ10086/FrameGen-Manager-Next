use std::ffi::c_char;
use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_infra::anr::AnrPackageService;
use fgm_infra::deployment::{DeploymentSnapshot, ProxyStatus};
use fgm_infra::library::{CoverService, EngineDetector, LibraryService};
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::PackLocator;
use fgm_infra::platform::FilePicker;
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, parse};
use super::commands_operation::{begin, finish_op, report_scan, report_total};
use super::{error_json, execute, execute_request};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddManualRequest {
    #[serde(default, alias = "path")]
    exe_path: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

/// Scans Steam, Epic, Xbox and loose folders and refreshes the cache.
pub(crate) fn scan_library() -> Result<Vec<fgm_domain::library::GameEntry>, AppError> {
    let paths = data_paths(None)?;
    paths.ensure_created()?;
    let operation = begin("libraryScan");
    report_total(&operation, 7);
    let result = LibraryService::scan_with_progress_cancelled(
        &paths,
        &operation.cancelled,
        |phase, completed, found| {
            report_scan(&operation, phase, completed, found);
        },
    );
    finish_op(&operation);
    let games = result?;
    super::commands::log_event(
        &paths,
        "info",
        "library scan",
        &[("games", &games.len().to_string())],
    );
    Ok(games)
}

/// Returns the cached library without scanning.
pub(crate) fn list_library() -> Result<Vec<fgm_domain::library::GameEntry>, AppError> {
    let paths = data_paths(None)?;
    Ok(LibraryService::list(&paths))
}

pub(crate) fn add_manual(request: &str) -> Result<Value, AppError> {
    let request: AddManualRequest = parse(request)?;
    let executable = match request.exe_path {
        Some(path) => absolute(Path::new(&path))?,
        None => match FilePicker::pick_executable(None) {
            Some(path) => path,
            None => return Ok(json!({ "ok": true, "cancelled": true })),
        },
    };
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let game = LibraryService::add_manual(&paths, &executable)?;
    Ok(json!({ "ok": true, "game": game }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetTargetRequest {
    game_id: String,
    executable: String,
    #[serde(default)]
    data_dir: Option<String>,
}

/// Remembers the executable the user picked as the deployment target. Games
/// inside a Steam library also gain their Steam AppID so the launch button can
/// start them online through Steam.
pub(crate) fn set_target(request: &str) -> Result<Value, AppError> {
    let request: SetTargetRequest = parse(request)?;
    let executable = absolute(Path::new(&request.executable))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let game = LibraryService::set_target_override(&paths, &request.game_id, &executable)?;
    let target = game.target_directory.display().to_string();
    super::commands::log_event(
        &paths,
        "info",
        "library target changed",
        &[("game", &request.game_id), ("target", &target)],
    );
    Ok(json!({ "ok": true, "game": game }))
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_library_set_target_json(request: *const u8, length: usize) -> *mut c_char {
    execute_request(request, length, set_target)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetGraphicsApiRequest {
    game_id: String,
    api: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn set_graphics_api(request: &str) -> Result<Value, AppError> {
    let request: SetGraphicsApiRequest = parse(request)?;
    let api = match request.api.trim().to_ascii_lowercase().as_str() {
        "dx12" | "d3d12" => fgm_domain::library::GraphicsApi::Dx12,
        "dx11" | "d3d11" => fgm_domain::library::GraphicsApi::Dx11,
        "dx10" | "d3d10" => fgm_domain::library::GraphicsApi::Dx10,
        "dx9" | "d3d9" => fgm_domain::library::GraphicsApi::Dx9,
        "vulkan" => fgm_domain::library::GraphicsApi::Vulkan,
        "opengl" => fgm_domain::library::GraphicsApi::OpenGl,
        "unknown" => fgm_domain::library::GraphicsApi::Unknown,
        _ => {
            return Err(AppError::new(ErrorCode::InvalidArgument).with("api", request.api.clone()));
        }
    };
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let game = LibraryService::set_graphics_api(&paths, &request.game_id, api)?;
    super::commands::log_event(
        &paths,
        "info",
        "library graphics api changed",
        &[("game", &request.game_id), ("api", &request.api)],
    );
    Ok(json!({ "ok": true, "game": game }))
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_library_set_graphics_api_json(
    request: *const u8,
    length: usize,
) -> *mut c_char {
    execute_request(request, length, set_graphics_api)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchRequest {
    game_id: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn launch(request: &str) -> Result<Value, AppError> {
    let request: LaunchRequest = parse(request)?;
    if request.game_id.trim().is_empty() {
        return Err(AppError::new(ErrorCode::InvalidArgument).with("gameId", request.game_id));
    }
    let paths = data_paths(request.data_dir.as_deref())?;
    LibraryService::launch(&paths, &request.game_id)?;
    Ok(json!({ "ok": true }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoverRequest {
    game_id: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn cover(request: &str) -> Result<Value, AppError> {
    let request: CoverRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let game = LibraryService::list(&paths)
        .into_iter()
        .chain(LibraryService::removed(&paths))
        .find(|game| game.id == request.game_id)
        .ok_or_else(|| {
            AppError::new(ErrorCode::FileNotFound).with("gameId", request.game_id.clone())
        })?;
    let settings = fgm_infra::settings::SettingsStore::new(paths.config().join("app.json"))
        .load()
        .unwrap_or_default();
    let path = CoverService::cover(&paths, &game, !settings.local_covers_only)?;
    Ok(json!({
        "ok": true,
        "path": path.map(|path| path.to_string_lossy().into_owned()),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoversRequest {
    #[serde(default)]
    game_ids: Option<Vec<String>>,
    #[serde(default)]
    data_dir: Option<String>,
}

/// Local-only cover preload. One library/settings read and one pass over every
/// game gives the renderer all cached Steam art and EXE icons before first paint.
pub(crate) fn covers(request: &str) -> Result<Value, AppError> {
    let request: CoversRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let wanted: Option<std::collections::HashSet<String>> =
        request.game_ids.map(|ids| ids.into_iter().collect());
    let mut games = LibraryService::list(&paths);
    games.extend(LibraryService::removed(&paths));
    let mut covers = Vec::new();
    for game in games {
        if let Some(wanted) = &wanted
            && !wanted.contains(&game.id)
        {
            continue;
        }
        if let Ok(Some(path)) = CoverService::cover(&paths, &game, false) {
            covers.push(json!({
                "gameId": game.id,
                "path": path.to_string_lossy(),
            }));
        }
    }
    Ok(json!({ "ok": true, "covers": covers }))
}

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
    let framegen_pack_version = pack_version("framegen.sm86");
    let smooth_rtx30_version = pack_version(fgm_infra::smooth_motion::LEGACY_SM_RTX30_PACK_ID);
    let smooth_rtx20_version = pack_version(fgm_infra::smooth_motion::LEGACY_SM_RTX20_PACK_ID);
    let dlss5_version = pack_version("dlss5.reshade-gitc");
    let frayxel_pack_version = pack_version(fgm_infra::frayxel::FRAYXEL_PACK_ID);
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
                    EngineDetector::detect_with_roots(
                        exe,
                        &[target.as_path(), game.install_directory.as_path()],
                    )
                })
                .unwrap_or_default();
            let engine = match engine {
                fgm_infra::library::GameEngine::ReEngine => "reEngine",
                fgm_infra::library::GameEngine::MtFramework => "mtFramework",
                fgm_infra::library::GameEngine::Unknown => "unknown",
            };
            let snapshot = DeploymentSnapshot::new(target, &paths.backups());
            let framegen = Some(snapshot.state("framegen.sm86", framegen_pack_version.as_deref()));
            let dlss5 = Some(snapshot.state("dlss5", dlss5_version.as_deref()));
            let anr = Some(snapshot.state("anr", anr_pack_version.as_deref()));
            let anr_version = snapshot.version("anr");
            let frayxel = Some(snapshot.state("frayxel", frayxel_pack_version.as_deref()));
            let frayxel_version = snapshot.version("frayxel");
            let frayxel_options = snapshot.options("frayxel").unwrap_or_default();
            let proxies = snapshot
                .proxies(target)
                .into_iter()
                .map(|entry| {
                    json!({
                        "module": entry.module,
                        "owner": entry.owner.key(),
                        "ownedByFramegen": entry.owned_by_framegen,
                    })
                })
                .collect::<Vec<Value>>();
            let smooth_pack_id = snapshot.pack_id("smooth-motion");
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
            let smooth_component = Some(snapshot.state("smooth-motion", smooth_expected_version));
            let smooth_files_ok = snapshot
                .files_present("smooth-motion", target)
                .unwrap_or(true);
            let smooth_installed_version = snapshot.version("smooth-motion");
            let smooth_options = snapshot.options("smooth-motion").unwrap_or_default();
            let framegen_installed_version = snapshot.version("framegen.sm86");
            let framegen_options = snapshot
                .options("framegen.sm86")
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

fn pack_version(pack_id: &str) -> Option<String> {
    let directory = PackLocator::find(pack_id)?;
    PackJson::load(&directory.join("pack.json"))
        .ok()
        .map(|pack| pack.version)
}

#[derive(Default, Deserialize)]
struct PickExecutableRequest {
    #[serde(default)]
    title: Option<String>,
}

/// Opens the native picker and returns the chosen executable path.
pub(crate) fn pick_executable(request: &str) -> Result<Value, AppError> {
    let request: PickExecutableRequest = parse(request)?;
    Ok(
        match FilePicker::pick_executable(request.title.as_deref()) {
            Some(path) => json!({ "ok": true, "path": path.to_string_lossy() }),
            None => json!({ "ok": true, "cancelled": true }),
        },
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_pick_executable_json() -> *mut c_char {
    execute(|| match pick_executable("{}") {
        Ok(value) => value,
        Err(error) => error_json(&error),
    })
}

/// Picker with a localized title, used by the napi bridge.
#[unsafe(no_mangle)]
pub extern "C" fn fgm_pick_executable_request_json(
    request: *const u8,
    length: usize,
) -> *mut c_char {
    execute_request(request, length, pick_executable)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameIdRequest {
    game_id: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn removed() -> Result<Value, AppError> {
    let paths = fgm_infra::paths::AppPaths::create_default(None)?;
    Ok(json!({
        "ok": true,
        "games": LibraryService::removed(&paths),
    }))
}

pub(crate) fn remove(request: &str) -> Result<Value, AppError> {
    let request: GameIdRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    LibraryService::remove(&paths, &request.game_id)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn restore_removed(request: &str) -> Result<Value, AppError> {
    let request: GameIdRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    LibraryService::restore_removed(&paths, &request.game_id)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn forget(request: &str) -> Result<Value, AppError> {
    let request: GameIdRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    LibraryService::forget(&paths, &request.game_id)?;
    Ok(json!({ "ok": true }))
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
    let rec = fgm_infra::deployment::recommend_framegen_proxy(
        &target,
        exe.as_deref(),
        &entries,
        request.avoid_dinput8,
    );
    let recommended_frayxel =
        fgm_infra::frayxel::FrayxelService::recommend_proxy(&target, &paths.backups());
    let recommended_sm = fgm_infra::smooth_motion::recommend_sm_proxy(
        &target,
        &paths.backups(),
        request.avoid_dinput8,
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
        "importedProxies": rec.imported_proxies,
        "detectedApi": rec.detected_api,
    }))
}

/// Removed games and proxy ownership exports.
#[unsafe(no_mangle)]
pub extern "C" fn fgm_library_removed_json() -> *mut c_char {
    execute(|| match removed() {
        Ok(value) => value,
        Err(error) => error_json(&error),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_library_remove_json(request: *const u8, length: usize) -> *mut c_char {
    execute_request(request, length, remove)
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_library_restore_removed_json(
    request: *const u8,
    length: usize,
) -> *mut c_char {
    execute_request(request, length, restore_removed)
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_library_forget_json(request: *const u8, length: usize) -> *mut c_char {
    execute_request(request, length, forget)
}

#[unsafe(no_mangle)]
pub extern "C" fn fgm_proxy_status_json(request: *const u8, length: usize) -> *mut c_char {
    execute_request(request, length, proxy_status)
}
