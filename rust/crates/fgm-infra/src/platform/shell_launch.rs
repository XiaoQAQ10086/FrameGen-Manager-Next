use std::path::Path;

#[cfg(windows)]
use std::ffi::{OsStr, c_void};
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::ptr;

use fgm_domain::error::{AppError, ErrorCode};

#[cfg(windows)]
const SW_SHOWNORMAL: i32 = 1;

#[cfg(windows)]
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        window: *mut c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> *mut c_void;
}

/// Starts an executable through the shell with a `runas` verb so a game that
/// declares `requireAdministrator` gets the normal UAC prompt instead of
/// failing with `ERROR_ELEVATION_REQUIRED` (os error 740).
#[cfg(windows)]
pub fn launch_elevated(
    executable: &Path,
    working_directory: Option<&Path>,
    args: &[&str],
) -> Result<(), AppError> {
    let operation = wide(OsStr::new("runas"));
    let file = wide(executable.as_os_str());
    let parameters_text = args
        .iter()
        .map(|argument| quote_argument(argument))
        .collect::<Vec<_>>()
        .join(" ");
    let parameters = wide(OsStr::new(&parameters_text));
    let directory = working_directory.map(|path| wide(path.as_os_str()));
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            directory
                .as_ref()
                .map_or(ptr::null(), |value| value.as_ptr()),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        return Ok(());
    }
    let reason = match result {
        2 => "the executable was not found",
        3 => "the working directory was not found",
        5 => "administrator elevation was cancelled or denied",
        31 => "there is no shell association for the executable",
        _ => "the shell could not start the executable",
    };
    Err(AppError::new(ErrorCode::AccessDenied)
        .with("path", executable.display().to_string())
        .with("reason", reason))
}

#[cfg(not(windows))]
pub fn launch_elevated(
    executable: &Path,
    _working_directory: Option<&Path>,
    _args: &[&str],
) -> Result<(), AppError> {
    Err(AppError::new(ErrorCode::AccessDenied)
        .with("path", executable.display().to_string())
        .with("reason", "administrator elevation is unavailable"))
}

/// Opens a validated URI or URL directly via `ShellExecuteW` without spawning `cmd.exe`.
#[cfg(windows)]
pub fn open_uri(uri: &str) -> Result<(), AppError> {
    let operation = wide(OsStr::new("open"));
    let file = wide(OsStr::new(uri));
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::Internal)
        .with("url", uri.to_string())
        .with("reason", format!("ShellExecuteW failed with code {result}")))
}

#[cfg(not(windows))]
pub fn open_uri(uri: &str) -> Result<(), AppError> {
    Err(AppError::new(ErrorCode::Internal)
        .with("url", uri.to_string())
        .with("reason", "shell URI launch is only supported on Windows"))
}

#[cfg(windows)]
fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn quote_argument(argument: &str) -> String {
    if !argument.is_empty()
        && !argument
            .chars()
            .any(|character| character.is_whitespace() || character == '"')
    {
        return argument.to_string();
    }
    let mut quoted = String::with_capacity(argument.len() + 2);
    quoted.push('"');
    let mut backslashes = 0usize;
    for ch in argument.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    quoted.push('\\');
                }
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    quoted.push('\\');
                }
                backslashes = 0;
                quoted.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        quoted.push('\\');
    }
    quoted.push('"');
    quoted
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn quotes_arguments_with_spaces_quotes_or_trailing_backslashes() {
        assert_eq!(quote_argument("plain"), "plain");
        assert_eq!(quote_argument("two words"), "\"two words\"");
        assert_eq!(quote_argument("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_argument("C:\\My Folder\\"), "\"C:\\My Folder\\\\\"");
        assert_eq!(quote_argument("a\\\"b"), "\"a\\\\\\\"b\"");
    }
}
