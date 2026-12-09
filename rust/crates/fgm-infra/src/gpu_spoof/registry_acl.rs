use std::ffi::c_void;
use std::ptr;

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
const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
const UNPROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x2000_0000;
const SE_DACL_PROTECTED: u16 = 0x1000;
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
    fn GetSecurityDescriptorControl(
        security_descriptor: *const c_void,
        control: *mut u16,
        revision: *mut u32,
    ) -> i32;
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

/// RAII guard that restores a registry key's original DACL and owner on drop,
/// keeping security descriptors on `SYSTEM`-owned keys unchanged after writes.
pub(crate) struct AclGuard {
    root: isize,
    wide_path: Vec<u16>,
    original_sd: *mut c_void,
    original_owner: *mut c_void,
    original_dacl: *mut c_void,
    dacl_protected: bool,
    owner_changed: bool,
    dacl_changed: bool,
}

impl Drop for AclGuard {
    fn drop(&mut self) {
        if self.dacl_changed || self.owner_changed {
            let mut access = KEY_WOW64_64KEY;
            if self.dacl_changed {
                access |= WRITE_DAC;
            }
            if self.owner_changed {
                access |= WRITE_OWNER;
            }
            let mut key = 0_isize;
            let status =
                unsafe { RegOpenKeyExW(self.root, self.wide_path.as_ptr(), 0, access, &mut key) };
            if status == 0 && key != 0 {
                // Restore DACL first while our handle holds WRITE_DAC and
                // WRITE_OWNER, then hand ownership back to the original owner.
                if self.dacl_changed {
                    let dacl_flags = dacl_security_flags(self.dacl_protected, true);
                    unsafe {
                        SetSecurityInfo(
                            key as *mut c_void,
                            SE_REGISTRY_KEY,
                            dacl_flags,
                            ptr::null_mut(),
                            ptr::null_mut(),
                            self.original_dacl,
                            ptr::null_mut(),
                        );
                    }
                }
                if self.owner_changed && !self.original_owner.is_null() {
                    unsafe {
                        SetSecurityInfo(
                            key as *mut c_void,
                            SE_REGISTRY_KEY,
                            OWNER_SECURITY_INFORMATION,
                            self.original_owner,
                            ptr::null_mut(),
                            ptr::null_mut(),
                            ptr::null_mut(),
                        );
                    }
                }
                unsafe { RegCloseKey(key) };
            }
        }
        if !self.original_sd.is_null() {
            unsafe { LocalFree(self.original_sd) };
            self.original_sd = ptr::null_mut();
        }
    }
}

/// Temporarily grants `BUILTIN\Administrators` write permission on a
/// `SYSTEM`-owned registry key and restores the original owner and DACL
/// when the returned [`AclGuard`] is dropped.
pub(crate) fn grant_admin_write_in(root: isize, sub_key: &str) -> Result<AclGuard, i32> {
    enable_security_privileges();
    let mut sid = administrators_sid()?;
    let wide_path: Vec<u16> = sub_key.encode_utf16().chain(std::iter::once(0)).collect();
    let mut guard = snapshot_security(root, wide_path)?;

    // Take ownership only if Administrators cannot already modify the DACL.
    let mut dac_key = 0_isize;
    let dac_status = unsafe {
        RegOpenKeyExW(
            root,
            guard.wide_path.as_ptr(),
            0,
            READ_CONTROL | WRITE_DAC | KEY_WOW64_64KEY,
            &mut dac_key,
        )
    };
    if dac_status != 0 || dac_key == 0 {
        let mut owner_key = 0_isize;
        let owner_status = unsafe {
            RegOpenKeyExW(
                root,
                guard.wide_path.as_ptr(),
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
        guard.owner_changed = true;
        let reopen_status = unsafe {
            RegOpenKeyExW(
                root,
                guard.wide_path.as_ptr(),
                0,
                READ_CONTROL | WRITE_DAC | KEY_WOW64_64KEY,
                &mut dac_key,
            )
        };
        if reopen_status != 0 || dac_key == 0 {
            return Err(if reopen_status != 0 { reopen_status } else { 5 });
        }
    }

    let result = add_admin_ace(
        dac_key as *mut c_void,
        guard.original_dacl,
        guard.dacl_protected,
        &mut sid,
    );
    unsafe { RegCloseKey(dac_key) };
    result?;
    guard.dacl_changed = true;
    Ok(guard)
}

fn snapshot_security(root: isize, wide_path: Vec<u16>) -> Result<AclGuard, i32> {
    let mut read_key = 0_isize;
    let status = unsafe {
        RegOpenKeyExW(
            root,
            wide_path.as_ptr(),
            0,
            READ_CONTROL | KEY_WOW64_64KEY,
            &mut read_key,
        )
    };
    if status != 0 || read_key == 0 {
        return Err(if status != 0 { status } else { 5 });
    }
    let mut original_owner: *mut c_void = ptr::null_mut();
    let mut original_dacl: *mut c_void = ptr::null_mut();
    let mut original_sd: *mut c_void = ptr::null_mut();
    let info_status = unsafe {
        GetSecurityInfo(
            read_key as *mut c_void,
            SE_REGISTRY_KEY,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut original_owner,
            ptr::null_mut(),
            &mut original_dacl,
            ptr::null_mut(),
            &mut original_sd,
        )
    };
    unsafe { RegCloseKey(read_key) };
    if info_status != 0 || original_sd.is_null() {
        if !original_sd.is_null() {
            unsafe { LocalFree(original_sd) };
        }
        return Err(if info_status != 0 {
            info_status as i32
        } else {
            5
        });
    }
    let mut control = 0_u16;
    let mut revision = 0_u32;
    let dacl_protected = unsafe {
        GetSecurityDescriptorControl(original_sd, &mut control, &mut revision) != 0
            && (control & SE_DACL_PROTECTED) != 0
    };
    Ok(AclGuard {
        root,
        wide_path,
        original_sd,
        original_owner,
        original_dacl,
        dacl_protected,
        owner_changed: false,
        dacl_changed: false,
    })
}

fn add_admin_ace(
    key_handle: *mut c_void,
    old_dacl: *mut c_void,
    dacl_protected: bool,
    sid: &mut [u8],
) -> Result<(), i32> {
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
        return Err(if acl_status != 0 {
            acl_status as i32
        } else {
            5
        });
    }

    let dacl_flags = dacl_security_flags(dacl_protected, false);
    let set_status = unsafe {
        SetSecurityInfo(
            key_handle,
            SE_REGISTRY_KEY,
            dacl_flags,
            ptr::null_mut(),
            ptr::null_mut(),
            new_dacl,
            ptr::null_mut(),
        )
    };
    unsafe { LocalFree(new_dacl) };
    if set_status != 0 {
        return Err(set_status as i32);
    }
    Ok(())
}

fn dacl_security_flags(dacl_protected: bool, restoring: bool) -> u32 {
    if dacl_protected {
        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION
    } else if restoring {
        DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION
    } else {
        DACL_SECURITY_INFORMATION
    }
}

fn enable_security_privileges() {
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
    // SeTakeOwnershipPrivilege lets us take ownership when DACL blocks WRITE_DAC;
    // SeRestorePrivilege lets AclGuard hand ownership back to NT AUTHORITY\SYSTEM.
    enable_privilege(token, "SeTakeOwnershipPrivilege");
    enable_privilege(token, "SeRestorePrivilege");
    unsafe { CloseHandle(token) };
}

fn enable_privilege(token: *mut c_void, privilege_name: &str) {
    let name: Vec<u16> = privilege_name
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
