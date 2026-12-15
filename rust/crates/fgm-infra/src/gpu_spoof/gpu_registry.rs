use std::ffi::c_void;

pub(crate) type Hkey = isize;

pub(crate) const HKEY_LOCAL_MACHINE: Hkey = 0x8000_0002_u32 as isize;
const KEY_READ: u32 = 0x0002_0019 | 0x0100;
const KEY_WRITE: u32 = 0x0000_0002 | 0x0000_0001 | 0x0100;
const ERROR_ACCESS_DENIED: i32 = 5;
pub(crate) const REG_SZ: u32 = 1;
pub(crate) const REG_EXPAND_SZ: u32 = 2;
pub(crate) const REG_BINARY: u32 = 3;
const MAX_QUERY_LENGTH: u32 = 16 * 1024;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        key: Hkey,
        sub_key: *const u16,
        options: u32,
        desired: u32,
        result: *mut Hkey,
    ) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        value_name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        length: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: Hkey,
        value_name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        length: u32,
    ) -> i32;
    fn RegEnumKeyExW(
        key: Hkey,
        index: u32,
        name: *mut u16,
        name_length: *mut u32,
        reserved: *mut u32,
        class: *mut u16,
        class_length: *mut u32,
        last_write: *mut c_void,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WriteAudit {
    pub acl_used: bool,
    pub acl_restore_error: Option<i32>,
}

/// Closes the registry key handle before dropping the optional [`AclGuard`],
/// guaranteeing the write handle is closed before the key's ACL/owner reverts.
struct WritableKey {
    handle: Hkey,
    acl_guard: Option<super::registry_acl::AclGuard>,
}

impl WritableKey {
    fn close_and_audit(mut self) -> WriteAudit {
        if self.handle != 0 {
            unsafe { RegCloseKey(self.handle) };
            self.handle = 0;
        }
        let Some(mut guard) = self.acl_guard.take() else {
            return WriteAudit::default();
        };
        let acl_restore_error = guard.restore_now().err();
        WriteAudit {
            acl_used: true,
            acl_restore_error,
        }
    }
}

impl Drop for WritableKey {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { RegCloseKey(self.handle) };
            self.handle = 0;
        }
    }
}

pub(crate) fn is_admin() -> bool {
    crate::platform::is_elevated()
}

pub(crate) fn read_string(sub_key: &str, value_name: &str) -> Option<String> {
    read_string_in(HKEY_LOCAL_MACHINE, sub_key, value_name)
}

pub(crate) fn read_string_in(root: Hkey, sub_key: &str, value_name: &str) -> Option<String> {
    let key = open_in(root, sub_key, KEY_READ)?;
    let name = wide(value_name);
    let mut kind = 0_u32;
    let mut length = 0_u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut length,
        )
    };
    if status != 0 || length == 0 || length > MAX_QUERY_LENGTH {
        unsafe { RegCloseKey(key) };
        return None;
    }
    let mut buffer = vec![0_u8; length as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    unsafe { RegCloseKey(key) };
    if status != 0 {
        return None;
    }
    Some(utf16z(&buffer))
}

pub(crate) fn read_dword(sub_key: &str, value_name: &str) -> Option<u32> {
    let key = open_in(HKEY_LOCAL_MACHINE, sub_key, KEY_READ)?;
    let name = wide(value_name);
    let mut kind = 0_u32;
    let mut data = 0_u32;
    let mut length = 4_u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            (&mut data as *mut u32).cast(),
            &mut length,
        )
    };
    unsafe { RegCloseKey(key) };
    if status != 0 || length != 4 {
        return None;
    }
    Some(data)
}

pub(crate) fn write_string(sub_key: &str, value_name: &str, value: &str) -> Result<(), String> {
    write_string_in(HKEY_LOCAL_MACHINE, sub_key, value_name, value)
}

pub(crate) fn write_string_audited(
    sub_key: &str,
    value_name: &str,
    value: &str,
) -> Result<WriteAudit, String> {
    write_string_in_audited(HKEY_LOCAL_MACHINE, sub_key, value_name, value)
}

pub(crate) fn write_string_in(
    root: Hkey,
    sub_key: &str,
    value_name: &str,
    value: &str,
) -> Result<(), String> {
    write_string_in_audited(root, sub_key, value_name, value).map(|_| ())
}

fn write_string_in_audited(
    root: Hkey,
    sub_key: &str,
    value_name: &str,
    value: &str,
) -> Result<WriteAudit, String> {
    let key = open_for_write_in(root, sub_key)?;
    let name = wide(value_name);
    let kind = query_value_kind(key.handle, &name)
        .filter(|existing| is_supported_string_kind(*existing))
        .unwrap_or(REG_SZ);
    set_utf16z_value(key.handle, &name, kind, value)?;
    Ok(key.close_and_audit())
}

/// Restores only already-existing values whose current string equals
/// `expected_current`, preserving each value's registry type and avoiding ACL
/// changes when no value matches. Used exclusively to clean up auxiliary keys
/// written by legacy `v2.5.3`–`v2.6.7` builds during restore.
pub(crate) fn restore_matching_values(
    sub_key: &str,
    value_names: &[&str],
    expected_current: &str,
    replacement: &str,
) -> Result<(usize, WriteAudit), String> {
    restore_matching_values_in(
        HKEY_LOCAL_MACHINE,
        sub_key,
        value_names,
        expected_current,
        replacement,
    )
}

pub(crate) fn restore_matching_values_in(
    root: Hkey,
    sub_key: &str,
    value_names: &[&str],
    expected_current: &str,
    replacement: &str,
) -> Result<(usize, WriteAudit), String> {
    if expected_current.trim().is_empty() || replacement.trim().is_empty() {
        return Ok((0, WriteAudit::default()));
    }
    let Some(read_key) = open_in(root, sub_key, KEY_READ) else {
        return Ok((0, WriteAudit::default()));
    };
    let mut targets: Vec<(Vec<u16>, u32)> = Vec::new();
    for &value_name in value_names {
        let name = wide(value_name);
        if let Some((kind, current)) = read_typed_string_handle(read_key, &name)
            && is_supported_string_kind(kind)
            && current.eq_ignore_ascii_case(expected_current)
        {
            targets.push((name, kind));
        }
    }
    unsafe { RegCloseKey(read_key) };
    if targets.is_empty() {
        return Ok((0, WriteAudit::default()));
    }
    let key = open_for_write_in(root, sub_key)?;
    let mut written = 0_usize;
    for (name, kind) in targets {
        set_utf16z_value(key.handle, &name, kind, replacement)?;
        written += 1;
    }
    let audit = key.close_and_audit();
    Ok((written, audit))
}

#[cfg(test)]
pub(crate) fn write_existing_values_in(
    root: Hkey,
    sub_key: &str,
    entries: &[(&str, &str)],
) -> Result<usize, String> {
    let Some(read_key) = open_in(root, sub_key, KEY_READ) else {
        return Ok(0);
    };
    let mut targets: Vec<(Vec<u16>, u32, &str)> = Vec::new();
    for &(value_name, value) in entries {
        let name = wide(value_name);
        if let Some(kind) = query_value_kind(read_key, &name)
            && is_supported_string_kind(kind)
        {
            targets.push((name, kind, value));
        }
    }
    unsafe { RegCloseKey(read_key) };
    if targets.is_empty() {
        return Ok(0);
    }

    let key = open_for_write_in(root, sub_key)?;
    let mut written = 0_usize;
    for (name, kind, value) in targets {
        set_utf16z_value(key.handle, &name, kind, value)?;
        written += 1;
    }
    Ok(written)
}

fn is_supported_string_kind(kind: u32) -> bool {
    matches!(kind, REG_SZ | REG_EXPAND_SZ | REG_BINARY)
}

fn read_typed_string_handle(key: Hkey, name: &[u16]) -> Option<(u32, String)> {
    let mut kind = 0_u32;
    let mut length = 0_u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut length,
        )
    };
    if status != 0 || length == 0 || length > MAX_QUERY_LENGTH {
        return None;
    }
    let mut buffer = vec![0_u8; length as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    (status == 0).then(|| (kind, utf16z(&buffer)))
}

fn query_value_kind(key: Hkey, name: &[u16]) -> Option<u32> {
    let mut kind = 0_u32;
    let mut length = 0_u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut length,
        )
    };
    (status == 0).then_some(kind)
}

fn set_utf16z_value(key: Hkey, name: &[u16], kind: u32, value: &str) -> Result<(), String> {
    let encoded: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = encoded.len() * 2;
    let status = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            kind,
            encoded.as_ptr().cast(),
            bytes as u32,
        )
    };
    if status != 0 {
        return Err(format!("registry write failed with code {status}"));
    }
    Ok(())
}

fn open_for_write_in(root: Hkey, sub_key: &str) -> Result<WritableKey, String> {
    match open_with_status(root, sub_key, KEY_WRITE) {
        Ok(handle) => Ok(WritableKey {
            handle,
            acl_guard: None,
        }),
        Err(ERROR_ACCESS_DENIED) if is_admin() || root != HKEY_LOCAL_MACHINE => {
            let guard =
                super::registry_acl::grant_admin_write_in(root, sub_key).map_err(|err| {
                    format!("could not open the registry key for writing (code 5, acl {err})")
                })?;
            let handle = open_with_status(root, sub_key, KEY_WRITE).map_err(|code| {
                format!(
                    "could not open the registry key for writing after ACL update (code {code})"
                )
            })?;
            Ok(WritableKey {
                handle,
                acl_guard: Some(guard),
            })
        }
        Err(code) => Err(format!(
            "could not open the registry key for writing (code {code})"
        )),
    }
}

pub(crate) fn sub_keys(sub_key: &str) -> Vec<String> {
    let Some(key) = open_in(HKEY_LOCAL_MACHINE, sub_key, KEY_READ) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut index = 0_u32;
    loop {
        let mut buffer = [0_u16; 512];
        let mut length = buffer.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                buffer.as_mut_ptr(),
                &mut length,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        if let Ok(name) = String::from_utf16(&buffer[..length as usize]) {
            names.push(name);
        }
        index += 1;
    }
    unsafe { RegCloseKey(key) };
    names
}

pub(crate) fn display_name(value: &str) -> String {
    value
        .rsplit_once(';')
        .map_or_else(|| value.to_string(), |(_, name)| name.trim().to_string())
}

fn open_in(root: Hkey, sub_key: &str, access: u32) -> Option<Hkey> {
    open_with_status(root, sub_key, access).ok()
}

fn open_with_status(root: Hkey, sub_key: &str, access: u32) -> Result<Hkey, i32> {
    let path = wide(sub_key);
    let mut key: Hkey = 0;
    let status = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, access, &mut key) };
    if status == 0 && key != 0 {
        Ok(key)
    } else {
        Err(if status != 0 { status } else { 5 })
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16z(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}
