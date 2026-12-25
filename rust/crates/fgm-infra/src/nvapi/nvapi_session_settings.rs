use std::path::Path;
use std::ptr;

use fgm_domain::error::AppError;

use super::nvapi_native::{
    APPLICATION_BUFFER_SIZE, APPLICATION_SLOTS, NVAPI_END_ENUMERATION, NVAPI_SETTING_NOT_FOUND,
    SMOOTH_MOTION_SETTING_ID, get_setting_value, initialize_application_slots, read_wide,
    set_setting_value, setting_buffer, wide,
};
use super::nvapi_profile::NvApiProfile;
use super::nvapi_session::{NvApiSession, call_failed};

impl NvApiSession {
    pub fn read_setting(
        &self,
        profile: NvApiProfile,
        setting_id: u32,
    ) -> Result<Option<u32>, AppError> {
        let mut buffer = setting_buffer(setting_id);
        let mut extra = 0_u32;
        let result = unsafe {
            (self.functions.get_setting)(
                self.session,
                profile.as_ptr(),
                setting_id,
                buffer.as_mut_ptr(),
                &mut extra,
            )
        };

        if result == 0 {
            return Ok(Some(get_setting_value(buffer.as_bytes())));
        }
        if result == NVAPI_SETTING_NOT_FOUND {
            return Ok(None);
        }
        Err(call_failed("DRS_GetSetting", result))
    }

    pub fn read_smooth_motion(&self, profile: NvApiProfile) -> Result<Option<u32>, AppError> {
        self.read_setting(profile, SMOOTH_MOTION_SETTING_ID)
    }

    pub fn set_dword(
        &self,
        profile: NvApiProfile,
        setting_id: u32,
        value: u32,
    ) -> Result<(), AppError> {
        let mut buffer = setting_buffer(setting_id);
        set_setting_value(buffer.as_bytes_mut(), value);
        let result = unsafe {
            (self.functions.set_setting)(self.session, profile.as_ptr(), buffer.as_mut_ptr(), 0, 0)
        };
        if result != 0 {
            return Err(call_failed("DRS_SetSetting", result));
        }
        Ok(())
    }

    pub fn save(&self) -> Result<(), AppError> {
        let result = unsafe { (self.functions.save_settings)(self.session) };
        if result != 0 {
            return Err(call_failed("DRS_SaveSettings", result));
        }
        Ok(())
    }

    pub(super) fn find_application(&self, name: &str, buffer: &mut [u8]) -> Option<NvApiProfile> {
        let name = wide(name);
        let mut profile = ptr::null_mut();
        let result = unsafe {
            (self.functions.find_application)(
                self.session,
                name.as_ptr(),
                &mut profile,
                buffer.as_mut_ptr(),
            )
        };
        (result == 0 && !profile.is_null()).then(|| NvApiProfile::from_raw(profile))
    }

    pub(super) fn profile_binds_executable(
        &self,
        profile: NvApiProfile,
        executable: &Path,
        buffer: &mut [u8],
    ) -> bool {
        let mut start_index = 0_u32;
        loop {
            initialize_application_slots(buffer);
            let mut count = APPLICATION_SLOTS as u32;
            let result = unsafe {
                (self.functions.enum_applications)(
                    self.session,
                    profile.as_ptr(),
                    start_index,
                    &mut count,
                    buffer.as_mut_ptr(),
                )
            };
            if result == NVAPI_END_ENUMERATION || result != 0 || count == 0 {
                return false;
            }

            let limit = (count as usize).min(APPLICATION_SLOTS);
            for index in 0..limit {
                let slot = index * APPLICATION_BUFFER_SIZE;
                for offset in [8, 4_104, 12_296] {
                    let stored = read_wide(buffer, slot + offset, 2_048);
                    if matches_executable(&stored, executable) {
                        return true;
                    }
                }
            }
            if limit < APPLICATION_SLOTS {
                return false;
            }
            start_index = start_index.saturating_add(limit as u32);
        }
    }
}

pub(super) fn matches_executable(stored: &str, executable: &Path) -> bool {
    let stored = stored.replace('/', "\\").trim().to_string();
    if stored.is_empty() {
        return false;
    }

    let target = executable.to_string_lossy().replace('/', "\\");
    if stored.eq_ignore_ascii_case(&target) {
        return true;
    }

    let Some(name) = target.rsplit('\\').next() else {
        return false;
    };
    if !stored.contains('\\') {
        return stored.eq_ignore_ascii_case(name);
    }

    !Path::new(&stored).is_absolute()
        && target
            .to_lowercase()
            .ends_with(&format!("\\{}", stored.to_lowercase()))
}
