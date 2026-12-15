use std::ffi::c_void;
use std::ptr;

use super::registry_acl_win32::{
    DACL_SECURITY_INFORMATION, ERROR_ACCESS_DENIED, ERROR_PRIVILEGE_NOT_HELD, ExplicitAccessW,
    GetSecurityDescriptorControl, GetSecurityInfo, KEY_ALL_ACCESS, KEY_WOW64_64KEY, LocalFree,
    NO_INHERITANCE, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, READ_CONTROL,
    RegCloseKey, RegOpenKeyExW, SE_DACL_PROTECTED, SE_REGISTRY_KEY, SET_ACCESS, SetEntriesInAclW,
    SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TrusteeW,
    UNPROTECTED_DACL_SECURITY_INFORMATION, WRITE_DAC, WRITE_OWNER, administrators_sid,
    enable_security_privileges, is_trusted_installer_sid,
};

/// RAII guard that restores a registry key's original DACL and owner on
/// [`AclGuard::restore_now`] or drop, keeping security descriptors on
/// `SYSTEM`-owned keys unchanged after writes.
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

impl AclGuard {
    /// Restores the original DACL and owner immediately and reports any Win32
    /// error code so callers can audit restoration failures instead of losing
    /// them silently in `Drop`.
    pub(crate) fn restore_now(&mut self) -> Result<(), i32> {
        if !self.dacl_changed && !self.owner_changed {
            return Ok(());
        }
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
        if status != 0 || key == 0 {
            return Err(if status != 0 {
                status
            } else {
                ERROR_ACCESS_DENIED
            });
        }
        let mut first_err: Option<i32> = None;
        if self.dacl_changed {
            let dacl_flags = dacl_security_flags(self.dacl_protected, true);
            let s = unsafe {
                SetSecurityInfo(
                    key as *mut c_void,
                    SE_REGISTRY_KEY,
                    dacl_flags,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    self.original_dacl,
                    ptr::null_mut(),
                )
            };
            if s == 0 {
                self.dacl_changed = false;
            } else {
                first_err.get_or_insert(s as i32);
            }
        }
        if self.owner_changed && !self.original_owner.is_null() {
            let s = unsafe {
                SetSecurityInfo(
                    key as *mut c_void,
                    SE_REGISTRY_KEY,
                    OWNER_SECURITY_INFORMATION,
                    self.original_owner,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            if s == 0 {
                self.owner_changed = false;
            } else {
                first_err.get_or_insert(s as i32);
            }
        }
        unsafe { RegCloseKey(key) };
        match first_err {
            Some(code) => Err(code),
            None => Ok(()),
        }
    }
}

impl Drop for AclGuard {
    fn drop(&mut self) {
        let _ = self.restore_now();
        if !self.original_sd.is_null() {
            unsafe { LocalFree(self.original_sd) };
            self.original_sd = ptr::null_mut();
        }
    }
}

/// Temporarily grants `BUILTIN\Administrators` write permission on a
/// `SYSTEM`-owned registry key and restores the original owner and DACL when
/// restored or dropped. Refuses `NT SERVICE\TrustedInstaller`-owned keys and
/// refuses taking ownership when `SeRestorePrivilege` cannot be enabled.
pub(crate) fn grant_admin_write_in(root: isize, sub_key: &str) -> Result<AclGuard, i32> {
    let (take_owner_ok, restore_ok) = enable_security_privileges();
    let mut sid = administrators_sid()?;
    let wide_path: Vec<u16> = sub_key.encode_utf16().chain(std::iter::once(0)).collect();
    let mut guard = snapshot_security(root, wide_path)?;
    if is_trusted_installer_sid(guard.original_owner) {
        return Err(ERROR_ACCESS_DENIED);
    }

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
        if !take_owner_ok || !restore_ok {
            return Err(ERROR_PRIVILEGE_NOT_HELD);
        }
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
            return Err(if owner_status != 0 {
                owner_status
            } else {
                ERROR_ACCESS_DENIED
            });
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
            return Err(if reopen_status != 0 {
                reopen_status
            } else {
                ERROR_ACCESS_DENIED
            });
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
        return Err(if status != 0 {
            status
        } else {
            ERROR_ACCESS_DENIED
        });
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
            ERROR_ACCESS_DENIED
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
            ERROR_ACCESS_DENIED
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

#[cfg(test)]
mod tests {
    use super::super::registry_acl_win32::{
        ExplicitAccessW, TokenPrivileges, TrusteeW, administrators_sid,
    };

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
