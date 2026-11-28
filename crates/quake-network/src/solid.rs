// SPDX-License-Identifier: GPL-2.0-or-later
//! q2proto solid box encoding; solid box encoding follows negotiated
//! protocol and game API.
//! Port of `src/network/q2/solid.ts`.

use quake_contracts::protocol::{Q2ProtocolIdentity, Q2SolidEncoding};

pub fn q2_solid_encoding(protocol: &Q2ProtocolIdentity, extended_game: bool) -> Q2SolidEncoding {
    match protocol {
        Q2ProtocolIdentity::Q2Classic { .. } => Q2SolidEncoding::Short,
        Q2ProtocolIdentity::Q2R1Q2 { revision, .. } => {
            if *revision >= 1905 {
                Q2SolidEncoding::R1Q2
            } else {
                Q2SolidEncoding::Short
            }
        }
        Q2ProtocolIdentity::Q2Q2Pro { .. } => {
            if extended_game {
                Q2SolidEncoding::Q2ProV2
            } else {
                Q2SolidEncoding::R1Q2
            }
        }
        _ => Q2SolidEncoding::Q2ProV2,
    }
}

fn clamp(value: f64, minimum: f64, maximum: f64) -> i64 {
    (value.trunc() as i64).clamp(minimum as i64, maximum as i64)
}

pub fn pack_q2_solid(min: (f64, f64, f64), max: (f64, f64, f64), encoding: Q2SolidEncoding) -> u32 {
    match encoding {
        Q2SolidEncoding::Short => {
            (clamp(max.0 / 8.0, 1.0, 31.0) as u32)
                | ((clamp(-min.2 / 8.0, 1.0, 31.0) as u32) << 5)
                | ((clamp((max.2 + 32.0) / 8.0, 1.0, 63.0) as u32) << 10)
        }
        Q2SolidEncoding::R1Q2 => {
            clamp(max.0, 1.0, 255.0) as u32
                | ((clamp(-min.2, 0.0, 255.0) as u32) << 8)
                | (((max.2 + 32768.0) as f32 as f64).trunc() as u32).clamp(0, 65535) << 16
        }
        Q2SolidEncoding::Q2ProV2 => {
            clamp(max.0, 1.0, 255.0) as u32
                | ((clamp(max.1, 1.0, 255.0) as u32) << 8)
                | ((clamp(-min.2, 0.0, 255.0) as u32) << 16)
                | (((max.2 + 32.0) as f32 as f64).trunc() as u32).clamp(0, 255) << 24
        }
    }
}

pub fn unpack_q2_solid(
    solid: u32,
    encoding: Q2SolidEncoding,
) -> ((f64, f64, f64), (f64, f64, f64)) {
    let x = if encoding == Q2SolidEncoding::Short {
        (solid & 31) * 8
    } else {
        solid & 255
    };
    let y = if encoding == Q2SolidEncoding::Q2ProV2 {
        (solid >> 8) & 255
    } else {
        x
    };
    let down = match encoding {
        Q2SolidEncoding::Short => ((solid >> 5) & 31) * 8,
        Q2SolidEncoding::R1Q2 => (solid >> 8) & 255,
        Q2SolidEncoding::Q2ProV2 => (solid >> 16) & 255,
    };
    let up: i64 = match encoding {
        Q2SolidEncoding::Short => ((solid >> 10) & 63) as i64 * 8 - 32,
        Q2SolidEncoding::R1Q2 => ((solid >> 16) & 65535) as i64 - 32768,
        Q2SolidEncoding::Q2ProV2 => ((solid >> 24) & 255) as i64 - 32,
    };
    (
        (
            -(x as i64) as f64,
            -(y as i64) as f64,
            -(down as i64) as f64,
        ),
        (x as f64, y as f64, up as f64),
    )
}
