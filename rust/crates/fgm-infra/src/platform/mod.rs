pub mod drive_roots;
pub mod elevation;
pub mod file_picker;
pub(crate) mod file_version;
pub mod icon_extract;
pub mod path_casing;
pub(crate) mod registry;
pub mod rtss;
pub mod shell_launch;
pub mod uptime;
pub mod window_corners;

pub use drive_roots::DriveRoots;
pub use elevation::is_elevated;
pub use file_picker::FilePicker;
pub use file_version::{company_name, is_microsoft_module, product_name};
pub use icon_extract::extract_exe_icon;
pub use path_casing::{normalize_display_path, normalize_display_path_cached};
pub use rtss::rtss_running;
pub use shell_launch::{launch_elevated, open_uri};
pub use uptime::boot_time_unix_ms;
pub use window_corners::set_rounded_corners;

/// Human readable Windows version from the registry (product name + build).
pub fn windows_version() -> String {
    const ROOT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut product = registry::read_string(registry::HKEY_LOCAL_MACHINE, ROOT, "ProductName")
        .unwrap_or_else(|| "Windows".to_string());
    let build = registry::read_string(registry::HKEY_LOCAL_MACHINE, ROOT, "CurrentBuild")
        .unwrap_or_default();
    if build.parse::<u32>().is_ok_and(|number| number >= 22_000)
        && let Some(rest) = product.strip_prefix("Windows 10")
    {
        product = format!("Windows 11{rest}");
    }
    let ubr = registry::read_dword(registry::HKEY_LOCAL_MACHINE, ROOT, "UBR").unwrap_or(0);
    if build.is_empty() {
        product
    } else {
        format!("{product} build {build}.{ubr}")
    }
}

/// Reads the WinINET proxy so WinHTTP downloads can follow the system HTTP proxy.
pub fn system_proxy() -> Option<String> {
    const ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let enabled = registry::read_dword(registry::HKEY_CURRENT_USER, ROOT, "ProxyEnable")?;
    if enabled == 0 {
        return None;
    }
    let raw = registry::read_string(registry::HKEY_CURRENT_USER, ROOT, "ProxyServer")?;
    parse_system_proxy(&raw)
}

fn parse_system_proxy(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('=') {
        let mut http_fallback = None;
        for part in trimmed.split(';') {
            if let Some((scheme, value)) = part.split_once('=') {
                let value = value.trim();
                if value.is_empty() {
                    continue;
                }
                if scheme.trim().eq_ignore_ascii_case("https") {
                    return Some(value.to_string());
                }
                if scheme.trim().eq_ignore_ascii_case("http") && http_fallback.is_none() {
                    http_fallback = Some(value.to_string());
                }
            }
        }
        return http_fallback;
    }
    Some(trimmed.to_string())
}

/// Decodes active-codepage (CP_ACP) ANSI bytes such as non-Unicode Windows
/// `.lnk` paths on CJK locales.
pub fn decode_ansi_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.is_ascii() {
        return std::str::from_utf8(bytes).ok().map(str::to_string);
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MultiByteToWideChar(
                code_page: u32,
                flags: u32,
                multi_byte_str: *const u8,
                cb_multi_byte: i32,
                wide_char_str: *mut u16,
                cch_wide_char: i32,
            ) -> i32;
        }
        const CP_ACP: u32 = 0;
        const MB_ERR_INVALID_CHARS: u32 = 0x0000_0008;
        let len = i32::try_from(bytes.len()).ok()?;
        let needed = unsafe {
            MultiByteToWideChar(
                CP_ACP,
                MB_ERR_INVALID_CHARS,
                bytes.as_ptr(),
                len,
                std::ptr::null_mut(),
                0,
            )
        };
        if needed <= 0 {
            return None;
        }
        let mut wide = vec![0_u16; needed as usize];
        let written = unsafe {
            MultiByteToWideChar(
                CP_ACP,
                MB_ERR_INVALID_CHARS,
                bytes.as_ptr(),
                len,
                wide.as_mut_ptr(),
                needed,
            )
        };
        if written <= 0 {
            return None;
        }
        wide.truncate(written as usize);
        Some(String::from_utf16_lossy(&wide))
    }
    #[cfg(not(windows))]
    {
        std::str::from_utf8(bytes).ok().map(str::to_string)
    }
}
