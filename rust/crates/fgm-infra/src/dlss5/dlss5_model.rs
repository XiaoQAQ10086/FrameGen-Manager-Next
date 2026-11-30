use std::path::PathBuf;

/// User-imported DLSS5 render model (`nvngx_dlssnr.dll`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dlss5Model {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
}
