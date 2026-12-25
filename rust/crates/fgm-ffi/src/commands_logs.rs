use fgm_domain::error::AppError;
use fgm_infra::logging::OperationLog;
use fgm_infra::paths::AppPaths;
use serde_json::{Value, json};

pub(crate) fn logs_clear() -> Result<Value, AppError> {
    let paths = AppPaths::create_default(None)?;
    let removed = OperationLog::clear_dir(&paths.logs());
    Ok(json!({ "ok": true, "removed": removed }))
}
