// SPDX-License-Identifier: GPL-2.0-or-later
//! PE load configuration directory.
//! Port of `src/guest/pe/directories.ts` (`readLoadConfiguration`).
//!
//! Old linkers record a directory size of 64 while the structure's own
//! Size is larger; the structure only has to fit the image.

use crate::pe::{PeFile, DIRECTORY_LOAD_CONFIG};
use crate::tls::{peek_u32, rva_to_offset};

/// Load configuration: raw bytes plus CFG guard state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadConfig {
    /// Length claimed by the structure Size field.
    pub size: u32,
    pub security_cookie_rva: Option<u32>,
    pub guard_check_rva: Option<u32>,
    pub guard_dispatch_rva: Option<u32>,
    pub guard_flags: u32,
}

fn pointer_rva(bytes: &[u8], file: &PeFile, rva: u32, offset: usize) -> Option<u32> {
    let value = {
        let base = peek_u32(bytes, file, rva + offset as u32)?;
        if file.pointer_bytes == 8 {
            // Read the upper half separately when present.
            let high = peek_u32(bytes, file, rva + offset as u32 + 4)?;
            ((high as u64) << 32) | (base as u64)
        } else {
            base as u64
        }
    };
    if value == 0 {
        return None;
    }
    if value < file.preferred_base {
        return None;
    }
    Some((value - file.preferred_base) as u32)
}

/// Reads the load configuration directory (index 10).
pub fn parse_load_config(bytes: &[u8], file: &PeFile) -> Result<Option<LoadConfig>, String> {
    let table = &file.directories[DIRECTORY_LOAD_CONFIG];
    if table.rva == 0 {
        return Ok(None);
    }
    let size = peek_u32(bytes, file, table.rva).ok_or("PE load-config: missing size")?;
    if size < 4 {
        return Err("PE load-config: invalid load configuration size".to_string());
    }
    let _ = rva_to_offset(file, table.rva, size as usize)
        .map_err(|_| "PE load-config: structure exceeds image".to_string())?;
    let width = file.pointer_bytes as usize;
    let (cookie_offset, check_offset, dispatch_offset, guard_offset) = if width == 4 {
        (60usize, 72usize, 76usize, 88usize)
    } else {
        (88usize, 112usize, 120usize, 144usize)
    };
    let field = |offset: usize| -> Option<u32> {
        if offset + width > size as usize {
            return None;
        }
        pointer_rva(bytes, file, table.rva, offset)
    };
    Ok(Some(LoadConfig {
        size,
        security_cookie_rva: field(cookie_offset),
        guard_check_rva: field(check_offset),
        guard_dispatch_rva: field(dispatch_offset),
        guard_flags: if guard_offset + 4 <= size as usize {
            peek_u32(bytes, file, table.rva + guard_offset as u32).unwrap_or(0)
        } else {
            0
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::{parse_pe_full, DIRECTORY_LOAD_CONFIG};

    fn pe64_with_load_config() -> Vec<u8> {
        let mut bytes = vec![0u8; 4096];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x64;
        bytes[69] = 0x86;
        bytes[70] = 1;
        bytes[84] = 240;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x02;
        bytes[optional + 27] = 0x40;
        bytes[optional + 28] = 0x01;
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x20;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        bytes[optional + 108] = 16;
        // Load-config dir (index 10): rva 0x1000, size 152 (64-bit).
        bytes[optional + 112 + 10 * 8 + 1] = 0x10;
        bytes[optional + 112 + 10 * 8 + 4] = 152;
        // Size field = 152 at raw 512.
        bytes[512] = 152;
        // Guard flags at +144 = 0x10 (CFG).
        bytes[512 + 144] = 0x10;
        let table = optional + 240;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 2] = b'e';
        bytes[table + 3] = b'x';
        bytes[table + 4] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02;
        bytes[table + 21] = 0x02;
        bytes[table + 39] = 0x60;
        bytes
    }

    #[test]
    fn parses_guard_flags() {
        let bytes = pe64_with_load_config();
        let file = parse_pe_full(&bytes).unwrap();
        assert_eq!(file.directories[DIRECTORY_LOAD_CONFIG].rva, 0x1000);
        let config = parse_load_config(&bytes, &file).unwrap().unwrap();
        assert_eq!(config.size, 152);
        assert_eq!(config.guard_flags, 0x10);
        assert_eq!(config.security_cookie_rva, None);
    }

    #[test]
    fn absent_returns_none() {
        let mut bytes = pe64_with_load_config();
        // Zero the directory entry.
        bytes[64 + 24 + 112 + 10 * 8 + 1] = 0;
        bytes[64 + 24 + 112 + 10 * 8 + 4] = 0;
        let file = parse_pe_full(&bytes).unwrap();
        assert!(parse_load_config(&bytes, &file).unwrap().is_none());
    }

    #[test]
    fn reads_32bit_guard_slots() {
        // `readLoadConfiguration` 32-bit field offsets (60/72/76/88).
        let mut bytes = vec![0u8; 4096];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x4c;
        bytes[69] = 0x01;
        bytes[70] = 1;
        bytes[84] = 224;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x01;
        bytes[optional + 30] = 0x40; // image base 0x400000 at +28
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x20;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        bytes[optional + 92] = 16;
        bytes[optional + 96 + 10 * 8 + 1] = 0x10;
        bytes[optional + 96 + 10 * 8 + 4] = 96;
        bytes[512] = 96; // structure size
        // Cookie pointer at +60 = base + 0x10, guard check at +72.
        bytes[512 + 60..512 + 64].copy_from_slice(&0x0040_0010u32.to_le_bytes());
        bytes[512 + 72..512 + 76].copy_from_slice(&0x0040_0020u32.to_le_bytes());
        bytes[512 + 88] = 0x24; // guard flags
        let table = optional + 224;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02;
        bytes[table + 21] = 0x02;
        bytes[table + 39] = 0x40;
        let file = parse_pe_full(&bytes).unwrap();
        let config = parse_load_config(&bytes, &file).unwrap().unwrap();
        assert_eq!(config.security_cookie_rva, Some(0x10));
        assert_eq!(config.guard_check_rva, Some(0x20));
        assert_eq!(config.guard_flags, 0x24);
    }
}
