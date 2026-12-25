use std::collections::BTreeSet;
use std::path::Path;

use fgm_domain::pack::AssetPack;

use crate::anr::{AnrPackageKind, AnrPackageService};
use crate::dlss5::Dlss5ModelStore;
use crate::paths::{AppPaths, TargetPath};

use super::dlss5_release::{DLSS5_PACK_ID, Dlss5ReleaseService};
use super::pack_inventory::{
    AnrAssetInventory, AssetFileEntry, Dlss5ModelAssetEntry, Dlss5ModelInventory,
};

pub(super) fn collect_pack_files(pack_dir: &Path, pack: &AssetPack) -> Vec<AssetFileEntry> {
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

pub(super) fn inspect_anr(paths: &AppPaths) -> AnrAssetInventory {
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

pub(super) fn inspect_dlss5_models(paths: &AppPaths) -> Dlss5ModelInventory {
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

fn normalize_rel(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

pub(super) fn same_path_key(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

pub(super) fn is_under_dir(path: &Path, dir: &Path) -> bool {
    let p = path_key(path);
    let d = path_key(dir);
    p == d || p.starts_with(&format!("{d}\\"))
}
