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
