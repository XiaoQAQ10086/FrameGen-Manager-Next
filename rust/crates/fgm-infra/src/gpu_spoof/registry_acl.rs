use std::ffi::c_void;
use std::ptr;

const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as isize;
const KEY_WOW64_64KEY: u32 = 0x0100;
const KEY_ALL_ACCESS: u32 = 0x000F_003F;
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
const TOKEN_QUERY: u32 = 0x0008;
const SE_PRIVILEGE_ENABLED: u32 = 0x0000_0002;
const WIN_BUILTIN_ADMINISTRATORS_SID: u32 = 26;
const SE_REGISTRY_KEY: u32 = 4;
const OWNER_SECURITY_INFORMATION: u32 = 0x0000_0001;
const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
const SET_ACCESS: u32 = 2;
const NO_INHERITANCE: u32 = 0;
const TRUSTEE_IS_SID: u32 = 0;
const TRUSTEE_IS_WELL_KNOWN_GROUP: u32 = 5;

#[repr(C)]
#[derive(Default)]
struct Luid {
    low_part: u32,
    high_part: i32,
}

#[repr(C)]
#[derive(Default)]
struct LuidAndAttributes {
    luid: Luid,
    attributes: u32,
}

#[repr(C)]
#[derive(Default)]
struct TokenPrivileges {
    privilege_count: u32,
    privileges: [LuidAndAttributes; 1],
}

#[repr(C)]
struct TrusteeW {
    multiple_trustee: *mut c_void,
    multiple_trustee_operation: u32,
    trustee_form: u32,
    trustee_type: u32,
    ptstr_name: *mut c_void,
}

#[repr(C)]
struct ExplicitAccessW {
    grf_access_permissions: u32,
    grf_access_mode: u32,
    grf_inheritance: u32,
    trustee: TrusteeW,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
    fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut Luid) -> i32;
    fn AdjustTokenPrivileges(
        token: *mut c_void,
        disable_all: i32,
        new_state: *const TokenPrivileges,
        buffer_length: u32,
        previous_state: *mut c_void,
        return_length: *mut u32,
    ) -> i32;
    fn CreateWellKnownSid(
        well_known_sid_type: u32,
        domain_sid: *const c_void,
        sid: *mut u8,
        cb_sid: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        key: isize,
        sub_key: *const u16,
        options: u32,
        desired: u32,
        result: *mut isize,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
    fn GetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        sid_owner: *mut *mut c_void,
        sid_group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        security_descriptor: *mut *mut c_void,
    ) -> u32;
    fn SetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        sid_owner: *mut c_void,
        sid_group: *mut c_void,
        dacl: *mut c_void,
        sacl: *mut c_void,
    ) -> u32;
    fn SetEntriesInAclW(
        count_of_explicit_entries: u32,
        list_of_explicit_entries: *const ExplicitAccessW,
        old_acl: *mut c_void,
        new_acl: *mut *mut c_void,
    ) -> u32;
}

/// Grants `BUILTIN\Administrators` write permission on a `SYSTEM`-owned
/// registry key (such as `Enum\PCI\<vendor>\<instance>`) while already running
/// with administrator rights.
pub(crate) fn grant_admin_write(sub_key: &str) -> Result<(), i32> {
    enable_take_ownership();
    let mut sid = administrators_sid()?;
    let wide_path: Vec<u16> = sub_key.encode_utf16().chain(std::iter::once(0)).collect();

    // First take ownership if Administrators cannot already modify the DACL.
    let mut dac_key = 0_isize;
    let dac_status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide_path.as_ptr(),
            0,
            READ_CONTROL | WRITE_DAC | KEY_WOW64_64KEY,
            &mut dac_key,
        )
    };
    if dac_status != 0 || dac_key == 0 {
        let mut owner_key = 0_isize;
        let owner_status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                wide_path.as_ptr(),
                0,
                WRITE_OWNER | KEY_WOW64_64KEY,
                &mut owner_key,
            )
        };
        if owner_status != 0 || owner_key == 0 {
            return Err(if owner_status != 0 { owner_status } else { 5 });
        }
        let set_owner_status = unsafe {
            SetSecurityInfo(
                owner_key as *mut c_void,
                SE_REGISTRY_KEY,
                OWNER_SECURITY_INFORMATION,
                sid.as_mut_ptr().cast(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        unsafe { RegCloseKey(owner_key) };
        if set_owner_status != 0 {
            return Err(set_owner_status as i32);
        }
        let reopen_status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                wide_path.as_ptr(),
                0,
                READ_CONTROL | WRITE_DAC | KEY_WOW64_64KEY,
                &mut dac_key,
            )
        };
        if reopen_status != 0 || dac_key == 0 {
            return Err(if reopen_status != 0 { reopen_status } else { 5 });
        }
    }

    let result = add_admin_ace(dac_key as *mut c_void, &mut sid);
    unsafe { RegCloseKey(dac_key) };
    result
}

fn add_admin_ace(key_handle: *mut c_void, sid: &mut [u8]) -> Result<(), i32> {
    let mut old_dacl: *mut c_void = ptr::null_mut();
    let mut sd: *mut c_void = ptr::null_mut();
    let get_status = unsafe {
        GetSecurityInfo(
            key_handle,
            SE_REGISTRY_KEY,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut old_dacl,
            ptr::null_mut(),
            &mut sd,
        )
    };
    if get_status != 0 {
        return Err(get_status as i32);
    }

    let ea = ExplicitAccessW {
        grf_access_permissions: KEY_ALL_ACCESS,
        grf_access_mode: SET_ACCESS,
        grf_inheritance: NO_INHERITANCE,
        trustee: TrusteeW {
            multiple_trustee: ptr::null_mut(),
            multiple_trustee_operation: 0,
            trustee_form: TRUSTEE_IS_SID,
            trustee_type: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstr_name: sid.as_mut_ptr().cast(),
        },
    };
    let mut new_dacl: *mut c_void = ptr::null_mut();
    let acl_status = unsafe { SetEntriesInAclW(1, &ea, old_dacl, &mut new_dacl) };
    if acl_status != 0 || new_dacl.is_null() {
        if !sd.is_null() {
            unsafe { LocalFree(sd) };
        }
        return Err(if acl_status != 0 {
            acl_status as i32
        } else {
            5
        });
    }

    let set_status = unsafe {
        SetSecurityInfo(
            key_handle,
            SE_REGISTRY_KEY,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            new_dacl,
            ptr::null_mut(),
        )
    };
    unsafe {
        LocalFree(new_dacl);
        if !sd.is_null() {
            LocalFree(sd);
        }
    }
    if set_status != 0 {
        return Err(set_status as i32);
    }
    Ok(())
}

fn enable_take_ownership() {
    let mut token: *mut c_void = ptr::null_mut();
    let ok = unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    };
    if ok == 0 || token.is_null() {
        return;
    }
    let name: Vec<u16> = "SeTakeOwnershipPrivilege"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut tp = TokenPrivileges::default();
    let found =
        unsafe { LookupPrivilegeValueW(ptr::null(), name.as_ptr(), &mut tp.privileges[0].luid) };
    if found != 0 {
        tp.privilege_count = 1;
        tp.privileges[0].attributes = SE_PRIVILEGE_ENABLED;
        unsafe {
            AdjustTokenPrivileges(token, 0, &tp, 0, ptr::null_mut(), ptr::null_mut());
        }
    }
    unsafe { CloseHandle(token) };
}

fn administrators_sid() -> Result<Vec<u8>, i32> {
    let mut size = 68_u32;
    let mut buffer = vec![0_u8; size as usize];
    let ok = unsafe {
        CreateWellKnownSid(
            WIN_BUILTIN_ADMINISTRATORS_SID,
            ptr::null(),
            buffer.as_mut_ptr(),
            &mut size,
        )
    };
    if ok == 0 {
        return Err(5);
    }
    buffer.truncate(size as usize);
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::{ExplicitAccessW, TokenPrivileges, TrusteeW, administrators_sid};

    #[test]
    fn win32_security_structs_match_abi_and_admin_sid_builds() {
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<TrusteeW>(), 32);
            assert_eq!(std::mem::size_of::<ExplicitAccessW>(), 48);
        }
        assert_eq!(std::mem::size_of::<TokenPrivileges>(), 16);
        assert!(!administrators_sid().unwrap().is_empty());
    }
}
