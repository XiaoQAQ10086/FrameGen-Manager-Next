use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use serde_json::{Value, json};

use crate::archive::ZipWriter;
use crate::deployment::DeploymentInspector;
use crate::dlss5::Dlss5Service;
use crate::gpu::GpuDetector;
use crate::library::LibraryService;
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::AppPaths;
use crate::pe::PeImports;
use crate::settings::SettingsStore;

const LOG_LIMIT: u64 = 4 * 1024 * 1024;

/// Builds the diagnostics bundle: log tail plus a non-sensitive summary.
pub struct DiagnosticsService;

impl DiagnosticsService {
    pub fn build_bundle(paths: &AppPaths) -> Result<Vec<u8>, AppError> {
        Self::build_bundle_with_log_limit(paths, LOG_LIMIT)
    }

    pub fn build_bundle_with_log_limit(
        paths: &AppPaths,
        log_limit: u64,
    ) -> Result<Vec<u8>, AppError> {
        let mut writer = ZipWriter::new();
        let log_path = paths.logs().join("fgm.log");
        if let Some(bytes) = read_tail(&log_path, log_limit) {
            writer.add_file("logs/fgm.log", &bytes);
        }

        let settings = SettingsStore::new(paths.config().join("app.json"))
            .load()
            .unwrap_or_default();
        let gpu = GpuDetector::detect_cached(paths);
        let dlss5_pack = PackLocator::find(Dlss5Service::PACK_ID)
            .and_then(|directory| PackJson::load(&directory.join("pack.json")).ok());
        let games = LibraryService::list(paths);
        let library: Vec<Value> = games
            .iter()
            .map(|game| {
                let arch = game.render_exe.as_deref().map_or("unknown", |exe| {
                    if !exe.is_file() {
                        "missing"
                    } else if PeImports::is_64_bit(exe) {
                        "x64"
                    } else {
                        "x86"
                    }
                });
                let framegen = DeploymentInspector::inspect(
                    "framegen.sm86",
                    &game.target_directory,
                    &paths.backups(),
                    None,
                )
                .ok();
                let dlss5 =
                    Dlss5Service::inspect(&game.target_directory, dlss5_pack.as_ref(), paths).ok();
                let anr = DeploymentInspector::inspect(
                    "anr",
                    &game.target_directory,
                    &paths.backups(),
                    None,
                )
                .ok();
                let frayxel = DeploymentInspector::inspect(
                    "frayxel",
                    &game.target_directory,
                    &paths.backups(),
                    None,
                )
                .ok();
                let smooth_motion = DeploymentInspector::inspect(
                    "smooth-motion",
                    &game.target_directory,
                    &paths.backups(),
                    None,
                )
                .ok();
                let reframework = DeploymentInspector::inspect(
                    "reframework",
                    &game.target_directory,
                    &paths.backups(),
                    None,
                )
                .ok();
                json!({
                    "name": game.name,
                    "source": game.source,
                    "graphicsApi": game.graphics_api,
                    "isManual": game.is_manual,
                    "hasRenderExe": game.render_exe.is_some(),
                    "arch": arch,
                    "framegen": framegen.map(|item| json!({
                        "state": item.state,
                        "packVersion": item.pack_version,
                        "proxySlot": item.options.as_ref().and_then(|o| o.get("proxySlot")).cloned(),
                    })),
                    "dlss5": dlss5.map(|item| json!({
                        "state": item.state,
                        "packVersion": item.pack_version,
                        "proxyModule": item.proxy_module,
                        "reShadePresent": item.re_shade_present,
                        "hotkeyVk": item.hotkey_vk,
                        "legacyFiles": item.legacy_files.len(),
                    })),
                    "anr": anr.map(|item| json!({
                        "state": item.state,
                        "packVersion": item.pack_version,
                    })),
                    "frayxel": frayxel.map(|item| json!({
                        "state": item.state,
                        "packVersion": item.pack_version,
                        "proxySlot": item.options.as_ref().and_then(|o| o.get("proxySlot")).cloned(),
                        "mode": item.options.as_ref().and_then(|o| o.get("mode")).cloned(),
                        "multiplier": item.options.as_ref().and_then(|o| o.get("multiplier")).cloned(),
                    })),
                    "smoothMotion": smooth_motion.map(|item| json!({
                        "state": item.state,
                        "packVersion": item.pack_version,
                        "proxySlot": item.options.as_ref().and_then(|o| o.get("proxySlot")).cloned(),
                    })),
                    "reframework": reframework.map(|item| json!({
                        "state": item.state,
                        "packVersion": item.pack_version,
                    })),
                })
            })
            .collect();
        let active_packs = PackLocator::active_versions(fgm_domain::version::VERSION);
        let summary = json!({
            "schemaVersion": 1,
            "version": fgm_domain::version::VERSION,
            "platform": "windows-x64",
            "windowsVersion": crate::platform::windows_version(),
            "activePacks": active_packs,
            "games": games.len(),
            "gpu": gpu.map(|gpu| json!({
                "name": gpu.name,
                "driverVersion": gpu.driver_version,
                "route": format!("{:?}", gpu.route),
                "hags": format!("{:?}", gpu.hags),
                "driverSupported": gpu.driver_supported,
            })),
            "settings": {
                "language": format!("{:?}", settings.language),
                "theme": settings.theme,
                "autoScanOnStartup": settings.auto_scan_on_startup,
                "showCovers": settings.show_covers,
                "localCoversOnly": settings.local_covers_only,
                "autoInstallReframework": settings.auto_install_reframework,
                "reframeworkChannel": settings.reframework_channel,
                "softwareRendering": settings.software_rendering,
            },
            "library": library,
        });
        writer.add_file(
            "summary.json",
            serde_json::to_vec_pretty(&summary)
                .map_err(|error| {
                    AppError::new(ErrorCode::Internal).with("reason", error.to_string())
                })?
                .as_slice(),
        );
        Ok(writer.finish())
    }

    pub fn export(paths: &AppPaths, destination: &Path) -> Result<(), AppError> {
        let bytes = Self::build_bundle(paths)?;
        std::fs::write(destination, bytes).map_err(|error| {
            let code = match error.kind() {
                std::io::ErrorKind::PermissionDenied => ErrorCode::AccessDenied,
                _ => ErrorCode::Internal,
            };
            AppError::new(code)
                .with("path", destination.display().to_string())
                .with("reason", error.to_string())
        })
    }
}

fn read_tail(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if length > limit {
        file.seek(SeekFrom::Start(length - limit)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
