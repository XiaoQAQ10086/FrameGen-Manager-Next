use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::pack_json::PackJson;
use crate::paths::{AppPaths, TargetPath};

use super::dlss5_stage::{make_staging_dir, stage_dlss5_update};
use super::dlss5_upstream::{resolve_latest_gitc, resolve_latest_reshade};
use super::pack_download::{io_error, prune_old_versions, single_segment};
use super::pack_index::{PackInstallReport, PackUpdateCandidate};
use super::pack_inventory::AssetFileEntry;
use super::pack_locator::PackLocator;
use super::pack_version::is_newer_pack;

pub const DLSS5_PACK_ID: &str = "dlss5.reshade-gitc";
pub const DLSS5_RESHADE_ID: &str = "dlss5.reshade";
pub const DLSS5_GITC_ID: &str = "dlss5.gitc";
pub const BUNDLED_RESHADE_VERSION: &str = "6.9.0";
pub const BUNDLED_GITC_VERSION: &str = "2.1.0";
pub const DLSS5_META_FILE: &str = "release-meta.json";
pub const RESHADE_DLL_64_REL: &str = "reshade/ReShade64.dll";
pub const RESHADE_DLL_32_REL: &str = "reshade/ReShade32.dll";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dlss5ReleaseMeta {
    pub reshade_version: String,
    pub gitc_version: String,
    pub label: String,
    pub pack_version: String,
    pub reshade64_sha256: String,
    pub reshade32_sha256: String,
}

/// Direct-upstream incremental updater for DLSS5 components:
/// `dlss5.reshade` (ReShade Add-on from `reshade.me`) and
/// `dlss5.gitc` (GITC Uplift from GitHub Releases), composed into the
/// backward-compatible `dlss5.reshade-gitc` deployment pack.
pub struct Dlss5ReleaseService;

impl Dlss5ReleaseService {
    pub fn is_dlss5_pack_id(id: &str) -> bool {
        id.eq_ignore_ascii_case(DLSS5_PACK_ID)
            || id.eq_ignore_ascii_case(DLSS5_RESHADE_ID)
            || id.eq_ignore_ascii_case(DLSS5_GITC_ID)
    }

    pub fn load_meta(pack_dir: &Path) -> Option<Dlss5ReleaseMeta> {
        let bytes = std::fs::read(pack_dir.join(DLSS5_META_FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn local_versions(pack_dir: &Path) -> (String, String) {
        if let Some(meta) = Self::load_meta(pack_dir)
            && !meta.reshade_version.trim().is_empty()
            && !meta.gitc_version.trim().is_empty()
        {
            return (meta.reshade_version, meta.gitc_version);
        }
        if let Ok(pack) = PackJson::load(&pack_dir.join("pack.json")) {
            let reshade = extract_labeled_version(&pack.display_name, "ReShade")
                .unwrap_or_else(|| BUNDLED_RESHADE_VERSION.to_string());
            let gitc = extract_labeled_version(&pack.display_name, "GITC Uplift")
                .or_else(|| extract_labeled_version(&pack.display_name, "GITC"))
                .unwrap_or_else(|| BUNDLED_GITC_VERSION.to_string());
            return (reshade, gitc);
        }
        (
            BUNDLED_RESHADE_VERSION.to_string(),
            BUNDLED_GITC_VERSION.to_string(),
        )
    }

    pub fn local_version_label(pack_dir: &Path, _fallback_version: &str) -> String {
        if let Some(meta) = Self::load_meta(pack_dir)
            && !meta.label.trim().is_empty()
        {
            return meta.label;
        }
        let (reshade, gitc) = Self::local_versions(pack_dir);
        format_dlss5_label(&reshade, &gitc)
    }

    pub fn extra_inventory_files(pack_dir: &Path) -> Vec<AssetFileEntry> {
        let mut out = Vec::new();
        for rel in [RESHADE_DLL_64_REL, RESHADE_DLL_32_REL] {
            if let Ok(path) = TargetPath::combine(pack_dir, rel)
                && let Ok(meta) = std::fs::metadata(&path)
                && meta.is_file()
            {
                out.push(AssetFileEntry {
                    relative_path: rel.to_string(),
                    size: meta.len(),
                    role: "runtime".to_string(),
                    exists: true,
                });
            }
        }
        out
    }

    pub fn check_components(
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
    ) -> Result<Vec<PackUpdateCandidate>, AppError> {
        Self::check_components_with_options(app_version, paths, None, None, None, cancelled)
    }

    pub fn check_components_with_options(
        app_version: &str,
        paths: &AppPaths,
        roots_override: Option<&[PathBuf]>,
        reshade_url: Option<&str>,
        gitc_url: Option<&str>,
        cancelled: &AtomicBool,
    ) -> Result<Vec<PackUpdateCandidate>, AppError> {
        let local_dir = match roots_override {
            Some(roots) => PackLocator::find_in_for_app(roots, DLSS5_PACK_ID, app_version),
            None => PackLocator::find_for_app(DLSS5_PACK_ID, app_version),
        };
        let Some(local_dir) = local_dir else {
            return Ok(Vec::new());
        };
        let local_pack = PackJson::load(&local_dir.join("pack.json"))?;
        let (local_reshade, local_gitc) = Self::local_versions(&local_dir);

        let (reshade_res, gitc_res) = std::thread::scope(|scope| {
            let r_handle = scope.spawn(|| resolve_latest_reshade(reshade_url, cancelled));
            let g_handle = scope.spawn(|| resolve_latest_gitc(gitc_url, paths, cancelled));
            (
                r_handle.join().unwrap_or_else(|_| {
                    Err(AppError::new(ErrorCode::Internal).with("reason", "reshade probe panicked"))
                }),
                g_handle.join().unwrap_or_else(|_| {
                    Err(AppError::new(ErrorCode::Internal).with("reason", "gitc probe panicked"))
                }),
            )
        });
        if let Err(ref error) = reshade_res
            && error.code == ErrorCode::OperationCancelled
        {
            return Err(error.clone());
        }
        if let Err(ref error) = gitc_res
            && error.code == ErrorCode::OperationCancelled
        {
            return Err(error.clone());
        }

        let (remote_reshade, remote_gitc) = match (reshade_res, gitc_res) {
            (Err(e1), Err(_)) => return Err(e1),
            (r, g) => (r.ok().flatten(), g.ok().flatten()),
        };

        let mut updates = Vec::new();
        let shader_files: Vec<_> = local_pack
            .files
            .iter()
            .flatten()
            .filter(|f| !is_gitc_file(&f.source) && !f.role.eq_ignore_ascii_case("model"))
            .collect();
        let shader_bytes: u64 = shader_files
            .iter()
            .map(|f| f.size.unwrap_or(0).max(0) as u64)
            .sum();

        if let Some(r) = remote_reshade
            .as_ref()
            .filter(|item| is_newer_pack(&item.version, &local_reshade))
        {
            let download_bytes = 4_500_000u64;
            updates.push(PackUpdateCandidate {
                id: DLSS5_RESHADE_ID.to_string(),
                display_name: format!("DLSS5 · ReShade {}", r.version),
                current_version: local_reshade.clone(),
                new_version: r.version.clone(),
                min_app_version: "2.0.0".to_string(),
                notes: format!("ReShade {local_reshade} → {}", r.version),
                download_bytes,
                reused_bytes: shader_bytes,
                total_bytes: shader_bytes.saturating_add(download_bytes),
                reused_files: shader_files.len(),
                download_files: 1,
            });
        }

        if let Some(g) = remote_gitc
            .as_ref()
            .filter(|item| is_newer_pack(&item.version, &local_gitc))
        {
            let download_bytes = g.archive_size.max(4_000_000);
            updates.push(PackUpdateCandidate {
                id: DLSS5_GITC_ID.to_string(),
                display_name: format!("DLSS5 · GITC Uplift {}", g.version),
                current_version: local_gitc.clone(),
                new_version: g.version.clone(),
                min_app_version: "2.0.0".to_string(),
                notes: format!("GITC Uplift {local_gitc} → {}", g.version),
                download_bytes,
                reused_bytes: shader_bytes,
                total_bytes: shader_bytes.saturating_add(download_bytes),
                reused_files: shader_files.len(),
                download_files: 1,
            });
        }

        Ok(updates)
    }

    pub fn install_component(
        component_id: &str,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        Self::install_component_with_options(
            component_id,
            app_version,
            paths,
            None,
            None,
            None,
            cancelled,
            &mut progress,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn install_component_with_options(
        component_id: &str,
        app_version: &str,
        paths: &AppPaths,
        roots_override: Option<&[PathBuf]>,
        reshade_url: Option<&str>,
        gitc_url: Option<&str>,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let want_reshade = component_id.eq_ignore_ascii_case(DLSS5_RESHADE_ID)
            || component_id.eq_ignore_ascii_case(DLSS5_PACK_ID);
        let want_gitc = component_id.eq_ignore_ascii_case(DLSS5_GITC_ID)
            || component_id.eq_ignore_ascii_case(DLSS5_PACK_ID);

        let local_dir = match roots_override {
            Some(roots) => PackLocator::find_in_for_app(roots, DLSS5_PACK_ID, app_version),
            None => PackLocator::find_for_app(DLSS5_PACK_ID, app_version),
        }
        .ok_or_else(|| AppError::new(ErrorCode::PackNotFound).with("packId", DLSS5_PACK_ID))?;
        let local_pack = PackJson::load(&local_dir.join("pack.json"))?;
        let (local_reshade, local_gitc) = Self::local_versions(&local_dir);

        let remote_reshade = if want_reshade {
            resolve_latest_reshade(reshade_url, cancelled)?
        } else {
            None
        };
        let remote_gitc = if want_gitc {
            resolve_latest_gitc(gitc_url, paths, cancelled)?
        } else {
            None
        };

        let reshade_update = remote_reshade
            .as_ref()
            .filter(|item| is_newer_pack(&item.version, &local_reshade));
        let gitc_update = remote_gitc
            .as_ref()
            .filter(|item| is_newer_pack(&item.version, &local_gitc));

        if reshade_update.is_none() && gitc_update.is_none() {
            return Err(AppError::new(ErrorCode::PackNotFound)
                .with("packId", component_id)
                .with("reason", "DLSS5 component is already up to date"));
        }

        let target_reshade = reshade_update.map_or(local_reshade.as_str(), |r| r.version.as_str());
        let target_gitc = gitc_update.map_or(local_gitc.as_str(), |g| g.version.as_str());
        let pack_version = encode_pack_version(target_reshade, target_gitc)?;
        let safe_version = single_segment(&pack_version)?;
        let staging = make_staging_dir(paths, &safe_version)?;

        let outcome = stage_dlss5_update(
            &local_dir,
            &local_pack,
            &local_dir,
            target_reshade,
            target_gitc,
            reshade_update,
            gitc_update,
            app_version,
            &staging,
            cancelled,
            progress,
        );
        let stats = match outcome {
            Ok(stats) => stats,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(error);
            }
        };

        let final_dir = activate_staged_dlss5(paths, &staging, &safe_version)?;
        let reported_version = if component_id.eq_ignore_ascii_case(DLSS5_RESHADE_ID) {
            target_reshade.to_string()
        } else if component_id.eq_ignore_ascii_case(DLSS5_GITC_ID) {
            target_gitc.to_string()
        } else {
            format_dlss5_label(target_reshade, target_gitc)
        };

        Ok(PackInstallReport {
            id: component_id.to_string(),
            version: reported_version,
            directory: final_dir.display().to_string(),
            reused_files: stats.reused_files,
            reused_bytes: stats.reused_bytes,
            downloaded_files: stats.downloaded_files,
            downloaded_bytes: stats.downloaded_bytes,
        })
    }

    /// Reverts a single DLSS5 component (`dlss5.reshade` or `dlss5.gitc`) back
    /// to its bundled baseline version while preserving any online update of
    /// the sibling component. If both components return to bundled baseline,
    /// removes `<data>/packs/dlss5.reshade-gitc` completely.
    pub fn revert_component_with_roots(
        component_id: &str,
        app_version: &str,
        paths: &AppPaths,
        roots: &[PathBuf],
        bundled_roots: &[PathBuf],
    ) -> Result<String, AppError> {
        let Some(bundled_dir) =
            PackLocator::find_in_for_app(bundled_roots, DLSS5_PACK_ID, app_version)
        else {
            return Err(AppError::new(ErrorCode::PackNotFound)
                .with("packId", component_id)
                .with("reason", "no bundled DLSS5 baseline pack is available"));
        };
        let Some(active_dir) = PackLocator::find_in_for_app(roots, DLSS5_PACK_ID, app_version)
        else {
            return Err(AppError::new(ErrorCode::PackNotFound).with("packId", component_id));
        };
        let (bundled_r, bundled_g) = Self::local_versions(&bundled_dir);
        let (active_r, active_g) = Self::local_versions(&active_dir);

        let revert_r = component_id.eq_ignore_ascii_case(DLSS5_RESHADE_ID);
        let revert_g = component_id.eq_ignore_ascii_case(DLSS5_GITC_ID);
        let next_r = if revert_r { &bundled_r } else { &active_r };
        let next_g = if revert_g { &bundled_g } else { &active_g };

        if (revert_r && active_r == bundled_r) || (revert_g && active_g == bundled_g) {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("packId", component_id)
                .with("reason", "component is already at the bundled baseline"));
        }

        let downloaded_root = paths.packs().join(DLSS5_PACK_ID);
        if next_r == &bundled_r && next_g == &bundled_g {
            if downloaded_root.is_dir() {
                std::fs::remove_dir_all(&downloaded_root)
                    .map_err(|error| io_error(&downloaded_root, error))?;
            }
            invalidate_fingerprint(paths);
            return Ok(if revert_r { bundled_r } else { bundled_g });
        }

        // One component remains online-updated: recompose using bundled source
        // for the reverted component and active source for the kept component.
        let pack_version = encode_pack_version(next_r, next_g)?;
        let safe_version = single_segment(&pack_version)?;
        let staging = make_staging_dir(paths, &safe_version)?;
        let bundled_pack = PackJson::load(&bundled_dir.join("pack.json"))?;
        let active_pack = PackJson::load(&active_dir.join("pack.json"))?;

        let source_dir = if revert_r { &bundled_dir } else { &active_dir };
        let source_pack = if revert_r {
            &bundled_pack
        } else {
            &active_pack
        };
        let gitc_source_dir = if revert_g { &bundled_dir } else { &active_dir };
        let outcome = stage_dlss5_update(
            source_dir,
            source_pack,
            gitc_source_dir,
            next_r,
            next_g,
            None,
            None,
            app_version,
            &staging,
            &AtomicBool::new(false),
            &mut |_, _| {},
        );
        if let Err(error) = outcome {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        activate_staged_dlss5(paths, &staging, &safe_version)?;
        Ok(if revert_r { bundled_r } else { bundled_g })
    }
}

fn activate_staged_dlss5(
    paths: &AppPaths,
    staging: &Path,
    safe_version: &str,
) -> Result<PathBuf, AppError> {
    let pack_root = paths.packs().join(DLSS5_PACK_ID);
    std::fs::create_dir_all(&pack_root).map_err(|error| io_error(&pack_root, error))?;
    let final_dir = pack_root.join(safe_version);
    if final_dir.exists() {
        let _ = std::fs::remove_dir_all(&final_dir);
    }
    if let Err(error) = std::fs::rename(staging, &final_dir) {
        let _ = std::fs::remove_dir_all(staging);
        return Err(io_error(&final_dir, error));
    }
    prune_old_versions(&pack_root, safe_version);
    invalidate_fingerprint(paths);
    Ok(final_dir)
}

pub(crate) fn is_gitc_file(source: &str) -> bool {
    let norm = source.replace('\\', "/");
    matches!(
        norm.to_ascii_lowercase().as_str(),
        "addons/gitc-uplift.addon64"
            | "addons/gitc-uplift.addon32"
            | "addons/gitc-uplift-helper64.exe"
            | "shaders/uplift.fx"
            | "shaders/upliftmask.fx"
    )
}

pub(super) fn format_dlss5_label(reshade: &str, gitc: &str) -> String {
    format!("ReShade {reshade} + GITC {gitc}")
}

pub fn encode_pack_version(reshade: &str, gitc: &str) -> Result<String, AppError> {
    let r = encode_triplet(reshade)?;
    let g = encode_triplet(gitc)?;
    Ok(format!("7.{r}.{g}"))
}

fn encode_triplet(raw: &str) -> Result<u64, AppError> {
    let parts: Vec<&str> = raw.trim().split('.').collect();
    if parts.len() != 3 {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", DLSS5_PACK_ID)
            .with("reason", format!("invalid semantic version '{raw}'")));
    }
    let parse = |part: &str, name: &str| {
        part.parse::<u64>().map_err(|_| {
            AppError::new(ErrorCode::PackInvalid)
                .with("packId", DLSS5_PACK_ID)
                .with("reason", format!("invalid version {name} in '{raw}'"))
        })
    };
    Ok(parse(parts[0], "major")? * 10_000
        + parse(parts[1], "minor")? * 100
        + parse(parts[2], "patch")?)
}

fn extract_labeled_version(display_name: &str, label: &str) -> Option<String> {
    let pos = display_name.find(label)?;
    let rest = display_name[pos + label.len()..].trim_start();
    let token = rest
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .next()?;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() == 3 && parts.iter().all(|p| !p.is_empty()) {
        Some(token.to_string())
    } else {
        None
    }
}
