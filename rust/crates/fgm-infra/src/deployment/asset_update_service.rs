use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use fgm_domain::deployment::{DeploymentManifest, DeploymentManifestState};
use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::dlss5::{Dlss5ModelStore, Dlss5Service};
use crate::fs::AtomicFile;
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::AppPaths;
use crate::reframework::ReframeworkService;
use crate::smooth_motion::SmoothMotionService;

use super::DeploymentEngine;

mod stale;

#[derive(Clone, Debug)]
pub struct ClearedAsset {
    pub family: String,
    pub target_directory: String,
    pub old_version: String,
    pub new_version: String,
}

#[derive(Clone, Debug)]
pub struct AssetUpgrade {
    pub family: String,
    pub target_directory: String,
    pub old_version: String,
    pub new_version: String,
}

#[derive(Clone, Debug)]
pub struct AssetFailure {
    pub family: String,
    pub target_directory: String,
    pub code: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct AssetUpdateReport {
    pub cleared: Vec<ClearedAsset>,
    pub upgraded: Vec<AssetUpgrade>,
    pub failed: Vec<AssetFailure>,
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
struct BackupFingerprint {
    manifests: u64,
    bytes: u64,
    newest_nanos: u128,
    /// Bundled pack versions; a shipped asset update must re-run reconciliation
    /// even though no manifest changed on disk.
    packs: String,
}

/// Detects deployed packs whose version no longer matches the bundled pack.
/// REFramework is upgraded in place automatically; other families are cleared
/// and left for the user to redeploy.
pub struct AssetUpdateService;

impl AssetUpdateService {
    pub fn reconcile(paths: &AppPaths, app_version: &str) -> AssetUpdateReport {
        // 2.4.14 and older embedded the render model in the pack. Preserve it
        // before an asset update clears those deployments.
        let _ = Dlss5ModelStore::ensure_legacy(paths);
        let fingerprint = backup_fingerprint(paths);
        if load_fingerprint(paths).as_ref() == Some(&fingerprint) {
            return AssetUpdateReport::default();
        }
        let mut report = AssetUpdateReport::default();
        let mut seen = HashSet::new();
        let mut deferred = false;
        for (family, target, manifest_directory, manifest) in manifests(paths) {
            if !target.is_dir() {
                // Uninstalled games leave manifests pointing at directories
                // that no longer exist. Treat them as stale instead of failing
                // every asset update; keep records for offline drives that are
                // still present in the library.
                if stale::target_is_library_game(paths, &target) {
                    // Do not persist the fingerprint: when the drive comes
                    // back, the next start must still run reconciliation.
                    deferred = true;
                } else {
                    stale::prune(paths, &family, &target, &manifest_directory);
                }
                continue;
            }
            let effective = effective_family(&family);
            if !matches!(
                manifest.state,
                DeploymentManifestState::Installed
                    | DeploymentManifestState::Partial
                    | DeploymentManifestState::Installing
            ) {
                continue;
            }
            let Some(pack_id) = pack_id(effective, &manifest) else {
                continue;
            };
            let Some((current_version, pack_directory)) = bundled_pack(&pack_id) else {
                continue;
            };
            if manifest.pack_version.is_empty()
                || !is_newer_pack(&current_version, &manifest.pack_version)
            {
                continue;
            }
            if !seen.insert((effective.to_string(), target.clone())) {
                continue;
            }
            // REFramework is a small, self-contained deployment. Replace the
            // deployed files with the new pack in place, preserving the user's
            // original backup, and tell the user afterwards.
            if effective == "reframework" {
                match ReframeworkService::upgrade_from(&pack_directory, &target, app_version, paths)
                {
                    Ok(true) => report.upgraded.push(AssetUpgrade {
                        family: effective.to_string(),
                        target_directory: target.display().to_string(),
                        old_version: manifest.pack_version.clone(),
                        new_version: current_version,
                    }),
                    Ok(false) => {}
                    Err(error) => report.failed.push(AssetFailure {
                        family: effective.to_string(),
                        target_directory: target.display().to_string(),
                        code: format!("{:?}", error.code),
                        reason: first_reason(&error),
                    }),
                }
                continue;
            }
            match clear(effective, &target, paths) {
                Ok(()) => report.cleared.push(ClearedAsset {
                    family: effective.to_string(),
                    target_directory: target.display().to_string(),
                    old_version: manifest.pack_version.clone(),
                    new_version: current_version,
                }),
                Err(error) => report.failed.push(AssetFailure {
                    family: effective.to_string(),
                    target_directory: target.display().to_string(),
                    code: format!("{:?}", error.code),
                    reason: first_reason(&error),
                }),
            }
        }
        if report.failed.is_empty() && !deferred {
            save_fingerprint(paths, &backup_fingerprint(paths));
        }
        report
    }
}

/// Forces the next reconcile to inspect manifests again.
pub fn invalidate_fingerprint(paths: &AppPaths) {
    let _ = std::fs::remove_file(fingerprint_path(paths));
}

fn fingerprint_path(paths: &AppPaths) -> PathBuf {
    paths.state().join("assets-fingerprint.json")
}

fn load_fingerprint(paths: &AppPaths) -> Option<BackupFingerprint> {
    let bytes = std::fs::read(fingerprint_path(paths)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_fingerprint(paths: &AppPaths, fingerprint: &BackupFingerprint) {
    if let Ok(bytes) = serde_json::to_vec_pretty(fingerprint) {
        let _ = AtomicFile::write(&fingerprint_path(paths), &bytes);
    }
}

fn backup_fingerprint(paths: &AppPaths) -> BackupFingerprint {
    let mut fingerprint = BackupFingerprint {
        manifests: 0,
        bytes: 0,
        newest_nanos: 0,
        packs: bundled_versions(),
    };
    let Ok(families) = std::fs::read_dir(paths.backups()) else {
        return fingerprint;
    };
    for family in families.flatten() {
        let Ok(keys) = std::fs::read_dir(family.path()) else {
            continue;
        };
        for key in keys.flatten() {
            let path = key.path().join("manifest.json");
            let Ok(metadata) = std::fs::metadata(&path) else {
                continue;
            };
            fingerprint.manifests += 1;
            fingerprint.bytes += metadata.len();
            if let Ok(modified) = metadata.modified()
                && let Ok(age) = modified.duration_since(UNIX_EPOCH)
            {
                fingerprint.newest_nanos = fingerprint.newest_nanos.max(age.as_nanos());
            }
        }
    }
    fingerprint
}

fn bundled_versions() -> String {
    let mut versions = std::collections::BTreeMap::new();
    for root in PackLocator::roots() {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let directory = entry.path();
            if !directory.is_dir() {
                continue;
            }
            let Some(id) = directory.file_name().map(|name| name.to_string_lossy()) else {
                continue;
            };
            if versions.contains_key(id.as_ref()) {
                continue;
            }
            if let Ok(pack) = PackJson::load(&directory.join("pack.json")) {
                versions.insert(id.into_owned(), pack.version);
            }
        }
    }
    versions
        .into_iter()
        .map(|(id, version)| format!("{id}:{version}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn manifests(paths: &AppPaths) -> Vec<(String, PathBuf, PathBuf, DeploymentManifest)> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(paths.backups()) else {
        return found;
    };
    for family_entry in entries.flatten() {
        if !family_entry.path().is_dir() {
            continue;
        }
        let family = family_entry.file_name().to_string_lossy().into_owned();
        let Ok(keys) = std::fs::read_dir(family_entry.path()) else {
            continue;
        };
        for key_entry in keys.flatten() {
            let path = key_entry.path().join("manifest.json");
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_slice::<DeploymentManifest>(&bytes) else {
                continue;
            };
            let Ok(target) = std::path::absolute(Path::new(&manifest.target_directory)) else {
                continue;
            };
            found.push((family.clone(), target, key_entry.path(), manifest));
        }
    }
    found
}

fn effective_family(family: &str) -> &str {
    if family == "framegen" || family == "framegen.sm86" {
        "framegen.sm86"
    } else {
        family
    }
}

fn pack_id(family: &str, manifest: &DeploymentManifest) -> Option<String> {
    match family {
        "framegen.sm86" => Some("framegen.sm86".to_string()),
        "smooth-motion" => Some(manifest.pack_id.clone()).filter(|id| !id.is_empty()),
        "dlss5" => Some(Dlss5Service::PACK_ID.to_string()),
        "reframework" => Some("reframework".to_string()),
        _ => None,
    }
}

fn bundled_pack(pack_id: &str) -> Option<(String, PathBuf)> {
    let directory = PackLocator::find(pack_id)?;
    let pack = PackJson::load(&directory.join("pack.json")).ok()?;
    Some((pack.version, directory))
}

fn clear(family: &str, target: &Path, paths: &AppPaths) -> Result<(), AppError> {
    if family == "dlss5" {
        // C# 2.x left the ReShade proxy and INI outside its manifest; the
        // update path removes those verified leftovers. Rust deployments keep
        // their tracked ReShade proxy and INI as before.
        let report = Dlss5Service::clear_for_update(target, paths)?;
        if report.conflicts.is_empty() {
            return Ok(());
        }
        return Err(AppError::new(ErrorCode::Conflict).with("reason", report.conflicts.join(", ")));
    }
    let report = DeploymentEngine::restore(
        family,
        target,
        &paths.backups(),
        &paths.state().join("locks"),
    )?;
    if family == "smooth-motion" {
        let executable = target.join("game.exe");
        let _ =
            SmoothMotionService::restore(&target.display().to_string(), &executable, paths.root());
        let _ = std::fs::remove_dir_all(target.join("RTXMFG"));
    } else if family == "framegen.sm86" && report.conflicts.is_empty() {
        // C# 2.x manifests omitted `ownedDirectories`; clean up runtime log
        // and JIT cache folders alongside the deployment once files restore.
        let _ = std::fs::remove_dir_all(target.join("dlssg_sm86"));
    }
    if report.conflicts.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::Conflict).with("reason", report.conflicts.join(", ")))
    }
}

fn first_reason(error: &AppError) -> String {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or_else(|| format!("{:?}", error.code), |(_, value)| value.clone())
}

/// Compares pack versions while treating `-bugfix[N]` / `-hotfix[N]` / `-fix[N]`
/// post-release tags (such as `0.4.3-bugfix` and `0.4.3-bugfix2`) as newer than
/// the bare release and ordering numbered fixes numerically.
pub(crate) fn is_newer_pack(candidate: &str, current: &str) -> bool {
    let Some(candidate) = parse_pack_version(candidate) else {
        return false;
    };
    let Some(current) = parse_pack_version(current) else {
        return false;
    };
    candidate > current
}

fn parse_pack_version(value: &str) -> Option<(u64, u64, u64, i8, u64, String)> {
    let trimmed = value.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next()?;
    let (core_raw, suffix_raw) = match without_build.split_once('-') {
        Some((core, suffix)) => (core, Some(suffix)),
        None => (without_build, None),
    };
    let core = core_raw
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if core.is_empty() {
        return None;
    }
    let (rank, fix_num, suffix) = match suffix_raw {
        None => (0, 0, String::new()),
        Some(raw) => {
            let lower = raw.to_ascii_lowercase();
            if let Some(rev) = parse_post_fix_revision(&lower) {
                (1, rev, String::new())
            } else {
                (-1, 0, lower)
            }
        }
    };
    Some((
        *core.first()?,
        *core.get(1).unwrap_or(&0),
        *core.get(2).unwrap_or(&0),
        rank,
        fix_num,
        suffix,
    ))
}

fn parse_post_fix_revision(lower: &str) -> Option<u64> {
    for prefix in ["bugfix", "hotfix", "fix"] {
        let Some(rest) = lower.strip_prefix(prefix) else {
            continue;
        };
        if rest.is_empty() {
            return Some(1);
        }
        let digits = rest.strip_prefix(['.', '-']).unwrap_or(rest);
        if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return digits.parse::<u64>().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests;
