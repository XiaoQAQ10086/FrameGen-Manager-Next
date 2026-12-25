use std::io::Read;
use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::safety::SafePath;

use crate::fs::AtomicFile;
use crate::paths::TargetPath;

const EOCD: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CENTRAL: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LOCAL: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
const MAX_EOCD_SEARCH: usize = 65_557;
const MAX_ENTRIES: usize = 20_000;
const MAX_UNCOMPRESSED: u64 = 4 * 1024 * 1024 * 1024;
const MAX_INITIAL_CAPACITY: usize = 64 * 1024;

/// Extracts a standard (non-ZIP64) archive into a directory with SafePath checks.
pub struct ZipArchive;

impl ZipArchive {
    pub fn extract_to(data: &[u8], destination: &Path) -> Result<usize, AppError> {
        let eocd = find_eocd(data).ok_or_else(|| invalid("ZIP end record not found"))?;
        let count = read_u16(data, eocd + 10)? as usize;
        let central_size = read_u32(data, eocd + 12)? as usize;
        let central_offset = read_u32(data, eocd + 16)? as usize;
        if count == 0
            || count == u16::MAX as usize
            || count > MAX_ENTRIES
            || central_size == u32::MAX as usize
            || central_offset == u32::MAX as usize
        {
            return Err(invalid("unsupported or empty ZIP"));
        }
        let central_total = central_size
            .checked_add(central_offset)
            .ok_or_else(|| invalid("invalid ZIP central directory"))?;
        let zip_start = eocd
            .checked_sub(central_total)
            .ok_or_else(|| invalid("invalid ZIP central directory"))?;

        let mut position = zip_start
            .checked_add(central_offset)
            .ok_or_else(|| invalid("invalid ZIP central directory"))?;
        let mut extracted = 0;
        let mut total = 0_u64;

        for _ in 0..count {
            let sig_end = position
                .checked_add(4)
                .ok_or_else(|| invalid("ZIP central directory overflow"))?;
            if data.get(position..sig_end) != Some(&CENTRAL) {
                return Err(invalid("invalid ZIP central entry"));
            }
            let method = read_u16(data, position + 10)?;
            let expected_crc = read_u32(data, position + 16)?;
            let compressed_size = read_u32(data, position + 20)? as usize;
            let uncompressed_size = read_u32(data, position + 24)? as usize;
            let name_length = read_u16(data, position + 28)? as usize;
            let extra_length = read_u16(data, position + 30)? as usize;
            let comment_length = read_u16(data, position + 32)? as usize;
            let local_offset = read_u32(data, position + 42)? as usize;
            if compressed_size == u32::MAX as usize
                || uncompressed_size == u32::MAX as usize
                || local_offset == u32::MAX as usize
            {
                return Err(invalid("ZIP64 entries are not supported"));
            }
            let name_start = position
                .checked_add(46)
                .ok_or_else(|| invalid("ZIP central directory overflow"))?;
            let name_end = name_start
                .checked_add(name_length)
                .ok_or_else(|| invalid("ZIP central directory overflow"))?;
            let name_bytes = data
                .get(name_start..name_end)
                .ok_or_else(|| invalid("truncated ZIP entry name"))?;
            let name = std::str::from_utf8(name_bytes)
                .map_err(|_| invalid("ZIP entry name is not UTF-8"))?;

            position = name_end
                .checked_add(extra_length)
                .and_then(|value| value.checked_add(comment_length))
                .ok_or_else(|| invalid("ZIP central directory overflow"))?;

            if name.ends_with('/') || name.ends_with('\\') {
                continue;
            }
            let relative = SafePath::normalize_relative(name)?;
            total = total
                .checked_add(uncompressed_size as u64)
                .ok_or_else(|| invalid("ZIP size overflow"))?;
            if total > MAX_UNCOMPRESSED {
                return Err(invalid("ZIP expands beyond the size limit"));
            }

            let bytes = read_entry(
                data,
                zip_start
                    .checked_add(local_offset)
                    .ok_or_else(|| invalid("invalid ZIP local offset"))?,
                method,
                expected_crc,
                compressed_size,
                uncompressed_size,
            )?;
            let target = TargetPath::combine(destination, &relative)?;
            AtomicFile::write_unsynced(&target, &bytes)?;
            extracted += 1;
        }

        Ok(extracted)
    }
}

fn read_entry(
    data: &[u8],
    local: usize,
    method: u16,
    expected_crc: u32,
    compressed_size: usize,
    uncompressed_size: usize,
) -> Result<Vec<u8>, AppError> {
    let sig_end = local
        .checked_add(4)
        .ok_or_else(|| invalid("ZIP local header overflow"))?;
    if data.get(local..sig_end) != Some(&LOCAL) {
        return Err(invalid("invalid ZIP local header"));
    }
    let name_length = read_u16(data, local + 26)? as usize;
    let extra_length = read_u16(data, local + 28)? as usize;
    let start = local
        .checked_add(30)
        .and_then(|value| value.checked_add(name_length))
        .and_then(|value| value.checked_add(extra_length))
        .ok_or_else(|| invalid("ZIP local header overflow"))?;
    let end = start
        .checked_add(compressed_size)
        .ok_or_else(|| invalid("ZIP payload overflow"))?;
    let compressed = data
        .get(start..end)
        .ok_or_else(|| invalid("truncated ZIP payload"))?;

    let bytes = match method {
        0 => compressed.to_vec(),
        8 => {
            let mut output = Vec::with_capacity(uncompressed_size.min(MAX_INITIAL_CAPACITY));
            let limit = (uncompressed_size as u64)
                .checked_add(1)
                .ok_or_else(|| invalid("ZIP size overflow"))?;
            flate2::read::DeflateDecoder::new(compressed)
                .take(limit)
                .read_to_end(&mut output)
                .map_err(|error| invalid(&error.to_string()))?;
            output
        }
        _ => return Err(invalid("unsupported ZIP compression method")),
    };
    if bytes.len() != uncompressed_size {
        return Err(invalid("ZIP entry size mismatch"));
    }
    let mut crc = flate2::Crc::new();
    crc.update(&bytes);
    if crc.sum() != expected_crc {
        return Err(invalid("ZIP entry CRC-32 mismatch"));
    }
    Ok(bytes)
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let start = data.len().saturating_sub(MAX_EOCD_SEARCH);
    (start..=data.len() - 22).rev().find(|&index| {
        if data.get(index..index + 4) != Some(&EOCD) {
            return false;
        }
        let comment_len = u16::from_le_bytes([data[index + 20], data[index + 21]]) as usize;
        index + 22 + comment_len == data.len()
    })
}

fn read_u16(data: &[u8], offset: usize) -> Result<u16, AppError> {
    Ok(u16::from_le_bytes([
        *data.get(offset).ok_or_else(|| invalid("truncated ZIP"))?,
        *data
            .get(offset + 1)
            .ok_or_else(|| invalid("truncated ZIP"))?,
    ]))
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32, AppError> {
    Ok(u32::from_le_bytes([
        *data.get(offset).ok_or_else(|| invalid("truncated ZIP"))?,
        *data
            .get(offset + 1)
            .ok_or_else(|| invalid("truncated ZIP"))?,
        *data
            .get(offset + 2)
            .ok_or_else(|| invalid("truncated ZIP"))?,
        *data
            .get(offset + 3)
            .ok_or_else(|| invalid("truncated ZIP"))?,
    ]))
}

fn invalid(reason: &str) -> AppError {
    AppError::new(ErrorCode::PackInvalid).with("reason", reason)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use super::*;

    fn build_deflate_zip(name: &str, payload: &[u8], declared_uncompressed: u32) -> Vec<u8> {
        let mut crc = flate2::Crc::new();
        crc.update(payload);
        let crc_val = crc.sum();
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(payload).unwrap();
        let compressed = encoder.finish().unwrap();

        let mut out = Vec::new();
        out.extend_from_slice(&LOCAL);
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&8_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&crc_val.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&declared_uncompressed.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&compressed);

        let central_offset = out.len() as u32;
        out.extend_from_slice(&CENTRAL);
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&8_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&crc_val.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&declared_uncompressed.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        let central_size = out.len() as u32 - central_offset;

        out.extend_from_slice(&EOCD);
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    #[test]
    fn rejects_deflate_bomb_exceeding_declared_size() {
        let dir = std::env::temp_dir().join(format!("fgm-zip-bomb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let payload = vec![b'A'; 4096];
        let zip = build_deflate_zip("bomb.txt", &payload, 10);
        let error = ZipArchive::extract_to(&zip, &dir).unwrap_err();
        assert_eq!(error.code, ErrorCode::PackInvalid);
        assert!(!dir.join("bomb.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
