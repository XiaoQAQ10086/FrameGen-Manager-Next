use std::ffi::c_void;
use std::ptr;

pub(crate) const HKEY_CURRENT_USER: usize = 0x8000_0001;
pub(crate) const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;

const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x0000_0004;
const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
const RRF_RT_REG_MULTI_SZ: u32 = 0x0000_0020;
const ERROR_NO_MORE_ITEMS: i32 = 259;

const KEY_READ: u32 = 0x0002_0019;

#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        hkey: isize,
        subkey: *const u16,
        options: u32,
        access: u32,
        result: *mut isize,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
    fn RegEnumKeyExW(
        key: isize,
        index: u32,
        name: *mut u16,
        name_len: *mut u32,
        reserved: *mut u32,
        class: *mut u16,
        class_len: *mut u32,
        last_write: *mut c_void,
    ) -> i32;
    fn RegQueryInfoKeyW(
        key: isize,
        class: *mut u16,
        class_length: *mut u32,
        reserved: *mut u32,
        subkeys: *mut u32,
        longest_subkey: *mut u32,
        longest_class: *mut u32,
        values: *mut u32,
        longest_value_name: *mut u32,
        longest_value: *mut u32,
        security: *mut u32,
        last_write: *mut FileTime,
    ) -> i32;
    fn RegGetValueW(
        hkey: *mut c_void,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

pub(crate) fn read_string(root: usize, subkey: &str, value: &str) -> Option<String> {
    read_string_with_flags(root, subkey, value, RRF_RT_REG_SZ)
}

pub(crate) fn read_any_string(root: usize, subkey: &str, value: &str) -> Option<String> {
    read_string_with_flags(root, subkey, value, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)
}

fn read_string_with_flags(root: usize, subkey: &str, value: &str, flags: u32) -> Option<String> {
    let subkey = wide(subkey);
    let value = wide(value);
    let root = root as *mut c_void;
    let mut size = 0_u32;

    let result = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    if result != 0 || size == 0 {
        return None;
    }

    let mut buffer = vec![0_u16; (size as usize).div_ceil(2)];
    let result = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 {
        return None;
    }

    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..end]);
    (!text.is_empty()).then_some(text)
}

pub(crate) fn subkeys(root: usize, subkey: &str) -> Vec<String> {
    let subkey = wide(subkey);
    let mut key = 0_isize;
    let status = unsafe { RegOpenKeyExW(root as isize, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 || key == 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut index = 0_u32;
    let mut buffer = [0_u16; 256];
    loop {
        let mut len = buffer.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                buffer.as_mut_ptr(),
                &mut len,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == 0 && len > 0 {
            names.push(String::from_utf16_lossy(&buffer[..len as usize]));
        } else if status != 0 {
            break;
        }
        index += 1;
    }
    unsafe { RegCloseKey(key) };
    names
}

pub(crate) fn read_multi_string(root: usize, subkey: &str, value: &str) -> Vec<String> {
    let subkey = wide(subkey);
    let value = wide(value);
    let mut size = 0_u32;
    let result = unsafe {
        RegGetValueW(
            root as *mut c_void,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_MULTI_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    if result != 0 || size == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0_u16; (size as usize).div_ceil(2)];
    let result = unsafe {
        RegGetValueW(
            root as *mut c_void,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_MULTI_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 {
        return Vec::new();
    }
    buffer
        .split(|unit| *unit == 0)
        .filter(|chunk| !chunk.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

pub(crate) fn read_dword(root: usize, subkey: &str, value: &str) -> Option<u32> {
    let subkey = wide(subkey);
    let value = wide(value);
    let mut data = 0_u32;
    let mut size = 4_u32;
    let result = unsafe {
        RegGetValueW(
            root as *mut c_void,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    (result == 0).then_some(data)
}

/// Last write time of the registry key holding `value`, in UNIX milliseconds.
pub(crate) fn dword_last_write_unix_ms(root: usize, subkey: &str, value: &str) -> Option<u64> {
    read_dword(root, subkey, value)?;
    let subkey = wide(subkey);
    let mut key = 0_isize;
    let status = unsafe { RegOpenKeyExW(root as isize, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 || key == 0 {
        return None;
    }
    let mut last_write = FileTime::default();
    let status = unsafe {
        RegQueryInfoKeyW(
            key,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut last_write,
        )
    };
    unsafe { RegCloseKey(key) };
    if status != 0 {
        return None;
    }
    let filetime = ((last_write.high as u64) << 32) | last_write.low as u64;
    if filetime == 0 {
        return None;
    }
    (filetime / 10_000).checked_sub(11_644_473_600_000)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
