use std::path::Path;

use fgm_domain::error::AppError;
use fgm_infra::dlss5::Dlss5ModelStore;
use serde::Deserialize;
use serde_json::{Value, json};

use super::commands::{absolute, data_paths, parse};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dlss5ImportModelRequest {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dlss5ModelRequest {
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dlss5SelectModelRequest {
    #[serde(default)]
    id: String,
    #[serde(default)]
    data_dir: Option<String>,
}

fn model_json(model: &fgm_infra::dlss5::Dlss5Model, active: bool) -> Value {
    json!({
        "id": model.id,
        "name": model.name,
        "size": model.size,
        "sha256": model.sha256,
        "path": model.path.display().to_string(),
        "active": active,
    })
}

pub(crate) fn dlss5_model_status(request: &str) -> Result<Value, AppError> {
    let request: Dlss5ModelRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let directory = Dlss5ModelStore::directory(&paths);
    let _ = std::fs::create_dir_all(&directory);
    // Preserve models embedded by 2.4.14 and earlier on first use.
    let _ = Dlss5ModelStore::ensure_legacy(&paths);
    let models = Dlss5ModelStore::list(&paths);
    let active = Dlss5ModelStore::active(&paths);
    let active_id = active.as_ref().map(|model| model.id.clone());
    let models: Vec<Value> = models
        .iter()
        .map(|model| model_json(model, active_id.as_deref() == Some(model.id.as_str())))
        .collect();
    Ok(json!({
        "ok": true,
        "present": active.is_some(),
        "activeId": active_id,
        "name": active.as_ref().map(|model| model.name.clone()),
        "models": models,
        "directory": directory.display().to_string(),
    }))
}

pub(crate) fn dlss5_select_model(request: &str) -> Result<Value, AppError> {
    let request: Dlss5SelectModelRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let model = Dlss5ModelStore::select(&paths, &request.id)?;
    Ok(json!({
        "ok": true,
        "id": model.as_ref().map(|model| model.id.clone()),
        "name": model.as_ref().map(|model| model.name.clone()),
    }))
}

pub(crate) fn dlss5_import_model(request: &str) -> Result<Value, AppError> {
    let request: Dlss5ImportModelRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    paths.ensure_created()?;
    let source = match request.path {
        Some(path) if !path.trim().is_empty() => absolute(Path::new(&path))?,
        _ => match fgm_infra::platform::FilePicker::pick_dll(None) {
            Some(path) => path,
            None => return Ok(json!({ "ok": true, "cancelled": true })),
        },
    };
    let model = Dlss5ModelStore::import(&paths, &source)?;
    Ok(json!({
        "ok": true,
        "id": model.id,
        "name": model.name,
        "size": model.size,
        "sha256": model.sha256,
        "path": model.path.display().to_string(),
    }))
}

pub(crate) fn dlss5_delete_model(request: &str) -> Result<Value, AppError> {
    let request: Dlss5SelectModelRequest = parse(request)?;
    let paths = data_paths(request.data_dir.as_deref())?;
    let id = if request.id.is_empty() {
        Dlss5ModelStore::active(&paths).map(|model| model.id)
    } else {
        Some(request.id)
    };
    let deleted = match id {
        Some(id) => Dlss5ModelStore::delete(&paths, &id)?,
        None => false,
    };
    Ok(json!({ "ok": true, "deleted": deleted }))
}
