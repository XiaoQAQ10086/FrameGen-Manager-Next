use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::PackValidator;
use serde::{Deserialize, Serialize};

use crate::archive::ZipArchive;
use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::pack_payload::PackPayloadValidator;
use crate::paths::{AppPaths, TargetPath};
use crate::pe::PeImports;

use super::fluxmotion_github::{ResolvedRelease, resolve_latest_release};
use super::fluxmotion_manifest::{
    FLUXMOTION_PACK_ID, FluxMotionManifest, build_asset_pack_with_title, synthesize_from_directory,
};
use super::pack_download::{download_verified, io_error, prune_old_versions, single_segment};
use super::pack_index::{PackInstallReport, PackUpdateCandidate};
use super::pack_locator::PackLocator;
use super::pack_version::{app_satisfies_min, is_newer_pack};

const RELEASE_META_FILE: &str = "release-meta.json";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FluxMotionReleaseMeta {
    pub tag: String,
    pub release_title: String,
    pub version: String,
    #[serde(default)]
    pub asset_updated_at: String,
    #[serde(default)]
    pub asset_size: u64,
}

/// Checks and installs FluxMotion updates from `XiaoQAQ10086/FluxMotion`
/// GitHub Releases using a single compact ZIP + embedded `manifest.json`,
/// followed by file-level SHA-256 delta updates into the local cache.
pub struct FluxMotionReleaseService;

impl FluxMotionReleaseService {
    pub const PACK_ID: &'static str = FLUXMOTION_PACK_ID;

    /// Returns the display title (upstream Release title/tag) for the currently
    /// active local FluxMotion pack, if available.
    pub fn local_release_title(pack_dir: &Path, fallback_version: &str) -> String {
        if let Some(meta) = load_release_meta(pack_dir)
            && !meta.release_title.trim().is_empty()
        {
            return meta.release_title;
        }
        if let Ok(bytes) = std::fs::read(pack_dir.join("manifest.json"))
            && let Ok(manifest) = FluxMotionManifest::parse(&bytes)
            && !manifest.tag.trim().is_empty()
        {
            return manifest.tag;
        }
        if fallback_version.starts_with(['v', 'V']) || fallback_version.is_empty() {
            fallback_version.to_string()
        } else {
            format!("v{fallback_version}")
        }
    }

    pub fn check(
        include_prerelease: bool,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
    ) -> Result<Option<PackUpdateCandidate>, AppError> {
        let Some(resolved) = resolve_latest_release(include_prerelease, paths, cancelled)? else {
            return Ok(None);
        };
        let local_dir = PackLocator::find_for_app(Self::PACK_ID, app_version);
        let local_pack = local_dir
            .as_deref()
            .and_then(|dir| PackJson::load(&dir.join("pack.json")).ok());
        let local_meta = local_dir.as_deref().and_then(load_release_meta);
        let current_version = local_pack
            .as_ref()
            .map(|pack| pack.version.clone())
            .unwrap_or_default();
        let current_label = local_dir
            .as_deref()
            .map(|dir| Self::local_release_title(dir, &current_version))
            .unwrap_or_else(|| current_version.clone());

        let same_version = !current_version.is_empty()
            && !is_newer_pack(&resolved.version, &current_version)
            && !is_newer_pack(&current_version, &resolved.version);
        let asset_republished = same_version
            && local_meta.as_ref().is_some_and(|meta| {
                (!resolved.asset_updated_at.is_empty()
                    && !meta.asset_updated_at.is_empty()
                    && meta.asset_updated_at != resolved.asset_updated_at)
                    || (resolved.archive_size > 0
                        && meta.asset_size > 0
                        && meta.asset_size != resolved.archive_size)
            });

        if !current_version.is_empty()
            && !is_newer_pack(&resolved.version, &current_version)
            && !asset_republished
        {
            return Ok(None);
        }

        Ok(Some(PackUpdateCandidate {
            id: Self::PACK_ID.to_string(),
            display_name: resolved.release_title.clone(),
            current_version: current_label,
            new_version: resolved.release_title,
            min_app_version: "2.0.0".to_string(),
            notes: resolved.notes,
            download_bytes: resolved.archive_size,
            reused_bytes: 0,
            total_bytes: resolved.archive_size,
            reused_files: 0,
            download_files: 1,
        }))
    }

    pub fn install(
        include_prerelease: bool,
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let resolved =
            resolve_latest_release(include_prerelease, paths, cancelled)?.ok_or_else(|| {
                AppError::new(ErrorCode::PackNotFound)
                    .with("packId", Self::PACK_ID)
                    .with("reason", "no matching FluxMotion release found")
            })?;
        Self::install_resolved(
            &resolved,
            app_version,
            paths,
            None,
            cancelled,
            &mut progress,
        )
    }

    fn install_resolved(
        resolved: &ResolvedRelease,
        app_version: &str,
        paths: &AppPaths,
        roots_override: Option<&[PathBuf]>,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let safe_id = single_segment(Self::PACK_ID)?;
        let safe_version = single_segment(&resolved.version)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let staging = paths
            .cache()
            .join("pack-staging")
            .join(format!("{safe_id}-{safe_version}-{stamp}"));
        std::fs::create_dir_all(&staging).map_err(|error| io_error(&staging, error))?;

        let staged = stage_single_zip_release(
            resolved,
            app_version,
            &staging,
            roots_override,
            cancelled,
            progress,
        );
        let (reused_files, reused_bytes, changed_files, changed_bytes) = match staged {
            Ok(stats) => stats,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(error);
            }
        };

        let pack_root = paths.packs().join(&safe_id);
        std::fs::create_dir_all(&pack_root).map_err(|error| io_error(&pack_root, error))?;
        let final_dir = pack_root.join(&safe_version);
        if final_dir.exists() {
            let _ = std::fs::remove_dir_all(&final_dir);
        }
        if let Err(error) = std::fs::rename(&staging, &final_dir) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(io_error(&final_dir, error));
        }
        prune_old_versions(&pack_root, &safe_version);
        invalidate_fingerprint(paths);

        Ok(PackInstallReport {
            id: Self::PACK_ID.to_string(),
            version: resolved.release_title.clone(),
            directory: final_dir.display().to_string(),
            reused_files,
            reused_bytes,
            downloaded_files: changed_files,
            downloaded_bytes: changed_bytes,
        })
    }
}

fn stage_single_zip_release(
    resolved: &ResolvedRelease,
    app_version: &str,
    staging: &Path,
    roots_override: Option<&[PathBuf]>,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(usize, u64, usize, u64), AppError> {
    let zip_path = staging.join("_fluxmotion.zip");
    download_verified(
        std::slice::from_ref(&resolved.archive_url),
        &zip_path,
        resolved.archive_sha256.as_deref(),
        cancelled,
        &mut |done| progress(done, resolved.archive_size),
    )?;

    let extract_dir = staging.join("_extracted");
    std::fs::create_dir_all(&extract_dir).map_err(|error| io_error(&extract_dir, error))?;
    let zip_bytes = std::fs::read(&zip_path).map_err(|error| io_error(&zip_path, error))?;
    ZipArchive::extract_to(&zip_bytes, &extract_dir)?;
    let _ = std::fs::remove_file(&zip_path);

    let manifest_file = extract_dir.join("manifest.json");
    let manifest = if manifest_file.is_file() {
        let raw = std::fs::read(&manifest_file).map_err(|error| io_error(&manifest_file, error))?;
        FluxMotionManifest::parse(&raw)?
    } else {
        synthesize_from_directory(&extract_dir, &resolved.version, &resolved.tag)?
    };
    if let Some(min_app) = manifest.min_app_version.as_deref()
        && !min_app.trim().is_empty()
        && !app_satisfies_min(min_app, app_version)
    {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", FLUXMOTION_PACK_ID)
            .with("minAppVersion", min_app.trim().to_string())
            .with("layoutChanged", "true")
            .with(
                "reason",
                "upstream FluxMotion release requires a newer app version",
            ));
    }

    // Verify every extracted file against manifest size + sha256, then perform
    // file-level delta staging against existing local cache files.
    let local_files = local_file_map(app_version, roots_override);
    let mut reused_files = 0_usize;
    let mut reused_bytes = 0_u64;
    let mut changed_files = 0_usize;
    let mut changed_bytes = 0_u64;

    for file in &manifest.files {
        let rel = file.normalized_path()?;
        let extracted = TargetPath::combine(&extract_dir, &rel)?;
        if !extracted.is_file() {
            return Err(AppError::new(ErrorCode::PackHashMismatch)
                .with("path", rel)
                .with("reason", "archive is missing file listed in manifest.json"));
        }
        let actual_size = std::fs::metadata(&extracted)
            .map_err(|error| io_error(&extracted, error))?
            .len();
        if actual_size != file.size {
            return Err(AppError::new(ErrorCode::PackHashMismatch)
                .with("path", rel)
                .with("reason", "extracted file size does not match manifest.json"));
        }
        let expected_hash = file.sha256.to_ascii_lowercase();
        let actual_hash = FileHasher::sha256_file(&extracted)?;
        if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
            return Err(AppError::new(ErrorCode::PackHashMismatch)
                .with("path", rel)
                .with("expected", expected_hash)
                .with("actual", actual_hash));
        }
        let lower_rel = rel.to_ascii_lowercase();
        if (lower_rel.ends_with(".dll") || lower_rel.ends_with(".asi"))
            && !PeImports::is_valid_pe64(&extracted)
        {
            return Err(AppError::new(ErrorCode::PackInvalid)
                .with("packId", FLUXMOTION_PACK_ID)
                .with("path", rel)
                .with("layoutChanged", "true")
                .with(
                    "reason",
                    "extracted binary is not a valid 64-bit Windows PE",
                ));
        }

        let dest = TargetPath::combine(staging, &rel)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
        }
        let unchanged = local_files.get(&expected_hash).is_some_and(|local_path| {
            std::fs::metadata(local_path).is_ok_and(|meta| meta.len() == file.size)
                && FileHasher::sha256_file(local_path)
                    .is_ok_and(|h| h.eq_ignore_ascii_case(&expected_hash))
                && std::fs::copy(local_path, &dest).is_ok()
        });
        if unchanged {
            reused_files += 1;
            reused_bytes = reused_bytes.saturating_add(file.size);
        } else {
            std::fs::copy(&extracted, &dest).map_err(|error| io_error(&dest, error))?;
            changed_files += 1;
            changed_bytes = changed_bytes.saturating_add(file.size);
        }
    }
    let _ = std::fs::remove_dir_all(&extract_dir);

    let pack = build_asset_pack_with_title(&manifest, Some(&resolved.release_title))?;
    let pack_bytes = serde_json::to_vec_pretty(&pack)
        .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?;
    AtomicFile::write(&staging.join("pack.json"), &pack_bytes)?;
    if let Ok(manifest_bytes) = serde_json::to_vec_pretty(&manifest) {
        let _ = AtomicFile::write(&staging.join("manifest.json"), &manifest_bytes);
    }
    let meta = FluxMotionReleaseMeta {
        tag: resolved.tag.clone(),
        release_title: resolved.release_title.clone(),
        version: pack.version.clone(),
        asset_updated_at: resolved.asset_updated_at.clone(),
        asset_size: resolved.archive_size,
    };
    if let Ok(meta_bytes) = serde_json::to_vec_pretty(&meta) {
        let _ = AtomicFile::write(&staging.join(RELEASE_META_FILE), &meta_bytes);
    }

    let schema = PackValidator::validate(&pack, Some(app_version));
    if !schema.is_valid() {
        return Err(AppError::new(ErrorCode::PackInvalid).with(
            "reason",
            format!(
                "FluxMotion pack schema invalid ({} issues)",
                schema.issues().len()
            ),
        ));
    }
    let payload = PackPayloadValidator::validate(&pack, staging, true);
    if !payload.is_valid() {
        return Err(AppError::new(ErrorCode::PackHashMismatch).with(
            "reason",
            format!(
                "FluxMotion payload invalid ({} issues)",
                payload.issues().len()
            ),
        ));
    }
    Ok((reused_files, reused_bytes, changed_files, changed_bytes))
}

fn load_release_meta(pack_dir: &Path) -> Option<FluxMotionReleaseMeta> {
    let bytes = std::fs::read(pack_dir.join(RELEASE_META_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn local_file_map(
    app_version: &str,
    roots_override: Option<&[PathBuf]>,
) -> HashMap<String, PathBuf> {
    let roots = roots_override
        .map(<[PathBuf]>::to_vec)
        .unwrap_or_else(PackLocator::roots);
    let mut map = HashMap::new();
    let Some(dir) = PackLocator::find_in_for_app(&roots, FLUXMOTION_PACK_ID, app_version) else {
        return map;
    };
    let Ok(pack) = PackJson::load(&dir.join("pack.json")) else {
        return map;
    };
    for file in pack.files.iter().flatten() {
        if let Some(hash) = &file.sha256
            && let Ok(path) = TargetPath::combine(&dir, &file.source)
            && path.is_file()
        {
            map.insert(hash.to_ascii_lowercase(), path);
        }
    }
    if let Some(ini) = &pack.ini
        && let Some(hash) = &ini.template_sha256
        && let Ok(path) = TargetPath::combine(&dir, &ini.template)
        && path.is_file()
    {
        map.insert(hash.to_ascii_lowercase(), path);
    }
    map
}
