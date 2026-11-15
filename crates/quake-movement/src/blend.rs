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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_accumulator_adopts_color() {
        let mut blend = [0.0; 4];
        g_add_blend(&mut blend, 1.0, 0.5, 0.0, 0.25);
        assert_eq!(blend, [1.0, 0.5, 0.0, 0.25]);
    }

    #[test]
    fn second_emission_blends_toward_alpha() {
        let mut blend = [1.0, 0.0, 0.0, 0.5];
        g_add_blend(&mut blend, 0.0, 1.0, 0.0, 0.5);
        assert_eq!(blend, [0.6666666666666666, 0.33333333333333337, 0.0, 0.75]);
    }

    #[test]
    fn nonpositive_alpha_noops() {
        let mut blend = [1.0, 2.0, 3.0, 0.5];
        g_add_blend(&mut blend, 9.0, 9.0, 9.0, 0.0);
        assert_eq!(blend, [1.0, 2.0, 3.0, 0.5]);
        g_add_blend(&mut blend, 9.0, 9.0, 9.0, -1.0);
        assert_eq!(blend, [1.0, 2.0, 3.0, 0.5]);
    }
}
