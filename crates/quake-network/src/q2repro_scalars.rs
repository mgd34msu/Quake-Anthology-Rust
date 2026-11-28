// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease scalar helpers.
//! Port of the encode/decode helpers in
//! `src/network/q2/codecs/q2repro.ts` (`createRereleaseContext`):
//! alpha/scale/loop encodings and fixed-point clamping.

/// `encodeAlpha` in `src/network/q2/codecs/q2repro.ts`.
pub fn encode_alpha(x: f64) -> i32 {
    if x == 0.0 {
        return 0;
    }
    let v = ((x * 255.0).trunc() as i64).clamp(1, 255);
    v as i32
}

/// `decodeAlpha`.
pub fn decode_alpha(byte: i32) -> f64 {
    if byte == 0 {
        0.0
    } else {
        byte as f64 / 255.0
    }
}

/// `encodeScale` in `src/network/q2/codecs/q2repro.ts`.
pub fn encode_scale(x: f64) -> i32 {
    if x == 0.0 {
        return 0;
    }
    let v = ((x * 16.0).trunc() as i64).clamp(1, 255);
    v as i32
}

/// `decodeScale`.
pub fn decode_scale(byte: i32) -> f64 {
    if byte == 0 {
        0.0
    } else {
        byte as f64 / 16.0
    }
}

/// `encodeLoopVolume`: 255 mirrors the "unset" zero.
pub fn encode_loop_volume(x: f64) -> i32 {
    if x == 0.0 {
        return 0;
    }
    let mut v = ((x * 255.0).trunc() as i64).clamp(0, 255);
    if v == 255 {
        v = 0;
    }
    v as i32
}

pub fn decode_loop_volume(byte: i32) -> f64 {
    if byte == 0 {
        0.0
    } else {
        byte as f64 / 255.0
    }
}

/// Loop attenuation sentinel.
pub const ATTN_LOOP_NONE: f64 = -1.0;

/// `encodeLoopAttenuation`.
pub fn encode_loop_attenuation(x: f64) -> i32 {
    if x == ATTN_LOOP_NONE {
        return 192;
    }
    let mut v = ((x * 64.0).trunc() as i64).clamp(0, 255);
    if v == 192 {
        v = 0;
    }
    v as i32
}

pub fn decode_loop_attenuation(byte: i32) -> f64 {
    if byte == 192 {
        ATTN_LOOP_NONE
    } else {
        byte as f64 / 64.0
    }
}

/// `clampInt16`.
pub fn clamp_int16(x: i64) -> i32 {
    x.clamp(-32768, 32767) as i32
}

/// `encodeFixed16`.
pub fn encode_fixed16(x: f64, scale: f64) -> i32 {
    clamp_int16((x * scale).trunc() as i64)
}

/// `decodeFixed16`.
pub fn decode_fixed16(value: i32, scale: f64) -> f64 {
    value as f64 / scale
}
