use std::collections::BTreeMap;
use std::path::Path;

use fgm_domain::deployment::DeploymentState;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::IniSetting;
use fgm_domain::version::VERSION;
use fgm_infra::deployment::{
    DeploymentEngine, DeploymentInspector, PackDeploymentPlanner, ProxyOwner, ProxyStatus,
};
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::PackLocator;
use fgm_infra::reframework::ReframeworkService;
use fgm_infra::smooth_motion::SmoothMotionService;
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, log_event, pack_directory, parse};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeployRequest {
    #[serde(default)]
    pack_id: String,
    #[serde(default)]
    pack_dir: Option<String>,
    target_dir: String,
    #[serde(default)]
    family: Option<String>,
    #[serde(default)]
    proxy_slot: Option<String>,
    #[serde(default)]
    game_exe: Option<String>,
    #[serde(default)]
    game_id: Option<String>,
    #[serde(default)]
    persist_exe: bool,
    #[serde(default)]
    app_version: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
    #[serde(default)]
    ini: Vec<IniSetting>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreRequest {
    target_dir: String,
    family: String,
    #[serde(default)]
    game_exe: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InspectRequest {
    target_dir: String,
    family: String,
    #[serde(default)]
    pack_id: Option<String>,
    #[serde(default)]
    pack_dir: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

/// Validates the FrameGen INI values against the upstream option set and
/// clamps XeSS to its 4X ceiling.
fn normalise_framegen_options(ini: &mut [IniSetting]) -> Result<(), AppError> {
    let engine = ini
        .iter()
        .find(|setting| setting.section == "FrameGeneration" && setting.key == "Engine")
        .map(|setting| setting.value.to_ascii_lowercase())
        .unwrap_or_else(|| "dlss".to_string());
    for setting in ini.iter() {
        let allowed: &[&str] = match (setting.section.as_str(), setting.key.as_str()) {
            ("FrameGeneration", "Engine") => &["DLSS", "XeSS"],
            ("FrameGeneration", "MaxGeneratedFrames") => &["1", "2", "3", "4", "5"],
            ("DLSSG", "Optimized") => &["0", "1", "2", "3"],
            ("DLSSG", "Mode") => &["Quality", "Performance"],
            ("DLSSG", "Preset") => &["A", "B", "C"],
            ("SuperResolution", "Mode") => &[
                "Off",
                "Auto-PERF",
                "Auto-INT8",
                "M-PERF",
                "L-PERF",
                "M-INT8",
                "L-INT8",
                "M-FP16",
                "L-FP16",
            ],
            ("RayReconstruction", "Mode") => &["Off", "Performance", "Mixed"],
            ("XeSSFG", "Mode") => &["Quality", "Performance"],
            ("XeSSFG", "FlowResolution") => &["Coarse", "Middle", "Fine", "CoarseAt4K"],
            ("XeSSFG", "UseHudless") => &["Auto", "0", "1"],
            _ => continue,
        };
        let matches = allowed.iter().any(|candidate| {
            if matches!(
                (setting.section.as_str(), setting.key.as_str()),
                ("FrameGeneration", "Engine")
                    | ("DLSSG", "Mode")
                    | ("DLSSG", "Preset")
                    | ("XeSSFG", "Mode")
                    | ("XeSSFG", "FlowResolution")
                    | ("XeSSFG", "UseHudless")
                    | ("SuperResolution", "Mode")
                    | ("RayReconstruction", "Mode")
            ) {
                setting.value.eq_ignore_ascii_case(candidate)
            } else {
                setting.value == *candidate
            }
        });
        if !matches {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("option", format!("{}.{}", setting.section, setting.key))
                .with("value", setting.value.clone())
                .with(
                    "reason",
                    format!("supported values: {}", allowed.join(", ")),
                ));
        }
    }
    if let Some(frames) = ini
        .iter_mut()
        .find(|setting| setting.section == "FrameGeneration" && setting.key == "MaxGeneratedFrames")
        && engine == "xess"
        && matches!(frames.value.as_str(), "4" | "5")
    {
        frames.value = "3".to_string();
    }
    Ok(())
}

pub(crate) fn deploy(request: &str) -> Result<Value, AppError> {
    let mut request: DeployRequest = parse(request)?;
    let pack_directory = pack_directory(request.pack_dir.as_deref(), &request.pack_id)?;
    let pack = PackJson::load(&pack_directory.join("pack.json"))?;
    let mut target_directory = absolute(Path::new(&request.target_dir))?;
    let app_version = request.app_version.unwrap_or_else(|| VERSION.to_string());
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let game_executable = request
        .game_exe
        .as_deref()
        .map(Path::new)
        .map(absolute)
        .transpose()?;
    if request.persist_exe
        && let (Some(game_id), Some(executable)) = (&request.game_id, &game_executable)
    {
        let game =
            fgm_infra::library::LibraryService::set_target_override(&paths, game_id, executable)?;
        target_directory = game.target_directory;
    }

    if pack.id.starts_with("framegen.") {
        normalise_framegen_options(&mut request.ini)?;
        if let Some(slot) = request.proxy_slot.as_deref() {
            let entries = ProxyStatus::inspect(&target_directory, &paths.backups())?;
            if let Some(entry) = entries
                .iter()
                .find(|entry| entry.module.eq_ignore_ascii_case(slot))
                && entry.owner != ProxyOwner::Framegen
            {
                return Err(AppError::new(ErrorCode::Conflict)
                    .with("module", entry.module.clone())
                    .with("owner", entry.owner.key().to_string())
                    .with("reason", "the selected proxy slot is already in use"));
            }
        }
        if let Some(executable) = game_executable.as_deref()
            && SmoothMotionService::inspect(executable).enabled == Some(true)
        {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("reason", "smooth motion is enabled for this game"));
        }
        let inspection = DeploymentInspector::inspect(
            "smooth-motion",
            &target_directory,
            &paths.backups(),
            None,
        )?;
        if inspection.has_manifest && inspection.state != DeploymentState::NotDeployed {
            return Err(AppError::new(ErrorCode::Conflict).with(
                "reason",
                "smooth motion is already deployed to this directory",
            ));
        }
        let anr = DeploymentInspector::inspect("anr", &target_directory, &paths.backups(), None)?;
        if anr.has_manifest && anr.state != DeploymentState::NotDeployed {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("owner", "anr")
                .with("reason", "ANR is already deployed to this directory"));
        }
        let frayxel =
            DeploymentInspector::inspect("frayxel", &target_directory, &paths.backups(), None)?;
        if frayxel.has_manifest && frayxel.state != DeploymentState::NotDeployed {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("owner", "frayxel")
                .with("reason", "Frayxel is already deployed to this directory"));
        }
    }

    let mut options = BTreeMap::new();
    if let Some(slot) = &request.proxy_slot {
        options.insert("proxySlot".to_string(), slot.clone());
    }
    for setting in &request.ini {
        options.insert(
            format!("ini.{}.{}", setting.section, setting.key),
            setting.value.clone(),
        );
    }

    let plan = PackDeploymentPlanner::plan(
        &pack,
        &pack_directory,
        &target_directory,
        &options,
        &request.ini,
        Some(&app_version),
    )?;

    let family = request.family.unwrap_or_else(|| pack.id.clone());

    let reframework_installed = if let Some(executable) = game_executable.as_deref() {
        ReframeworkService::install_before_deploy(
            executable,
            &target_directory,
            &app_version,
            &paths,
            plan.proxy_slot.as_deref(),
        )?
    } else {
        false
    };

    let operation = super::commands_operation::begin("deploy");
    let report = DeploymentEngine::apply(
        &plan.files,
        &target_directory,
        &family,
        &pack.id,
        &pack.version,
        &options,
        &pack.owned_directories,
        game_executable.as_deref(),
        &paths.backups(),
        &paths.state().join("locks"),
        &operation.cancelled,
        Some(operation.as_ref()),
    );
    super::commands_operation::finish_op(&operation);
    let report = report?;
    if family == "framegen.sm86" {
        fgm_infra::deployment::DeployPrefs::save(&paths, &target_directory, &options);
    }

    let files = report.files_written.to_string();
    let engine = request
        .ini
        .iter()
        .find(|setting| {
            setting.section == "FrameGeneration" && setting.key.eq_ignore_ascii_case("Engine")
        })
        .map_or("DLSS", |setting| setting.value.as_str());
    let preset = request
        .ini
        .iter()
        .find(|setting| setting.section == "DLSSG" && setting.key.eq_ignore_ascii_case("Preset"))
        .map_or("", |setting| setting.value.as_str());
    let proxy_slot = plan.proxy_slot.as_deref().unwrap_or("");
    let target = target_directory.display().to_string();
    let backed_up = report.files_backed_up.to_string();
    let warnings = report.warnings.len().to_string();
    let reframework_str = if reframework_installed {
        "true"
    } else {
        "false"
    };
    log_event(
        &paths,
        "info",
        "deploy",
        &[
            ("family", &family),
            ("packId", &pack.id),
            ("packVersion", &pack.version),
            ("proxySlot", proxy_slot),
            ("target", &target),
            ("files", &files),
            ("backedUp", &backed_up),
            ("warnings", &warnings),
            ("engine", engine),
            ("preset", preset),
            ("reframeworkInstalled", reframework_str),
        ],
    );
    Ok(json!({
        "ok": true,
        "state": report.state,
        "filesWritten": report.files_written,
        "filesBackedUp": report.files_backed_up,
        "warnings": report.warnings,
        "proxySlot": plan.proxy_slot,
    }))
}

pub(crate) fn restore(request: &str) -> Result<Value, AppError> {
    let request: RestoreRequest = parse(request)?;
    let target_directory = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;

    let game_executable = match request.game_exe.as_deref() {
        Some(path) => Some(absolute(Path::new(path))?),
        None => fgm_infra::library::render_exe_for_target(&paths, &target_directory),
    };
    if let Some(executable) = game_executable.as_deref()
        && fgm_infra::process::GameProcessProbe::is_running(executable)
    {
        return Err(AppError::new(ErrorCode::GameRunning)
            .with("path", executable.display().to_string())
            .with("reason", "the game is still running"));
    }

    let report = DeploymentEngine::restore(
        &request.family,
        &target_directory,
        &paths.backups(),
        &paths.state().join("locks"),
    )?;

    if request.family == "framegen.sm86" && report.conflicts.is_empty() {
        let runtime = target_directory.join("dlssg_sm86");
        let _ = std::fs::remove_dir_all(runtime.join("logs"));
        let _ = std::fs::remove_dir_all(runtime.join("jit"));
        let _ = std::fs::remove_dir(&runtime);
    }
    let conflict_sample = report
        .conflicts
        .iter()
        .take(3)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    log_event(
        &paths,
        "info",
        "restore",
        &[
            ("family", &request.family),
            ("target", &target_directory.display().to_string()),
            ("restored", &report.restored_files.to_string()),
            ("removed", &report.removed_files.to_string()),
            ("conflicts", &report.conflicts.len().to_string()),
            ("warnings", &report.warnings.len().to_string()),
            ("conflict", &conflict_sample),
        ],
    );
    Ok(json!({
        "ok": true,
        "restoredFiles": report.restored_files,
        "removedFiles": report.removed_files,
        "conflicts": report.conflicts,
        "warnings": report.warnings,
    }))
}

pub(crate) fn inspect(request: &str) -> Result<Value, AppError> {
    let request: InspectRequest = parse(request)?;
    let target_directory = absolute(Path::new(&request.target_dir))?;
    let pack = match (&request.pack_id, &request.pack_dir) {
        (_, Some(directory)) => {
            let directory = absolute(Path::new(directory))?;
            Some(PackJson::load(&directory.join("pack.json"))?)
        }
        (Some(pack_id), None) => {
            let directory = PackLocator::find(pack_id).ok_or_else(|| {
                AppError::new(ErrorCode::PackNotFound).with("packId", pack_id.clone())
            })?;
            Some(PackJson::load(&directory.join("pack.json"))?)
        }
        (None, None) => None,
    };
    let paths = data_paths(request.data_dir.as_deref())?;

    let inspection = DeploymentInspector::inspect(
        &request.family,
        &target_directory,
        &paths.backups(),
        pack.as_ref(),
    )?;

    Ok(json!({
        "ok": true,
        "state": inspection.state,
        "hasManifest": inspection.has_manifest,
        "packVersion": inspection.pack_version,
        "details": inspection.details,
        "options": inspection.options,
    }))
}

#[cfg(test)]
#[path = "commands_deploy_tests.rs"]
mod tests;
