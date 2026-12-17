use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::AssetPack;
use fgm_domain::safety::SafePath;
use serde::Serialize;

use crate::anr::{AnrPackageKind, AnrPackageService};
use crate::dlss5::Dlss5ModelStore;
use crate::pack_json::PackJson;
use crate::paths::{AppPaths, TargetPath};
use crate::settings::SettingsStore;
use crate::smooth_motion::{LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID};

use super::dlss5_inventory::inspect_dlss5_components;
use super::dlss5_release::{DLSS5_GITC_ID, DLSS5_PACK_ID, DLSS5_RESHADE_ID, Dlss5ReleaseService};
use super::fluxmotion_manifest::FLUXMOTION_PACK_ID;
use super::fluxmotion_release::FluxMotionReleaseService;
use super::pack_locator::PackLocator;
use super::reframework_release::{
    REFRAMEWORK_PACK_ID, ReframeworkReleaseService, ReframeworkStableInventory,
};

/// Ordered list of standard asset packs managed by the Asset Management page.
pub const MANAGED_PACK_IDS: [&str; 6] = [
    "framegen.sm86",
    LEGACY_SM_RTX30_PACK_ID,
    LEGACY_SM_RTX20_PACK_ID,
    FLUXMOTION_PACK_ID,
    "reframework",
    "dlss5.reshade-gitc",
];

fn supports_online_update(pack_id: &str) -> bool {
    !pack_id.eq_ignore_ascii_case(LEGACY_SM_RTX30_PACK_ID)
        && !pack_id.eq_ignore_ascii_case(LEGACY_SM_RTX20_PACK_ID)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetFileEntry {
    pub relative_path: String,
    pub size: u64,
    pub role: String,
    pub exists: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedPackInventory {
    pub id: String,
    pub display_name: String,
    pub active_version: Option<String>,
    pub bundled_version: Option<String>,
    pub source: String,
    pub can_revert: bool,
    pub supports_online_update: bool,
    pub directory: Option<String>,
    pub total_bytes: u64,
    pub file_count: usize,
    pub files: Vec<AssetFileEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnrAssetInventory {
    pub installed: bool,
    pub version: Option<String>,
    pub kind: Option<String>,
    pub directory: String,
    pub total_bytes: u64,
    pub file_count: usize,
    pub files: Vec<AssetFileEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dlss5ModelAssetEntry {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub exists: bool,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dlss5ModelInventory {
    pub directory: String,
    pub active_id: Option<String>,
    pub total_bytes: u64,
    pub file_count: usize,
    pub models: Vec<Dlss5ModelAssetEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetInventoryReport {
    pub packs: Vec<ManagedPackInventory>,
    pub anr: AnrAssetInventory,
    pub dlss5_models: Dlss5ModelInventory,
    pub reframework_channel: String,
    pub reframework_stable: ReframeworkStableInventory,
}

/// Read-only local metadata inventory plus safe downloaded-pack rollback.
pub struct PackInventoryService;

impl PackInventoryService {
    pub fn inspect(app_version: &str, paths: &AppPaths) -> AssetInventoryReport {
        Self::inspect_with_roots(app_version, paths, &PackLocator::roots())
    }

    pub fn inspect_with_roots(
        app_version: &str,
        paths: &AppPaths,
        roots: &[PathBuf],
    ) -> AssetInventoryReport {
        let data_packs = paths.packs();
        let bundled_roots: Vec<PathBuf> = roots
            .iter()
            .filter(|root| !same_path_key(root, &data_packs))
            .cloned()
            .collect();

        let mut packs: Vec<ManagedPackInventory> = MANAGED_PACK_IDS
            .iter()
            .filter(|id| !id.eq_ignore_ascii_case(DLSS5_PACK_ID))
            .map(|id| inspect_pack(id, app_version, roots, &bundled_roots, &data_packs))
            .collect();
        packs.extend(inspect_dlss5_components(
            app_version,
            roots,
            &bundled_roots,
            &data_packs,
        ));
        let anr = inspect_anr(paths);
        let dlss5_models = inspect_dlss5_models(paths);
        let channel = SettingsStore::new(paths.config().join("app.json"))
            .load()
            .map(|settings| {
                ReframeworkReleaseService::normalize_channel(&settings.reframework_channel)
            })
            .unwrap_or("nightly")
            .to_string();
        let reframework_stable = ReframeworkReleaseService::inspect_stable(paths);

        AssetInventoryReport {
            packs,
            anr,
            dlss5_models,
            reframework_channel: channel,
            reframework_stable,
        }
    }

    /// Deletes only the user-downloaded override directory under
    /// `<data>/packs/<pack_id>` so the app safely falls back to its bundled
    /// baseline pack.
    pub fn revert_downloaded_pack(
        pack_id: &str,
        app_version: &str,
        paths: &AppPaths,
    ) -> Result<String, AppError> {
        Self::revert_downloaded_pack_with_roots(pack_id, app_version, paths, &PackLocator::roots())
    }

    pub fn revert_downloaded_pack_with_roots(
        pack_id: &str,
        app_version: &str,
        paths: &AppPaths,
        roots: &[PathBuf],
    ) -> Result<String, AppError> {
        let normalized = SafePath::normalize_relative(pack_id)?;
        let is_dlss5_component = normalized.eq_ignore_ascii_case(DLSS5_RESHADE_ID)
            || normalized.eq_ignore_ascii_case(DLSS5_GITC_ID);
        if normalized.contains('/')
            || (!is_dlss5_component
                && (!supports_online_update(&normalized)
                    || !MANAGED_PACK_IDS
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(&normalized))))
        {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("packId", pack_id.to_string())
                .with("reason", "pack is not a managed built-in asset pack"));
        }

        let data_packs = paths.packs();
        let bundled_roots: Vec<PathBuf> = roots
            .iter()
            .filter(|root| !same_path_key(root, &data_packs))
            .cloned()
            .collect();
        if is_dlss5_component {
            return Dlss5ReleaseService::revert_component_with_roots(
                &normalized,
                app_version,
                paths,
                roots,
                &bundled_roots,
            );
        }
        let Some(bundled_dir) =
            PackLocator::find_in_for_app(&bundled_roots, &normalized, app_version)
        else {
            return Err(AppError::new(ErrorCode::PackNotFound)
                .with("packId", normalized)
                .with(
                    "reason",
                    "no bundled baseline pack is available to revert to",
                ));
        };
        let bundled_pack = PackJson::load(&bundled_dir.join("pack.json"))?;

        let downloaded_dir = TargetPath::combine(&data_packs, &normalized)?;
        if !downloaded_dir.is_dir() {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("path", downloaded_dir.display().to_string())
                .with("reason", "no downloaded override exists for this pack"));
        }
        std::fs::remove_dir_all(&downloaded_dir).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", downloaded_dir.display().to_string())
                .with("reason", error.to_string())
        })?;
        Ok(bundled_pack.version)
    }
}

fn inspect_pack(
    pack_id: &str,
    app_version: &str,
    all_roots: &[PathBuf],
    bundled_roots: &[PathBuf],
    data_packs: &Path,
) -> ManagedPackInventory {
    let active_dir = PackLocator::find_in_for_app(all_roots, pack_id, app_version);
    let bundled_dir = PackLocator::find_in_for_app(bundled_roots, pack_id, app_version);
    let bundled_version = bundled_dir
        .as_deref()
        .and_then(|dir| {
            PackJson::load(&dir.join("pack.json"))
                .ok()
                .map(|pack| (dir, pack))
        })
        .map(|(dir, pack)| format_pack_version_label(&pack.id, dir, &pack.version));
    let online_supported = supports_online_update(pack_id);

    let Some(dir) = active_dir else {
        return missing_or_unreadable_pack(
            pack_id,
            bundled_version,
            "missing",
            false,
            online_supported,
            None,
        );
    };

    let is_downloaded = online_supported && is_under_dir(&dir, data_packs);
    let can_revert =
        is_downloaded && data_packs.join(pack_id).is_dir() && bundled_version.is_some();
    let source = if is_downloaded {
        "downloaded"
    } else {
        "bundled"
    };

    let Ok(pack) = PackJson::load(&dir.join("pack.json")) else {
        return missing_or_unreadable_pack(
            pack_id,
            bundled_version,
            source,
            can_revert,
            online_supported,
            Some(dir.display().to_string()),
        );
    };

    let files = collect_pack_files(&dir, &pack);
    let total_bytes = files.iter().map(|entry| entry.size).sum();
    let file_count = files.len();
    let active_version = format_pack_version_label(&pack.id, &dir, &pack.version);

    ManagedPackInventory {
        id: pack.id,
        display_name: pack.display_name,
        active_version: Some(active_version),
        bundled_version,
        source: source.to_string(),
        can_revert,
        supports_online_update: online_supported,
        directory: Some(dir.display().to_string()),
        total_bytes,
        file_count,
        files,
    }
}

fn missing_or_unreadable_pack(
    pack_id: &str,
    bundled_version: Option<String>,
    source: &str,
    can_revert: bool,
    supports_online_update: bool,
    directory: Option<String>,
) -> ManagedPackInventory {
    ManagedPackInventory {
        id: pack_id.to_string(),
        display_name: pack_id.to_string(),
        active_version: None,
        bundled_version,
        source: source.to_string(),
        can_revert,
        supports_online_update,
        directory,
        total_bytes: 0,
        file_count: 0,
        files: Vec::new(),
    }
}

fn collect_pack_files(pack_dir: &Path, pack: &AssetPack) -> Vec<AssetFileEntry> {
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();

    for file in pack.files.iter().flatten() {
        let rel = normalize_rel(&file.source);
        if !seen.insert(rel.to_ascii_lowercase()) {
            continue;
        }
        let path = TargetPath::combine(pack_dir, &file.source).ok();
        let metadata = path.as_deref().and_then(|p| std::fs::metadata(p).ok());
        let exists = metadata.as_ref().is_some_and(|meta| meta.is_file());
        let size = metadata
            .as_ref()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len())
            .unwrap_or_else(|| file.size.unwrap_or(0).max(0) as u64);
        entries.push(AssetFileEntry {
            relative_path: rel,
            size,
            role: if file.role.is_empty() {
                "other".to_string()
            } else {
                file.role.clone()
            },
            exists,
        });
    }

    if let Some(ini) = pack.ini.as_ref()
        && !ini.template.trim().is_empty()
    {
        push_extra_file(pack_dir, &ini.template, "config", &mut seen, &mut entries);
    }

    for step in pack.steps.iter().flatten() {
        if !step.kind.eq_ignore_ascii_case("runInstaller") {
            continue;
        }
        if let Some(arguments) = step.arguments.as_ref()
            && let Some((_, source)) = arguments
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("source"))
        {
            push_extra_file(pack_dir, source, "installer", &mut seen, &mut entries);
        }
    }

    if pack.id.eq_ignore_ascii_case(DLSS5_PACK_ID) {
        for extra in Dlss5ReleaseService::extra_inventory_files(pack_dir) {
            if seen.insert(extra.relative_path.to_ascii_lowercase()) {
                entries.push(extra);
            }
        }
    }

    entries.sort_by(|a, b| {
        a.relative_path
            .to_ascii_lowercase()
            .cmp(&b.relative_path.to_ascii_lowercase())
    });
    entries
}

fn push_extra_file(
    pack_dir: &Path,
    source: &str,
    role: &str,
    seen: &mut BTreeSet<String>,
    entries: &mut Vec<AssetFileEntry>,
) {
    let rel = normalize_rel(source);
    if !seen.insert(rel.to_ascii_lowercase()) {
        return;
    }
    let metadata = TargetPath::combine(pack_dir, source)
        .ok()
        .and_then(|path| std::fs::metadata(path).ok());
    let exists = metadata.as_ref().is_some_and(|meta| meta.is_file());
    let size = metadata
        .as_ref()
        .filter(|meta| meta.is_file())
        .map_or(0, |meta| meta.len());
    entries.push(AssetFileEntry {
        relative_path: rel,
        size,
        role: role.to_string(),
        exists,
    });
}

fn inspect_anr(paths: &AppPaths) -> AnrAssetInventory {
    let Some(info) = AnrPackageService::load_current(paths.root()) else {
        return AnrAssetInventory {
            installed: false,
            version: None,
            kind: None,
            directory: paths.packs().join("anr-fg").display().to_string(),
            total_bytes: 0,
            file_count: 0,
            files: Vec::new(),
        };
    };
    let mut files = Vec::new();
    collect_directory_files(&info.payload_directory, &info.payload_directory, &mut files);
    files.sort_by_key(|a| a.relative_path.to_ascii_lowercase());
    let total_bytes = files.iter().map(|entry| entry.size).sum();
    let file_count = files.len();
    let kind = match info.kind {
        AnrPackageKind::Full => "full",
        AnrPackageKind::Addon => "addon",
    };
    AnrAssetInventory {
        installed: true,
        version: Some(info.version),
        kind: Some(kind.to_string()),
        directory: info.payload_directory.display().to_string(),
        total_bytes,
        file_count,
        files,
    }
}

fn collect_directory_files(root: &Path, current: &Path, out: &mut Vec<AssetFileEntry>) {
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_directory_files(root, &path, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .ok()
                .map(|p| normalize_rel(&p.to_string_lossy()))
                .unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
            out.push(AssetFileEntry {
                relative_path: rel,
                size: entry.metadata().map_or(0, |meta| meta.len()),
                role: "payload".to_string(),
                exists: true,
            });
        }
    }
}

fn inspect_dlss5_models(paths: &AppPaths) -> Dlss5ModelInventory {
    let active_id = Dlss5ModelStore::active(paths).map(|model| model.id);
    let models: Vec<Dlss5ModelAssetEntry> = Dlss5ModelStore::list(paths)
        .into_iter()
        .map(|model| Dlss5ModelAssetEntry {
            exists: model.path.is_file(),
            active: active_id.as_deref() == Some(model.id.as_str()),
            id: model.id,
            name: model.name,
            size: model.size,
        })
        .collect();
    Dlss5ModelInventory {
        directory: Dlss5ModelStore::files_directory(paths)
            .display()
            .to_string(),
        active_id,
        total_bytes: models.iter().map(|model| model.size).sum(),
        file_count: models.len(),
        models,
    }
}

fn format_pack_version_label(pack_id: &str, pack_dir: &Path, version: &str) -> String {
    if pack_id.eq_ignore_ascii_case(REFRAMEWORK_PACK_ID) {
        ReframeworkReleaseService::local_nightly_label(pack_dir, version)
    } else if pack_id.eq_ignore_ascii_case(FLUXMOTION_PACK_ID) {
        FluxMotionReleaseService::local_release_title(pack_dir, version)
    } else if pack_id.eq_ignore_ascii_case(DLSS5_PACK_ID) {
        Dlss5ReleaseService::local_version_label(pack_dir, version)
    } else {
        version.to_string()
    }
}

fn normalize_rel(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn same_path_key(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

fn is_under_dir(path: &Path, dir: &Path) -> bool {
    let p = path_key(path);
    let d = path_key(dir);
    p == d || p.starts_with(&format!("{d}\\"))
}

#[cfg(test)]
#[path = "pack_inventory_tests.rs"]
mod tests;
