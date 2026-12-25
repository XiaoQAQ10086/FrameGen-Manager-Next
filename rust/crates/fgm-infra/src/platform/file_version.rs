use std::ffi::c_void;
use std::path::Path;

#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(path: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(path: *const u16, handle: u32, length: u32, data: *mut c_void) -> i32;
    fn VerQueryValueW(
        block: *const c_void,
        sub_block: *const u16,
        buffer: *mut *mut c_void,
        length: *mut u32,
    ) -> i32;
}

/// Reads the `ProductName` string from a PE version resource.
pub fn product_name(path: &Path) -> Option<String> {
    read_string(path, "ProductName")
}

/// Reads the `CompanyName` string from a PE version resource.
pub fn company_name(path: &Path) -> Option<String> {
    read_string(path, "CompanyName")
}

/// Returns true when a PE module declares Microsoft in its `CompanyName`
/// version resource.
pub fn is_microsoft_module(path: &Path) -> bool {
    company_name(path).is_some_and(|company| company.to_ascii_lowercase().contains("microsoft"))
}

fn read_string(path: &Path, key: &str) -> Option<String> {
    let path = wide(&path.display().to_string());
    let mut handle = 0_u32;
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), &mut handle) };
    if size == 0 {
        return None;
    }

    let mut block = vec![0_u8; size as usize];
    let ok = unsafe { GetFileVersionInfoW(path.as_ptr(), handle, size, block.as_mut_ptr().cast()) };
    if ok == 0 {
        return None;
    }

    let mut candidates = translations(&block);
    for fallback in ["040904B0", "040904E4", "04090000", "000004B0"] {
        if !candidates
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(fallback))
        {
            candidates.push(fallback.to_string());
        }
    }

    for language in candidates {
        let sub = wide(&format!("\\StringFileInfo\\{language}\\{key}"));
        let mut pointer: *mut c_void = std::ptr::null_mut();
        let mut length = 0_u32;
        let ok = unsafe {
            VerQueryValueW(
                block.as_ptr().cast(),
                sub.as_ptr(),
                &mut pointer,
                &mut length,
            )
        };
        if ok != 0
            && !pointer.is_null()
            && length > 0
            && let Some(units) = read_unaligned_u16s_in_block(&block, pointer, length as usize)
        {
            let text = utf16z(&units);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn translations(block: &[u8]) -> Vec<String> {
    let sub = wide("\\VarFileInfo\\Translation");
    let mut pointer: *mut c_void = std::ptr::null_mut();
    let mut length = 0_u32;
    let ok = unsafe {
        VerQueryValueW(
            block.as_ptr().cast(),
            sub.as_ptr(),
            &mut pointer,
            &mut length,
        )
    };
    if ok == 0 || pointer.is_null() || length < 4 {
        return Vec::new();
    }

    let Some(units) = read_unaligned_u16s_in_block(block, pointer, length as usize / 2) else {
        return Vec::new();
    };
    units
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| format!("{:04X}{:04X}", pair[0], pair[1]))
        .collect()
}

fn read_unaligned_u16s_in_block(
    block: &[u8],
    pointer: *const c_void,
    count: usize,
) -> Option<Vec<u16>> {
    let byte_len = count.checked_mul(std::mem::size_of::<u16>())?;
    let base = block.as_ptr() as usize;
    let end = base.checked_add(block.len())?;
    let start = pointer as usize;
    let slice_end = start.checked_add(byte_len)?;
    if start < base || slice_end > end {
        return None;
    }
    let slice = &block[(start - base)..(slice_end - base)];
    Some(
        slice
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_ne_bytes(pair))
            .collect(),
    )
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16z(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end]).trim().to_string()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reads_full_company_and_product_names_from_system_dll() {
        let root = std::env::var_os("SystemRoot").expect("SystemRoot should be set on Windows");
        let kernel32 = PathBuf::from(root).join("System32").join("kernel32.dll");
        let company = company_name(&kernel32).expect("kernel32.dll should have CompanyName");
        assert!(
            company.contains("Microsoft"),
            "expected full CompanyName without truncation, got {company:?}"
        );
        let product = product_name(&kernel32).expect("kernel32.dll should have ProductName");
        assert!(
            product.contains("Windows"),
            "expected full ProductName without truncation, got {product:?}"
        );
    }
}
