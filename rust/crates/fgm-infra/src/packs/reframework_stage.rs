use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::{AssetPack, AssetPackFile, AssetPackStep, PackTrust, PackValidator};

use crate::archive::ZipArchive;
use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::pack_payload::PackPayloadValidator;
use crate::paths::AppPaths;
use crate::pe::PeImports;

use super::pack_download::{download_verified, io_error};
use super::pack_locator::PackLocator;
use super::reframework_github::ResolvedNightly;
use super::reframework_release::{NIGHTLY_META_FILE, REFRAMEWORK_PACK_ID, ReframeworkNightlyMeta};

pub(super) fn stage_nightly_zip(
    resolved: &ResolvedNightly,
    app_version: &str,
    staging: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(usize, u64, usize, u64), AppError> {
    let zip_path = staging.join("_reframework.zip");
    download_verified(
        std::slice::from_ref(&resolved.archive_url),
        &zip_path,
        resolved.archive_sha256.as_deref(),
        cancelled,
        &mut |done| progress(done, resolved.archive_size),
    )?;
    let extract_dir = staging.join("_extracted");
    std::fs::create_dir_all(&extract_dir).map_err(|error| io_error(&extract_dir, error))?;
    let bytes = std::fs::read(&zip_path).map_err(|error| io_error(&zip_path, error))?;
    ZipArchive::extract_to(&bytes, &extract_dir)?;
    let _ = std::fs::remove_file(&zip_path);

    let dll_src = find_file_case_insensitive(&extract_dir, "dinput8.dll").ok_or_else(|| {
        AppError::new(ErrorCode::PackInvalid)
            .with("packId", REFRAMEWORK_PACK_ID)
            .with("layoutChanged", "true")
            .with("reason", "REFramework archive is missing dinput8.dll")
    })?;
    if !PeImports::is_valid_pe64(&dll_src) {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", REFRAMEWORK_PACK_ID)
            .with("path", "dinput8.dll")
            .with("layoutChanged", "true")
            .with(
                "reason",
                "extracted dinput8.dll is not a valid 64-bit Windows PE",
            ));
    }

    let dll_hash = FileHasher::sha256_file(&dll_src)?;
    let dll_size = std::fs::metadata(&dll_src)
        .map_err(|error| io_error(&dll_src, error))?
        .len();
    let dll_dest = staging.join("dinput8.dll");
    let reused_dll = existing_reframework_dll(app_version).is_some_and(|local| {
        FileHasher::sha256_file(&local).is_ok_and(|h| h.eq_ignore_ascii_case(&dll_hash))
            && std::fs::copy(&local, &dll_dest).is_ok()
    });
    if !reused_dll {
        std::fs::copy(&dll_src, &dll_dest).map_err(|error| io_error(&dll_dest, error))?;
    }

    let mut files = vec![Some(AssetPackFile {
        source: "dinput8.dll".to_string(),
        target: "dinput8.dll".to_string(),
        role: "runtime".to_string(),
        required: true,
        proxy_slot: false,
        sha256: Some(dll_hash),
        size: Some(dll_size as i64),
    })];
    if let Some(rev_src) = find_file_case_insensitive(&extract_dir, "reframework_revision.txt") {
        let rev_dest = staging.join("reframework_revision.txt");
        std::fs::copy(&rev_src, &rev_dest).map_err(|error| io_error(&rev_dest, error))?;
        let rev_hash = FileHasher::sha256_file(&rev_dest)?;
        let rev_size = std::fs::metadata(&rev_dest)
            .map_err(|error| io_error(&rev_dest, error))?
            .len();
        files.push(Some(AssetPackFile {
            source: "reframework_revision.txt".to_string(),
            target: "reframework_revision.txt".to_string(),
            role: "config".to_string(),
            required: true,
            proxy_slot: false,
            sha256: Some(rev_hash),
            size: Some(rev_size as i64),
        }));
    }
    let _ = std::fs::remove_dir_all(&extract_dir);

    let pack = AssetPack {
        schema_version: 1,
        id: REFRAMEWORK_PACK_ID.to_string(),
        version: resolved.pack_version.clone(),
        display_name: format!("REFramework {} (RE Engine)", resolved.label),
        min_app_version: "2.0.0".to_string(),
        gpu_routes: vec!["Any".to_string()],
        owned_directories: Vec::new(),
        files,
        ini: None,
        steps: vec![Some(AssetPackStep {
            kind: "copyFiles".to_string(),
            arguments: None,
        })],
        trust: PackTrust::Verified,
    };
    write_and_validate_pack(&pack, app_version, staging)?;
    let meta = ReframeworkNightlyMeta {
        tag: resolved.tag.clone(),
        label: resolved.label.clone(),
        build: resolved.build,
        pack_version: resolved.pack_version.clone(),
    };
    if let Ok(meta_bytes) = serde_json::to_vec_pretty(&meta) {
        let _ = AtomicFile::write(&staging.join(NIGHTLY_META_FILE), &meta_bytes);
    }

    Ok(if reused_dll {
        (1, dll_size, 0, 0)
    } else {
        (0, 0, 1, dll_size)
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage_single_dll_zip(
    url: &str,
    expected_size: u64,
    expected_sha256: Option<&str>,
    version: &str,
    display_name: &str,
    staging: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<u64, AppError> {
    let zip_path = staging.join("_stable.zip");
    download_verified(
        &[url.to_string()],
        &zip_path,
        expected_sha256,
        cancelled,
        progress,
    )?;
    let extract_dir = staging.join("_extracted");
    std::fs::create_dir_all(&extract_dir).map_err(|error| io_error(&extract_dir, error))?;
    let bytes = std::fs::read(&zip_path).map_err(|error| io_error(&zip_path, error))?;
    ZipArchive::extract_to(&bytes, &extract_dir)?;
    let _ = std::fs::remove_file(&zip_path);

    let dll_src = find_file_case_insensitive(&extract_dir, "dinput8.dll").ok_or_else(|| {
        AppError::new(ErrorCode::PackInvalid)
            .with("packId", REFRAMEWORK_PACK_ID)
            .with("layoutChanged", "true")
            .with(
                "reason",
                "REFramework stable archive is missing dinput8.dll",
            )
    })?;
    if !PeImports::is_valid_pe64(&dll_src) {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", REFRAMEWORK_PACK_ID)
            .with("path", "dinput8.dll")
            .with("layoutChanged", "true")
            .with(
                "reason",
                "extracted dinput8.dll is not a valid 64-bit Windows PE",
            ));
    }

    let dll_dest = staging.join("dinput8.dll");
    std::fs::copy(&dll_src, &dll_dest).map_err(|error| io_error(&dll_dest, error))?;
    let _ = std::fs::remove_dir_all(&extract_dir);
    let dll_hash = FileHasher::sha256_file(&dll_dest)?;
    let dll_size = std::fs::metadata(&dll_dest)
        .map_err(|error| io_error(&dll_dest, error))?
        .len();
    let pack = AssetPack {
        schema_version: 1,
        id: REFRAMEWORK_PACK_ID.to_string(),
        version: version.to_string(),
        display_name: display_name.to_string(),
        min_app_version: "2.0.0".to_string(),
        gpu_routes: vec!["Any".to_string()],
        owned_directories: Vec::new(),
        files: vec![Some(AssetPackFile {
            source: "dinput8.dll".to_string(),
            target: "dinput8.dll".to_string(),
            role: "runtime".to_string(),
            required: true,
            proxy_slot: false,
            sha256: Some(dll_hash),
            size: Some(dll_size as i64),
        })],
        ini: None,
        steps: vec![Some(AssetPackStep {
            kind: "copyFiles".to_string(),
            arguments: None,
        })],
        trust: PackTrust::Verified,
    };
    write_and_validate_pack(&pack, fgm_domain::version::VERSION, staging)?;
    Ok(if expected_size > 0 {
        expected_size
    } else {
        dll_size
    })
}

pub(super) fn make_staging_dir(
    paths: &AppPaths,
    prefix: &str,
    version: &str,
) -> Result<PathBuf, AppError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = paths
        .cache()
        .join("pack-staging")
        .join(format!("{prefix}-{version}-{stamp}"));
    std::fs::create_dir_all(&staging).map_err(|error| io_error(&staging, error))?;
    Ok(staging)
}

fn write_and_validate_pack(
    pack: &AssetPack,
    app_version: &str,
    staging: &Path,
) -> Result<(), AppError> {
    let pack_bytes = serde_json::to_vec_pretty(pack)
        .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?;
    AtomicFile::write(&staging.join("pack.json"), &pack_bytes)?;
    let schema = PackValidator::validate(pack, Some(app_version));
    if !schema.is_valid() {
        return Err(AppError::new(ErrorCode::PackInvalid).with(
            "reason",
            format!(
                "REFramework pack schema invalid ({} issues)",
                schema.issues().len()
            ),
        ));
    }
    let payload = PackPayloadValidator::validate(pack, staging, true);
    if !payload.is_valid() {
        return Err(AppError::new(ErrorCode::PackHashMismatch).with(
            "reason",
            format!(
                "REFramework payload invalid ({} issues)",
                payload.issues().len()
            ),
        ));
    }
    Ok(())
}

fn existing_reframework_dll(app_version: &str) -> Option<PathBuf> {
    let dir = PackLocator::find_for_app(REFRAMEWORK_PACK_ID, app_version)?;
    let _ = PackJson::load(&dir.join("pack.json")).ok()?;
    let dll = dir.join("dinput8.dll");
    dll.is_file().then_some(dll)
}

fn find_file_case_insensitive(root: &Path, target: &str) -> Option<PathBuf> {
    let direct = root.join(target);
    if direct.is_file() {
        return Some(direct);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(target))
            {
                return Some(path);
            }
        }
    }
    None
}
