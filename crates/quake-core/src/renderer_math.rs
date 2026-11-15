// SPDX-License-Identifier: GPL-2.0-or-later
//! Renderer lookup and fast-normalization math.
//! Port of `src/core/renderer-math.ts` (id Software `tr_init.c` `q_math.c`).

use quake_contracts::math::Vec3;

use crate::math::{dot3, scale3};
use crate::numeric::{bits_to_float32, float32_to_bits};

#[path = "rendmath_goldens.rs"]
mod rendmath_goldens;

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
    inverse = inverse * correction;
    inverse
}

/// `q_math.c` `VectorNormalizeFast` with the original single `Q_rsqrt` iteration.
pub fn normalize_fast3(value: Vec3) -> Vec3 {
    scale3(value, inverse_sqrt32(dot3(value, value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    fn format_js_number(value: f64) -> String {
        if value.is_nan() {
            return "NaN".to_string();
        }
        if value == f64::INFINITY {
            return "Infinity".to_string();
        }
        if value == f64::NEG_INFINITY {
            return "-Infinity".to_string();
        }
        if value == 0.0 {
            return "0".to_string();
        }
        let magnitude = value.abs();
        if magnitude >= 1e-6 && magnitude < 1e21 {
            format!("{value}")
        } else {
            let scientific = format!("{value:e}");
            if scientific.contains("e-") {
                scientific
            } else {
                scientific.replace('e', "e+")
            }
        }
    }

    fn num(value: f32) -> String {
        format_js_number(value as f64)
    }

    fn run_case(case: &rendmath_goldens::RendMathCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "sine-table" => {
                let table = (0..1024)
                    .map(|index| num(renderer_sine(index)))
                    .collect::<Vec<_>>()
                    .join(",");
                obs.push(("table".to_string(), table));
            }
            "sine-index" => {
                for (key, index) in [
                    ("neg1", -1),
                    ("wrap", 1024),
                    ("negwrap", -1025),
                    ("zero", 0),
                    ("max32", i32::MAX),
                    ("min32", i32::MIN),
                    ("mask1", 2049),
                ] {
                    obs.push((key.to_string(), num(renderer_sine(index))));
                }
            }
            "rsqrt" => {
                #[allow(clippy::approx_constant)]
                let values = [
                    ("one", 1.0),
                    ("four", 4.0),
                    ("quarter", 0.25),
                    ("two", 2.0),
                    ("hundred", 100.0),
                    ("zero", 0.0),
                    ("huge", 1e10),
                    ("tiny", 1e-10),
                    ("pi", 3.14159),
                    ("neg", -1.0),
                ];
                for (key, value) in values {
                    obs.push((key.to_string(), num(inverse_sqrt32(value))));
                }
            }
            "normalize-fast" => {
                for (key, xyz) in [
                    ("unit-x", (1.0, 0.0, 0.0)),
                    ("zero", (0.0, 0.0, 0.0)),
                    ("pythag", (3.0, 4.0, 0.0)),
                    ("ones", (1.0, 1.0, 1.0)),
                    ("mixed", (-2.0, 5.0, -7.0)),
                    ("small", (0.001, 0.002, 0.003)),
                    ("neg", (-5.0, -12.0, 0.0)),
                ] {
                    let v = normalize_fast3(vec3(xyz.0 as f32, xyz.1 as f32, xyz.2 as f32));
                    obs.push((
                        key.to_string(),
                        format!("{},{},{}", num(v.x), num(v.y), num(v.z)),
                    ));
                }
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn rendmath_goldens() {
        for &case in rendmath_goldens::RENDMATH_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "rendmath case {}", case.name);
        }
    }
}
