use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::PackValidator;

use crate::archive::ZipArchive;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::pack_payload::PackPayloadValidator;
use crate::paths::TargetPath;

use super::pack_download::{download_verified, io_error};
use super::pack_index::PackIndexEntry;
use super::pack_update_service::local_file_map;
use super::pack_version::app_satisfies_min;

pub(super) fn stage_and_validate(
    entry: &PackIndexEntry,
    app_version: &str,
    staging: &Path,
    roots_override: Option<&[PathBuf]>,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(usize, u64, usize, u64), AppError> {
    let (reused_files, reused_bytes, downloaded_files, downloaded_bytes) =
        if !entry.files.is_empty() {
            stage_delta_files(
                entry,
                app_version,
                staging,
                roots_override,
                cancelled,
                progress,
            )?
        } else if let Some(archive) = &entry.archive {
            let zip_path = staging.join("_pack.zip");
            download_verified(
                &archive.urls,
                &zip_path,
                Some(&archive.sha256),
                cancelled,
                &mut |done| progress(done, archive.size),
            )?;
            let bytes = std::fs::read(&zip_path).map_err(|error| io_error(&zip_path, error))?;
            ZipArchive::extract_to(&bytes, staging)?;
            let _ = std::fs::remove_file(&zip_path);
            if !staging.join("pack.json").is_file()
                && let Some(manifest_url) = entry.manifest_url.as_deref()
            {
                download_verified(
                    &[manifest_url.to_string()],
                    &staging.join("pack.json"),
                    entry.manifest_sha256.as_deref(),
                    cancelled,
                    &mut |_| {},
                )?;
            }
            (0, 0, 1, archive.size)
        } else {
            return Err(AppError::new(ErrorCode::PackInvalid).with(
                "reason",
                "pack index entry provides neither files nor archive",
            ));
        };

    let pack = PackJson::load(&staging.join("pack.json"))?;
    if pack.schema_version != 1
        || !pack.id.eq_ignore_ascii_case(&entry.id)
        || pack.version != entry.version
    {
        return Err(AppError::new(ErrorCode::PackInvalid).with(
            "reason",
            "downloaded pack.json does not match index metadata",
        ));
    }
    if !app_satisfies_min(&pack.min_app_version, app_version) {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("minAppVersion", pack.min_app_version.clone())
            .with("reason", "downloaded pack requires a newer app version"));
    }
    if pack
        .steps
        .iter()
        .flatten()
        .any(|step| step.kind.eq_ignore_ascii_case("runInstaller"))
    {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("reason", "remote packs are not permitted to run installers"));
    }

    let schema = PackValidator::validate(&pack, Some(app_version));
    if !schema.is_valid() {
        return Err(AppError::new(ErrorCode::PackInvalid).with(
            "reason",
            format!("pack schema invalid ({} issues)", schema.issues().len()),
        ));
    }
    let payload = PackPayloadValidator::validate(&pack, staging, true);
    if !payload.is_valid() {
        return Err(AppError::new(ErrorCode::PackHashMismatch).with(
            "reason",
            format!("pack payload invalid ({} issues)", payload.issues().len()),
        ));
    }
    Ok((
        reused_files,
        reused_bytes,
        downloaded_files,
        downloaded_bytes,
    ))
}

fn stage_delta_files(
    entry: &PackIndexEntry,
    app_version: &str,
    staging: &Path,
    roots_override: Option<&[PathBuf]>,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(usize, u64, usize, u64), AppError> {
    let manifest_url = entry.manifest_url.as_deref().ok_or_else(|| {
        AppError::new(ErrorCode::PackInvalid).with("reason", "delta pack missing manifestUrl")
    })?;
    download_verified(
        &[manifest_url.to_string()],
        &staging.join("pack.json"),
        entry.manifest_sha256.as_deref(),
        cancelled,
        &mut |_| {},
    )?;

    let local_files = local_file_map(&entry.id, app_version, roots_override);
    let total_bytes: u64 = entry.files.iter().map(|f| f.size).sum();
    let mut completed = 0u64;
    let mut reused_files = 0usize;
    let mut reused_bytes = 0u64;
    let mut downloaded_files = 0usize;
    let mut downloaded_bytes = 0u64;

    for file in &entry.files {
        if cancelled.load(Ordering::Relaxed) {
            return Err(AppError::new(ErrorCode::OperationCancelled));
        }
        let dest = TargetPath::combine(staging, &file.source)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
        }
        let expected = file.sha256.to_ascii_lowercase();
        let reused = local_files.get(&expected).is_some_and(|local_path| {
            FileHasher::sha256_file(local_path)
                .is_ok_and(|actual| actual.eq_ignore_ascii_case(&expected))
                && std::fs::copy(local_path, &dest).is_ok()
        });
        if reused {
            reused_files += 1;
            reused_bytes = reused_bytes.saturating_add(file.size);
            completed = completed.saturating_add(file.size);
            progress(completed, total_bytes);
            continue;
        }
        let base = completed;
        download_verified(&file.urls, &dest, Some(&expected), cancelled, &mut |done| {
            progress(base.saturating_add(done), total_bytes);
        })?;
        downloaded_files += 1;
        downloaded_bytes = downloaded_bytes.saturating_add(file.size);
        completed = completed.saturating_add(file.size);
        progress(completed, total_bytes);
    }
    Ok((
        reused_files,
        reused_bytes,
        downloaded_files,
        downloaded_bytes,
    ))
}
