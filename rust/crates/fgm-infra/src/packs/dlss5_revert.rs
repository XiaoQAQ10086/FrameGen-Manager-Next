use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::pack_json::PackJson;
use crate::paths::AppPaths;

use super::dlss5_release::{DLSS5_GITC_ID, DLSS5_PACK_ID, DLSS5_RESHADE_ID, Dlss5ReleaseService};
use super::dlss5_stage::{make_staging_dir, stage_dlss5_update};
use super::pack_download::{activate_staged_pack, io_error, single_segment};
use super::pack_locator::PackLocator;

impl Dlss5ReleaseService {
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
        activate_staged_pack(paths, DLSS5_PACK_ID, &staging, &safe_version, 0)?;
        Ok(if revert_r { bundled_r } else { bundled_g })
    }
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

pub(super) fn extract_labeled_version(display_name: &str, label: &str) -> Option<String> {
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
