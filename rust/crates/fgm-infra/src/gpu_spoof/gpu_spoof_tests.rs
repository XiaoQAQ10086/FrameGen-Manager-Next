use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::gpu_registry::{
    Hkey, REG_BINARY, REG_EXPAND_SZ, REG_SZ, is_admin, read_string_in, restore_matching_values_in,
    write_existing_values_in, write_string_in,
};
use super::registry_acl::grant_admin_write_in;

const HKEY_CURRENT_USER: Hkey = 0x8000_0001_u32 as isize;
const KEY_READ: u32 = 0x0002_0019 | 0x0100;
const KEY_WRITE: u32 = 0x0000_0002 | 0x0000_0001 | 0x0100;
const KEY_ALL_ACCESS: u32 = 0x000F_003F | 0x0100;
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const KEY_WOW64_64KEY: u32 = 0x0100;
const ERROR_ACCESS_DENIED: i32 = 5;
const REG_DWORD: u32 = 4;
const SE_REGISTRY_KEY: u32 = 4;
const OWNER_SECURITY_INFORMATION: u32 = 0x0000_0001;
const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
const UNPROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x2000_0000;
const SDDL_REVISION_1: u32 = 1;
const WIN_WORLD_SID: u32 = 1;
const WIN_LOCAL_SYSTEM_SID: u32 = 22;
const WRITE_OWNER: u32 = 0x0008_0000;
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
const TOKEN_QUERY: u32 = 0x0008;
const SE_PRIVILEGE_ENABLED: u32 = 0x0000_0002;
const SET_ACCESS: u32 = 2;
const NO_INHERITANCE: u32 = 0;
const TRUSTEE_IS_SID: u32 = 0;
const TRUSTEE_IS_WELL_KNOWN_GROUP: u32 = 5;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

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
    fn RegCreateKeyExW(
        key: Hkey,
        sub_key: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        desired: u32,
        security: *const c_void,
        result: *mut Hkey,
        disposition: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        key: Hkey,
        sub_key: *const u16,
        options: u32,
        desired: u32,
        result: *mut Hkey,
    ) -> i32;
    fn RegDeleteKeyExW(key: Hkey, sub_key: *const u16, sam_desired: u32, reserved: u32) -> i32;
    fn RegSetValueExW(
        key: Hkey,
        value_name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        length: u32,
    ) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        value_name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        length: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
    fn CreateWellKnownSid(
        well_known_sid_type: u32,
        domain_sid: *const c_void,
        sid: *mut u8,
        cb_sid: *mut u32,
    ) -> i32;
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
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
        security_descriptor: *const c_void,
        requested_string_sd_revision: u32,
        security_information: u32,
        string_security_descriptor: *mut *mut u16,
        string_security_descriptor_len: *mut u32,
    ) -> i32;
}

struct TempHkcuKey {
    sub_key: String,
}

impl TempHkcuKey {
    fn create(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let sub_key = format!(r"Software\FrameGenManagerNext-Test-{label}-{pid}-{nanos}-{seq}");
        let wide_path = wide(&sub_key);
        let mut handle: Hkey = 0;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                ptr::null(),
                0,
                KEY_ALL_ACCESS,
                ptr::null(),
                &mut handle,
                ptr::null_mut(),
            )
        };
        assert_eq!(status, 0, "failed to create HKCU test key {sub_key}");
        unsafe { RegCloseKey(handle) };
        Self { sub_key }
    }

    fn set_raw(&self, name: &str, kind: u32, bytes: &[u8]) {
        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                KEY_WRITE,
                &mut handle,
            )
        };
        assert_eq!(status, 0);
        let wide_name = wide(name);
        let write_status = unsafe {
            RegSetValueExW(
                handle,
                wide_name.as_ptr(),
                0,
                kind,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        };
        unsafe { RegCloseKey(handle) };
        assert_eq!(write_status, 0);
    }

    fn query_raw(&self, name: &str) -> Option<(u32, Vec<u8>)> {
        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                KEY_READ,
                &mut handle,
            )
        };
        assert_eq!(status, 0);
        let wide_name = wide(name);
        let mut kind = 0_u32;
        let mut len = 0_u32;
        let q1 = unsafe {
            RegQueryValueExW(
                handle,
                wide_name.as_ptr(),
                ptr::null_mut(),
                &mut kind,
                ptr::null_mut(),
                &mut len,
            )
        };
        if q1 != 0 {
            unsafe { RegCloseKey(handle) };
            return None;
        }
        let mut buf = vec![0_u8; len as usize];
        let q2 = unsafe {
            RegQueryValueExW(
                handle,
                wide_name.as_ptr(),
                ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        unsafe { RegCloseKey(handle) };
        (q2 == 0).then_some((kind, buf))
    }

    fn sddl(&self) -> String {
        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                READ_CONTROL | KEY_WOW64_64KEY,
                &mut handle,
            )
        };
        assert_eq!(status, 0);
        let mut sd: *mut c_void = ptr::null_mut();
        let sec_info = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let info = unsafe {
            GetSecurityInfo(
                handle as *mut c_void,
                SE_REGISTRY_KEY,
                sec_info,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut sd,
            )
        };
        unsafe { RegCloseKey(handle) };
        assert_eq!(info, 0);
        let mut sddl_ptr: *mut u16 = ptr::null_mut();
        let mut sddl_len = 0_u32;
        let ok = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                SDDL_REVISION_1,
                sec_info,
                &mut sddl_ptr,
                &mut sddl_len,
            )
        };
        assert_ne!(ok, 0);
        let text = unsafe {
            let slice = std::slice::from_raw_parts(sddl_ptr, sddl_len as usize);
            String::from_utf16_lossy(slice)
                .trim_end_matches('\0')
                .to_string()
        };
        unsafe {
            LocalFree(sddl_ptr.cast());
            LocalFree(sd);
        }
        text
    }

    fn set_protected_readonly_dacl(&self) {
        let mut world_sid = vec![0_u8; 68];
        let mut size = world_sid.len() as u32;
        let ok = unsafe {
            CreateWellKnownSid(
                WIN_WORLD_SID,
                ptr::null(),
                world_sid.as_mut_ptr(),
                &mut size,
            )
        };
        assert_ne!(ok, 0);
        world_sid.truncate(size as usize);

        let ea = ExplicitAccessW {
            grf_access_permissions: KEY_READ,
            grf_access_mode: SET_ACCESS,
            grf_inheritance: NO_INHERITANCE,
            trustee: TrusteeW {
                multiple_trustee: ptr::null_mut(),
                multiple_trustee_operation: 0,
                trustee_form: TRUSTEE_IS_SID,
                trustee_type: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstr_name: world_sid.as_mut_ptr().cast(),
            },
        };
        let mut new_dacl: *mut c_void = ptr::null_mut();
        let acl_status = unsafe { SetEntriesInAclW(1, &ea, ptr::null_mut(), &mut new_dacl) };
        assert_eq!(acl_status, 0);

        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let open_status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                WRITE_DAC | KEY_WOW64_64KEY,
                &mut handle,
            )
        };
        assert_eq!(open_status, 0);
        let set_status = unsafe {
            SetSecurityInfo(
                handle as *mut c_void,
                SE_REGISTRY_KEY,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                new_dacl,
                ptr::null_mut(),
            )
        };
        unsafe {
            LocalFree(new_dacl);
            RegCloseKey(handle);
        }
        assert_eq!(set_status, 0);
    }

    fn set_system_owner(&self) {
        enable_test_privilege("SeRestorePrivilege");
        let mut system_sid = vec![0_u8; 68];
        let mut size = system_sid.len() as u32;
        let ok = unsafe {
            CreateWellKnownSid(
                WIN_LOCAL_SYSTEM_SID,
                ptr::null(),
                system_sid.as_mut_ptr(),
                &mut size,
            )
        };
        assert_ne!(ok, 0);
        system_sid.truncate(size as usize);

        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let open_status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                WRITE_OWNER | KEY_WOW64_64KEY,
                &mut handle,
            )
        };
        assert_eq!(open_status, 0);
        let set_status = unsafe {
            SetSecurityInfo(
                handle as *mut c_void,
                SE_REGISTRY_KEY,
                OWNER_SECURITY_INFORMATION,
                system_sid.as_mut_ptr().cast(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        unsafe { RegCloseKey(handle) };
        assert_eq!(set_status, 0);
    }

    fn open_write_status(&self) -> i32 {
        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                KEY_WRITE,
                &mut handle,
            )
        };
        if status == 0 && handle != 0 {
            unsafe { RegCloseKey(handle) };
        }
        status
    }
}

impl Drop for TempHkcuKey {
    fn drop(&mut self) {
        // Ensure we have permission to delete even if the test assigned
        // NT AUTHORITY\SYSTEM ownership and a protected read-only DACL.
        let _guard = grant_admin_write_in(HKEY_CURRENT_USER, &self.sub_key).ok();
        let wide_path = wide(&self.sub_key);
        let mut handle: Hkey = 0;
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide_path.as_ptr(),
                0,
                WRITE_DAC | KEY_WOW64_64KEY,
                &mut handle,
            )
        };
        if status == 0 && handle != 0 {
            unsafe {
                SetSecurityInfo(
                    handle as *mut c_void,
                    SE_REGISTRY_KEY,
                    DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
                RegCloseKey(handle);
            }
        }
        unsafe {
            RegDeleteKeyExW(HKEY_CURRENT_USER, wide_path.as_ptr(), KEY_WOW64_64KEY, 0);
        }
    }
}

fn enable_test_privilege(name: &str) {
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
    let wide_name = wide(name);
    let mut tp = TokenPrivileges::default();
    if unsafe { LookupPrivilegeValueW(ptr::null(), wide_name.as_ptr(), &mut tp.privileges[0].luid) }
        != 0
    {
        tp.privilege_count = 1;
        tp.privileges[0].attributes = SE_PRIVILEGE_ENABLED;
        unsafe {
            AdjustTokenPrivileges(token, 0, &tp, 0, ptr::null_mut(), ptr::null_mut());
        }
    }
    unsafe { CloseHandle(token) };
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16z_bytes(value: &str) -> Vec<u8> {
    value
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[test]
fn write_existing_values_preserves_value_types_and_skips_missing_or_dword() {
    let key = TempHkcuKey::create("types");
    key.set_raw("DriverDesc", REG_SZ, &utf16z_bytes("RTX 3070"));
    key.set_raw(
        "HardwareInformation.AdapterString",
        REG_BINARY,
        &utf16z_bytes("RTX 3070"),
    );
    key.set_raw(
        "HardwareInformation.ChipType",
        REG_EXPAND_SZ,
        &utf16z_bytes("RTX 3070"),
    );
    key.set_raw(
        "HardwareInformation.MemorySize",
        REG_DWORD,
        &0x1234_5678_u32.to_le_bytes(),
    );

    let target = "NVIDIA GeForce RTX 5090";
    let written = write_existing_values_in(
        HKEY_CURRENT_USER,
        &key.sub_key,
        &[
            ("DriverDesc", target),
            ("HardwareInformation.AdapterString", target),
            ("HardwareInformation.ChipType", target),
            ("HardwareInformation.MemorySize", target),
            ("MissingValue", target),
        ],
    )
    .unwrap();

    assert_eq!(written, 3);
    let expected_bytes = utf16z_bytes(target);
    assert_eq!(
        key.query_raw("DriverDesc"),
        Some((REG_SZ, expected_bytes.clone()))
    );
    assert_eq!(
        key.query_raw("HardwareInformation.AdapterString"),
        Some((REG_BINARY, expected_bytes.clone()))
    );
    assert_eq!(
        key.query_raw("HardwareInformation.ChipType"),
        Some((REG_EXPAND_SZ, expected_bytes))
    );
    assert_eq!(
        read_string_in(
            HKEY_CURRENT_USER,
            &key.sub_key,
            "HardwareInformation.AdapterString"
        )
        .as_deref(),
        Some(target)
    );
    assert_eq!(
        key.query_raw("HardwareInformation.MemorySize"),
        Some((REG_DWORD, 0x1234_5678_u32.to_le_bytes().to_vec()))
    );
    assert_eq!(key.query_raw("MissingValue"), None);
}

/// Strips the `AI` (`SE_DACL_AUTO_INHERITED`) flag that Windows `SetSecurityInfo`
/// unconditionally sets on a freshly created key while leaving owner, `P`
/// protection flag, and every ACE untouched.
fn normalize_sddl(sddl: &str) -> String {
    sddl.replace("D:PAI(", "D:P(").replace("D:AI(", "D:(")
}

#[test]
fn acl_guard_restores_unprotected_security_descriptor_on_drop() {
    let key = TempHkcuKey::create("acl-unprotected");
    let before = key.sddl();
    {
        let _guard = grant_admin_write_in(HKEY_CURRENT_USER, &key.sub_key).unwrap();
    }
    let after = key.sddl();
    assert_eq!(normalize_sddl(&after), normalize_sddl(&before));
}

#[test]
fn acl_guard_restores_protected_readonly_dacl_after_scoped_write() {
    let key = TempHkcuKey::create("acl-protected");
    key.set_raw("DeviceDesc", REG_SZ, &utf16z_bytes("RTX 3070"));
    key.set_protected_readonly_dacl();

    let before = key.sddl();
    assert!(
        before.contains("D:P"),
        "expected protected DACL, got {before}"
    );
    assert_eq!(key.open_write_status(), ERROR_ACCESS_DENIED);

    if is_admin() {
        write_string_in(
            HKEY_CURRENT_USER,
            &key.sub_key,
            "DeviceDesc",
            "NVIDIA GeForce RTX 5090",
        )
        .unwrap();
        assert_eq!(
            read_string_in(HKEY_CURRENT_USER, &key.sub_key, "DeviceDesc").as_deref(),
            Some("NVIDIA GeForce RTX 5090")
        );
    } else {
        let _guard = grant_admin_write_in(HKEY_CURRENT_USER, &key.sub_key).unwrap();
    }

    assert_eq!(key.sddl(), before);
    assert_eq!(key.open_write_status(), ERROR_ACCESS_DENIED);
}

#[test]
fn acl_guard_restores_system_owner_and_protected_dacl_after_scoped_write() {
    if !is_admin() {
        return;
    }
    let key = TempHkcuKey::create("acl-system-owner");
    key.set_raw("DeviceDesc", REG_SZ, &utf16z_bytes("RTX 3070"));
    key.set_protected_readonly_dacl();
    key.set_system_owner();

    let before = key.sddl();
    assert!(
        before.starts_with("O:SYD:P"),
        "expected SYSTEM-owned protected DACL, got {before}"
    );
    assert_eq!(key.open_write_status(), ERROR_ACCESS_DENIED);

    write_string_in(
        HKEY_CURRENT_USER,
        &key.sub_key,
        "DeviceDesc",
        "NVIDIA GeForce RTX 5060",
    )
    .unwrap();

    assert_eq!(
        read_string_in(HKEY_CURRENT_USER, &key.sub_key, "DeviceDesc").as_deref(),
        Some("NVIDIA GeForce RTX 5060")
    );
    assert_eq!(key.sddl(), before);
    assert_eq!(key.open_write_status(), ERROR_ACCESS_DENIED);
}

#[test]
fn restore_matching_values_only_restores_spoofed_entries_and_preserves_types() {
    let key = TempHkcuKey::create("restore-matching");
    let spoofed = "NVIDIA GeForce RTX 5090";
    let driver = "NVIDIA GeForce RTX 3070";
    let unrelated = "Intel(R) UHD Graphics";

    key.set_raw("DriverDesc", REG_SZ, &utf16z_bytes(spoofed));
    key.set_raw(
        "HardwareInformation.AdapterString",
        REG_BINARY,
        &utf16z_bytes(spoofed),
    );
    key.set_raw(
        "HardwareInformation.ChipType",
        REG_EXPAND_SZ,
        &utf16z_bytes(unrelated),
    );
    key.set_raw(
        "HardwareInformation.MemorySize",
        REG_DWORD,
        &0x1234_5678_u32.to_le_bytes(),
    );

    let (restored, audit) = restore_matching_values_in(
        HKEY_CURRENT_USER,
        &key.sub_key,
        &[
            "DriverDesc",
            "HardwareInformation.AdapterString",
            "HardwareInformation.ChipType",
            "HardwareInformation.MemorySize",
            "MissingValue",
        ],
        spoofed,
        driver,
    )
    .unwrap();

    assert_eq!(restored, 2);
    assert_eq!(audit.acl_restore_error, None);
    assert_eq!(
        key.query_raw("DriverDesc"),
        Some((REG_SZ, utf16z_bytes(driver)))
    );
    assert_eq!(
        key.query_raw("HardwareInformation.AdapterString"),
        Some((REG_BINARY, utf16z_bytes(driver)))
    );
    assert_eq!(
        key.query_raw("HardwareInformation.ChipType"),
        Some((REG_EXPAND_SZ, utf16z_bytes(unrelated)))
    );
    assert_eq!(
        key.query_raw("HardwareInformation.MemorySize"),
        Some((REG_DWORD, 0x1234_5678_u32.to_le_bytes().to_vec()))
    );
}

#[test]
fn acl_guard_restore_now_succeeds_and_is_idempotent_on_drop() {
    let key = TempHkcuKey::create("acl-restore-now");
    let before = key.sddl();
    {
        let mut guard = grant_admin_write_in(HKEY_CURRENT_USER, &key.sub_key).unwrap();
        assert_eq!(guard.restore_now(), Ok(()));
        assert_eq!(guard.restore_now(), Ok(()));
    }
    let after = key.sddl();
    assert_eq!(normalize_sddl(&after), normalize_sddl(&before));
}

#[test]
fn sorts_multi_nvidia_adapters_with_primary_high_vram_gpu_first() {
    use super::display_adapter::DisplayAdapter;
    use super::gpu_spoof_service::{resolve_adapter, sort_adapters_by_dxgi};
    use crate::gpu::dxgi_probe::DxgiAdapter;

    let secondary_path =
        r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_1F08&SUBSYS_11111462&REV_A1\4&1111&0&0008";
    let primary_path =
        r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2204&SUBSYS_222210DE&REV_A1\4&2222&0&0009";
    let mut adapters = vec![
        DisplayAdapter {
            instance_path: secondary_path.to_string(),
            driver_index: "0001".to_string(),
            driver_name: "NVIDIA GeForce RTX 2060".to_string(),
            device_desc: "NVIDIA GeForce RTX 2060".to_string(),
            display_name: "NVIDIA GeForce RTX 2060".to_string(),
            dedicated_vram: 0,
        },
        DisplayAdapter {
            instance_path: primary_path.to_string(),
            driver_index: "0002".to_string(),
            driver_name: "NVIDIA GeForce RTX 3090".to_string(),
            device_desc: "NVIDIA GeForce RTX 3090".to_string(),
            display_name: "NVIDIA GeForce RTX 3090".to_string(),
            dedicated_vram: 0,
        },
    ];
    let dxgi = vec![
        DxgiAdapter {
            vendor_id: 0x10DE,
            device_id: 0x1F08,
            subsys_id: 0x1111_1462,
            revision: 0xA1,
            name: "NVIDIA GeForce RTX 2060".to_string(),
            dedicated_vram: 6 * 1024 * 1024 * 1024,
        },
        DxgiAdapter {
            vendor_id: 0x10DE,
            device_id: 0x2204,
            subsys_id: 0x2222_10DE,
            revision: 0xA1,
            name: "NVIDIA GeForce RTX 3090".to_string(),
            dedicated_vram: 24 * 1024 * 1024 * 1024,
        },
    ];

    sort_adapters_by_dxgi(&mut adapters, &dxgi);

    assert_eq!(adapters[0].driver_name, "NVIDIA GeForce RTX 3090");
    assert_eq!(adapters[0].dedicated_vram, 24 * 1024 * 1024 * 1024);
    assert_eq!(adapters[1].driver_name, "NVIDIA GeForce RTX 2060");
    assert_eq!(adapters[1].dedicated_vram, 6 * 1024 * 1024 * 1024);

    let (idx, matched) =
        resolve_adapter(&adapters, 0, Some(&secondary_path.to_lowercase())).unwrap();
    assert_eq!(idx, 1);
    assert_eq!(matched.driver_name, "NVIDIA GeForce RTX 2060");
}

#[test]
fn sorts_identical_dual_nvidia_adapters_by_dxgi_order_without_duplicate_claim() {
    use super::display_adapter::DisplayAdapter;
    use super::gpu_spoof_service::sort_adapters_by_dxgi;
    use crate::gpu::dxgi_probe::DxgiAdapter;

    let slot_a =
        r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_140A7377&REV_A1\4&1111&0&0008";
    let slot_b =
        r"SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE&DEV_2484&SUBSYS_140A7377&REV_A1\4&2222&0&0009";
    let mut adapters = vec![
        DisplayAdapter {
            instance_path: slot_b.to_string(),
            driver_index: "0002".to_string(),
            driver_name: "NVIDIA GeForce RTX 3070".to_string(),
            device_desc: "NVIDIA GeForce RTX 3070".to_string(),
            display_name: "NVIDIA GeForce RTX 3070".to_string(),
            dedicated_vram: 0,
        },
        DisplayAdapter {
            instance_path: slot_a.to_string(),
            driver_index: "0001".to_string(),
            driver_name: "NVIDIA GeForce RTX 3070".to_string(),
            device_desc: "NVIDIA GeForce RTX 3070".to_string(),
            display_name: "NVIDIA GeForce RTX 3070".to_string(),
            dedicated_vram: 0,
        },
    ];
    let dxgi = vec![
        DxgiAdapter {
            vendor_id: 0x10DE,
            device_id: 0x2484,
            subsys_id: 0x140A_7377,
            revision: 0xA1,
            name: "NVIDIA GeForce RTX 3070".to_string(),
            dedicated_vram: 8 * 1024 * 1024 * 1024,
        },
        DxgiAdapter {
            vendor_id: 0x10DE,
            device_id: 0x2484,
            subsys_id: 0x140A_7377,
            revision: 0xA1,
            name: "NVIDIA GeForce RTX 3070".to_string(),
            dedicated_vram: 8 * 1024 * 1024 * 1024,
        },
    ];

    sort_adapters_by_dxgi(&mut adapters, &dxgi);

    assert_eq!(adapters[0].dedicated_vram, 8 * 1024 * 1024 * 1024);
    assert_eq!(adapters[1].dedicated_vram, 8 * 1024 * 1024 * 1024);
    assert_eq!(adapters[0].instance_path, slot_a);
    assert_eq!(adapters[1].instance_path, slot_b);
}
