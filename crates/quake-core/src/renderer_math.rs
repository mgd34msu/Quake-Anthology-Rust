// SPDX-License-Identifier: GPL-2.0-or-later
//! Renderer lookup and fast-normalization math.
//! Port of `src/core/renderer-math.ts` (id Software `tr_init.c` `q_math.c`).

use quake_contracts::math::Vec3;

use crate::math::{dot3, scale3};
use crate::numeric::{bits_to_float32, float32_to_bits};

const FUNCTION_TABLE_SIZE: i32 = 1024;
const FUNCTION_TABLE_MASK: i32 = FUNCTION_TABLE_SIZE - 1;

fn build_sine_table() -> [f32; 1024] {
    let mut table = [0.0f32; 1024];
    for (index, entry) in table.iter_mut().enumerate() {
        let degrees = ((index as f64 * 360.0) / 1023.0) as f32;
        *entry = ((degrees as f64 * std::f64::consts::PI) / 180.0).sin() as f32;
    }
    table
}

fn sine_table() -> &'static [f32; 1024] {
    static TABLE: std::sync::OnceLock<[f32; 1024]> = std::sync::OnceLock::new();
    TABLE.get_or_init(build_sine_table)
}

/// Returns `tr.sinTable[index & 1023]`.
///
/// The TS validates that the index is a safe signed 32-bit integer; the
/// Rust `i32` parameter guarantees that by construction.
pub fn renderer_sine(index: i32) -> f32 {
    sine_table()[(index & FUNCTION_TABLE_MASK) as usize]
}

/// `q_math.c` `Q_rsqrt` with the original 32-bit alias and one refinement.
pub fn inverse_sqrt32(square: f32) -> f32 {
    let source_bits = float32_to_bits(square) as i32;
    let approximate_bits = 0x5f3759dfi32.wrapping_sub(source_bits >> 1);
    let mut inverse = bits_to_float32(approximate_bits as u32);
    let half_square = square * 0.5;
    let half_times_inverse = half_square * inverse;
    let correction_product = half_times_inverse * inverse;
    let correction = 1.5 - correction_product;
    inverse *= correction;
    inverse
}

/// `q_math.c` `VectorNormalizeFast` with the original single `Q_rsqrt` iteration.
pub fn normalize_fast3(value: Vec3) -> Vec3 {
    scale3(value, inverse_sqrt32(dot3(value, value)))
}
