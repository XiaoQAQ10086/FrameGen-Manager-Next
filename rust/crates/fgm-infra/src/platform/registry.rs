use std::ffi::c_void;
use std::ptr;

pub(crate) const HKEY_CURRENT_USER: usize = 0x8000_0001;
pub(crate) const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;

const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
const RRF_RT_REG_MULTI_SZ: u32 = 0x0000_0020;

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
    let subkey = wide(subkey);
    let value = wide(value);
    let root = root as *mut c_void;
    let mut size = 0_u32;

    let result = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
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
            RRF_RT_REG_SZ,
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
