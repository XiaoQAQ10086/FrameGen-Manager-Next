use std::ffi::c_void;
use std::ptr;

pub(super) const KEY_WOW64_64KEY: u32 = 0x0100;
pub(super) const KEY_ALL_ACCESS: u32 = 0x000F_003F;
pub(super) const READ_CONTROL: u32 = 0x0002_0000;
pub(super) const WRITE_DAC: u32 = 0x0004_0000;
pub(super) const WRITE_OWNER: u32 = 0x0008_0000;
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
const TOKEN_QUERY: u32 = 0x0008;
const SE_PRIVILEGE_ENABLED: u32 = 0x0000_0002;
const WIN_BUILTIN_ADMINISTRATORS_SID: u32 = 26;
pub(super) const SE_REGISTRY_KEY: u32 = 4;
pub(super) const OWNER_SECURITY_INFORMATION: u32 = 0x0000_0001;
pub(super) const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
pub(super) const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
pub(super) const UNPROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x2000_0000;
pub(super) const SE_DACL_PROTECTED: u16 = 0x1000;
pub(super) const SET_ACCESS: u32 = 2;
pub(super) const NO_INHERITANCE: u32 = 0;
pub(super) const TRUSTEE_IS_SID: u32 = 0;
pub(super) const TRUSTEE_IS_WELL_KNOWN_GROUP: u32 = 5;
pub(super) const ERROR_ACCESS_DENIED: i32 = 5;
pub(super) const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;
const TRUSTED_INSTALLER_SID: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

#[repr(C)]
#[derive(Default)]
pub(super) struct Luid {
    low_part: u32,
    high_part: i32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct LuidAndAttributes {
    luid: Luid,
    attributes: u32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct TokenPrivileges {
    privilege_count: u32,
    privileges: [LuidAndAttributes; 1],
}

#[repr(C)]
pub(super) struct TrusteeW {
    pub(super) multiple_trustee: *mut c_void,
    pub(super) multiple_trustee_operation: u32,
    pub(super) trustee_form: u32,
    pub(super) trustee_type: u32,
    pub(super) ptstr_name: *mut c_void,
}

#[repr(C)]
pub(super) struct ExplicitAccessW {
    pub(super) grf_access_permissions: u32,
    pub(super) grf_access_mode: u32,
    pub(super) grf_inheritance: u32,
    pub(super) trustee: TrusteeW,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    pub(super) fn LocalFree(mem: *mut c_void) -> *mut c_void;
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
    pub(super) fn RegOpenKeyExW(
        key: isize,
        sub_key: *const u16,
        options: u32,
        desired: u32,
        result: *mut isize,
    ) -> i32;
    pub(super) fn RegCloseKey(key: isize) -> i32;
    pub(super) fn GetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        sid_owner: *mut *mut c_void,
        sid_group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        security_descriptor: *mut *mut c_void,
    ) -> u32;
    pub(super) fn GetSecurityDescriptorControl(
        security_descriptor: *const c_void,
        control: *mut u16,
        revision: *mut u32,
    ) -> i32;
    pub(super) fn SetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        sid_owner: *mut c_void,
        sid_group: *mut c_void,
        dacl: *mut c_void,
        sacl: *mut c_void,
    ) -> u32;
    pub(super) fn SetEntriesInAclW(
        count_of_explicit_entries: u32,
        list_of_explicit_entries: *const ExplicitAccessW,
        old_acl: *mut c_void,
        new_acl: *mut *mut c_void,
    ) -> u32;
    fn ConvertSidToStringSidW(sid: *const c_void, string_sid: *mut *mut u16) -> i32;
}

pub(super) fn enable_security_privileges() -> (bool, bool) {
    let mut token: *mut c_void = ptr::null_mut();
    let ok = unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    };
    if ok == 0 || token.is_null() {
        return (false, false);
    }
    let take_ok = enable_privilege(token, "SeTakeOwnershipPrivilege");
    let restore_ok = enable_privilege(token, "SeRestorePrivilege");
    unsafe { CloseHandle(token) };
    (take_ok, restore_ok)
}

fn enable_privilege(token: *mut c_void, privilege_name: &str) -> bool {
    let name: Vec<u16> = privilege_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut tp = TokenPrivileges::default();
    let found =
        unsafe { LookupPrivilegeValueW(ptr::null(), name.as_ptr(), &mut tp.privileges[0].luid) };
    if found == 0 {
        return false;
    }
    tp.privilege_count = 1;
    tp.privileges[0].attributes = SE_PRIVILEGE_ENABLED;
    let ok = unsafe { AdjustTokenPrivileges(token, 0, &tp, 0, ptr::null_mut(), ptr::null_mut()) };
    ok != 0 && unsafe { GetLastError() } == 0
}

pub(super) fn is_trusted_installer_sid(sid: *const c_void) -> bool {
    if sid.is_null() {
        return false;
    }
    let mut raw: *mut u16 = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut raw) } == 0 || raw.is_null() {
        return false;
    }
    let mut len = 0_usize;
    while unsafe { *raw.add(len) } != 0 {
        len += 1;
    }
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(raw, len) });
    unsafe { LocalFree(raw.cast()) };
    text.eq_ignore_ascii_case(TRUSTED_INSTALLER_SID)
}

pub(super) fn administrators_sid() -> Result<Vec<u8>, i32> {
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
        return Err(ERROR_ACCESS_DENIED);
    }
    buffer.truncate(size as usize);
    Ok(buffer)
}
