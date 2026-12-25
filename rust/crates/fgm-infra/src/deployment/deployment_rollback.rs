use std::path::{Path, PathBuf};

use fgm_domain::deployment::DeployedFileRecord;

use super::backup_store::BackupStore;
use super::deployment_file::DeploymentFile;
use super::deployment_support::{
    clear_readonly, prune_empty_directories, transient_backup_relative,
};

pub(crate) fn rollback(
    planned: &[(DeploymentFile, PathBuf)],
    records: &[DeployedFileRecord],
    applied: &[usize],
    store: &BackupStore,
    backup_directory: &Path,
    target_directory: &Path,
) -> bool {
    let mut complete = true;

    // Only files this run actually replaced need to be undone. Untouched and
    // already-up-to-date files keep the content the previous deployment left.
    for &index in applied.iter().rev() {
        let (_, target) = &planned[index];
        let record = &records[index];
        let transient = transient_backup_relative(&record.relative_path);
        if target.exists() {
            let _ = clear_readonly(target);
        }
        if store
            .backup_file_path(backup_directory, &transient)
            .is_ok_and(|path| path.is_file())
        {
            if store
                .restore_file(backup_directory, &transient, target)
                .is_err()
            {
                complete = false;
            }
        } else if record.existed_before {
            let Some(relative) = record.backup_relative_path.as_deref() else {
                complete = false;
                continue;
            };
            if store
                .restore_file(backup_directory, relative, target)
                .is_err()
            {
                complete = false;
            }
        } else if target.exists() && std::fs::remove_file(target).is_err() {
            complete = false;
        }
    }

    let directories: std::collections::BTreeSet<PathBuf> = planned
        .iter()
        .filter_map(|(_, target)| target.parent().map(Path::to_path_buf))
        .collect();
    prune_empty_directories(target_directory, &directories);

    complete
}
