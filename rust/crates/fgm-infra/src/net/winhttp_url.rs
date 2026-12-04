use std::path::{Path, PathBuf};

use fgm_domain::error::{AppError, ErrorCode};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

pub(super) struct ParsedUrl {
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) path: String,
    pub(super) secure: bool,
}

pub(super) fn parse_url(url: &str) -> Result<ParsedUrl, AppError> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| network("URL has no scheme"))?;
    let secure = match scheme.to_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(network("unsupported URL scheme")),
    };
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    if authority.contains('@') {
        return Err(network("URL userinfo is not supported"));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => (
            host.to_string(),
            port.parse::<u16>().map_err(|_| network("invalid port"))?,
        ),
        _ => (authority.to_string(), if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err(network("URL host is empty"));
    }
    Ok(ParsedUrl {
        host,
        port,
        path,
        secure,
    })
}

pub(super) fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    path.with_file_name(format!("{name}.fgm-download"))
}

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(super) fn network(reason: &str) -> AppError {
    AppError::new(ErrorCode::NetworkError).with("reason", reason)
}

pub(super) fn last_network_error() -> AppError {
    let code = unsafe { GetLastError() };
    network(&format!("WinHTTP error {code}"))
}

pub(super) fn io_error(path: &Path, error: std::io::Error) -> AppError {
    AppError::new(ErrorCode::Internal)
        .with("path", path.display().to_string())
        .with("reason", error.to_string())
}
