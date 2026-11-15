// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2Pro entity delta codec.
//! Pure core of `writeQ2ProEntity` and `readQ2ProEntity` in
//! `src/network/q2/codecs/q2pro-fields.ts`: byte/word/long width
//! selection, origin/angle streams, and the extension gates built
//! on `q2pro_scalars`.

use crate::coord::{MessageReader, SizeBuf};
use crate::q2pro_scalars::{q2pro_extensions, q2pro_extensions_v2, read_q2pro_int23, write_q2pro_int23};

/// Wire entity state (`EntityStateT` in `../state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityState {
    pub number: i32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub old_origin: [f64; 3],
    pub modelindex: i32,
    pub modelindex2: i32,
    pub modelindex3: i32,
    pub modelindex4: i32,
    pub frame: i32,
    pub skinnum: i32,
    pub effects: i32,
    pub renderfx: i32,
    pub solid: i32,
    pub sound: i32,
    pub event: i32,
    pub alpha: f64,
    pub scale: f64,
    pub loop_volume: f64,
    pub loop_attenuation: f64,
    pub morefx: i32,
}

impl Default for EntityState {
    fn default() -> Self {
        Self {
            number: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            old_origin: [0.0; 3],
            modelindex: 0,
            modelindex2: 0,
            modelindex3: 0,
            modelindex4: 0,
            frame: 0,
            skinnum: 0,
            effects: 0,
            renderfx: 0,
            solid: 0,
            sound: 0,
            event: 0,
            alpha: 0.0,
            scale: 0.0,
            loop_volume: 0.0,
            loop_attenuation: 0.0,
            morefx: 0,
        }
    }
}

const ORIGIN_BITS: [u64; 3] = [1, 2, 512];
const ANGLE_BITS: [u64; 3] = [1024, 4, 8];
const MODEL_BITS: [u64; 4] = [2048, 1048576, 2097152, 4194304];
const NUMBER16: u64 = 256;
const ANGLE16: u64 = 8192;
const MODEL16: u64 = 268435456;
const MORE_FX8: u64 = 536870912;
const ALPHA: u64 = 1073741824;
const SCALE: u64 = 4294967296;
const MORE_FX16: u64 = 8589934592;

fn width(value: i32, byte: u64, word: u64) -> u64 {
    if (value as u32) < 256 {
        byte
    } else if (value as u32) < 65536 {
        word
    } else {
        byte | word
    }
}

fn write_width(buf: &mut SizeBuf, bits: u64, value: i32, byte: u64, word: u64) {
    if bits & (byte | word) == (byte | word) {
        buf.write_long(value);
    } else if bits & byte != 0 {
        buf.write_byte(value as u8);
    } else if bits & word != 0 {
        buf.write_short(value as i16);
    }
}

fn read_width(reader: &mut MessageReader<'_>, bits: u64, previous: i32, byte: u64, word: u64) -> i32 {
    if bits & (byte | word) == (byte | word) {
        reader.long()
    } else if bits & byte != 0 {
        reader.byte() as i32
    } else if bits & word != 0 {
        reader.short() as u16 as i32
    } else {
        previous
    }
}

fn write_angle(buf: &mut SizeBuf, value: f64) {
    let byte = ((value * 256.0) / 360.0).trunc() as i64 & 0xff;
    buf.write_byte(byte as u8);
}

fn write_angle16(buf: &mut SizeBuf, value: f64) {
    let masked = (((value * 65536.0) / 360.0).trunc() as i64 & 0xffff) as i16;
    buf.write_short(masked);
}

/// `writeQ2ProEntity`.
pub fn write_q2pro_entity(
    buf: &mut SizeBuf,
    revision: i64,
    flags: i64,
    from: &EntityState,
    to: &EntityState,
    force: bool,
    new_entity: bool,
) -> Result<bool, String> {
    if !(1..8191).contains(&to.number) {
        return Err("Q2PRO entity number outside source range".to_string());
    }
    let extended = q2pro_extensions(revision, flags);
    let v2 = q2pro_extensions_v2(revision, flags);
    let mut bits: u64 = 0;
    for i in 0..3 {
        if from.origin[i] != to.origin[i] {
            bits |= ORIGIN_BITS[i];
        }
        if from.angles[i] != to.angles[i] {
            bits |= ANGLE_BITS[i];
        }
    }
    if bits & (ANGLE_BITS[0] | ANGLE_BITS[1] | ANGLE_BITS[2]) != 0 && revision >= 1018 {
        bits |= ANGLE16;
    }
    let old_models = [from.modelindex, from.modelindex2, from.modelindex3, from.modelindex4];
    let models = [to.modelindex, to.modelindex2, to.modelindex3, to.modelindex4];
    for i in 0..4 {
        if old_models[i] != models[i] {
            bits |= MODEL_BITS[i];
            if models[i] > 255 {
                bits |= MODEL16;
            }
        }
    }
    if from.frame != to.frame {
        bits |= if to.frame < 256 { 16 } else { 131072 };
    }
    if from.skinnum != to.skinnum {
        bits |= width(to.skinnum, 65536, 33554432);
    }
    if from.effects != to.effects {
        bits |= width(to.effects, 16384, 524288);
    }
    if from.renderfx != to.renderfx {
        bits |= width(to.renderfx, 4096, 262144);
    }
    if from.morefx != to.morefx {
        bits |= width(to.morefx, MORE_FX8, MORE_FX16);
    }
    if from.alpha != to.alpha {
        bits |= ALPHA;
    }
    if from.scale != to.scale {
        bits |= SCALE;
    }
    if !extended && bits & (MODEL16 | MORE_FX8 | MORE_FX16 | ALPHA | SCALE) != 0 {
        return Err("Q2PRO entity needs negotiated game extensions".to_string());
    }
    if from.solid != to.solid {
        bits |= 134217728;
    }
    if to.event != 0 {
        bits |= 32;
    }
    let volume_changed = from.loop_volume != to.loop_volume;
    let attenuation_changed = from.loop_attenuation != to.loop_attenuation;
    if from.sound != to.sound || volume_changed || attenuation_changed {
        bits |= 67108864;
    }
    if !extended && (to.sound > 255 || volume_changed || attenuation_changed) {
        return Err("Q2PRO looping sound needs negotiated game extensions".to_string());
    }
    let old_origin_changed = from.old_origin != to.old_origin;
    if new_entity || ((to.renderfx & 128) != 0 && (revision < 1017 || old_origin_changed)) {
        bits |= 16777216;
    }
    if bits == 0 && !force {
        return Ok(false);
    }
    if to.number >= 256 {
        bits |= NUMBER16;
    }
    for i in (1..=4).rev() {
        if bits >> (i * 8) != 0 {
            bits |= 1u64 << (i * 8 - 1);
        }
    }
    buf.write_byte((bits & 255) as u8);
    for i in 1..=4 {
        if bits & (1u64 << (i * 8 - 1)) != 0 {
            buf.write_byte((bits >> (i * 8)) as u8);
        }
    }
    if bits & NUMBER16 != 0 {
        buf.write_short(to.number as i16);
    } else {
        buf.write_byte(to.number as u8);
    }
    for i in 0..4 {
        if bits & MODEL_BITS[i] != 0 {
            if bits & MODEL16 != 0 {
                buf.write_short(models[i] as i16);
            } else {
                buf.write_byte(models[i] as u8);
            }
        }
    }
    if bits & 16 != 0 {
        buf.write_byte(to.frame as u8);
    } else if bits & 131072 != 0 {
        buf.write_short(to.frame as i16);
    }
    write_width(buf, bits, to.skinnum, 65536, 33554432);
    write_width(buf, bits, to.effects, 16384, 524288);
    write_width(buf, bits, to.renderfx, 4096, 262144);
    for i in 0..3 {
        if bits & ORIGIN_BITS[i] != 0 {
            let current = (to.origin[i] * 8.0).trunc() as i32;
            if v2 {
                write_q2pro_int23(buf, current, (from.origin[i] * 8.0).trunc() as i32)?;
            } else {
                buf.write_short(current as i16);
            }
        }
    }
    for i in 0..3 {
        if bits & ANGLE_BITS[i] != 0 {
            if bits & ANGLE16 != 0 {
                write_angle16(buf, to.angles[i]);
            } else {
                write_angle(buf, to.angles[i]);
            }
        }
    }
    if bits & 16777216 != 0 {
        for value in to.old_origin {
            if v2 {
                write_q2pro_int23(buf, (value * 8.0).trunc() as i32, 0)?;
            } else {
                buf.write_short((value * 8.0).trunc() as i16);
            }
        }
    }
    if bits & 67108864 != 0 {
        if extended {
            buf.write_short((to.sound | if volume_changed { 16384 } else { 0 } | if attenuation_changed { 32768 } else { 0 }) as i16);
            if volume_changed {
                buf.write_byte((to.loop_volume * 255.0).trunc() as u8);
            }
            if attenuation_changed {
                buf.write_byte(if to.loop_attenuation == -1.0 {
                    192
                } else {
                    (to.loop_attenuation * 64.0).trunc() as u8
                });
            }
        } else {
            buf.write_byte(to.sound as u8);
        }
    }
    if bits & 32 != 0 {
        buf.write_byte(to.event as u8);
    }
    if bits & 134217728 != 0 {
        buf.write_long(to.solid);
    }
    write_width(buf, bits, to.morefx, MORE_FX8, MORE_FX16);
    if bits & ALPHA != 0 {
        buf.write_byte(if to.alpha == 0.0 {
            0
        } else {
            (to.alpha * 255.0).trunc().clamp(1.0, 255.0) as u8
        });
    }
    if bits & SCALE != 0 {
        buf.write_byte(if to.scale == 0.0 {
            0
        } else {
            (to.scale * 16.0).trunc().clamp(1.0, 255.0) as u8
        });
    }
    Ok(true)
}

/// `readQ2ProEntity`.
#[allow(clippy::too_many_arguments)]
pub fn read_q2pro_entity(
    reader: &mut MessageReader<'_>,
    revision: i64,
    flags: i64,
    from: &EntityState,
    to: &mut EntityState,
    number: i32,
    bit_number: u32,
) {
    let bits = bit_number as u64;
    let extended = q2pro_extensions(revision, flags);
    let v2 = q2pro_extensions_v2(revision, flags);
    let mut next = from.clone();
    next.number = number;
    next.event = 0;
    let model = |reader: &mut MessageReader<'_>| -> i32 {
        if extended && bits & MODEL16 != 0 {
            reader.short() as u16 as i32
        } else {
            reader.byte() as i32
        }
    };
    if bits & 2048 != 0 {
        next.modelindex = model(reader);
    }
    if bits & 1048576 != 0 {
        next.modelindex2 = model(reader);
    }
    if bits & 2097152 != 0 {
        next.modelindex3 = model(reader);
    }
    if bits & 4194304 != 0 {
        next.modelindex4 = model(reader);
    }
    if bits & 16 != 0 {
        next.frame = reader.byte() as i32;
    } else if bits & 131072 != 0 {
        next.frame = reader.short() as u16 as i32;
    }
    next.skinnum = read_width(reader, bits, next.skinnum, 65536, 33554432);
    next.effects = read_width(reader, bits, next.effects, 16384, 524288);
    next.renderfx = read_width(reader, bits, next.renderfx, 4096, 262144);
    for i in 0..3 {
        if bits & ORIGIN_BITS[i] != 0 {
            next.origin[i] = if v2 {
                read_q2pro_int23(reader, (from.origin[i] * 8.0).trunc() as i32) as f64 / 8.0
            } else {
                reader.short() as f64 / 8.0
            };
        }
    }
    for i in 0..3 {
        if bits & ANGLE_BITS[i] != 0 {
            next.angles[i] = if bits & ANGLE16 != 0 {
                reader.short() as f64 * (360.0 / 65536.0)
            } else {
                (reader.char() as f64) * (360.0 / 256.0)
            };
        }
    }
    if bits & 16777216 != 0 {
        for i in 0..3 {
            next.old_origin[i] = if v2 {
                read_q2pro_int23(reader, 0) as f64 / 8.0
            } else {
                reader.short() as f64 / 8.0
            };
        }
    }
    if bits & 67108864 != 0 {
        if extended {
            let sound = reader.short() as u16 as u32;
            next.sound = (sound & 16383) as i32;
            if sound & 16384 != 0 {
                next.loop_volume = reader.byte() as f64 / 255.0;
            }
            if sound & 32768 != 0 {
                let value = reader.byte();
                next.loop_attenuation = if value == 192 { -1.0 } else { value as f64 / 64.0 };
            }
        } else {
            next.sound = reader.byte() as i32;
        }
    }
    if bits & 32 != 0 {
        next.event = reader.byte() as i32;
    }
    if bits & 134217728 != 0 {
        next.solid = reader.long();
    }
    next.morefx = read_width(reader, bits, next.morefx, MORE_FX8, MORE_FX16);
    if bits & ALPHA != 0 {
        next.alpha = reader.byte() as f64 / 255.0;
    }
    if bits & SCALE != 0 {
        next.scale = reader.byte() as f64 / 16.0;
    }
    *to = next;
}

#[cfg(test)]
mod q2pro_entity_tests {
    use super::*;

    #[test]
    fn origin_delta_roundtrip() {
        let from = EntityState::default();
        let mut to = from.clone();
        to.number = 3;
        to.origin = [8.0, -16.0, 24.0];
        to.frame = 7;
        let mut buf = SizeBuf::new(64);
        assert!(write_q2pro_entity(&mut buf, 1024, 0, &from, &to, false, true).unwrap());
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let (number, bits) = crate::q2pro_scalars::read_q2pro_entity_bits(&mut reader);
        let mut back = from.clone();
        read_q2pro_entity(&mut reader, 1024, 0, &from, &mut back, number as i32, bits);
        assert_eq!(back.number, 3);
        assert_eq!(back.origin, to.origin);
        assert_eq!(back.frame, 7);
    }

    #[test]
    fn no_change_skips() {
        let from = EntityState { number: 3, ..Default::default() };
        let mut buf = SizeBuf::new(8);
        assert!(!write_q2pro_entity(&mut buf, 1024, 0, &from, &from, false, false).unwrap());
        assert!(write_q2pro_entity(&mut buf, 1024, 0, &from, &from, true, false).unwrap());
    }

    #[test]
    fn bad_number() {
        let mut buf = SizeBuf::new(8);
        let to = EntityState { number: 0, ..Default::default() };
        assert!(write_q2pro_entity(&mut buf, 1024, 0, &EntityState::default(), &to, true, true).is_err());
    }
}
