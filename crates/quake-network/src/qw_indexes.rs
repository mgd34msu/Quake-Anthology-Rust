// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld index helpers.
//! Port of `writeModelIndex`/`readModelIndex`,
//! `writeSoundIndex`/`readSoundIndex`, and
//! `writePrecacheCount`/`readPrecacheCount` in
//! `src/network/q1/codecs/qw28.ts` (byte) and
//! `qw29.ts` (short).

use crate::coord::{MessageReader, SizeBuf};

/// `writeModelIndex`.
pub fn write_model_index(buf: &mut SizeBuf, value: i32, wide: bool) {
    if wide {
        buf.write_short(value as i16);
    } else {
        buf.write_byte(value as u8);
    }
}

/// `readModelIndex`.
pub fn read_model_index(reader: &mut MessageReader<'_>, wide: bool) -> i32 {
    if wide {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    }
}

/// `writeSoundIndex`.
pub fn write_sound_index(buf: &mut SizeBuf, value: i32, wide: bool) {
    write_model_index(buf, value, wide);
}

/// `readSoundIndex`.
pub fn read_sound_index(reader: &mut MessageReader<'_>, wide: bool) -> i32 {
    if wide {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    }
}

/// `writePrecacheCount`.
pub fn write_precache_count(buf: &mut SizeBuf, value: i32, wide: bool) {
    write_model_index(buf, value, wide);
}

/// `readPrecacheCount`.
pub fn read_precache_count(reader: &mut MessageReader<'_>, wide: bool) -> i32 {
    if wide {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    }
}
