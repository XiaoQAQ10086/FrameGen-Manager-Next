use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fgm_domain::deployment::{DeploymentManifest, DeploymentManifestState};
use fgm_domain::error::AppError;
use fgm_domain::library::GameEntry;

use crate::gpu_spoof::GpuSpoofService;
use crate::library::{LibraryService, path_key};
use crate::paths::AppPaths;
use crate::smooth_motion::SmProfileRecord;

use super::{
    BatchRestoreGame, BatchRestoreInventory, BatchRestoreItem, BatchRestoreService,
    BatchRestoreSystemItem, category_order,
};

struct GameMetadata {
    id: String,
    name: String,
    exe_path: Option<String>,
    origin: String,
}

struct PendingGame {
    id: String,
    name: String,
    target_directory: String,
    exe_path: Option<String>,
    origin: String,
    reachable: bool,
    items: BTreeMap<String, BatchRestoreItem>,
}

impl BatchRestoreService {
    /// Scans active library, removed games, all backup manifests (including
    /// legacy C# 2.x `framegen` records), Smooth Motion profile backups and
    /// system-level GPU spoof state without hashing game files on disk.
    pub fn inspect(paths: &AppPaths) -> Result<BatchRestoreInventory, AppError> {
        let mut known = BTreeMap::<String, GameMetadata>::new();
        for game in LibraryService::removed(paths) {
            insert_known(&mut known, game, "removed");
        }
        for game in LibraryService::list(paths) {
            insert_known(&mut known, game, "library");
        }

        let mut grouped = BTreeMap::<String, PendingGame>::new();
        scan_backup_manifests(paths, &known, &mut grouped);
        scan_sm_profiles(paths, &known, &mut grouped);

        let mut games = grouped
            .into_values()
            .filter(|entry| !entry.items.is_empty())
            .map(|entry| {
                let mut items: Vec<BatchRestoreItem> = entry.items.into_values().collect();
                items.sort_by_key(|item| category_order(&item.category));
                BatchRestoreGame {
                    id: entry.id,
                    name: entry.name,
                    target_directory: entry.target_directory,
                    exe_path: entry.exe_path,
                    origin: entry.origin,
                    reachable: entry.reachable,
                    items,
                }
            })
            .collect::<Vec<_>>();

        games.sort_by(|left, right| {
            right
                .reachable
                .cmp(&left.reachable)
                .then_with(|| origin_order(&left.origin).cmp(&origin_order(&right.origin)))
                .then_with(|| {
                    left.name
                        .to_ascii_lowercase()
                        .cmp(&right.name.to_ascii_lowercase())
                })
        });

        let mut system_items = Vec::new();
        // Skip full PCI registry + DevNode enumeration when no GPU spoof
        // manifest exists on disk (the common case for >95% of users).
        if paths
            .state()
            .join("gpu-name")
            .join("manifest.json")
            .is_file()
            && let Ok(spoof) = GpuSpoofService::inspect(paths)
            && let Some(applied) = spoof.applied
        {
            let driver_name = if !applied.driver_name.is_empty() {
                applied.driver_name
            } else {
                applied.original_device_desc
            };
            let adapter_index = spoof
                .adapters
                .iter()
                .position(|adapter| {
                    adapter
                        .instance_path
                        .eq_ignore_ascii_case(&applied.instance_path)
                })
                .unwrap_or(0);
            system_items.push(BatchRestoreSystemItem {
                category: "gpu-spoof".to_string(),
                applied_name: applied.applied_name,
                driver_name,
                adapter_index,
                elevated: spoof.elevated,
            });
        }

        Ok(BatchRestoreInventory {
            games,
            system_items,
        })
    }
}

fn insert_known(known: &mut BTreeMap<String, GameMetadata>, game: GameEntry, origin: &str) {
    let key = path_key(&game.target_directory);
    known.insert(
        key,
        GameMetadata {
            id: game.id,
            name: game.name,
            exe_path: game
                .render_exe
                .map(|path| path.to_string_lossy().into_owned()),
            origin: origin.to_string(),
        },
    );
}

fn scan_backup_manifests(
    paths: &AppPaths,
    known: &BTreeMap<String, GameMetadata>,
    grouped: &mut BTreeMap<String, PendingGame>,
) {
    let Ok(families) = std::fs::read_dir(paths.backups()) else {
        return;
    };
    for family_entry in families.flatten() {
        if !family_entry.path().is_dir() {
            continue;
        }
        let folder = family_entry.file_name().to_string_lossy().into_owned();
        let Some((category, legacy)) = map_backup_family(&folder) else {
            continue;
        };
        let Ok(keys) = std::fs::read_dir(family_entry.path()) else {
            continue;
        };
        for key_entry in keys.flatten() {
            let manifest_path = key_entry.path().join("manifest.json");
            let Ok(bytes) = std::fs::read(&manifest_path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_slice::<DeploymentManifest>(&bytes) else {
                continue;
            };
            if matches!(
                manifest.state,
                DeploymentManifestState::RolledBack
                    | DeploymentManifestState::Restored
                    | DeploymentManifestState::Planned
            ) {
                continue;
            }
            let Some(target) = absolute_target(&manifest.target_directory) else {
                continue;
            };
            let exe_hint = manifest
                .options
                .get("gameExe")
                .filter(|value| !value.trim().is_empty())
                .cloned();
            let entry = ensure_game_entry(grouped, known, &target, None, exe_hint);
            let version =
                (!manifest.pack_version.trim().is_empty()).then(|| manifest.pack_version.clone());
            // Prefer non-legacy manifest if both `framegen.sm86` and C# 2.x `framegen` exist.
            match entry.items.get(category) {
                Some(existing) if !existing.legacy && legacy => {}
                _ => {
                    entry.items.insert(
                        category.to_string(),
                        BatchRestoreItem {
                            category: category.to_string(),
                            version,
                            legacy,
                        },
                    );
                }
            }
        }
    }
}

fn scan_sm_profiles(
    paths: &AppPaths,
    known: &BTreeMap<String, GameMetadata>,
    grouped: &mut BTreeMap<String, PendingGame>,
) {
    let sm_dir = paths.backups().join("sm-profiles");
    let Ok(entries) = std::fs::read_dir(&sm_dir) else {
        return;
    };
    for file_entry in entries.flatten() {
        let path = file_entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(record) = serde_json::from_slice::<SmProfileRecord>(&bytes) else {
            continue;
        };
        let Some(target) = absolute_target(&record.target_directory) else {
            continue;
        };
        let name_hint = (!record.game.trim().is_empty()).then_some(record.game.as_str());
        let exe_hint = (!record.exe_path.trim().is_empty()).then(|| record.exe_path.clone());
        let entry = ensure_game_entry(grouped, known, &target, name_hint, exe_hint);
        entry
            .items
            .entry("smooth-motion".to_string())
            .or_insert_with(|| BatchRestoreItem {
                category: "smooth-motion".to_string(),
                version: None,
                legacy: false,
            });
    }
}

fn ensure_game_entry<'a>(
    grouped: &'a mut BTreeMap<String, PendingGame>,
    known: &BTreeMap<String, GameMetadata>,
    target: &Path,
    name_hint: Option<&str>,
    exe_hint: Option<String>,
) -> &'a mut PendingGame {
    let key = path_key(target);
    let entry = grouped.entry(key.clone()).or_insert_with(|| {
        if let Some(meta) = known.get(&key) {
            PendingGame {
                id: meta.id.clone(),
                name: meta.name.clone(),
                target_directory: target.to_string_lossy().into_owned(),
                exe_path: meta.exe_path.clone().or_else(|| exe_hint.clone()),
                origin: meta.origin.clone(),
                reachable: target.is_dir(),
                items: BTreeMap::new(),
            }
        } else {
            let fallback = name_hint
                .map(ToString::to_string)
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| fallback_game_name(target));
            PendingGame {
                id: format!("orphan:{key}"),
                name: fallback,
                target_directory: target.to_string_lossy().into_owned(),
                exe_path: exe_hint.clone(),
                origin: "orphaned".to_string(),
                reachable: target.is_dir(),
                items: BTreeMap::new(),
            }
        }
    });
    if entry.exe_path.is_none() && exe_hint.is_some() {
        entry.exe_path = exe_hint;
    }
    entry
}

fn map_backup_family(folder: &str) -> Option<(&'static str, bool)> {
    match folder {
        "framegen.sm86" => Some(("framegen", false)),
        "framegen" => Some(("framegen", true)),
        "smooth-motion" => Some(("smooth-motion", false)),
        "dlss5" => Some(("dlss5", false)),
        "anr" => Some(("anr", false)),
        "frayxel" => Some(("frayxel", false)),
        "reframework" => Some(("reframework", false)),
        _ => None,
    }
}

fn absolute_target(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return None;
    }
    std::path::absolute(path).ok()
}

fn fallback_game_name(target: &Path) -> String {
    target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| target.display().to_string())
}

fn origin_order(origin: &str) -> u8 {
    match origin {
        "library" => 0,
        "removed" => 1,
        _ => 2,
    }
}
