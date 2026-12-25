use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::{ProxyOwner, ProxyStatus};
use crate::hashing::FileHasher;
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::TargetPath;

use super::smooth_motion_components::{LEGACY_SM_RTX20_PACK_ID, LEGACY_SM_RTX30_PACK_ID};
use super::smooth_motion_plan::SM_INI_FILENAME;

/// Known SHA-256 digests of older `smooth-motion.rtx30` / `rtx20` files so
/// manifest-less orphan cleanup remains backward-compatible across upgrades.
const LEGACY_ORPHAN_FILES: [(&str, &str); 4] = [
    (
        "version.dll",
        "0a9684288be14cdfa44a042c6e2f4c490f0114dca1729aef925be95490b74a50",
    ),
    (
        "version.dll",
        "7b6fd97e626c2d55ad0597a68e4f6fb84a76eeee3ee42405b032acbb588dce0f",
    ),
    (
        "normal.asi",
        "e6fe728f7a97caea87d594aa4bf18b239c1aadb9b245ee92f0390ecaba915016",
    ),
    (
        "runtime-manifest.json",
        "92e16f20b372d2897fa7d64c85aef572cdf4b6038db70e1a9c19b13d42be630d",
    ),
];

pub(super) fn has_legacy_orphan_files(target_directory: &Path) -> bool {
    LEGACY_ORPHAN_FILES.iter().any(|(rel, expected)| {
        TargetPath::combine(target_directory, rel).is_ok_and(|target| {
            target.is_file()
                && FileHasher::sha256_file(&target)
                    .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
        })
    })
}

pub(super) fn remove_legacy_orphan_files(target_directory: &Path) -> usize {
    let mut removed = 0;
    for (rel, expected) in LEGACY_ORPHAN_FILES {
        let Ok(target) = TargetPath::combine(target_directory, rel) else {
            continue;
        };
        if target.is_file()
            && FileHasher::sha256_file(&target)
                .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
            && std::fs::remove_file(&target).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

pub(super) fn restore_orphaned(target_directory: &Path) -> Result<usize, AppError> {
    let mut removed = 0;
    for pack_id in [LEGACY_SM_RTX30_PACK_ID, LEGACY_SM_RTX20_PACK_ID] {
        if let Some(pack_directory) = PackLocator::find(pack_id) {
            removed += restore_orphaned_from(&pack_directory, target_directory)?;
        }
    }
    removed += remove_legacy_orphan_files(target_directory);
    if removed > 0 {
        cleanup_runtime_dirs(target_directory);
    }
    Ok(removed)
}

pub(super) fn restore_orphaned_from(
    pack_directory: &Path,
    target_directory: &Path,
) -> Result<usize, AppError> {
    let pack = PackJson::load(&pack_directory.join("pack.json"))?;
    let has_matching_asi = pack
        .files
        .iter()
        .flatten()
        .find(|file| file.target.eq_ignore_ascii_case("SmoothMotion30.asi"))
        .and_then(|file| {
            let expected = file.sha256.as_deref()?;
            let path = TargetPath::combine(target_directory, &file.target).ok()?;
            let actual = FileHasher::sha256_file(&path).ok()?;
            Some(actual.eq_ignore_ascii_case(expected))
        })
        .unwrap_or(false);
    let mut removed = 0;
    for file in pack.files.iter().flatten() {
        let Some(expected) = file.sha256.as_deref() else {
            continue;
        };
        // Never remove an unrelated game/mod UAL proxy unless SmoothMotion30.asi
        // from our pack is also present in the same directory.
        if file.proxy_slot && !file.target.eq_ignore_ascii_case("version.dll") && !has_matching_asi
        {
            continue;
        }
        let Ok(target) = TargetPath::combine(target_directory, &file.target) else {
            continue;
        };
        if !target.is_file() {
            continue;
        }
        let Ok(actual) = FileHasher::sha256_file(&target) else {
            continue;
        };
        if !actual.eq_ignore_ascii_case(expected) {
            continue;
        }
        if std::fs::remove_file(&target).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

pub(crate) fn cleanup_runtime_dirs(target_directory: &Path) {
    let flux_dir = target_directory.join("fluxmotion");
    let _ = std::fs::remove_dir_all(flux_dir.join("logs"));
    let _ = std::fs::remove_dir(&flux_dir);
    let _ = std::fs::remove_dir_all(target_directory.join("RTXMFG"));
    let _ = std::fs::remove_file(target_directory.join("nvsmooth30.log"));
    let _ = SM_INI_FILENAME;
}

pub(super) fn maybe_chain_existing_proxy(
    target_directory: &Path,
    proxy_slot: &str,
    chain_existing: bool,
    backups_root: &Path,
) -> Result<Option<(String, String)>, AppError> {
    let target_path = TargetPath::combine(target_directory, proxy_slot)?;
    if !target_path.is_file() {
        return Ok(None);
    }
    let entries = ProxyStatus::inspect(target_directory, backups_root)?;
    let existing = entries
        .iter()
        .find(|entry| entry.module.eq_ignore_ascii_case(proxy_slot));
    if let Some(entry) = existing {
        if entry.owner == ProxyOwner::SmoothMotion {
            return Ok(None);
        }
        let can_chain = entry.owner == ProxyOwner::Other && chain_name_for(proxy_slot).is_some();
        if !chain_existing || !can_chain {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", entry.module.clone())
                .with("owner", entry.owner.key().to_string())
                .with("canChain", if can_chain { "true" } else { "false" })
                .with("reason", "the selected proxy slot is already in use"));
        }
        let Some(chained_name) = chain_name_for(proxy_slot) else {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", proxy_slot.to_string())
                .with("reason", "cannot chain-load this proxy slot"));
        };
        let chained_path = TargetPath::combine(target_directory, &chained_name)?;
        if chained_path.exists() {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", chained_name)
                .with("reason", "chained original proxy already exists"));
        }
        std::fs::rename(&target_path, &chained_path).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", target_path.display().to_string())
                .with("reason", error.to_string())
        })?;
        return Ok(Some((chained_name, proxy_slot.to_string())));
    }
    Ok(None)
}

fn chain_name_for(proxy_slot: &str) -> Option<String> {
    if proxy_slot.contains('/') || proxy_slot.contains('\\') {
        return None;
    }
    let stem = proxy_slot
        .strip_suffix(".dll")
        .or_else(|| proxy_slot.strip_suffix(".DLL"))?;
    Some(format!("{stem}-original.dll"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_chain_original_dll_name() {
        assert_eq!(
            chain_name_for("version.dll").as_deref(),
            Some("version-original.dll")
        );
        assert_eq!(chain_name_for("plugins/proxy.dll"), None);
    }
}
