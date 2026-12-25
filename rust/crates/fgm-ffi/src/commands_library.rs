use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_infra::library::{CoverService, LibraryService};
use fgm_infra::platform::FilePicker;
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, parse};
use super::commands_operation::{begin, finish_op, report_scan, report_total};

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
