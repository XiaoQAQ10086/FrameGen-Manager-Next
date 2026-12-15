use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};

const IMAGE_FILE_MACHINE_I386: u16 = 0x014C;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeArch {
    X64,
    X86,
    Arm64,
    Unknown,
}

/// Reads the PE COFF machine field from a Windows executable without executing it.
pub fn detect_pe_arch(path: &Path) -> PeArch {
    let Ok(mut file) = File::open(path) else {
        return PeArch::Unknown;
    };
    let mut dos = [0_u8; 64];
    if file.read_exact(&mut dos).is_err() || &dos[0..2] != b"MZ" {
        return PeArch::Unknown;
    }
    let pe_offset = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if file.seek(SeekFrom::Start(pe_offset)).is_err() {
        return PeArch::Unknown;
    }
    let mut header = [0_u8; 6];
    if file.read_exact(&mut header).is_err() || &header[0..4] != b"PE\0\0" {
        return PeArch::Unknown;
    }
    let machine = u16::from_le_bytes([header[4], header[5]]);
    match machine {
        IMAGE_FILE_MACHINE_AMD64 => PeArch::X64,
        IMAGE_FILE_MACHINE_I386 => PeArch::X86,
        IMAGE_FILE_MACHINE_ARM64 => PeArch::Arm64,
        _ => PeArch::Unknown,
    }
}

/// Blocks 32-bit (x86) game executables because FluxMotion is 64-bit only.
pub fn ensure_x64_executable(path: &Path) -> Result<(), AppError> {
    if detect_pe_arch(path) == PeArch::X86 {
        return Err(AppError::new(ErrorCode::InvalidArgument)
            .with("arch", "x86")
            .with("path", path.display().to_string())
            .with(
                "reason",
                "32-bit (x86) executables are not supported; FluxMotion requires a 64-bit (x64) game",
            ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_pe(machine: u16, label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("fgm-pe-{label}-{}-{nanos}.exe", std::process::id()));
        let mut bytes = vec![0_u8; 0x90];
        bytes[0] = b'M';
        bytes[1] = b'Z';
        bytes[60..64].copy_from_slice(&0x80_u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn detects_x64_and_rejects_x86_pe_headers() {
        let x64 = write_pe(IMAGE_FILE_MACHINE_AMD64, "x64");
        let x86 = write_pe(IMAGE_FILE_MACHINE_I386, "x86");

        assert_eq!(detect_pe_arch(&x64), PeArch::X64);
        assert!(ensure_x64_executable(&x64).is_ok());

        assert_eq!(detect_pe_arch(&x86), PeArch::X86);
        let err = ensure_x64_executable(&x86).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        assert!(err.context.iter().any(|(k, v)| k == "arch" && v == "x86"));

        let _ = std::fs::remove_file(x64);
        let _ = std::fs::remove_file(x86);
    }
}
