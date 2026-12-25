use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fgm_domain::error::{AppError, ErrorCode};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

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
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (authority, path) = match rest.find(['/', '?']) {
        Some(idx) if rest.as_bytes()[idx] == b'/' => (&rest[..idx], rest[idx..].to_string()),
        Some(idx) => (&rest[..idx], format!("/{}", &rest[idx..])),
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

pub(super) fn resolve_redirect(base: &ParsedUrl, location: &str) -> Result<String, AppError> {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return Err(network("redirect Location header is empty"));
    }
    if trimmed.contains("://") {
        return Ok(trimmed.to_string());
    }
    let scheme = if base.secure { "https" } else { "http" };
    if let Some(rest) = trimmed.strip_prefix("//") {
        return Ok(format!("{scheme}://{rest}"));
    }
    let default_port = if base.secure { 443 } else { 80 };
    let authority = if base.port == default_port {
        base.host.clone()
    } else {
        format!("{}:{}", base.host, base.port)
    };
    if trimmed.starts_with('/') {
        Ok(format!("{scheme}://{authority}{trimmed}"))
    } else {
        let base_dir = base
            .path
            .rsplit_once('/')
            .map_or("/", |(dir, _)| if dir.is_empty() { "/" } else { dir });
        let prefix = if base_dir.ends_with('/') {
            base_dir.to_string()
        } else {
            format!("{base_dir}/")
        };
        Ok(format!("{scheme}://{authority}{prefix}{trimmed}"))
    }
}

pub(super) fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{name}.{}-{seq}.fgm-download", std::process::id()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_protocol_relative_redirects_and_unique_temp_paths() {
        let base = parse_url("https://example.com/releases/latest").unwrap();
        assert_eq!(
            resolve_redirect(&base, "/files/app.exe").unwrap(),
            "https://example.com/files/app.exe"
        );
        assert_eq!(
            resolve_redirect(&base, "//cdn.example.com/app.exe").unwrap(),
            "https://cdn.example.com/app.exe"
        );
        assert_eq!(
            resolve_redirect(&base, "v2/app.exe").unwrap(),
            "https://example.com/releases/v2/app.exe"
        );
        let a = temp_path(Path::new("C:\\tmp\\cover.jpg"));
        let b = temp_path(Path::new("C:\\tmp\\cover.jpg"));
        assert_ne!(a, b);
    }
}
