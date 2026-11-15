// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 particle/damage messages.
//! Port of the svc_particle and svc_damage arms in
//! `writeNetQuakeMessage` (writers) and the matching decode
//! arms in `NetQuakeDecoder.decode`.

use crate::coord::{MessageReader, SizeBuf};
use crate::prfl::read_coord_flags;

/// Writes the svc_particle message (op 18).
pub fn write_particle(buf: &mut SizeBuf, origin: [f64; 3], direction: [f64; 3], count: i32, color: i32) {
    buf.write_byte(18);
    for value in origin {
        buf.write_coord(value as f32);
    }
    for value in direction {
        buf.write_byte((value * 16.0).trunc() as u8);
    }
    buf.write_byte(count as u8);
    buf.write_byte(color as u8);
}

/// Decoded particle.
#[derive(Clone, Debug, PartialEq)]
pub struct Particle {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub count: i32,
    pub color: i32,
}

/// `decode` svc_particle arm.
pub fn read_particle(reader: &mut MessageReader<'_>, flags: i32) -> Particle {
    let origin = [
        read_coord_flags(reader, flags),
        read_coord_flags(reader, flags),
        read_coord_flags(reader, flags),
    ];
    let direction = [
        reader.char() as f64 / 16.0,
        reader.char() as f64 / 16.0,
        reader.char() as f64 / 16.0,
    ];
    Particle {
        origin,
        direction,
        count: reader.byte() as i32,
        color: reader.byte() as i32,
    }
}

/// Writes the svc_damage message (op 19).
pub fn write_damage(buf: &mut SizeBuf, armor: i32, blood: i32, source: [f64; 3]) {
    buf.write_byte(19);
    buf.write_byte(armor as u8);
    buf.write_byte(blood as u8);
    for value in source {
        buf.write_coord(value as f32);
    }
}

/// Decoded damage.
#[derive(Clone, Debug, PartialEq)]
pub struct Damage {
    pub armor: i32,
    pub blood: i32,
    pub source: [f64; 3],
}

/// `decode` svc_damage arm.
pub fn read_damage(reader: &mut MessageReader<'_>, flags: i32) -> Damage {
    Damage {
        armor: reader.byte() as i32,
        blood: reader.byte() as i32,
        source: [
            read_coord_flags(reader, flags),
            read_coord_flags(reader, flags),
            read_coord_flags(reader, flags),
        ],
    }
}

#[cfg(test)]
mod q1_fx_tests {
    use super::*;

    #[test]
    fn particle_roundtrip() {
        let mut buf = SizeBuf::new(32);
        write_particle(&mut buf, [8.0, 16.0, 24.0], [1.0, -0.5, 0.0], 12, 7);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_particle(&mut reader, 0);
        assert_eq!(back.origin, [8.0, 16.0, 24.0]);
        assert_eq!(back.direction[0], 1.0);
        assert_eq!((back.count, back.color), (12, 7));
    }

    #[test]
    fn damage_roundtrip() {
        let mut buf = SizeBuf::new(32);
        write_damage(&mut buf, 25, 30, [1.0, 2.0, 3.0]);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_damage(&mut reader, 0);
        assert_eq!((back.armor, back.blood), (25, 30));
        assert_eq!(back.source, [1.0, 2.0, 3.0]);
    }
}
