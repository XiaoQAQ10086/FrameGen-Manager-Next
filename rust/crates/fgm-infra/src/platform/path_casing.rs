use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Normalizes a Windows path for display and storage:
/// - Converts `/` to `\`, collapses duplicate separators, strips trailing `\`
///   (except drive roots like `D:\`), and uppercases the drive letter.
/// - On Windows, resolves each existing component's actual on-disk casing via
///   `FindFirstFileW` without resolving symlinks, junctions, or `subst` drives
///   (preserving `DeploymentKey` stability).
pub fn normalize_display_path(path: &Path) -> PathBuf {
    let mut cache = HashMap::new();
    normalize_display_path_cached(path, &mut cache)
}

/// Batch variant sharing a per-component lookup cache so scanning/loading many
/// games under the same root (e.g. `D:\Steam\steamapps\common`) probes shared
/// parent directories only once.
pub fn normalize_display_path_cached(
    path: &Path,
    cache: &mut HashMap<String, Option<String>>,
) -> PathBuf {
    let cleaned = clean_separators(path);
    if cleaned.is_empty() {
        return PathBuf::new();
    }
    #[cfg(windows)]
    {
        PathBuf::from(resolve_disk_casing(&cleaned, cache))
    }
    #[cfg(not(windows))]
    {
        let _ = cache;
        PathBuf::from(cleaned)
    }
}

fn clean_separators(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let candidate = if path.is_absolute() {
        std::path::absolute(path)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| trimmed.to_string())
    } else {
        trimmed.to_string()
    };

    let mut text = candidate.replace('/', "\\");
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        text = format!(r"\\{rest}");
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_string();
    }

    let is_unc = text.starts_with(r"\\");
    let body = if is_unc {
        text.trim_start_matches('\\')
    } else {
        text.as_str()
    };
    let mut collapsed = String::with_capacity(text.len());
    if is_unc {
        collapsed.push_str(r"\\");
    }
    let mut prev_sep = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_sep {
                collapsed.push('\\');
                prev_sep = true;
            }
        } else {
            collapsed.push(ch);
            prev_sep = false;
        }
    }

    // Uppercase Windows drive letter (`d:\...` -> `D:\...`).
    let bytes = collapsed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let upper = bytes[0].to_ascii_uppercase() as char;
        collapsed.replace_range(0..1, &upper.to_string());
    }

    // Trim trailing `\` except for a drive root (`D:\`).
    while collapsed.len() > 3 && collapsed.ends_with('\\') {
        collapsed.pop();
    }
    if collapsed.len() == 2 && collapsed.as_bytes()[1] == b':' {
        collapsed.push('\\');
    }
    collapsed
}

#[cfg(windows)]
fn resolve_disk_casing(cleaned: &str, cache: &mut HashMap<String, Option<String>>) -> String {
    let bytes = cleaned.as_bytes();
    let (mut built, rest) =
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            let root = cleaned[..2].to_string();
            let rest = cleaned[2..].trim_start_matches('\\');
            (root, rest)
        } else if let Some(after_unc) = cleaned.strip_prefix(r"\\") {
            let mut parts = after_unc.splitn(3, '\\');
            let Some(server) = parts.next().filter(|s| !s.is_empty()) else {
                return cleaned.to_string();
            };
            let Some(share) = parts.next().filter(|s| !s.is_empty()) else {
                return cleaned.to_string();
            };
            let root = format!(r"\\{server}\{share}");
            let rest = parts.next().unwrap_or("");
            (root, rest)
        } else {
            return cleaned.to_string();
        };

    if rest.is_empty() {
        if built.len() == 2 && built.as_bytes()[1] == b':' {
            built.push('\\');
        }
        return built;
    }

    let mut probing = true;
    for component in rest.split('\\').filter(|part| !part.is_empty()) {
        if !probing || component.contains('*') || component.contains('?') {
            built.push('\\');
            built.push_str(component);
            continue;
        }
        let query = format!("{built}\\{component}");
        let key = query.to_ascii_lowercase();
        let resolved = if let Some(cached) = cache.get(&key) {
            cached.clone()
        } else {
            let found = win32::exact_component_name(&query);
            cache.insert(key, found.clone());
            found
        };
        built.push('\\');
        match resolved {
            // Only replace when the on-disk name differs solely in casing.
            // Expanding an 8.3 short alias (e.g. `ADMINI~1` -> `Administrator`)
            // would change `path_key` / `DeploymentKey` and orphan existing backups.
            Some(actual) if actual.eq_ignore_ascii_case(component) => built.push_str(&actual),
            Some(_) => built.push_str(component),
            None => {
                built.push_str(component);
                probing = false;
            }
        }
    }
    built
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;

    const INVALID_HANDLE_VALUE: *mut c_void = -1_isize as *mut c_void;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct Win32FindDataW {
        file_attributes: u32,
        creation_time: FileTime,
        last_access_time: FileTime,
        last_write_time: FileTime,
        file_size_high: u32,
        file_size_low: u32,
        reserved0: u32,
        reserved1: u32,
        file_name: [u16; 260],
        alternate_file_name: [u16; 14],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstFileW(
            file_name: *const u16,
            find_file_data: *mut Win32FindDataW,
        ) -> *mut c_void;
        fn FindClose(handle: *mut c_void) -> i32;
    }

    pub(super) fn exact_component_name(path: &str) -> Option<String> {
        let extended;
        let query = if path.len() > 240 && !path.starts_with(r"\\?\") {
            extended = if let Some(rest) = path.strip_prefix(r"\\") {
                format!(r"\\?\UNC\{rest}")
            } else {
                format!(r"\\?\{path}")
            };
            extended.as_str()
        } else {
            path
        };
        let wide: Vec<u16> = query.encode_utf16().chain(std::iter::once(0)).collect();
        let mut data = std::mem::MaybeUninit::<Win32FindDataW>::zeroed();
        let handle = unsafe { FindFirstFileW(wide.as_ptr(), data.as_mut_ptr()) };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return None;
        }
        let data = unsafe {
            let _ = FindClose(handle);
            data.assume_init()
        };
        let end = data
            .file_name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(data.file_name.len());
        let name = String::from_utf16_lossy(&data.file_name[..end]);
        if name.is_empty() || name == "." || name == ".." {
            None
        } else {
            Some(name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn cleans_mixed_slashes_and_drive_letter_case_for_missing_paths() {
        let normalized = normalize_display_path(Path::new(
            "d:/nonexistent_fgm_root//Steam/steamapps\\common/MyGame/",
        ));
        assert_eq!(
            normalized,
            PathBuf::from(r"D:\nonexistent_fgm_root\Steam\steamapps\common\MyGame")
        );
    }

    #[cfg(windows)]
    #[test]
    fn resolves_exact_on_disk_casing_without_following_or_corrupting_paths() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fgm-CaseTest-{stamp}"));
        let dir = root.join("SteamLibrary").join("Dragons Dogma 2");
        let exe = dir.join("DD2.exe");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&exe, b"stub").unwrap();

        let mangled = exe
            .to_string_lossy()
            .to_ascii_lowercase()
            .replace('\\', "/");
        let resolved = normalize_display_path(Path::new(&mangled));
        let text = resolved.to_string_lossy();

        assert!(!text.contains('/'), "expected pure backslashes, got {text}");
        assert!(
            text.ends_with(r"\SteamLibrary\Dragons Dogma 2\DD2.exe"),
            "expected exact on-disk casing, got {text}"
        );
        let first = text.chars().next().unwrap();
        assert!(
            first.is_ascii_uppercase(),
            "expected uppercase drive letter, got {text}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
