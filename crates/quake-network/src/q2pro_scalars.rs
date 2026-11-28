// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2Pro scalar wire codecs.
//! Pure core of `src/network/q2/codecs/q2pro-fields.ts`: extension
//! feature gates, signed-23-bit coordinates (delta or absolute
//! frames), varuint64, and fog delta bits. Entity streams build on
//! these and stay in `q2pro_entity`.

use crate::coord::{MessageReader, SizeBuf};

/// Feature gate: `q2proExtensions`.
pub fn q2pro_extensions(revision: i64, flags: i64) -> bool {
    (revision >= 1024 && (flags & 8) != 0) || (revision >= 1025 && (flags & 16) != 0)
}

/// Feature gate: `q2proExtensionsV2`.
pub fn q2pro_extensions_v2(revision: i64, flags: i64) -> bool {
    revision >= 1025 && (flags & 16) != 0
}

/// `readQ2ProInt23`: absolute frame or signed delta (eighths).
pub fn read_q2pro_int23(reader: &mut MessageReader<'_>, previous: i32) -> i32 {
    let word = reader.short();
    if (word & 1) != 0 {
        let high = reader.char() as i32;
        let combined = (word as i32 & 0xffff) | (high << 16);
        combined >> 1
    } else {
        previous + ((word as i32) >> 1)
    }
}

/// `writeQ2ProInt23`.
pub fn write_q2pro_int23(buf: &mut SizeBuf, current: i32, previous: i32) -> Result<(), String> {
    if !(-4194304..=4194303).contains(&current) {
        return Err("Q2PRO coordinate exceeds signed 23-bit range".to_string());
    }
    let delta = current - previous;
    if (-16384..16384).contains(&delta) {
        buf.write_short((delta << 1) as i16);
    } else {
        let value = (current << 1) | 1;
        buf.write_short(value as i16);
        buf.write_byte(((value as u32) >> 16) as u8);
    }
    Ok(())
}

/// `readQ2ProVar64`.
pub fn read_q2pro_var64(reader: &mut MessageReader<'_>) -> Result<u64, String> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    loop {
        if shift >= 70 {
            return Err("Unterminated Q2PRO variable uint64".to_string());
        }
        let byte = reader.byte();
        if reader.badread || (shift == 63 && byte > 1) {
            return Err("Invalid Q2PRO variable uint64".to_string());
        }
        result |= ((byte as u64) & 127) << shift;
        if (byte & 128) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift > 63 {
            return Err("Invalid Q2PRO variable uint64".to_string());
        }
    }
}

/// `writeQ2ProVar64`.
pub fn write_q2pro_var64(buf: &mut SizeBuf, mut value: u64) -> Result<(), String> {
    loop {
        let byte = (value & 127) as u8;
        value >>= 7;
        buf.write_byte(byte | if value != 0 { 128 } else { 0 });
        if value == 0 {
            break;
        }
    }
    Ok(())
}

/// Fog delta bits (`q2proFogBits`).
#[allow(clippy::too_many_arguments)]
pub fn q2pro_fog_bits(
    from_color: &[u8; 3],
    to_color: &[u8; 3],
    from_density: u16,
    to_density: u16,
    from_sky: u16,
    to_sky: u16,
    from_height_density: u16,
    to_height_density: u16,
    from_falloff: u16,
    to_falloff: u16,
    from_start: &[u8; 3],
    to_start: &[u8; 3],
    from_end: &[u8; 3],
    to_end: &[u8; 3],
    from_start_dist: i32,
    to_start_dist: i32,
    from_end_dist: i32,
    to_end_dist: i32,
) -> u8 {
    let differs = |a: &[u8; 3], b: &[u8; 3]| a != b;
    (if differs(from_color, to_color) { 1 } else { 0 })
        | (if from_density != to_density || from_sky != to_sky {
            2
        } else {
            0
        })
        | (if from_height_density != to_height_density {
            4
        } else {
            0
        })
        | (if from_falloff != to_falloff { 8 } else { 0 })
        | (if differs(from_start, to_start) { 16 } else { 0 })
        | (if differs(from_end, to_end) { 32 } else { 0 })
        | (if from_start_dist != to_start_dist {
            64
        } else {
            0
        })
        | (if from_end_dist != to_end_dist { 128 } else { 0 })
}

/// Q2Pro player fog (`Q2ProPlayerFog` in `../state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ProFog {
    pub color: [u8; 3],
    pub density: u16,
    pub sky_factor: u16,
    pub height_density: u16,
    pub height_falloff: u16,
    pub height_start_color: [u8; 3],
    pub height_end_color: [u8; 3],
    pub height_start_distance: i32,
    pub height_end_distance: i32,
}

/// `readQ2ProFog`.
pub fn read_q2pro_fog(reader: &mut MessageReader<'_>, from: &Q2ProFog) -> Q2ProFog {
    let bits = reader.byte();
    let mut to = from.clone();
    let color = |reader: &mut MessageReader<'_>| [reader.byte(), reader.byte(), reader.byte()];
    if bits & 1 != 0 {
        to.color = color(reader);
    }
    if bits & 2 != 0 {
        to.density = reader.short() as u16;
        to.sky_factor = reader.short() as u16;
    }
    if bits & 4 != 0 {
        to.height_density = reader.short() as u16;
    }
    if bits & 8 != 0 {
        to.height_falloff = reader.short() as u16;
    }
    if bits & 16 != 0 {
        to.height_start_color = color(reader);
    }
    if bits & 32 != 0 {
        to.height_end_color = color(reader);
    }
    if bits & 64 != 0 {
        to.height_start_distance = read_q2pro_int23(reader, 0);
    }
    if bits & 128 != 0 {
        to.height_end_distance = read_q2pro_int23(reader, 0);
    }
    to
}

/// `writeQ2ProFog`.
pub fn write_q2pro_fog(buf: &mut SizeBuf, bits: u8, fog: &Q2ProFog) {
    buf.write_byte(bits);
    let color = |buf: &mut SizeBuf, values: &[u8; 3]| {
        for value in values {
            buf.write_byte(*value);
        }
    };
    if bits & 1 != 0 {
        color(buf, &fog.color);
    }
    if bits & 2 != 0 {
        buf.write_short(fog.density as i16);
        buf.write_short(fog.sky_factor as i16);
    }
    if bits & 4 != 0 {
        buf.write_short(fog.height_density as i16);
    }
    if bits & 8 != 0 {
        buf.write_short(fog.height_falloff as i16);
    }
    if bits & 16 != 0 {
        color(buf, &fog.height_start_color);
    }
    if bits & 32 != 0 {
        color(buf, &fog.height_end_color);
    }
    if bits & 64 != 0 {
        let _ = write_q2pro_int23(buf, fog.height_start_distance, 0);
    }
    if bits & 128 != 0 {
        let _ = write_q2pro_int23(buf, fog.height_end_distance, 0);
    }
}

/// `readQ2ProEntityBits`: (number, bits as u32).
pub fn read_q2pro_entity_bits(reader: &mut MessageReader<'_>) -> (u16, u32) {
    let mut bits = reader.byte() as u64;
    for i in 1..=4 {
        if bits & (1u64 << (i * 8 - 1)) != 0 {
            bits |= (reader.byte() as u64) << (i * 8);
        }
    }
    let number = if bits & (1u64 << 8) != 0 {
        reader.short() as u16
    } else {
        reader.byte() as u16
    };
    (number, bits as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coord::{MessageReader, SizeBuf};

    #[test]
    fn var64_roundtrip() {
        for value in [0u64, 1, 127, 128, 16_383, 16_384, u32::MAX as u64, u64::MAX] {
            let mut buf = SizeBuf::new(16);
            write_q2pro_var64(&mut buf, value).expect("write must succeed");
            let written = buf.data[..buf.offset].to_vec();
            let mut reader = MessageReader::new(&written);
            assert_eq!(
                read_q2pro_var64(&mut reader).expect("own encoding must decode"),
                value
            );
        }
    }

    #[test]
    fn var64_truncated_input_errors() {
        // Continuation bit set but the stream ends: must error, not spin
        // on the reader's EOF sentinel.
        let mut reader = MessageReader::new(&[0x80]);
        assert!(read_q2pro_var64(&mut reader).is_err());
        let mut reader = MessageReader::new(&[]);
        assert!(read_q2pro_var64(&mut reader).is_err());
    }
}
