// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 color blend.
//! Pure core of `src/movement/q2/math.ts` (`G_AddBlend`).

/// Adds an `(r, g, b, a)` emission into a blend accumulator, in place.
pub fn g_add_blend(blend: &mut [f64; 4], r: f64, g: f64, b: f64, a: f64) {
    if a <= 0.0 {
        return;
    }
    let alpha = blend[3] + (1.0 - blend[3]) * a;
    let fraction = blend[3] / alpha;
    blend[0] = blend[0] * fraction + r * (1.0 - fraction);
    blend[1] = blend[1] * fraction + g * (1.0 - fraction);
    blend[2] = blend[2] * fraction + b * (1.0 - fraction);
    blend[3] = alpha;
}
