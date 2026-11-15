// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 damage blend interpolation.
//! Port of `src/app/bootstrap/q2-damage-blend.ts` (`interpolateQ2DamageBlend`):
//! float32-rounded componentwise blending. The DrawBatch emission stays
//! with the render pipeline.

use quake_contracts::math::Vec4;

fn round(value: f32) -> f32 {
    f32::from_le_bytes(value.to_le_bytes())
}

/// `interpolateQ2DamageBlend`.
pub fn interpolate_q2_damage_blend(previous: Option<Vec4>, current: Vec4, fraction: f32) -> Vec4 {
    let Some(previous) = previous else { return current };
    if previous.w == 0.0 {
        return current;
    }
    let component = |before: f32, after: f32| round(before + round(round(after - before) * fraction));
    Vec4 {
        x: component(previous.x, current.x),
        y: component(previous.y, current.y),
        z: component(previous.z, current.z),
        w: component(previous.w, current.w),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec4;

    #[test]
    fn missing_or_zero_previous_returns_current() {
        let current = vec4(1.0, 0.5, 0.25, 1.0);
        assert_eq!(interpolate_q2_damage_blend(None, current, 0.5), current);
        assert_eq!(
            interpolate_q2_damage_blend(Some(vec4(0.0, 0.0, 0.0, 0.0)), current, 0.5),
            current
        );
    }

    #[test]
    fn blends_components() {
        let blended = interpolate_q2_damage_blend(
            Some(vec4(0.0, 0.0, 0.0, 1.0)),
            vec4(1.0, 1.0, 1.0, 0.5),
            0.5,
        );
        assert_eq!(blended.x, 0.5);
        assert_eq!(blended.w, 0.75);
        // Full blend reaches the current value.
        let full = interpolate_q2_damage_blend(Some(vec4(0.0, 0.0, 0.0, 1.0)), vec4(2.0, 3.0, 4.0, 5.0), 1.0);
        assert_eq!(full, vec4(2.0, 3.0, 4.0, 5.0));
    }
}
