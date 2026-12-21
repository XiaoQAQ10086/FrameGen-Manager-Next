use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::{
    AssetPack, AssetPackFile, AssetPackIni, AssetPackStep, PackTrust, PackValidator,
};

use crate::archive::ZipArchive;
use crate::deployment::asset_update_service::invalidate_fingerprint;
use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::pack_payload::PackPayloadValidator;
use crate::paths::{AppPaths, TargetPath};
use crate::pe::PeImports;

use super::framegen_github::{
    ResolvedFramegenRelease, default_ini_stock_values, resolve_latest_release,
};
use super::pack_download::{download_verified, io_error, prune_old_versions, single_segment};
use super::pack_index::{PackInstallReport, PackUpdateCandidate};
use super::pack_locator::PackLocator;
use super::pack_version::is_newer_pack;

pub const FRAMEGEN_PACK_ID: &str = "framegen.sm86";

const ALT_PROXY_NAMES: [&str; 5] = [
    "winmm.dll",
    "dbghelp.dll",
    "dinput8.dll",
    "dxgi.dll",
    "d3d12.dll",
];

/// Checks and installs `framegen.sm86` updates directly from upstream
/// `sdli1995/dlssg_for_sm86` GitHub Releases with strict 64-bit PE & layout
/// validation and file-level SHA-256 local reuse.
pub struct FramegenReleaseService;

impl FramegenReleaseService {
    pub const PACK_ID: &'static str = FRAMEGEN_PACK_ID;

    pub fn check(
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
    ) -> Result<Option<PackUpdateCandidate>, AppError> {
        let Some(resolved) = resolve_latest_release(paths, cancelled)? else {
            return Ok(None);
        };
        let local_dir = PackLocator::find_for_app(Self::PACK_ID, app_version);
        let local_pack = local_dir
            .as_deref()
            .and_then(|dir| PackJson::load(&dir.join("pack.json")).ok());
        let current_version = local_pack
            .as_ref()
            .map(|pack| pack.version.clone())
            .unwrap_or_default();

        if !current_version.is_empty() && !is_newer_pack(&resolved.version, &current_version) {
            return Ok(None);
        }

        Ok(Some(PackUpdateCandidate {
            id: Self::PACK_ID.to_string(),
            display_name: resolved.release_title.clone(),
            current_version,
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
        app_version: &str,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PackInstallReport, AppError> {
        let resolved = resolve_latest_release(paths, cancelled)?.ok_or_else(|| {
            AppError::new(ErrorCode::PackNotFound)
                .with("packId", Self::PACK_ID)
                .with("reason", "no matching upstream FrameGen release found")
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

    pub(super) fn install_resolved(
        resolved: &ResolvedFramegenRelease,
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

        let staged = stage_release_zip(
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

fn stage_release_zip(
    resolved: &ResolvedFramegenRelease,
    app_version: &str,
    staging: &Path,
    roots_override: Option<&[PathBuf]>,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(usize, u64, usize, u64), AppError> {
    let zip_path = staging.join("_framegen.zip");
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

    let content_root = find_content_root(&extract_dir).ok_or_else(|| {
        AppError::new(ErrorCode::PackInvalid)
            .with("packId", FRAMEGEN_PACK_ID)
            .with("layoutChanged", "true")
            .with(
                "reason",
                "upstream FrameGen archive layout changed: missing version.dll, dlssg_sm86.ini, or dlssg_sm86/",
            )
    })?;

    let local_files = local_file_map(app_version, roots_override);
    let mut stats = StageStats::default();
    let mut pack_files: Vec<Option<AssetPackFile>> = Vec::new();

    // 1. Default proxy (`version.dll`) — required and must be valid 64-bit PE.
    let version_src = content_root.join("version.dll");
    let (v_hash, v_size) = stage_verified_file(
        &version_src,
        "version.dll",
        true,
        staging,
        &local_files,
        &mut stats,
    )?;
    pack_files.push(Some(AssetPackFile {
        source: "version.dll".to_string(),
        target: "version.dll".to_string(),
        role: "proxy".to_string(),
        required: true,
        proxy_slot: true,
        sha256: Some(v_hash),
        size: Some(v_size),
    }));

    // 2. Alternative proxies (`alternatives/*.dll`).
    for alt in ALT_PROXY_NAMES {
        let rel = format!("alternatives/{alt}");
        let src = content_root.join("alternatives").join(alt);
        if !src.is_file() {
            continue;
        }
        let (hash, size) =
            stage_verified_file(&src, &rel, true, staging, &local_files, &mut stats)?;
        pack_files.push(Some(AssetPackFile {
            source: rel,
            target: alt.to_string(),
            role: "proxy".to_string(),
            required: true,
            proxy_slot: true,
            sha256: Some(hash),
            size: Some(size),
        }));
    }

    // 3. All runtime DLLs under `dlssg_sm86/` (scanned dynamically for forward compatibility).
    let mut runtime_paths = Vec::new();
    collect_files(
        &content_root.join("dlssg_sm86"),
        &content_root,
        &mut runtime_paths,
    )?;
    runtime_paths.sort();

    let mut has_core_runtime = false;
    for rel in runtime_paths {
        let lower = rel.to_ascii_lowercase();
        if !lower.ends_with(".dll") {
            continue;
        }
        if lower.ends_with("sm86_backend.dll") || lower.ends_with("nvngx_dlssg.dll") {
            has_core_runtime = true;
        }
        let src = TargetPath::combine(&content_root, &rel)?;
        let (hash, size) =
            stage_verified_file(&src, &rel, true, staging, &local_files, &mut stats)?;
        let role = if lower.contains("/sr/") {
            "sr"
        } else {
            "runtime"
        };
        pack_files.push(Some(AssetPackFile {
            source: rel.clone(),
            target: rel,
            role: role.to_string(),
            required: true,
            proxy_slot: false,
            sha256: Some(hash),
            size: Some(size),
        }));
    }
    if !has_core_runtime {
        return Err(AppError::new(ErrorCode::PackInvalid)
            .with("packId", FRAMEGEN_PACK_ID)
            .with("layoutChanged", "true")
            .with(
                "reason",
                "upstream FrameGen archive is missing required dlssg_sm86 runtime DLLs",
            ));
    }

    // 4. INI template (`dlssg_sm86.ini`).
    let ini_src = content_root.join("dlssg_sm86.ini");
    let (ini_hash, ini_size) = stage_verified_file(
        &ini_src,
        "dlssg_sm86.ini",
        false,
        staging,
        &local_files,
        &mut stats,
    )?;

    let _ = std::fs::remove_dir_all(&extract_dir);

    let pack = AssetPack {
        schema_version: 1,
        id: FRAMEGEN_PACK_ID.to_string(),
        version: resolved.version.clone(),
        display_name: format!("FrameGen SM86 ({})", resolved.release_title),
        min_app_version: "2.0.0".to_string(),
        gpu_routes: vec![
            "Sm86".to_string(),
            "Sm75".to_string(),
            "NotNeeded".to_string(),
        ],
        owned_directories: vec!["dlssg_sm86".to_string()],
        files: pack_files,
        ini: Some(AssetPackIni {
            target: "dlssg_sm86.ini".to_string(),
            template: "dlssg_sm86.ini".to_string(),
            mode: "merge".to_string(),
            template_sha256: Some(ini_hash),
            template_size: Some(ini_size),
            stock_values: default_ini_stock_values(),
        }),
        steps: vec![
            Some(AssetPackStep {
                kind: "copyFiles".to_string(),
                arguments: None,
            }),
            Some(AssetPackStep {
                kind: "writeIni".to_string(),
                arguments: None,
            }),
        ],
        trust: PackTrust::Verified,
    };

    let pack_bytes = serde_json::to_vec_pretty(&pack)
        .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?;
    AtomicFile::write(&staging.join("pack.json"), &pack_bytes)?;

    let schema = PackValidator::validate(&pack, Some(app_version));
    if !schema.is_valid() {
        return Err(AppError::new(ErrorCode::PackInvalid).with(
            "reason",
            format!(
                "FrameGen pack schema invalid ({} issues)",
                schema.issues().len()
            ),
        ));
    }
    let payload = PackPayloadValidator::validate(&pack, staging, true);
    if !payload.is_valid() {
        return Err(AppError::new(ErrorCode::PackHashMismatch).with(
            "reason",
            format!(
                "FrameGen payload invalid ({} issues)",
                payload.issues().len()
            ),
        ));
    }

    Ok((
        stats.reused_files,
        stats.reused_bytes,
        stats.changed_files,
        stats.changed_bytes,
    ))
}

#[derive(Default)]
struct StageStats {
    reused_files: usize,
    reused_bytes: u64,
    changed_files: usize,
    changed_bytes: u64,
}

fn stage_verified_file(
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

fn find_content_root(extract_dir: &Path) -> Option<PathBuf> {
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

fn collect_files(dir: &Path, root: &Path, out: &mut Vec<String>) -> Result<(), AppError> {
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

fn local_file_map(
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
