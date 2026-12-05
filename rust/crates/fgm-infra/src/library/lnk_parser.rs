use std::path::{Path, PathBuf};

const HEADER_SIZE: usize = 0x4C;
const HAS_LINK_TARGET_ID_LIST: u32 = 0x01;
const HAS_LINK_INFO: u32 = 0x02;
const HAS_NAME: u32 = 0x04;
const HAS_RELATIVE_PATH: u32 = 0x08;
const HAS_WORKING_DIR: u32 = 0x10;
const IS_UNICODE: u32 = 0x80;
const VOLUME_ID_AND_LOCAL_BASE_PATH: u32 = 0x01;
const SHLLINK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutTarget {
    pub target: Option<PathBuf>,
    pub working_dir: Option<PathBuf>,
}

/// Minimal pure-Rust reader for Windows `.lnk` (`[MS-SHLLINK]`) files.
pub struct LnkParser;

impl LnkParser {
    pub fn parse_file(path: &Path) -> Option<ShortcutTarget> {
        let bytes = std::fs::read(path).ok()?;
        Self::parse_bytes(&bytes, path.parent())
    }

    pub fn parse_bytes(bytes: &[u8], shortcut_dir: Option<&Path>) -> Option<ShortcutTarget> {
        if bytes.len() < HEADER_SIZE {
            return None;
        }
        if le_u32(bytes, 0)? as usize != HEADER_SIZE || bytes[4..20] != SHLLINK_CLSID {
            return None;
        }
        let flags = le_u32(bytes, 20)?;
        let mut offset = HEADER_SIZE;

        if flags & HAS_LINK_TARGET_ID_LIST != 0 {
            let id_list_size = le_u16(bytes, offset)? as usize;
            offset = offset.checked_add(2 + id_list_size)?;
        }

        let mut target = None;
        if flags & HAS_LINK_INFO != 0 {
            let info_size = le_u32(bytes, offset)? as usize;
            if info_size >= 12 && offset + info_size <= bytes.len() {
                target = parse_link_info(&bytes[offset..offset + info_size]);
            }
            offset = offset.checked_add(info_size)?;
        }

        let unicode = flags & IS_UNICODE != 0;
        if flags & HAS_NAME != 0 {
            let (_, next) = read_string_data(bytes, offset, unicode)?;
            offset = next;
        }
        let relative = if flags & HAS_RELATIVE_PATH != 0 {
            let (text, next) = read_string_data(bytes, offset, unicode)?;
            offset = next;
            Some(text)
        } else {
            None
        };
        let working_dir = if flags & HAS_WORKING_DIR != 0 {
            let (text, _) = read_string_data(bytes, offset, unicode)?;
            (!text.is_empty()).then(|| PathBuf::from(text))
        } else {
            None
        };

        if target.is_none()
            && let Some(rel) = relative
        {
            if let Some(base) = working_dir.as_deref().or(shortcut_dir) {
                target = Some(base.join(rel));
            } else {
                target = Some(PathBuf::from(rel));
            }
        }

        (target.is_some() || working_dir.is_some()).then_some(ShortcutTarget {
            target,
            working_dir,
        })
    }
}

fn parse_link_info(info: &[u8]) -> Option<PathBuf> {
    let header_size = le_u32(info, 4)? as usize;
    let info_flags = le_u32(info, 8)?;
    if info_flags & VOLUME_ID_AND_LOCAL_BASE_PATH == 0 {
        return None;
    }

    if header_size >= 0x24
        && let Some(unicode_off) = le_u32(info, 0x1C).map(|v| v as usize)
        && unicode_off > 0
    {
        let base = read_utf16_z(info, unicode_off)?;
        let suffix = le_u32(info, 0x20)
            .map(|v| v as usize)
            .filter(|&off| off > 0)
            .and_then(|off| read_utf16_z(info, off))
            .unwrap_or_default();
        return combine_path(&base, &suffix);
    }

    let base_off = le_u32(info, 0x10)? as usize;
    let base = read_ascii_z(info, base_off)?;
    let suffix = le_u32(info, 0x18)
        .map(|v| v as usize)
        .filter(|&off| off > 0)
        .and_then(|off| read_ascii_z(info, off))
        .unwrap_or_default();
    combine_path(&base, &suffix)
}

fn combine_path(base: &str, suffix: &str) -> Option<PathBuf> {
    if base.is_empty() {
        return None;
    }
    if suffix.is_empty() {
        Some(PathBuf::from(base))
    } else {
        Some(PathBuf::from(base).join(suffix))
    }
}

fn read_string_data(bytes: &[u8], offset: usize, unicode: bool) -> Option<(String, usize)> {
    let char_count = le_u16(bytes, offset)? as usize;
    let start = offset + 2;
    let byte_len = if unicode { char_count * 2 } else { char_count };
    let end = start.checked_add(byte_len)?;
    if end > bytes.len() {
        return None;
    }
    let slice = &bytes[start..end];
    let text = if unicode {
        let units: Vec<u16> = slice
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(slice).into_owned()
    };
    Some((text, end))
}

fn read_utf16_z(bytes: &[u8], start: usize) -> Option<String> {
    if start >= bytes.len() {
        return None;
    }
    let mut units = Vec::new();
    for &pair in bytes[start..].as_chunks::<2>().0 {
        let code = u16::from_le_bytes(pair);
        if code == 0 {
            break;
        }
        units.push(code);
    }
    (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
}

fn read_ascii_z(bytes: &[u8], start: usize) -> Option<String> {
    if start >= bytes.len() {
        return None;
    }
    let slice = &bytes[start..];
    let end = slice.iter().position(|b| *b == 0).unwrap_or(slice.len());
    let raw = &slice[..end];
    // Reject broken high bytes when Unicode LinkInfo / StringData should handle it.
    if raw.is_empty() || !raw.is_ascii() {
        return None;
    }
    std::str::from_utf8(raw).ok().map(str::to_string)
}

fn le_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
