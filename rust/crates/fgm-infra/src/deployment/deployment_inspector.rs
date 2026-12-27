use std::path::Path;

use fgm_domain::deployment::{DeploymentFamily, DeploymentManifest, DeploymentState};
use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::pack::AssetPack;

use crate::paths::TargetPath;

use super::backup_store::BackupStore;
use super::deployment_inspection::DeploymentInspection;
use super::deployment_support::hash_file;

/// Read-only deployment state inspection for the library and UI.
pub struct DeploymentInspector;

impl DeploymentInspector {
    pub fn inspect(
        family: &str,
        target_directory: &Path,
        backups_root: &Path,
        pack: Option<&AssetPack>,
    ) -> Result<DeploymentInspection, AppError> {
        if !target_directory.is_absolute() {
            return Err(AppError::new(ErrorCode::InvalidPath)
                .with("path", target_directory.display().to_string())
                .with("reason", "target directory must be absolute"));
        }

        let store = BackupStore::new(backups_root.to_path_buf());
        match store.load_manifest(family, target_directory)? {
            Some(manifest) => inspect_manifest(&manifest, target_directory, pack),
            None => inspect_without_manifest(target_directory, pack),
        }
    }

    /// Rejects deployment when any mutually exclusive family from
    /// [`DeploymentFamily::conflicting_families`] is already deployed in
    /// `target_directory`.
    pub fn ensure_no_conflicting_family(
        family: DeploymentFamily,
        target_directory: &Path,
        backups_root: &Path,
    ) -> Result<(), AppError> {
        for other in family.conflicting_families() {
            let inspection =
                Self::inspect(other.family_id(), target_directory, backups_root, None)?;
            if inspection.has_manifest && inspection.state != DeploymentState::NotDeployed {
                return Err(AppError::new(ErrorCode::Conflict)
                    .with("owner", other.owner_key())
                    .with(
                        "reason",
                        "another frame generation mode is already deployed to this directory",
                    ));
            }
        }
        Ok(())
    }
}

fn inspect_manifest(
    manifest: &DeploymentManifest,
    target_directory: &Path,
    pack: Option<&AssetPack>,
) -> Result<DeploymentInspection, AppError> {
    if matches!(
        manifest.state,
        fgm_domain::deployment::DeploymentManifestState::Restored
            | fgm_domain::deployment::DeploymentManifestState::RolledBack
            | fgm_domain::deployment::DeploymentManifestState::Planned
    ) {
        return Ok(DeploymentInspection {
            state: DeploymentState::NotDeployed,
            pack_version: Some(manifest.pack_version.clone()),
            has_manifest: true,
            details: vec!["pack files are not currently deployed".to_string()],
            options: Some(manifest.options.clone()),
        });
    }

    let mut conflicts = 0;
    let mut missing = 0;
    let mut details = Vec::new();

    for record in &manifest.files {
        let target = match TargetPath::combine(target_directory, &record.relative_path) {
            Ok(target) => target,
            Err(error) => {
                conflicts += 1;
                details.push(format!(
                    "{}: {}",
                    record.relative_path,
                    first_reason(&error)
                ));
                continue;
            }
        };

        if !target.is_file() {
            missing += 1;
            details.push(format!("{}: missing", record.relative_path));
            continue;
        }

        match hash_file(&target) {
            Ok(hash) if hash.eq_ignore_ascii_case(&record.sha256) => {}
            Ok(_) if is_runtime_config(record) => {
                // Plugins such as ReShade (`ReShade.ini`) and OptiScaler
                // (`OptiScaler.ini`) legitimately rewrite their INI files at
                // runtime; treat them as healthy while still checking binaries.
            }
            Ok(_) => {
                conflicts += 1;
                details.push(format!("{}: modified", record.relative_path));
            }
            Err(error) => {
                conflicts += 1;
                details.push(format!(
                    "{}: {}",
                    record.relative_path,
                    first_reason(&error)
                ));
            }
        }
    }

    let outdated = pack.is_some_and(|pack| pack.version != manifest.pack_version);
    let state = if conflicts > 0 {
        DeploymentState::Conflict
    } else if missing > 0 {
        DeploymentState::Partial
    } else if outdated {
        DeploymentState::Outdated
    } else {
        DeploymentState::Installed
    };

    Ok(DeploymentInspection {
        state,
        pack_version: Some(manifest.pack_version.clone()),
        has_manifest: true,
        details,
        options: Some(manifest.options.clone()),
    })
}

fn inspect_without_manifest(
    target_directory: &Path,
    pack: Option<&AssetPack>,
) -> Result<DeploymentInspection, AppError> {
    let Some(pack) = pack else {
        return Ok(DeploymentInspection {
            state: DeploymentState::NotDeployed,
            pack_version: None,
            has_manifest: false,
            details: Vec::new(),
            options: None,
        });
    };

    let mut matches = 0;
    let mut details = Vec::new();
    for file in pack.files.iter().flatten() {
        let target = match TargetPath::combine(target_directory, &file.target) {
            Ok(target) => target,
            Err(_) => continue,
        };
        if !target.is_file() {
            continue;
        }
        let Some(expected) = file.sha256.as_deref() else {
            continue;
        };
        if hash_file(&target).is_ok_and(|hash| hash.eq_ignore_ascii_case(expected)) {
            matches += 1;
            details.push(format!("{}: matches the pack", file.target));
        }
    }

    Ok(DeploymentInspection {
        state: if matches > 0 {
            DeploymentState::InstalledWithoutManifest
        } else {
            DeploymentState::NotDeployed
        },
        pack_version: None,
        has_manifest: false,
        details,
        options: None,
    })
}

fn is_runtime_config(record: &fgm_domain::deployment::DeployedFileRecord) -> bool {
    record.role.eq_ignore_ascii_case("config")
        || record.relative_path.to_ascii_lowercase().ends_with(".ini")
}

fn first_reason(error: &AppError) -> &str {
    error
        .context
        .iter()
        .find(|(key, _)| key == "reason")
        .map_or("inspection failed", |(_, value)| value.as_str())
}
