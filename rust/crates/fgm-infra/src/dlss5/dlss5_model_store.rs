use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fgm_domain::error::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::fs::AtomicFile;
use crate::hashing::FileHasher;
use crate::library::LibraryService;
use crate::packs::PackLocator;
use crate::paths::AppPaths;

use super::dlss5_model::Dlss5Model;
use super::dlss5_service::Dlss5Service;

const MODEL_FILE: &str = "nvngx_dlssnr.dll";
const META_FILE: &str = "model.json";
const INDEX_FILE: &str = "index.json";
const MIGRATION_FILE: &str = "legacy-model-migrated";

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelIndex {
    #[serde(default)]
    active: Option<String>,
    #[serde(default)]
    models: Vec<ModelEntry>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelEntry {
    id: String,
    name: String,
    file: String,
    size: u64,
    sha256: String,
    imported_unix_ms: i64,
}

/// Stores user-imported render models. Any DLL is accepted; one model is
/// selected as active and copied to the fixed GITC target on deployment.
pub struct Dlss5ModelStore;

impl Dlss5ModelStore {
    pub fn directory(paths: &AppPaths) -> PathBuf {
        paths.models().join("dlss5")
    }

    pub fn files_directory(paths: &AppPaths) -> PathBuf {
        Self::directory(paths).join("files")
    }

    pub fn list(paths: &AppPaths) -> Vec<Dlss5Model> {
        let index = Self::load_index(paths);
        index
            .models
            .into_iter()
            .filter_map(|entry| Self::to_model(paths, entry))
            .collect()
    }

    pub fn active(paths: &AppPaths) -> Option<Dlss5Model> {
        let index = Self::load_index(paths);
        let id = index.active?;
        index
            .models
            .into_iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| Self::to_model(paths, entry))
    }

    pub fn require(paths: &AppPaths) -> Result<Dlss5Model, AppError> {
        let Some(mut model) = Self::active(paths) else {
            return Err(AppError::new(ErrorCode::FileNotFound)
                .with("reason", "DLSS5 render model is not imported"));
        };
        if model.sha256.is_empty() {
            model.sha256 = FileHasher::sha256_file(&model.path)?;
        }
        Ok(model)
    }

    pub fn import(paths: &AppPaths, source: &Path) -> Result<Dlss5Model, AppError> {
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if !extension.eq_ignore_ascii_case("dll") {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("reason", "select a DLL render model"));
        }
        let metadata = std::fs::metadata(source).map_err(|error| {
            AppError::new(ErrorCode::FileNotFound)
                .with("path", source.display().to_string())
                .with("reason", error.to_string())
        })?;
        if !metadata.is_file() || metadata.len() < 1024 {
            return Err(AppError::new(ErrorCode::InvalidArgument)
                .with("path", source.display().to_string())
                .with("reason", "the selected file is not a usable DLL"));
        }

        let sha256 = FileHasher::sha256_file(source)?;
        let id = sha256[..16].to_string();
        let mut index = Self::load_index(paths);
        if let Some(existing) = index.models.iter().find(|entry| entry.id == id) {
            let model = Self::to_model(paths, existing.clone())
                .ok_or_else(|| AppError::new(ErrorCode::FileNotFound).with("model", id.clone()))?;
            index.active = Some(id);
            Self::save_index(paths, &index)?;
            return Ok(model);
        }

        let files = Self::files_directory(paths);
        std::fs::create_dir_all(&files).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", files.display().to_string())
                .with("reason", error.to_string())
        })?;
        let file = format!("{id}.dll");
        let destination = files.join(&file);
        let temporary = files.join(format!("{id}.part"));
        let _ = std::fs::remove_file(&temporary);
        std::fs::copy(source, &temporary).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", source.display().to_string())
                .with("reason", error.to_string())
        })?;
        let _ = std::fs::remove_file(&destination);
        std::fs::rename(&temporary, &destination).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", destination.display().to_string())
                .with("reason", error.to_string())
        })?;

        let entry = ModelEntry {
            id: id.clone(),
            name: source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| MODEL_FILE.to_string()),
            file,
            size: metadata.len(),
            sha256,
            imported_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |value| value.as_millis() as i64),
        };
        let model = Self::to_model(paths, entry.clone()).ok_or_else(|| {
            AppError::new(ErrorCode::Internal).with("reason", "model copy failed")
        })?;
        index.models.push(entry);
        index.active = Some(id);
        Self::save_index(paths, &index)?;
        Ok(model)
    }

    pub fn select(paths: &AppPaths, id: &str) -> Result<Option<Dlss5Model>, AppError> {
        let mut index = Self::load_index(paths);
        if id.trim().is_empty() {
            index.active = None;
            Self::save_index(paths, &index)?;
            return Ok(None);
        }
        let entry = index
            .models
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| {
                AppError::new(ErrorCode::FileNotFound).with("modelId", id.to_string())
            })?;
        index.active = Some(id.to_string());
        Self::save_index(paths, &index)?;
        Self::to_model(paths, entry)
            .map(Some)
            .ok_or_else(|| AppError::new(ErrorCode::FileNotFound).with("modelId", id.to_string()))
    }

    pub fn delete(paths: &AppPaths, id: &str) -> Result<bool, AppError> {
        let mut index = Self::load_index(paths);
        let Some(entry) = index.models.iter().find(|entry| entry.id == id).cloned() else {
            return Ok(false);
        };
        let _ = std::fs::remove_file(Self::files_directory(paths).join(&entry.file));
        index.models.retain(|entry| entry.id != id);
        if index.active.as_deref() == Some(id) {
            index.active = index.models.first().map(|entry| entry.id.clone());
        }
        Self::save_index(paths, &index)?;
        Ok(true)
    }

    /// Imports the model bundled by 2.4.14 and earlier, or one already
    /// deployed in a game folder, before an asset update clears the old pack.
    /// Runs once; deleting the result must not silently import it again.
    pub fn ensure_legacy(paths: &AppPaths) -> Result<Option<Dlss5Model>, AppError> {
        if let Some(model) = Self::active(paths) {
            return Ok(Some(model));
        }
        let directory = Self::directory(paths);
        let marker = directory.join(MIGRATION_FILE);
        if marker.is_file() {
            return Ok(None);
        }
        let _ = std::fs::create_dir_all(&directory);
        let mut sources: Vec<PathBuf> = LibraryService::list(paths)
            .into_iter()
            .map(|game| game.target_directory.join("GITC-Uplift").join(MODEL_FILE))
            .collect();
        if let Some(pack) = PackLocator::find(Dlss5Service::PACK_ID) {
            sources.push(pack.join(MODEL_FILE));
        }
        for source in sources {
            if source.is_file() {
                let model = Self::import(paths, &source)?;
                let _ = std::fs::write(&marker, b"1");
                return Ok(Some(model));
            }
        }
        let _ = std::fs::write(&marker, b"1");
        Ok(None)
    }

    fn to_model(paths: &AppPaths, entry: ModelEntry) -> Option<Dlss5Model> {
        let path = Self::files_directory(paths).join(&entry.file);
        path.is_file().then_some(Dlss5Model {
            id: entry.id,
            name: entry.name,
            path,
            size: entry.size,
            sha256: entry.sha256,
        })
    }

    fn index_path(paths: &AppPaths) -> PathBuf {
        Self::directory(paths).join(INDEX_FILE)
    }

    fn load_index(paths: &AppPaths) -> ModelIndex {
        let path = Self::index_path(paths);
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(index) = serde_json::from_slice::<ModelIndex>(&bytes)
        {
            return index;
        }
        Self::migrate_single_model(paths).unwrap_or_default()
    }

    fn save_index(paths: &AppPaths, index: &ModelIndex) -> Result<(), AppError> {
        std::fs::create_dir_all(Self::directory(paths)).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", Self::directory(paths).display().to_string())
                .with("reason", error.to_string())
        })?;
        let bytes = serde_json::to_vec_pretty(index).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&Self::index_path(paths), &bytes)
    }

    /// Converts the single-model layout used by the first 2.5 test builds.
    fn migrate_single_model(paths: &AppPaths) -> Option<ModelIndex> {
        let directory = Self::directory(paths);
        let old = directory.join(MODEL_FILE);
        if !old.is_file() {
            return None;
        }
        let sha256 = FileHasher::sha256_file(&old).ok()?;
        let id = sha256[..16].to_string();
        let file = format!("{id}.dll");
        let files = Self::files_directory(paths);
        std::fs::create_dir_all(&files).ok()?;
        std::fs::copy(&old, files.join(&file)).ok()?;
        let name = std::fs::read(directory.join(META_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| value.get("originalName")?.as_str().map(str::to_string))
            .unwrap_or_else(|| MODEL_FILE.to_string());
        let entry = ModelEntry {
            id: id.clone(),
            name,
            file,
            size: std::fs::metadata(&old).ok()?.len(),
            sha256,
            imported_unix_ms: 0,
        };
        let index = ModelIndex {
            active: Some(id),
            models: vec![entry],
        };
        let _ = Self::save_index(paths, &index);
        let _ = std::fs::remove_file(old);
        let _ = std::fs::remove_file(directory.join(META_FILE));
        Some(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> AppPaths {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        AppPaths::new(
            std::env::temp_dir().join(format!("fgm-dlss5-model-{stamp}")),
            false,
        )
        .unwrap()
    }

    fn dll(paths: &AppPaths, name: &str, fill: u8) -> PathBuf {
        std::fs::create_dir_all(paths.root()).unwrap();
        let path = paths.root().join(name);
        std::fs::write(&path, vec![fill; 4096]).unwrap();
        path
    }

    #[test]
    fn imports_selects_and_deletes_multiple_models() {
        let paths = paths();
        let first = dll(&paths, "first.dll", 1);
        let second = dll(&paths, "second.dll", 2);

        let one = Dlss5ModelStore::import(&paths, &first).unwrap();
        let two = Dlss5ModelStore::import(&paths, &second).unwrap();
        assert_eq!(Dlss5ModelStore::list(&paths).len(), 2);
        assert_eq!(Dlss5ModelStore::active(&paths).unwrap().id, two.id);

        Dlss5ModelStore::select(&paths, &one.id).unwrap();
        assert_eq!(Dlss5ModelStore::active(&paths).unwrap().name, "first.dll");

        assert!(Dlss5ModelStore::delete(&paths, &one.id).unwrap());
        assert_eq!(Dlss5ModelStore::active(&paths).unwrap().id, two.id);
        assert!(Dlss5ModelStore::delete(&paths, &two.id).unwrap());
        assert!(Dlss5ModelStore::active(&paths).is_none());
    }

    #[test]
    fn missing_model_is_reported() {
        let paths = paths();
        let error = Dlss5ModelStore::require(&paths).unwrap_err();
        assert_eq!(error.code, ErrorCode::FileNotFound);
    }

    #[test]
    fn rejects_non_dll_files() {
        let paths = paths();
        std::fs::create_dir_all(paths.root()).unwrap();
        let source = paths.root().join("model.txt");
        std::fs::write(&source, vec![1_u8; 4096]).unwrap();
        assert_eq!(
            Dlss5ModelStore::import(&paths, &source).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;
    use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};

    #[test]
    fn migrates_a_model_from_an_existing_game_deployment_once() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-dlss5-legacy-{stamp}"));
        let target = root.join("game");
        std::fs::create_dir_all(target.join("GITC-Uplift")).unwrap();
        std::fs::write(
            target.join("GITC-Uplift").join("nvngx_dlssnr.dll"),
            vec![5_u8; 4096],
        )
        .unwrap();
        let paths = AppPaths::new(root.join("data"), false).unwrap();
        paths.ensure_created().unwrap();
        let cache = crate::library::LibraryCache {
            games: vec![GameEntry {
                id: "game".to_string(),
                name: "Game".to_string(),
                source: LibrarySource::Manual,
                install_directory: target.clone(),
                render_exe: Some(target.join("game.exe")),
                target_directory: target.clone(),
                graphics_api: GraphicsApi::Unknown,
                app_id: None,
                is_manual: true,
            }],
            ..crate::library::LibraryCache::default()
        };
        crate::library::LibraryStore::new(paths.library().join("library.json"))
            .save(&cache)
            .unwrap();

        let model = Dlss5ModelStore::ensure_legacy(&paths).unwrap().unwrap();
        assert_eq!(model.name, "nvngx_dlssnr.dll");
        assert_eq!(model.size, 4096);
        assert_eq!(Dlss5ModelStore::active(&paths).unwrap().id, model.id);

        let id = model.id.clone();
        assert!(Dlss5ModelStore::delete(&paths, &id).unwrap());
        assert!(Dlss5ModelStore::ensure_legacy(&paths).unwrap().is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
