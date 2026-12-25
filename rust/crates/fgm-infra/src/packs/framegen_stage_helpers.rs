use std::collections::HashMap;
use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};

use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::paths::TargetPath;
use crate::pe::PeImports;

use super::framegen_release::FRAMEGEN_PACK_ID;
use super::pack_download::io_error;
use super::pack_locator::PackLocator;

#[derive(Default)]
pub(super) struct StageStats {
    pub(super) reused_files: usize,
    pub(super) reused_bytes: u64,
    pub(super) changed_files: usize,
    pub(super) changed_bytes: u64,
}

pub(super) fn stage_verified_file(
    extracted: &Path,
    rel: &str,
    require_pe64: bool,
    staging: &Path,
    local_files: &HashMap<String, PathBuf>,
    stats: &mut StageStats,
) -> Result<(String, i64), AppError> {
    if require_pe64 && !PeImports::is_valid_pe64(extracted) {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", FRAMEGEN_PACK_ID)
            .with("path", rel.to_string())
            .with("layoutChanged", "true")
            .with("reason", "extracted DLL is not a valid 64-bit Windows PE"));
    }
    let raw_size = std::fs::metadata(extracted)
        .map_err(|error| io_error(extracted, error))?
        .len();
    let size = i64::try_from(raw_size).map_err(|_| {
        AppError::new(ErrorCode::PackInvalid).with("reason", "file size exceeds i64 range")
    })?;
    let hash = FileHasher::sha256_file(extracted)?.to_ascii_lowercase();
    let dest = TargetPath::combine(staging, rel)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
    }
    let reused = local_files.get(&hash).is_some_and(|local_path| {
        std::fs::metadata(local_path).is_ok_and(|meta| meta.len() == raw_size)
            && FileHasher::sha256_file(local_path).is_ok_and(|h| h.eq_ignore_ascii_case(&hash))
            && std::fs::copy(local_path, &dest).is_ok()
    });
    if reused {
        stats.reused_files += 1;
        stats.reused_bytes = stats.reused_bytes.saturating_add(raw_size);
    } else {
        std::fs::copy(extracted, &dest).map_err(|error| io_error(&dest, error))?;
        stats.changed_files += 1;
        stats.changed_bytes = stats.changed_bytes.saturating_add(raw_size);
    }
    Ok((hash, size))
}

pub(super) fn find_content_root(extract_dir: &Path) -> Option<PathBuf> {
    if has_expected_root(extract_dir) {
        return Some(extract_dir.to_path_buf());
    }
    let entries = std::fs::read_dir(extract_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && has_expected_root(&path) {
            return Some(path);
        }
    }
    None
}

fn has_expected_root(dir: &Path) -> bool {
    dir.join("version.dll").is_file()
        && dir.join("dlssg_sm86.ini").is_file()
        && dir.join("dlssg_sm86").is_dir()
}

pub(super) fn collect_files(
    dir: &Path,
    root: &Path,
    out: &mut Vec<String>,
) -> Result<(), AppError> {
    let entries = std::fs::read_dir(dir).map_err(|error| io_error(dir, error))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, root, out)?;
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

pub(super) fn local_file_map(
    app_version: &str,
    roots_override: Option<&[PathBuf]>,
) -> HashMap<String, PathBuf> {
    let roots = roots_override
        .map(<[PathBuf]>::to_vec)
        .unwrap_or_else(PackLocator::roots);
    let mut map = HashMap::new();
    let Some(dir) = PackLocator::find_in_for_app(&roots, FRAMEGEN_PACK_ID, app_version) else {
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
