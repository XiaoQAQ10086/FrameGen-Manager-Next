use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::{AssetPack, AssetPackFile, AssetPackStep, PackTrust, PackValidator};

use crate::archive::ZipArchive;
use crate::dlss5::ReShadeInstaller;
use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_payload::PackPayloadValidator;
use crate::paths::{AppPaths, TargetPath};
use crate::pe::PeImports;
use crate::platform::file_version::product_name;

use super::dlss5_release::{
    DLSS5_META_FILE, DLSS5_PACK_ID, Dlss5ReleaseMeta, RESHADE_DLL_32_REL, RESHADE_DLL_64_REL,
    encode_pack_version, format_dlss5_label,
};
use super::dlss5_upstream::{ResolvedGitc, ResolvedReShade, fetch_gitc_checksums};
use super::pack_download::{download_verified, io_error};
use crate::updates::UpdateSource;

const GITC_FILES: [(&str, &str, &str); 5] = [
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

fn stage_gitc_from_upstream(
    gitc: &ResolvedGitc,
    staging: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
    pack_files: &mut Vec<Option<AssetPackFile>>,
) -> Result<u64, AppError> {
    let checksums = fetch_gitc_checksums(gitc, cancelled);
    let zip_name = gitc
        .archive_url
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let expected_zip_sha = gitc
        .archive_sha256
        .clone()
        .or_else(|| checksums.get(&zip_name).cloned());

    let zip_path = staging.join("_gitc.zip");
    let urls = if gitc.archive_url.starts_with("file://") {
        vec![gitc.archive_url.clone()]
    } else {
        UpdateSource::mirrors(&gitc.archive_url)
    };
    download_verified(
        &urls,
        &zip_path,
        expected_zip_sha.as_deref(),
        cancelled,
        progress,
    )?;
    let bytes = std::fs::read(&zip_path).map_err(|error| io_error(&zip_path, error))?;
    let zip_len = bytes.len() as u64;
    let extract_dir = staging.join("_gitc_extract");
    ZipArchive::extract_to(&bytes, &extract_dir)?;
    let _ = std::fs::remove_file(&zip_path);

    for (source, target, role) in GITC_FILES {
        let extracted = find_extracted_file(&extract_dir, source).ok_or_else(|| {
            layout_error(&format!(
                "GITC Uplift archive is missing required file '{source}'"
            ))
        })?;
        let dst = TargetPath::combine(staging, source)?;
        copy_with_parents(&extracted, &dst)?;
        verify_gitc_binary(source, &dst, &checksums)?;
        let size = std::fs::metadata(&dst)
            .map_err(|error| io_error(&dst, error))?
            .len();
        let sha = FileHasher::sha256_file(&dst)?;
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

    let _ = std::fs::remove_dir_all(&extract_dir);
    Ok(zip_len)
}

fn verify_gitc_binary(
    source: &str,
    path: &Path,
    checksums: &HashMap<String, String>,
) -> Result<(), AppError> {
    if let Some(expected) = checksums.get(&source.to_ascii_lowercase()) {
        let actual = FileHasher::sha256_file(path)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(AppError::new(ErrorCode::PackHashMismatch)
                .with("target", source)
                .with("expected", expected.clone())
                .with("actual", actual));
        }
    }
    let lower = source.to_ascii_lowercase();
    if (lower.ends_with(".addon64") || lower.ends_with("helper64.exe"))
        && !PeImports::is_valid_pe64(path)
    {
        return Err(layout_error(&format!(
            "GITC Uplift file '{source}' is not a valid 64-bit Windows PE binary"
        )));
    }
    if lower.ends_with(".addon32") && !PeImports::is_valid_pe32(path) {
        return Err(layout_error(&format!(
            "GITC Uplift file '{source}' is not a valid 32-bit Windows PE binary"
        )));
    }
    Ok(())
}

fn stage_reshade_from_upstream(
    reshade: &ResolvedReShade,
    staging: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(String, String, u64), AppError> {
    let temp_exe = staging.join("_reshade_setup.exe");
    let urls = vec![reshade.url.clone()];
    download_verified(&urls, &temp_exe, None, cancelled, progress)?;
    let data = std::fs::read(&temp_exe).map_err(|error| io_error(&temp_exe, error))?;
    let exe_len = data.len() as u64;
    let _ = std::fs::remove_file(&temp_exe);

    let dll64 = ReShadeInstaller::extract_entry_from_bytes(&data, "ReShade64.dll")
        .ok_or_else(|| layout_error("ReShade setup archive does not contain ReShade64.dll"))?;
    let dll32 = ReShadeInstaller::extract_entry_from_bytes(&data, "ReShade32.dll")
        .ok_or_else(|| layout_error("ReShade setup archive does not contain ReShade32.dll"))?;

    let strict_brand = !reshade.url.starts_with("file://");
    let (sha64, sha32) = write_and_verify_reshade_dlls(staging, &dll64, &dll32, strict_brand)?;
    Ok((sha64, sha32, exe_len))
}

fn stage_reshade_from_local(
    local_dir: &Path,
    local_pack: &AssetPack,
    staging: &Path,
) -> Result<(String, String, u64), AppError> {
    let local64 = TargetPath::combine(local_dir, RESHADE_DLL_64_REL)?;
    let local32 = TargetPath::combine(local_dir, RESHADE_DLL_32_REL)?;
    if local64.is_file() && local32.is_file() {
        let dll64 = std::fs::read(&local64).map_err(|error| io_error(&local64, error))?;
        let dll32 = std::fs::read(&local32).map_err(|error| io_error(&local32, error))?;
        let (sha64, sha32) = write_and_verify_reshade_dlls(staging, &dll64, &dll32, false)?;
        return Ok((sha64, sha32, (dll64.len() + dll32.len()) as u64));
    }

    let setup_rel = local_pack
        .steps
        .iter()
        .flatten()
        .find(|step| step.kind.eq_ignore_ascii_case("runInstaller"))
        .and_then(|step| step.arguments.as_ref())
        .and_then(|args| {
            args.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("source"))
                .map(|(_, v)| v.clone())
        })
        .ok_or_else(|| {
            AppError::new(ErrorCode::PackNotFound)
                .with("packId", DLSS5_PACK_ID)
                .with(
                    "reason",
                    "local ReShade binaries or bundled setup not found",
                )
        })?;
    let setup_path = TargetPath::combine(local_dir, &setup_rel)?;
    let data = std::fs::read(&setup_path).map_err(|error| io_error(&setup_path, error))?;
    let dll64 =
        ReShadeInstaller::extract_entry_from_bytes(&data, "ReShade64.dll").ok_or_else(|| {
            layout_error("local bundled ReShade setup does not contain ReShade64.dll")
        })?;
    let dll32 =
        ReShadeInstaller::extract_entry_from_bytes(&data, "ReShade32.dll").ok_or_else(|| {
            layout_error("local bundled ReShade setup does not contain ReShade32.dll")
        })?;
    let (sha64, sha32) = write_and_verify_reshade_dlls(staging, &dll64, &dll32, false)?;
    Ok((sha64, sha32, (dll64.len() + dll32.len()) as u64))
}

fn write_and_verify_reshade_dlls(
    staging: &Path,
    dll64: &[u8],
    dll32: &[u8],
    strict_brand: bool,
) -> Result<(String, String), AppError> {
    let dst64 = TargetPath::combine(staging, RESHADE_DLL_64_REL)?;
    let dst32 = TargetPath::combine(staging, RESHADE_DLL_32_REL)?;
    AtomicFile::write(&dst64, dll64)?;
    AtomicFile::write(&dst32, dll32)?;

    if !PeImports::is_valid_pe64(&dst64) {
        return Err(layout_error(
            "extracted ReShade64.dll is not a valid 64-bit Windows PE binary",
        ));
    }
    if !PeImports::is_valid_pe32(&dst32) {
        return Err(layout_error(
            "extracted ReShade32.dll is not a valid 32-bit Windows PE binary",
        ));
    }
    verify_reshade_brand(&dst64, "ReShade64.dll", strict_brand)?;
    verify_reshade_brand(&dst32, "ReShade32.dll", strict_brand)?;

    Ok((
        FileHasher::sha256_file(&dst64)?,
        FileHasher::sha256_file(&dst32)?,
    ))
}

fn verify_reshade_brand(path: &Path, label: &str, strict: bool) -> Result<(), AppError> {
    match product_name(path) {
        Some(name) if name.to_ascii_lowercase().contains("reshade") => Ok(()),
        Some(other) => Err(layout_error(&format!(
            "extracted {label} has unexpected ProductName '{other}'"
        ))),
        None if strict => Err(layout_error(&format!(
            "extracted {label} is missing ReShade version metadata"
        ))),
        None => Ok(()),
    }
}

fn find_extracted_file(extract_dir: &Path, source: &str) -> Option<PathBuf> {
    let direct = TargetPath::combine(extract_dir, source).ok()?;
    if direct.is_file() {
        return Some(direct);
    }
    // Support single top-level wrapper folder inside upstream ZIPs.
    let entries: Vec<PathBuf> = std::fs::read_dir(extract_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() {
        let nested = TargetPath::combine(&entries[0], source).ok()?;
        if nested.is_file() {
            return Some(nested);
        }
    }
    None
}

fn is_gitc_source(source: &str) -> bool {
    let norm = source.replace('\\', "/");
    GITC_FILES
        .iter()
        .any(|(expected, _, _)| expected.eq_ignore_ascii_case(&norm))
}

fn copy_with_parents(src: &Path, dst: &Path) -> Result<(), AppError> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
    }
    std::fs::copy(src, dst).map_err(|error| io_error(dst, error))?;
    Ok(())
}

fn layout_error(reason: &str) -> AppError {
    AppError::new(ErrorCode::PackInvalid)
        .with("packId", DLSS5_PACK_ID)
        .with("layoutChanged", "true")
        .with("reason", reason)
}
