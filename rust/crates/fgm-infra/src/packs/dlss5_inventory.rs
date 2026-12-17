use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use fgm_domain::pack::AssetPack;

use crate::pack_json::PackJson;
use crate::paths::TargetPath;

use super::dlss5_release::{
    BUNDLED_GITC_VERSION, BUNDLED_RESHADE_VERSION, DLSS5_GITC_ID, DLSS5_PACK_ID, DLSS5_RESHADE_ID,
    Dlss5ReleaseService, is_gitc_file,
};
use super::pack_inventory::{AssetFileEntry, ManagedPackInventory};
use super::pack_locator::PackLocator;

/// Builds the two independent DLSS5 Asset Management cards (`dlss5.reshade` and
/// `dlss5.gitc`) from the composed `dlss5.reshade-gitc` pack directory.
pub(super) fn inspect_dlss5_components(
    app_version: &str,
    all_roots: &[PathBuf],
    bundled_roots: &[PathBuf],
    data_packs: &Path,
) -> Vec<ManagedPackInventory> {
    let active_dir = PackLocator::find_in_for_app(all_roots, DLSS5_PACK_ID, app_version);
    let bundled_dir = PackLocator::find_in_for_app(bundled_roots, DLSS5_PACK_ID, app_version);
    let (bundled_r, bundled_g) = bundled_dir
        .as_deref()
        .map(Dlss5ReleaseService::local_versions)
        .unwrap_or_else(|| {
            (
                BUNDLED_RESHADE_VERSION.to_string(),
                BUNDLED_GITC_VERSION.to_string(),
            )
        });
    let has_bundled = bundled_dir.is_some();

    let Some(dir) = active_dir else {
        return vec![
            missing_entry(
                DLSS5_RESHADE_ID,
                "DLSS5 · ReShade",
                has_bundled.then_some(bundled_r),
            ),
            missing_entry(
                DLSS5_GITC_ID,
                "DLSS5 · GITC Uplift",
                has_bundled.then_some(bundled_g),
            ),
        ];
    };

    let (active_r, active_g) = Dlss5ReleaseService::local_versions(&dir);
    let pack = PackJson::load(&dir.join("pack.json")).ok();
    let is_downloaded_dir = path_under(&dir, data_packs);
    let r_downloaded = is_downloaded_dir && (!has_bundled || active_r != bundled_r);
    let g_downloaded = is_downloaded_dir && (!has_bundled || active_g != bundled_g);

    let (r_files, g_files) = pack
        .as_ref()
        .map(|p| split_dlss5_files(&dir, p))
        .unwrap_or_default();

    let r_bytes: u64 = r_files.iter().map(|f| f.size).sum();
    let g_bytes: u64 = g_files.iter().map(|f| f.size).sum();
    let dir_str = Some(dir.display().to_string());

    vec![
        ManagedPackInventory {
            id: DLSS5_RESHADE_ID.to_string(),
            display_name: format!("ReShade {active_r}"),
            active_version: Some(active_r),
            bundled_version: has_bundled.then_some(bundled_r),
            source: if r_downloaded {
                "downloaded"
            } else {
                "bundled"
            }
            .to_string(),
            can_revert: r_downloaded && has_bundled,
            supports_online_update: true,
            directory: dir_str.clone(),
            total_bytes: r_bytes,
            file_count: r_files.len(),
            files: r_files,
        },
        ManagedPackInventory {
            id: DLSS5_GITC_ID.to_string(),
            display_name: format!("GITC Uplift {active_g}"),
            active_version: Some(active_g),
            bundled_version: has_bundled.then_some(bundled_g),
            source: if g_downloaded {
                "downloaded"
            } else {
                "bundled"
            }
            .to_string(),
            can_revert: g_downloaded && has_bundled,
            supports_online_update: true,
            directory: dir_str,
            total_bytes: g_bytes,
            file_count: g_files.len(),
            files: g_files,
        },
    ]
}

fn split_dlss5_files(
    pack_dir: &Path,
    pack: &AssetPack,
) -> (Vec<AssetFileEntry>, Vec<AssetFileEntry>) {
    let mut r_entries = Vec::new();
    let mut g_entries = Vec::new();
    let mut seen = BTreeSet::new();

    for file in pack.files.iter().flatten() {
        let rel = file
            .source
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        if !seen.insert(rel.to_ascii_lowercase()) {
            continue;
        }
        let metadata = TargetPath::combine(pack_dir, &file.source)
            .ok()
            .and_then(|p| std::fs::metadata(p).ok());
        let exists = metadata.as_ref().is_some_and(|m| m.is_file());
        let size = metadata
            .as_ref()
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .unwrap_or_else(|| file.size.unwrap_or(0).max(0) as u64);
        let entry = AssetFileEntry {
            relative_path: rel.clone(),
            size,
            role: if file.role.is_empty() {
                "other".to_string()
            } else {
                file.role.clone()
            },
            exists,
        };
        if is_gitc_file(&rel) {
            g_entries.push(entry);
        } else {
            r_entries.push(entry);
        }
    }

    for step in pack.steps.iter().flatten() {
        if step.kind.eq_ignore_ascii_case("runInstaller")
            && let Some(args) = step.arguments.as_ref()
            && let Some((_, source)) = args.iter().find(|(k, _)| k.eq_ignore_ascii_case("source"))
        {
            let rel = source
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_string();
            if seen.insert(rel.to_ascii_lowercase()) {
                let meta = TargetPath::combine(pack_dir, source)
                    .ok()
                    .and_then(|p| std::fs::metadata(p).ok());
                r_entries.push(AssetFileEntry {
                    relative_path: rel,
                    size: meta.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len()),
                    role: "installer".to_string(),
                    exists: meta.as_ref().is_some_and(|m| m.is_file()),
                });
            }
        }
    }

    for extra in Dlss5ReleaseService::extra_inventory_files(pack_dir) {
        if seen.insert(extra.relative_path.to_ascii_lowercase()) {
            r_entries.push(extra);
        }
    }

    r_entries.sort_by(|a, b| {
        a.relative_path
            .to_ascii_lowercase()
            .cmp(&b.relative_path.to_ascii_lowercase())
    });
    g_entries.sort_by(|a, b| {
        a.relative_path
            .to_ascii_lowercase()
            .cmp(&b.relative_path.to_ascii_lowercase())
    });
    (r_entries, g_entries)
}

fn missing_entry(id: &str, name: &str, bundled_version: Option<String>) -> ManagedPackInventory {
    ManagedPackInventory {
        id: id.to_string(),
        display_name: name.to_string(),
        active_version: None,
        bundled_version,
        source: "missing".to_string(),
        can_revert: false,
        supports_online_update: true,
        directory: None,
        total_bytes: 0,
        file_count: 0,
        files: Vec::new(),
    }
}

fn path_under(path: &Path, dir: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let p = norm(path);
    let d = norm(dir);
    p == d || p.starts_with(&format!("{d}\\"))
}
