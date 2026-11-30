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
const MIGRATION_FILE: &str = "legacy-model-migrated";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelMeta {
    original_name: String,
    sha256: String,
    size: u64,
    imported_unix_ms: i64,
}

/// Stores one user-imported render model. Any DLL is accepted; the file is
/// copied to a fixed name so the DLSS5 pack can reference it predictably.
pub struct Dlss5ModelStore;

impl Dlss5ModelStore {
    pub fn directory(paths: &AppPaths) -> PathBuf {
        paths.models().join("dlss5")
    }

    pub fn path(paths: &AppPaths) -> PathBuf {
        Self::directory(paths).join(MODEL_FILE)
    }

    pub fn status(paths: &AppPaths) -> Option<Dlss5Model> {
        let path = Self::path(paths);
        let metadata = std::fs::metadata(&path).ok()?;
        if !metadata.is_file() {
            return None;
        }
        let meta = Self::read_meta(paths);
        Some(Dlss5Model {
            name: meta
                .as_ref()
                .map(|meta| meta.original_name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| MODEL_FILE.to_string()),
            path,
            size: metadata.len(),
            sha256: meta.map(|meta| meta.sha256).unwrap_or_default(),
        })
    }

    pub fn require(paths: &AppPaths) -> Result<Dlss5Model, AppError> {
        let Some(mut model) = Self::status(paths) else {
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

        let directory = Self::directory(paths);
        std::fs::create_dir_all(&directory).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", directory.display().to_string())
                .with("reason", error.to_string())
        })?;
        let destination = Self::path(paths);
        let temporary = directory.join("nvngx_dlssnr.dll.part");
        let _ = std::fs::remove_file(&temporary);
        std::fs::copy(source, &temporary).map_err(|error| {
            AppError::new(ErrorCode::AccessDenied)
                .with("path", source.display().to_string())
                .with("reason", error.to_string())
        })?;
        let size = std::fs::metadata(&temporary)
            .map_err(|error| AppError::new(ErrorCode::Internal).with("reason", error.to_string()))?
            .len();
        let sha256 = FileHasher::sha256_file(&temporary)?;
        let _ = std::fs::remove_file(&destination);
        std::fs::rename(&temporary, &destination).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", destination.display().to_string())
                .with("reason", error.to_string())
        })?;

        let meta = ModelMeta {
            original_name: source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| MODEL_FILE.to_string()),
            sha256: sha256.clone(),
            size,
            imported_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |value| value.as_millis() as i64),
        };
        let bytes = serde_json::to_vec_pretty(&meta).map_err(|error| {
            AppError::new(ErrorCode::Internal).with("reason", error.to_string())
        })?;
        AtomicFile::write(&directory.join(META_FILE), &bytes)?;

        Ok(Dlss5Model {
            name: meta.original_name,
            path: destination,
            size,
            sha256,
        })
    }

    pub fn delete(paths: &AppPaths) -> bool {
        let directory = Self::directory(paths);
        let model = std::fs::remove_file(Self::path(paths)).is_ok();
        let _ = std::fs::remove_file(directory.join(META_FILE));
        model
    }

    /// Imports the model bundled by 2.4.14 and earlier, or one already
    /// deployed in a game folder, before an asset update clears the old pack.
    pub fn ensure_legacy(paths: &AppPaths) -> Result<Option<Dlss5Model>, AppError> {
        if let Some(model) = Self::status(paths) {
            return Ok(Some(model));
        }
        // Run the legacy migration once. If the user later deletes the model,
        // a deployed game copy must not silently restore it again.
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

    fn read_meta(paths: &AppPaths) -> Option<ModelMeta> {
        let path = Self::directory(paths).join(META_FILE);
        let bytes = std::fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok()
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

    #[test]
    fn imports_replaces_and_deletes_a_model() {
        let paths = paths();
        let source = paths.root().join("my-model.dll");
        std::fs::create_dir_all(paths.root()).unwrap();
        std::fs::write(&source, vec![7_u8; 4096]).unwrap();

        let model = Dlss5ModelStore::import(&paths, &source).unwrap();
        assert_eq!(model.name, "my-model.dll");
        assert_eq!(model.size, 4096);
        assert_eq!(model.path, Dlss5ModelStore::path(&paths));
        assert!(Dlss5ModelStore::status(&paths).is_some());

        let second = paths.root().join("other.dll");
        std::fs::write(&second, vec![8_u8; 2048]).unwrap();
        let replacement = Dlss5ModelStore::import(&paths, &second).unwrap();
        assert_eq!(replacement.size, 2048);
        assert_eq!(Dlss5ModelStore::status(&paths).unwrap().name, "other.dll");

        assert!(Dlss5ModelStore::delete(&paths));
        assert!(Dlss5ModelStore::status(&paths).is_none());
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
    fn migrates_a_model_from_an_existing_game_deployment() {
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
        assert!(Dlss5ModelStore::path(&paths).is_file());

        assert!(Dlss5ModelStore::delete(&paths));
        assert!(Dlss5ModelStore::ensure_legacy(&paths).unwrap().is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
