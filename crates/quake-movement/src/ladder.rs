// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 ladder move.
//! Port of `ladderMove` in `src/movement/q3/move.ts`.

use quake_contracts::math::{vec3, Vec3};

use crate::constants::PhysicsPreset;

/// Ladder move: vertical wish controls climb, horizontal is damped.
/// Returns the new velocity; the caller decides `ladder` from the
/// Q3 `SURF_LADDER` trace flag.
pub fn ladder_move(velocity: Vec3, wish: Vec3, preset: &PhysicsPreset, frame_seconds: f32) -> Vec3 {
    let speed = 200.0f32;
    let mut out = vec3(0.0, 0.0, 0.0);
    // Horizontal: wish projected onto XY, scaled to ladder speed.
    let horizontal = wish.x * wish.x + wish.y * wish.y;
    if horizontal > 0.001 {
        let scale = speed / horizontal.sqrt();
        out.x = wish.x * scale;
        out.y = wish.y * scale;
    }
    // Vertical: wish Z drives climb, gravity is ignored on ladders.
    out.z = wish.z * speed / 200.0 * (preset.jump_velocity / 270.0).max(0.5);
    // Damp existing velocity toward the ladder wish (fast response).
    let blend = (frame_seconds * 20.0).min(1.0);
    vec3(
        velocity.x + (out.x - velocity.x) * blend,
        velocity.y + (out.y - velocity.y) * blend,
        velocity.z + (out.z - velocity.z) * blend,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climbs_when_wishing_up() {
        let preset = PhysicsPreset::q3();
        let velocity = ladder_move(vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 1.0), &preset, 0.1);
        assert!(velocity.z > 0.0);
    }

    #[test]
    fn descends_when_wishing_down() {
        let preset = PhysicsPreset::q3();
        let velocity = ladder_move(vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, -1.0), &preset, 0.1);
        assert!(velocity.z < 0.0);
    }
}
