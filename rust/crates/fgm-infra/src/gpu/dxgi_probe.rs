use std::ffi::c_void;
use std::ptr;

use super::live_adapter::is_virtual_adapter;

const VENDOR_MICROSOFT: u32 = 0x1414;
const MAX_DXGI_ADAPTERS: u32 = 32;
const DXGI_ADAPTER_FLAG_REMOTE: u32 = 1;
const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DxgiAdapter {
    pub vendor_id: u32,
    pub device_id: u32,
    pub subsys_id: u32,
    pub revision: u32,
    pub name: String,
    pub dedicated_vram: u64,
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const IID_IDXGI_FACTORY1: Guid = Guid {
    data1: 0x770a_ae78,
    data2: 0xf26f,
    data3: 0x4dba,
    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};

#[repr(C)]
struct DxgiAdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    adapter_luid_low: u32,
    adapter_luid_high: i32,
    flags: u32,
}

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(riid: *const Guid, factory: *mut *mut c_void) -> i32;
}

struct ComPtr(*mut c_void);

impl Drop for ComPtr {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe {
            let vtbl = *(self.0 as *const *const usize);
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl.add(2));
            let _ = release(self.0);
        }
    }
}

/// Enumerates active hardware DXGI adapters, filtering WARP, Basic Render
/// Driver, and known virtual/streaming adapters.
pub(crate) fn enumerate_dxgi_adapters() -> Vec<DxgiAdapter> {
    let mut raw_factory = ptr::null_mut();
    let hr = unsafe { CreateDXGIFactory1(&IID_IDXGI_FACTORY1, &mut raw_factory) };
    if hr != 0 || raw_factory.is_null() {
        return Vec::new();
    }
    let factory = ComPtr(raw_factory);
    let mut adapters = Vec::new();
    for index in 0..MAX_DXGI_ADAPTERS {
        let mut raw_adapter = ptr::null_mut();
        let enum_hr = unsafe {
            let vtbl = *(factory.0 as *const *const usize);
            let enum_adapters1: unsafe extern "system" fn(
                *mut c_void,
                u32,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(*vtbl.add(12));
            enum_adapters1(factory.0, index, &mut raw_adapter)
        };
        if enum_hr != 0 || raw_adapter.is_null() {
            break;
        }
        let adapter = ComPtr(raw_adapter);
        let mut desc = unsafe { std::mem::zeroed::<DxgiAdapterDesc1>() };
        let desc_hr = unsafe {
            let vtbl = *(adapter.0 as *const *const usize);
            let get_desc1: unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32 =
                std::mem::transmute(*vtbl.add(10));
            get_desc1(adapter.0, &mut desc)
        };
        if desc_hr != 0 {
            continue;
        }
        if (desc.flags & (DXGI_ADAPTER_FLAG_REMOTE | DXGI_ADAPTER_FLAG_SOFTWARE)) != 0
            || desc.vendor_id == VENDOR_MICROSOFT
        {
            continue;
        }
        let end = desc
            .description
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(desc.description.len());
        let name = String::from_utf16_lossy(&desc.description[..end])
            .trim()
            .to_string();
        if name.is_empty() || is_virtual_adapter(&name) {
            continue;
        }
        adapters.push(DxgiAdapter {
            vendor_id: desc.vendor_id,
            device_id: desc.device_id,
            subsys_id: desc.sub_sys_id,
            revision: desc.revision,
            name,
            dedicated_vram: desc.dedicated_video_memory as u64,
        });
    }
    adapters
}
