// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 sound decode.
//! Port of the svc_sound decode arm in
//! `NetQuakeDecoder.decode` (the inverse of the phase-1115
//! wide writer): field-mask volume/attenuation defaults,
//! the NQ15 packed word, and the origin vector.

use crate::coord::MessageReader;
use crate::prfl::read_coord_flags;
use crate::q1_constants::{SND_ATTENUATION, SND_VOLUME};

/// Decoded sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Sound {
    pub entity: i32,
    pub channel: i32,
    pub index: i32,
    pub volume: i32,
    pub attenuation: f64,
    pub origin: [f64; 3],
}

/// `decode` svc_sound arm.
pub fn decode_q1_sound(reader: &mut MessageReader<'_>, large: bool, flags: i32) -> Q1Sound {
    let mask = reader.byte() as i32;
    let volume = if mask & SND_VOLUME != 0 {
        reader.byte() as i32
    } else {
        255
    };
    let attenuation = if mask & SND_ATTENUATION != 0 {
        reader.byte() as f64 / 64.0
    } else {
        1.0
    };
    let (entity, channel) = if large {
        (reader.short() as u32 as i32 & 0xffff, reader.byte() as i32)
    } else {
        let word = reader.short() as u32 as i32 & 0xffff;
        (word >> 3, word & 7)
    };
    let index = if large {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    };
    let origin = [
        read_coord_flags(reader, flags),
        read_coord_flags(reader, flags),
        read_coord_flags(reader, flags),
    ];
    Q1Sound {
        entity,
        channel,
        index,
        volume,
        attenuation,
        origin,
    }
}

/// `readStaticSoundIndex`: byte (NQ15) or short (wide).
pub fn read_static_sound_index(reader: &mut MessageReader<'_>, version2: bool) -> i32 {
    if version2 {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    }
}
