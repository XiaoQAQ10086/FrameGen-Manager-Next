use std::path::Path;

use fgm_domain::deployment::DeploymentManifest;

use crate::deployment::RestoreReport;
use crate::hashing::{FileHasher, sha256_hex};
use crate::library::{LibraryService, path_key};
use crate::pack_json::PackJson;
use crate::packs::PackLocator;
use crate::paths::{AppPaths, TargetPath};

use super::dlss5_service::{Dlss5Service, PROXY_CANDIDATES, installer_source};
use super::reshade_installer::ReShadeInstaller;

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
    let pack_directory = PackLocator::find(Dlss5Service::PACK_ID)?;
    let pack = PackJson::load(&pack_directory.join("pack.json")).ok()?;
    let source = installer_source(&pack.steps)?;
    let setup = TargetPath::combine(&pack_directory, &source).ok()?;
    let module = ReShadeInstaller::extract_module(&setup, &game_exe).ok()?;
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
        let ours = module_hash.as_deref().is_some_and(|expected| {
            FileHasher::sha256_file(&proxy)
                .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected))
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
