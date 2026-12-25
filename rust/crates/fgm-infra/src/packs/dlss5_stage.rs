use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::{AssetPack, AssetPackFile, AssetPackStep, PackTrust, PackValidator};

use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_payload::PackPayloadValidator;
use crate::paths::{AppPaths, TargetPath};

use super::dlss5_release::{
    DLSS5_META_FILE, DLSS5_PACK_ID, Dlss5ReleaseMeta, encode_pack_version, format_dlss5_label,
};
use super::dlss5_stage_sources::{
    copy_with_parents, is_gitc_source, layout_error, stage_gitc_from_upstream,
    stage_reshade_from_local, stage_reshade_from_upstream,
};
use super::dlss5_upstream::{ResolvedGitc, ResolvedReShade};
use super::pack_download::io_error;

pub(super) const GITC_FILES: [(&str, &str, &str); 5] = [
    ("Addons/gitc-uplift.addon64", "gitc-uplift.addon64", "addon"),
    ("Addons/gitc-uplift.addon32", "gitc-uplift.addon32", "addon"),
    (
        "Addons/gitc-uplift-helper64.exe",
        "gitc-uplift-helper64.exe",
        "other",
    ),
    (
        "Shaders/Uplift.fx",
        "reshade-shaders/Shaders/GITC-Uplift/Uplift.fx",
        "shader",
    ),
    (
        "Shaders/UpliftMask.fx",
        "reshade-shaders/Shaders/GITC-Uplift/UpliftMask.fx",
        "shader",
    ),
];

pub(super) struct StageStats {
    pub(super) reused_files: usize,
    pub(super) reused_bytes: u64,
    pub(super) downloaded_files: usize,
    pub(super) downloaded_bytes: u64,
}

pub(super) fn make_staging_dir(paths: &AppPaths, version: &str) -> Result<PathBuf, AppError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = paths
        .cache()
        .join("pack-staging")
        .join(format!("dlss5-{version}-{stamp}"));
    std::fs::create_dir_all(&dir).map_err(|error| io_error(&dir, error))?;
    Ok(dir)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage_dlss5_update(
    local_dir: &Path,
    local_pack: &AssetPack,
    gitc_local_dir: &Path,
    target_reshade: &str,
    target_gitc: &str,
    reshade_download: Option<&ResolvedReShade>,
    gitc_download: Option<&ResolvedGitc>,
    app_version: &str,
    staging: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<StageStats, AppError> {
    let mut stats = StageStats {
        reused_files: 0,
        reused_bytes: 0,
        downloaded_files: 0,
        downloaded_bytes: 0,
    };

    let estimated_total = reshade_download.map_or(0, |_| 4_500_000u64)
        + gitc_download.map_or(0, |g| g.archive_size.max(4_000_000));
    let mut progress_offset = 0u64;

    // 1. Reuse all non-GITC shader/texture files from the current active pack.
    let mut pack_files: Vec<Option<AssetPackFile>> = Vec::new();
    for file in local_pack.files.iter().flatten() {
        if is_gitc_source(&file.source) || file.role.eq_ignore_ascii_case("model") {
            continue;
        }
        let src = TargetPath::combine(local_dir, &file.source)?;
        let dst = TargetPath::combine(staging, &file.source)?;
        copy_with_parents(&src, &dst)?;
        let size = std::fs::metadata(&dst)
            .map_err(|error| io_error(&dst, error))?
            .len();
        let sha = FileHasher::sha256_file(&dst)?;
        stats.reused_files += 1;
        stats.reused_bytes = stats.reused_bytes.saturating_add(size);
        pack_files.push(Some(AssetPackFile {
            source: file.source.clone(),
            target: file.target.clone(),
            role: file.role.clone(),
            required: file.required,
            proxy_slot: file.proxy_slot,
            sha256: Some(sha),
            size: Some(size as i64),
        }));
    }

    // 2. Stage GITC Uplift (download if newer, otherwise reuse local files).
    if let Some(gitc) = gitc_download {
        let zip_bytes = stage_gitc_from_upstream(
            gitc,
            staging,
            cancelled,
            &mut |done| {
                progress(
                    progress_offset.saturating_add(done),
                    estimated_total.max(done),
                );
            },
            &mut pack_files,
        )?;
        stats.downloaded_files += 1;
        stats.downloaded_bytes = stats.downloaded_bytes.saturating_add(zip_bytes);
        progress_offset = progress_offset.saturating_add(zip_bytes);
    } else {
        for (source, target, role) in GITC_FILES {
            let src = TargetPath::combine(gitc_local_dir, source)?;
            let dst = TargetPath::combine(staging, source)?;
            copy_with_parents(&src, &dst)?;
            let size = std::fs::metadata(&dst)
                .map_err(|error| io_error(&dst, error))?
                .len();
            let sha = FileHasher::sha256_file(&dst)?;
            stats.reused_files += 1;
            stats.reused_bytes = stats.reused_bytes.saturating_add(size);
            pack_files.push(Some(AssetPackFile {
                source: source.to_string(),
                target: target.to_string(),
                role: role.to_string(),
                required: true,
                proxy_slot: false,
                sha256: Some(sha),
                size: Some(size as i64),
            }));
        }
    }

    // 3. Stage ReShade DLLs statically (NEVER execute any downloaded EXE!).
    let (reshade64_sha, reshade32_sha) = if let Some(reshade) = reshade_download {
        let (sha64, sha32, bytes) =
            stage_reshade_from_upstream(reshade, staging, cancelled, &mut |done| {
                progress(
                    progress_offset.saturating_add(done),
                    estimated_total.max(progress_offset.saturating_add(done)),
                );
            })?;
        stats.downloaded_files += 1;
        stats.downloaded_bytes = stats.downloaded_bytes.saturating_add(bytes);
        (sha64, sha32)
    } else {
        let (sha64, sha32, reused) = stage_reshade_from_local(local_dir, local_pack, staging)?;
        stats.reused_files += 2;
        stats.reused_bytes = stats.reused_bytes.saturating_add(reused);
        (sha64, sha32)
    };

    // 4. Write validated pack.json (trust=remote, copyFiles only, NO runInstaller) + meta.
    let pack_version = encode_pack_version(target_reshade, target_gitc)?;
    let label = format_dlss5_label(target_reshade, target_gitc);
    let manifest = AssetPack {
        schema_version: 1,
        id: DLSS5_PACK_ID.to_string(),
        version: pack_version.clone(),
        display_name: format!("DLSS5 ReShade {target_reshade} + GITC Uplift {target_gitc}"),
        min_app_version: "2.0.0".to_string(),
        gpu_routes: vec!["Sm86".to_string(), "Sm75".to_string()],
        owned_directories: vec!["GITC-Uplift".to_string()],
        files: pack_files,
        ini: None,
        steps: vec![Some(AssetPackStep {
            kind: "copyFiles".to_string(),
            arguments: None,
        })],
        trust: PackTrust::Verified,
    };
    let schema = PackValidator::validate(&manifest, Some(app_version));
    if !schema.is_valid() {
        return Err(layout_error(&format!(
            "generated DLSS5 pack schema invalid ({} issues)",
            schema.issues().len()
        )));
    }
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?;
    AtomicFile::write(&staging.join("pack.json"), &manifest_bytes)?;

    let meta = Dlss5ReleaseMeta {
        reshade_version: target_reshade.to_string(),
        gitc_version: target_gitc.to_string(),
        label,
        pack_version,
        reshade64_sha256: reshade64_sha,
        reshade32_sha256: reshade32_sha,
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?;
    AtomicFile::write(&staging.join(DLSS5_META_FILE), &meta_bytes)?;

    let payload = PackPayloadValidator::validate(&manifest, staging, true);
    if !payload.is_valid() {
        return Err(AppError::new(ErrorCode::PackHashMismatch).with(
            "reason",
            format!(
                "DLSS5 pack payload invalid ({} issues)",
                payload.issues().len()
            ),
        ));
    }

    Ok(stats)
}
