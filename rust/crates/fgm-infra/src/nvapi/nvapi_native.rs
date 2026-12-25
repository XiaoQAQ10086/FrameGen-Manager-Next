use std::ffi::c_void;
use std::path::Path;

pub(crate) const ID_INITIALIZE: u32 = 0x0150_E828;
pub(crate) const ID_UNLOAD: u32 = 0xD22B_DD7E;
pub(crate) const ID_CREATE_SESSION: u32 = 0x0694_D52E;
pub(crate) const ID_LOAD_SETTINGS: u32 = 0x375D_BD6B;
pub(crate) const ID_GET_BASE_PROFILE: u32 = 0xDA84_66A0;
pub(crate) const ID_FIND_PROFILE: u32 = 0x7E4A_9A0B;
pub(crate) const ID_CREATE_PROFILE: u32 = 0xCC17_6068;
pub(crate) const ID_CREATE_APPLICATION: u32 = 0x4347_A9DE;
pub(crate) const ID_FIND_APPLICATION: u32 = 0xEEE5_66B2;
pub(crate) const ID_GET_SETTING: u32 = 0xEA99_498D;
pub(crate) const ID_SET_SETTING: u32 = 0x8A2C_F5F5;
pub(crate) const ID_DELETE_SETTING: u32 = 0xD20D_29DF;
pub(crate) const ID_SAVE_SETTINGS: u32 = 0xFCBC_7E14;
pub(crate) const ID_PROFILE_INFO: u32 = 0x61CD_6FD6;
pub(crate) const ID_DESTROY_SESSION: u32 = 0xDAD9_CFF8;
pub(crate) const ID_ENUM_PROFILES: u32 = 0xBC37_1EE0;
pub(crate) const ID_ENUM_APPLICATIONS: u32 = 0x7FA2_173A;

pub const SMOOTH_MOTION_SETTING_ID: u32 = 0xB0D3_84C0;

pub(crate) const SETTING_BUFFER_SIZE: usize = 12_320;
pub(crate) const PROFILE_BUFFER_SIZE: usize = 4_116;
pub(crate) const APPLICATION_BUFFER_SIZE: usize = 20_492;
pub(crate) const SETTING_VALUE_OFFSET: usize = 8_220;
pub(crate) const PROFILE_NAME_OFFSET: usize = 4;
pub(crate) const APPLICATION_FILE_IN_FOLDER_OFFSET: usize = 12_296;
pub(crate) const APPLICATION_SLOTS: usize = 32;
pub(crate) const APPLICATION_VERSION: u32 = 4;
pub(crate) const NVAPI_SETTING_NOT_FOUND: i32 = -160;
pub(crate) const NVAPI_END_ENUMERATION: i32 = -162;

/// 4-byte-aligned byte buffer for NVAPI C structs (`NVDRS_*`).
pub(crate) struct AlignedBuffer {
    words: Vec<u32>,
}

impl AlignedBuffer {
    pub(crate) fn zeroed(byte_len: usize) -> Self {
        let word_len = byte_len.div_ceil(4);
        Self {
            words: vec![0_u32; word_len],
        }
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        // SAFETY: `words` is a valid initialized `Vec<u32>` whose bytes are
        // always readable as `&[u8]`.
        unsafe {
            std::slice::from_raw_parts(
                self.words.as_ptr().cast::<u8>(),
                self.words.len() * std::mem::size_of::<u32>(),
            )
        }
    }

    pub(crate) fn as_bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: exclusive `&mut self` guarantees unique access to the backing
        // initialized `Vec<u32>` storage.
        unsafe {
            std::slice::from_raw_parts_mut(
                self.words.as_mut_ptr().cast::<u8>(),
                self.words.len() * std::mem::size_of::<u32>(),
            )
        }
    }

    pub(crate) fn as_mut_ptr(&mut self) -> *mut u8 {
        self.words.as_mut_ptr().cast::<u8>()
    }
}

pub(crate) type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
pub(crate) type Unload = unsafe extern "C" fn() -> i32;
pub(crate) type GetBaseProfile = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> i32;
pub(crate) type FindProfile =
    unsafe extern "C" fn(*mut c_void, *const u16, *mut *mut c_void) -> i32;
pub(crate) type FindApplication =
    unsafe extern "C" fn(*mut c_void, *const u16, *mut *mut c_void, *mut u8) -> i32;
pub(crate) type CreateProfile = unsafe extern "C" fn(*mut c_void, *mut u8, *mut *mut c_void) -> i32;
pub(crate) type CreateApplication = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut u8) -> i32;
pub(crate) type ProfileInfo = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut u8) -> i32;
pub(crate) type DeleteSetting = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;
pub(crate) type GetSetting =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut u8, *mut u32) -> i32;
pub(crate) type SetSetting =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut u8, u32, u32) -> i32;
pub(crate) type SaveSettings = unsafe extern "C" fn(*mut c_void) -> i32;
pub(crate) type DestroySession = unsafe extern "C" fn(*mut c_void) -> i32;
pub(crate) type EnumProfiles = unsafe extern "C" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
pub(crate) type EnumApplications =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut u32, *mut u8) -> i32;

pub(crate) struct NvApiFunctions {
    pub unload: Unload,
    pub get_base_profile: GetBaseProfile,
    pub find_profile: FindProfile,
    pub create_profile: CreateProfile,
    pub find_application: FindApplication,
    pub create_application: CreateApplication,
    pub profile_info: ProfileInfo,
    pub get_setting: GetSetting,
    pub set_setting: SetSetting,
    pub delete_setting: DeleteSetting,
    pub save_settings: SaveSettings,
    pub destroy_session: Option<DestroySession>,
    pub enum_profiles: EnumProfiles,
    pub enum_applications: EnumApplications,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
}

pub(crate) unsafe fn load_nvapi() -> Option<(*mut c_void, QueryInterface)> {
    let name = wide("nvapi64.dll");
    let library = unsafe { LoadLibraryW(name.as_ptr()) };
    if library.is_null() {
        return None;
    }

    let symbol = c"nvapi_QueryInterface";
    let pointer = unsafe { GetProcAddress(library, symbol.as_ptr().cast()) };
    if pointer.is_null() {
        unsafe { FreeLibrary(library) };
        return None;
    }

    let query: QueryInterface = unsafe { std::mem::transmute(pointer) };
    Some((library, query))
}

pub(crate) unsafe fn free_library(library: *mut c_void) {
    unsafe {
        let _ = FreeLibrary(library);
    }
}

pub(crate) unsafe fn query_fn<T: Copy>(query: QueryInterface, id: u32) -> Option<T> {
    const {
        assert!(std::mem::size_of::<T>() == std::mem::size_of::<*mut c_void>());
    }
    let pointer = unsafe { query(id) };
    if pointer.is_null() {
        return None;
    }
    Some(unsafe { std::mem::transmute_copy(&pointer) })
}

pub(crate) fn setting_buffer(setting_id: u32) -> AlignedBuffer {
    let mut buffer = AlignedBuffer::zeroed(SETTING_BUFFER_SIZE);
    write_version(buffer.as_bytes_mut(), SETTING_BUFFER_SIZE as u32, 1);
    write_wide(buffer.as_bytes_mut(), 4, 2_048, "PLACEHOLDER");
    write_u32(buffer.as_bytes_mut(), 4_100, setting_id);
    buffer
}

pub(crate) fn profile_buffer(name: &str) -> AlignedBuffer {
    let mut buffer = AlignedBuffer::zeroed(PROFILE_BUFFER_SIZE);
    write_version(buffer.as_bytes_mut(), PROFILE_BUFFER_SIZE as u32, 1);
    write_wide(buffer.as_bytes_mut(), PROFILE_NAME_OFFSET, 2_048, name);
    buffer
}

pub(crate) fn profile_info_buffer() -> AlignedBuffer {
    let mut buffer = AlignedBuffer::zeroed(PROFILE_BUFFER_SIZE);
    write_version(buffer.as_bytes_mut(), PROFILE_BUFFER_SIZE as u32, 1);
    buffer
}

pub(crate) fn set_setting_value(buffer: &mut [u8], value: u32) {
    write_u32(buffer, SETTING_VALUE_OFFSET, value);
}

pub(crate) fn get_setting_value(buffer: &[u8]) -> u32 {
    read_u32(buffer, SETTING_VALUE_OFFSET)
}

pub(crate) fn application_buffer(executable: &Path) -> AlignedBuffer {
    let mut buffer = AlignedBuffer::zeroed(APPLICATION_BUFFER_SIZE);
    write_version(
        buffer.as_bytes_mut(),
        APPLICATION_BUFFER_SIZE as u32,
        APPLICATION_VERSION,
    );

    let name = executable
        .file_name()
        .map_or_else(String::new, |value| value.to_string_lossy().into_owned());
    write_wide(buffer.as_bytes_mut(), 8, 2_048, &name);

    if let Some(parent) = executable.parent() {
        write_wide(
            buffer.as_bytes_mut(),
            APPLICATION_FILE_IN_FOLDER_OFFSET,
            2_048,
            &parent.to_string_lossy(),
        );
    }
    buffer
}

pub(crate) fn initialize_application_slots(buffer: &mut [u8]) {
    buffer.fill(0);
    let version = (APPLICATION_BUFFER_SIZE as u32) | (APPLICATION_VERSION << 16);
    for index in 0..APPLICATION_SLOTS {
        write_u32(buffer, index * APPLICATION_BUFFER_SIZE, version);
    }
}

pub(crate) fn read_wide(buffer: &[u8], offset: usize, max_chars: usize) -> String {
    let mut units = Vec::new();
    for index in 0..max_chars {
        let start = offset + index * 2;
        let Some(bytes) = buffer.get(start..start + 2) else {
            break;
        };
        let unit = u16::from_le_bytes([bytes[0], bytes[1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
}

pub(crate) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn write_version(buffer: &mut [u8], size: u32, version: u32) {
    write_u32(buffer, 0, size | (version << 16));
}

fn write_u32(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(buffer: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buffer[offset],
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
    ])
}

fn write_wide(buffer: &mut [u8], offset: usize, max_chars: usize, value: &str) {
    for (index, unit) in value.encode_utf16().take(max_chars - 1).enumerate() {
        let start = offset + index * 2;
        buffer[start..start + 2].copy_from_slice(&unit.to_le_bytes());
    }
}
