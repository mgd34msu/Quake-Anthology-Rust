// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld precache lists.
//! Port of the model-list/sound-list decode arm in
//! `QuakeWorldDecoder.decode` (the inverse of the signon
//! server's 725-byte packing) plus the per-profile
//! precache limits (256 on QW28, 8192 on QW29).

use crate::coord::MessageReader;

/// Precache count reader: byte (QW28) or short (QW29).
pub fn read_precache_count(reader: &mut MessageReader<'_>, wide: bool) -> i32 {
    if wide {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    }
}

/// One precache list.
#[derive(Clone, Debug, PartialEq)]
pub struct PrecacheList {
    pub first: i32,
    pub names: Vec<String>,
    pub next: i32,
}

/// `decode` model-list/sound-list arm: reads until an empty
/// name, enforcing the profile limit.
pub fn read_quake_world_precache(
    reader: &mut MessageReader<'_>,
    wide: bool,
    max_precache: i32,
) -> Result<Option<PrecacheList>, String> {
    let first = read_precache_count(reader, wide);
    let mut names = Vec::new();
    loop {
        let name = reader.string(2047);
        if reader.badread {
            return Err("Truncated message".to_string());
        }
        if name.is_empty() {
            break;
        }
        if first + names.len() as i32 + 1 >= max_precache {
            return Err("QW precache overflow".to_string());
        }
        names.push(name);
    }
    let next = read_precache_count(reader, wide);
    Ok(Some(PrecacheList { first, names, next }))
}

/// QW28 precache limit.
pub const QW28_MAX_PRECACHE: i32 = 256;
/// QW29 precache limit.
pub const QW29_MAX_PRECACHE: i32 = 8192;
