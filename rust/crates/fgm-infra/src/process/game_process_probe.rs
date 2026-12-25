use std::ffi::c_void;
use std::path::Path;

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;
const STACK_PATH_UNITS: usize = 1_024;
const MAX_PATH_UNITS: usize = 32_768;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[repr(C)]
struct ProcessEntry32W {
    size: u32,
    usage: u32,
    process_id: u32,
    default_heap_id: usize,
    module_id: u32,
    thread_count: u32,
    parent_process_id: u32,
    priority_class_base: i32,
    flags: u32,
    exe_file: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
    fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn GetLastError() -> u32;
}

/// Checks whether a game executable is running.
pub struct GameProcessProbe;

impl GameProcessProbe {
    /// Returns true when a process with the executable's file name is running.
    /// A path match is preferred, but an inaccessible path falls back to the
    /// name so protected game processes are not treated as stopped.
    /// Returns true when any process with the given executable name is running.
    pub fn is_name_running(name: &str) -> bool {
        let wanted = name.trim().to_ascii_lowercase();
        if wanted.is_empty() {
            return false;
        }
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
                return false;
            }
            let snapshot = Handle(snapshot);
            let mut entry = ProcessEntry32W {
                size: std::mem::size_of::<ProcessEntry32W>() as u32,
                usage: 0,
                process_id: 0,
                default_heap_id: 0,
                module_id: 0,
                thread_count: 0,
                parent_process_id: 0,
                priority_class_base: 0,
                flags: 0,
                exe_file: [0; 260],
            };
            let mut more = Process32FirstW(snapshot.0, &mut entry) != 0;
            while more {
                if utf16z(&entry.exe_file).eq_ignore_ascii_case(&wanted) {
                    return true;
                }
                entry.size = std::mem::size_of::<ProcessEntry32W>() as u32;
                more = Process32NextW(snapshot.0, &mut entry) != 0;
            }
        }
        false
    }

    pub fn is_running(exe_path: &Path) -> bool {
        if exe_path.as_os_str().is_empty() {
            return false;
        }

        let Some(stem) = exe_path.file_stem() else {
            return false;
        };
        let Some(stem) = stem.to_str() else {
            return false;
        };
        if stem.is_empty() {
            return false;
        }

        let wanted = format!("{stem}.exe").to_lowercase();
        let Some(full_path) = normalized_path_key(exe_path) else {
            return false;
        };

        for_each_process(|entry| {
            let name = utf16z(&entry.exe_file).to_lowercase();
            name == wanted && process_matches(entry.process_id, &full_path)
        })
    }

    /// Returns true when any accessible running process originates inside `directory`.
    pub fn is_directory_running(directory: &Path) -> bool {
        if directory.as_os_str().is_empty() || directory.parent().is_none() {
            return false;
        }
        let Some(mut prefix) = normalized_path_key(directory) else {
            return false;
        };
        if !prefix.ends_with('\\') {
            prefix.push('\\');
        }

        for_each_process(|entry| {
            query_process_path_key(entry.process_id).is_some_and(|path| path.starts_with(&prefix))
        })
    }
}

fn for_each_process(mut predicate: impl FnMut(&ProcessEntry32W) -> bool) -> bool {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return false;
        }
        let snapshot = Handle(snapshot);

        let mut entry = ProcessEntry32W {
            size: std::mem::size_of::<ProcessEntry32W>() as u32,
            usage: 0,
            process_id: 0,
            default_heap_id: 0,
            module_id: 0,
            thread_count: 0,
            parent_process_id: 0,
            priority_class_base: 0,
            flags: 0,
            exe_file: [0; 260],
        };

        let mut more = Process32FirstW(snapshot.0, &mut entry) != 0;
        while more {
            if predicate(&entry) {
                return true;
            }
            entry.size = std::mem::size_of::<ProcessEntry32W>() as u32;
            more = Process32NextW(snapshot.0, &mut entry) != 0;
        }
    }
    false
}

fn query_process_path_key(process_id: u32) -> Option<String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if process.is_null() {
        return None;
    }
    let process = Handle(process);

    let mut stack_buf = [0_u16; STACK_PATH_UNITS];
    let mut size = stack_buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, stack_buf.as_mut_ptr(), &mut size) };
    if ok != 0 {
        return normalized_path_key(Path::new(&utf16z(&stack_buf[..size as usize])));
    }
    if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }

    let mut heap_buf = vec![0_u16; MAX_PATH_UNITS];
    let mut heap_size = heap_buf.len() as u32;
    let ok =
        unsafe { QueryFullProcessImageNameW(process.0, 0, heap_buf.as_mut_ptr(), &mut heap_size) };
    if ok == 0 {
        return None;
    }

    normalized_path_key(Path::new(&utf16z(&heap_buf[..heap_size as usize])))
}

fn process_matches(process_id: u32, full_path: &str) -> bool {
    // Only fall back to true on an inaccessible process because `name == wanted`
    // already matched an entry with the target game's executable filename.
    query_process_path_key(process_id).is_none_or(|path| path == full_path)
}

fn normalized_path_key(path: &Path) -> Option<String> {
    let absolute = std::path::absolute(path).ok()?;
    let mut text = absolute.to_string_lossy().replace('/', "\\");
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("\\\\?\\unc\\") {
        text = format!("\\\\{}", &text[8..]);
    } else if lower.starts_with("\\\\?\\") {
        text = text[4..].to_string();
    }
    let mut normalized = text.to_lowercase();
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    Some(normalized)
}

fn utf16z(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
