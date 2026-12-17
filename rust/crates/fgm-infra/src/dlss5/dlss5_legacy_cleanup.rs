use std::path::Path;

use fgm_domain::deployment::DeploymentManifest;

use crate::deployment::RestoreReport;
use crate::hashing::{FileHasher, sha256_hex};
use crate::library::{LibraryService, path_key};
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::AppPaths;

use super::dlss5_service::{Dlss5Service, PROXY_CANDIDATES};
use super::reshade_installer::ReShadeInstaller;

/// Verified SHA-256 hashes of historical ReShade Add-on DLLs shipped by C# 2.x
/// (ReShade 6.8.0 x64 & x86), kept so legacy users upgrading past 6.9.0 still
/// get clean verified proxy removal.
const LEGACY_CSHARP_RESHADE_HASHES: [&str; 2] = [
    "0cee63f9c9f13f3ac909c5b4903f4dbb4b719a7ab3b4f13b0deaf83c814b94f7",
    "da430e0a9c6eecefa0d1b27d05e16c426fb5d04e808b194d914eaac4b31bc0f8",
];

pub(super) fn is_csharp_manifest(manifest: &DeploymentManifest) -> bool {
    !manifest.options.contains_key("packDir")
        && !manifest
            .files
            .iter()
            .any(|file| file.role.eq_ignore_ascii_case("proxy"))
}

fn legacy_csharp_proxy_hash(
    manifest: &DeploymentManifest,
    target_directory: &Path,
    paths: &AppPaths,
) -> Option<String> {
    let game_exe = manifest
        .options
        .get("gameExe")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let target = path_key(target_directory);
            LibraryService::list(paths)
                .into_iter()
                .find(|game| path_key(&game.target_directory) == target)
                .and_then(|game| game.render_exe)
        })?;
    let pack_directory = PackLocator::find_bundled_for_app(
        Dlss5Service::PACK_ID,
        fgm_domain::version::VERSION,
        paths,
    )
    .or_else(|| PackLocator::find(Dlss5Service::PACK_ID))?;
    let pack = PackJson::load(&pack_directory.join("pack.json")).ok()?;
    let module = ReShadeInstaller::load_pack_module(&pack_directory, &pack, &game_exe).ok()?;
    Some(sha256_hex(&module))
}

pub(super) fn cleanup_csharp_reshade(
    target_directory: &Path,
    manifest: &DeploymentManifest,
    paths: &AppPaths,
    report: &mut RestoreReport,
) {
    let module_hash = legacy_csharp_proxy_hash(manifest, target_directory, paths);
    let mut remaining = false;

    for name in PROXY_CANDIDATES {
        let proxy = target_directory.join(name);
        if !proxy.is_file() || !ReShadeInstaller::is_reshade_module(&proxy) {
            continue;
        }
        let ours = FileHasher::sha256_file(&proxy).is_ok_and(|actual| {
            module_hash
                .as_deref()
                .is_some_and(|expected| actual.eq_ignore_ascii_case(expected))
                || LEGACY_CSHARP_RESHADE_HASHES
                    .iter()
                    .any(|expected| actual.eq_ignore_ascii_case(expected))
        });
        if !ours {
            remaining = true;
            continue;
        }
        if let Err(error) = std::fs::remove_file(&proxy) {
            remaining = true;
            report.warnings.push(format!(
                "{name}: could not remove legacy ReShade proxy ({error})"
            ));
        }
    }

    if remaining {
        report.warnings.push(
            "legacy ReShade proxy was left in place because it could not be verified".to_string(),
        );
        return;
    }

    let ini = target_directory.join("ReShade.ini");
    if ini.is_file()
        && let Some(backup) = backup_csharp_ini(&ini, target_directory, paths)
    {
        report.warnings.push(format!(
            "legacy ReShade.ini backed up to {}",
            backup.display()
        ));
    }
    for name in ["ReShade.ini", "ReShade.log", "ReShadePreset.ini"] {
        let _ = std::fs::remove_file(target_directory.join(name));
    }
}

fn backup_csharp_ini(
    ini: &Path,
    target_directory: &Path,
    paths: &AppPaths,
) -> Option<std::path::PathBuf> {
    let directory = paths.state().join("legacy-dlss5");
    std::fs::create_dir_all(&directory).ok()?;
    let key = sha256_hex(target_directory.to_string_lossy().as_bytes());
    let destination = directory.join(format!("{}-ReShade.ini", &key[..16]));
    std::fs::copy(ini, &destination).ok()?;
    Some(destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_csharp_manifests_without_proxy_records() {
        let csharp: DeploymentManifest = serde_json::from_str(
            r#"{
              "schemaVersion": 1,
              "familyId": "dlss5",
              "packId": "dlss5.reshade-gitc",
              "packVersion": "6.8.9",
              "targetDirectory": "C:/Games/Demo",
              "state": "installed",
              "files": [{
                "relativePath": "gitc-uplift.addon64",
                "sha256": "aa",
                "size": 1,
                "existedBefore": false,
                "role": "addon"
              }],
              "options": { "api": "Direct3D12" }
            }"#,
        )
        .unwrap();
        let rust: DeploymentManifest = serde_json::from_str(
            r#"{
              "schemaVersion": 1,
              "familyId": "dlss5",
              "packId": "dlss5.reshade-gitc",
              "packVersion": "6.9.0",
              "targetDirectory": "C:/Games/Demo",
              "state": "installed",
              "files": [{
                "relativePath": "dxgi.dll",
                "sha256": "bb",
                "size": 1,
                "existedBefore": false,
                "role": "proxy"
              }],
              "options": { "packDir": "packs/dlss5.reshade-gitc" }
            }"#,
        )
        .unwrap();

        assert!(is_csharp_manifest(&csharp));
        assert!(!is_csharp_manifest(&rust));
    }
}
