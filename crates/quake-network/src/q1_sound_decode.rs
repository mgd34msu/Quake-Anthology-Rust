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
pub fn decode_q1_sound(
    reader: &mut MessageReader<'_>,
    large: bool,
    flags: i32,
) -> Q1Sound {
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
        (
            reader.short() as u32 as i32 & 0xffff,
            reader.byte() as i32,
        )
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

#[cfg(test)]
mod q1_sound_decode_tests {
    use super::*;
    use crate::q1_wide_clientdata::write_wide_sound;

    #[test]
    fn defaults() {
        let mut buf = crate::coord::SizeBuf::new(32);
        write_wide_sound(&mut buf, 5, 1, 9, 255, 1.0, [8.0, 16.0, 24.0], 0);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = decode_q1_sound(&mut reader, false, 0);
        assert_eq!((back.entity, back.channel), (5, 1));
        assert_eq!(back.index, 9);
        assert_eq!((back.volume, back.attenuation), (255, 1.0));
        assert_eq!(back.origin, [8.0, 16.0, 24.0]);
    }

    #[test]
    fn non_defaults() {
        let mut buf = crate::coord::SizeBuf::new(32);
        write_wide_sound(&mut buf, 8192, 2, 300, 128, 0.5, [0.0, 0.0, 0.0], 0);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = decode_q1_sound(&mut reader, true, 0);
        assert_eq!(back.entity, 8192);
        assert_eq!(back.channel, 2);
        assert_eq!(back.index, 300);
        assert_eq!(back.volume, 128);
        assert_eq!(back.attenuation, 0.5);
    }
}
