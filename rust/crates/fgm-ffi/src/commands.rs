use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fgm_domain::deployment::DeploymentState;
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::IniSetting;
use fgm_domain::version::VERSION;
use fgm_infra::deployment::{
    AssetUpdateService, DeploymentEngine, DeploymentInspector, PackDeploymentPlanner, ProxyOwner,
    ProxyStatus, invalidate_fingerprint,
};
use fgm_infra::pack_json::PackJson;
use fgm_infra::packs::PackLocator;
use fgm_infra::paths::AppPaths;
use fgm_infra::reframework::ReframeworkService;
use fgm_infra::smooth_motion::SmoothMotionService;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) use super::commands_logging::log_event;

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
    }

    let mut options = BTreeMap::new();
    if let Some(slot) = &request.proxy_slot {
        options.insert("proxySlot".to_string(), slot.clone());
    }
    // Persist the dialog choices so reopening the dialog and redeploying keeps
    // them (C# stored the same values in the deployment manifest).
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

    if let Some(executable) = game_executable.as_deref() {
        ReframeworkService::install_before_deploy(
            executable,
            &target_directory,
            &app_version,
            &paths,
            plan.proxy_slot.as_deref(),
        )?;
    }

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
    super::commands_operation::finish();
    let report = report?;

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
    log_event(
        &paths,
        "info",
        "deploy",
        &[
            ("family", &family),
            ("packId", &pack.id),
            ("files", &files),
            ("engine", engine),
            ("preset", preset),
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

    let report = DeploymentEngine::restore(
        &request.family,
        &target_directory,
        &paths.backups(),
        &paths.state().join("locks"),
    )?;

    if request.family == "framegen.sm86" {
        let runtime = target_directory.join("dlssg_sm86");
        let _ = std::fs::remove_dir_all(runtime.join("logs"));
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

pub(crate) fn parse<T: for<'de> Deserialize<'de>>(request: &str) -> Result<T, AppError> {
    serde_json::from_str(request).map_err(|error| {
        AppError::new(ErrorCode::InvalidArgument).with("reason", error.to_string())
    })
}

fn pack_directory(explicit: Option<&str>, pack_id: &str) -> Result<PathBuf, AppError> {
    if let Some(directory) = explicit {
        return absolute(Path::new(directory));
    }
    PackLocator::find(pack_id)
        .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("packId", pack_id))
}

pub(crate) fn data_paths(directory: Option<&str>) -> Result<AppPaths, AppError> {
    match directory {
        Some(directory) => AppPaths::new(Path::new(directory), false),
        None => AppPaths::create_default(None),
    }
}

pub(crate) fn absolute(path: &Path) -> Result<PathBuf, AppError> {
    std::path::absolute(path).map_err(|error| {
        AppError::new(ErrorCode::InvalidPath)
            .with("path", path.display().to_string())
            .with("reason", error.to_string())
    })
}

pub(crate) fn assets_reconcile() -> Result<Value, AppError> {
    let paths = data_paths(None)?;
    paths.ensure_created()?;
    let report = AssetUpdateService::reconcile(&paths, VERSION);
    Ok(json!({
        "ok": true,
        "cleared": report.cleared.iter().map(|item| json!({
            "family": item.family,
            "targetDirectory": item.target_directory,
            "oldVersion": item.old_version,
            "newVersion": item.new_version,
        })).collect::<Vec<Value>>(),
        "upgraded": report.upgraded.iter().map(|item| json!({
            "family": item.family,
            "targetDirectory": item.target_directory,
            "oldVersion": item.old_version,
            "newVersion": item.new_version,
        })).collect::<Vec<Value>>(),
        "failed": report.failed.iter().map(|item| json!({
            "family": item.family,
            "targetDirectory": item.target_directory,
            "code": item.code,
            "reason": item.reason,
        })).collect::<Vec<Value>>(),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssetUpgradeRequest {
    target_dir: String,
    #[serde(default)]
    data_dir: Option<String>,
}

pub(crate) fn assets_upgrade(request: &str) -> Result<Value, AppError> {
    let request: AssetUpgradeRequest = parse(request)?;
    let target = absolute(Path::new(&request.target_dir))?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let upgraded = ReframeworkService::upgrade(&target, VERSION, &paths)?;
    invalidate_fingerprint(&paths);
    Ok(json!({ "ok": true, "upgraded": upgraded }))
}

pub(crate) fn settings_get() -> Result<Value, AppError> {
    let paths = AppPaths::create_default(None)?;
    let store = fgm_infra::settings::SettingsStore::new(paths.config().join("app.json"));
    let settings = store.load()?;
    super::commands_logging::log_startup(&paths, &settings);
    Ok(json!({ "ok": true, "settings": settings }))
}

pub(crate) fn settings_set(request: &str) -> Result<Value, AppError> {
    let settings: fgm_infra::settings::AppSettings = parse(request)?;
    let paths = AppPaths::create_default(None)?;
    paths.ensure_created()?;
    let store = fgm_infra::settings::SettingsStore::new(paths.config().join("app.json"));
    store.save(&settings)?;
    log_event(
        &paths,
        "info",
        "settings saved",
        &[("theme", &settings.theme)],
    );
    Ok(json!({ "ok": true, "settings": settings }))
}

pub(crate) fn gpu() -> Result<Value, AppError> {
    let paths = AppPaths::create_default(None)?;
    let info = fgm_infra::gpu::GpuDetector::detect_cached(&paths);
    let rtss = fgm_infra::platform::rtss_running();
    let value = info.map(|info| {
        json!({
            "name": info.name,
            "driverVersion": info.driver_version,
            "route": info.route,
            "driverSupported": info.driver_supported,
            "hags": hags_key(info.hags),
        })
    });
    Ok(json!({ "ok": true, "gpu": value, "rtss": rtss }))
}

fn hags_key(state: fgm_infra::gpu::HagsState) -> &'static str {
    match state {
        fgm_infra::gpu::HagsState::Unknown => "unknown",
        fgm_infra::gpu::HagsState::Disabled => "off",
        fgm_infra::gpu::HagsState::Enabled => "on",
        fgm_infra::gpu::HagsState::PendingReboot => "pending",
        fgm_infra::gpu::HagsState::Unsupported => "unsupported",
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LogsTailRequest {
    #[serde(default = "default_log_lines")]
    max_lines: usize,
}

const fn default_log_lines() -> usize {
    500
}

pub(crate) fn logs_tail(request: &str) -> Result<Value, AppError> {
    let request: LogsTailRequest = parse(request)?;
    let paths = AppPaths::create_default(None)?;
    let log = fgm_infra::logging::OperationLog::new(paths.logs().join("fgm.log"));
    let lines = log.tail(request.max_lines.min(5_000))?;
    Ok(json!({ "ok": true, "lines": lines }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands_sm::sm_inspect_many;
    use fgm_infra::hashing::FileHasher;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn deploy_inspect_restore_round_trip() {
        let root = unique_dir("ffi-deploy");
        let pack_dir = root.join("pack");
        let target = root.join("game");
        let data = root.join("data");
        fs::create_dir_all(&pack_dir).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(pack_dir.join("version.dll"), b"runtime").unwrap();
        let hash = FileHasher::sha256_file(&pack_dir.join("version.dll")).unwrap();
        let size = fs::metadata(pack_dir.join("version.dll")).unwrap().len();
        fs::write(
            pack_dir.join("pack.json"),
            format!(
                r#"{{
  "schemaVersion": 1,
  "id": "test.pack",
  "version": "1.0.0",
  "displayName": "Test",
  "minAppVersion": "1.0.0",
  "gpuRoutes": ["Any"],
  "files": [{{"source":"version.dll","target":"version.dll","role":"runtime","sha256":"{hash}","size":{size}}}],
  "trust": "bundled"
}}"#
            ),
        )
        .unwrap();

        let deploy_request = json!({
            "packDir": pack_dir,
            "targetDir": target,
            "family": "test.pack",
            "appVersion": "2.4.0",
            "dataDir": data,
        })
        .to_string();
        let deployed = deploy(&deploy_request).unwrap();
        assert_eq!(deployed["ok"], true);
        assert_eq!(deployed["state"], "installed");
        assert_eq!(
            fs::read_to_string(target.join("version.dll")).unwrap(),
            "runtime"
        );

        let inspect_request = json!({
            "packDir": pack_dir,
            "targetDir": target,
            "family": "test.pack",
            "dataDir": data,
        })
        .to_string();
        let inspected = inspect(&inspect_request).unwrap();
        assert_eq!(inspected["state"], "installed");

        let restore_request = json!({
            "targetDir": target,
            "family": "test.pack",
            "dataDir": data,
        })
        .to_string();
        let restored = restore(&restore_request).unwrap();
        assert_eq!(restored["removedFiles"], 1);
        assert!(!target.join("version.dll").exists());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sm_inspect_many_is_read_only() {
        let exe = std::env::current_exe().unwrap();
        let request = json!({ "exePaths": [exe] }).to_string();
        let value = sm_inspect_many(&request).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["states"].as_array().unwrap().len(), 1);
    }

    fn frames_option(engine: &str, frames: &str) -> Vec<IniSetting> {
        vec![
            IniSetting {
                section: "FrameGeneration".to_string(),
                key: "Engine".to_string(),
                value: engine.to_string(),
            },
            IniSetting {
                section: "FrameGeneration".to_string(),
                key: "MaxGeneratedFrames".to_string(),
                value: frames.to_string(),
            },
        ]
    }

    #[test]
    fn keeps_6x_for_dlss_and_clamps_xess() {
        let mut dlss = frames_option("DLSS", "5");
        normalise_framegen_options(&mut dlss).unwrap();
        assert_eq!(dlss[1].value, "5");

        let mut xess = frames_option("XeSS", "5");
        normalise_framegen_options(&mut xess).unwrap();
        assert_eq!(xess[1].value, "3");
    }

    #[test]
    fn rejects_values_removed_or_never_supported_upstream() {
        for (section, key, value) in [
            ("DLSSG", "Preset", "Auto"),
            ("SuperResolution", "Mode", "On"),
            ("XeSSFG", "FlowResolution", "Ultra"),
            ("XeSSFG", "UseHudless", "2"),
            ("DLSSG", "Mode", "Fast"),
            ("XeSSFG", "Mode", "Ultra"),
            ("RayReconstruction", "Mode", "INT8"),
            ("FrameGeneration", "Engine", "FSR"),
        ] {
            let mut ini = vec![IniSetting {
                section: section.to_string(),
                key: key.to_string(),
                value: value.to_string(),
            }];
            let error = normalise_framegen_options(&mut ini).unwrap_err();
            assert_eq!(
                error.code,
                ErrorCode::InvalidArgument,
                "{section}.{key}={value}"
            );
        }
    }

    #[test]
    fn accepts_5x_for_dlss_and_clamps_to_4x_for_xess() {
        let mut dlss_ini = frames_option("DLSS", "4");
        normalise_framegen_options(&mut dlss_ini).unwrap();
        assert_eq!(dlss_ini[1].value, "4");

        let mut xess_ini = frames_option("XeSS", "4");
        normalise_framegen_options(&mut xess_ini).unwrap();
        assert_eq!(xess_ini[1].value, "3");
    }

    #[test]
    fn accepts_043_tier_and_ray_reconstruction_options() {
        let mut ini = vec![
            IniSetting {
                section: "DLSSG".to_string(),
                key: "Mode".to_string(),
                value: "Performance".to_string(),
            },
            IniSetting {
                section: "XeSSFG".to_string(),
                key: "Mode".to_string(),
                value: "Performance".to_string(),
            },
            IniSetting {
                section: "SuperResolution".to_string(),
                key: "Mode".to_string(),
                value: "Auto-PERF".to_string(),
            },
            IniSetting {
                section: "RayReconstruction".to_string(),
                key: "Mode".to_string(),
                value: "Mixed".to_string(),
            },
        ];
        normalise_framegen_options(&mut ini).unwrap();
    }

    fn unique_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fgm-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }
}
