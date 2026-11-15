// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic air/categorize/jump pure kernels.
//! Pure core of `src/movement/q2/classic.ts` (`PM_AirMove` wish
//! composition, `PM_CatagorizePosition` ground/water sampling,
//! `PM_CheckJump`, and the water-jump part of `PM_CheckSpecialMovement`).
//!
//! Full branch orchestration (tracing, ladder, currents) stays host-side.

use crate::q2_masks::{
    CONTENTS_SLIME, CONTENTS_SOLID, CONTENTS_WATER, MASK_WATER, PMF_DUCKED, PMF_JUMP_HELD,
    PMF_ON_GROUND, PMF_TIME_LAND, PMF_TIME_WATERJUMP, PM_DEAD,
};

/// Classic max/duck speeds.
pub const PM_MAXSPEED: f64 = 300.0;
pub const PM_DUCKSPEED: f64 = 100.0;
/// Ground-jump impulse (and floor).
pub const JUMP_VELOCITY: f64 = 270.0;

/// Wish velocity from forward/right move inputs (z flattened).
pub fn wish_velocity(
    forward: [f64; 3],
    right: [f64; 3],
    forward_move: f64,
    side_move: f64,
) -> [f64; 3] {
    [
        forward[0] * forward_move + right[0] * side_move,
        forward[1] * forward_move + right[1] * side_move,
        0.0,
    ]
}

/// Normalize a wish direction; returns (direction, speed).
pub fn wish_direction(wish: [f64; 3]) -> ([f64; 3], f64) {
    let speed = (wish[0] * wish[0] + wish[1] * wish[1] + wish[2] * wish[2]).sqrt();
    if speed == 0.0 {
        (wish, 0.0)
    } else {
        (
            [wish[0] / speed, wish[1] / speed, wish[2] / speed],
            speed,
        )
    }
}

/// Cap wish speed at duck/max speed; returns the capped speed.
pub fn cap_wish_speed(wish_speed: f64, ducked: bool) -> f64 {
    let cap = if ducked { PM_DUCKSPEED } else { PM_MAXSPEED };
    wish_speed.min(cap)
}

/// Ladder vertical damping: decay toward zero when no vertical wish.
pub fn ladder_vertical(velocity_z: f64, gravity: f64, frametime: f64) -> f64 {
    if velocity_z > 0.0 {
        (velocity_z - gravity * frametime).max(0.0)
    } else {
        (velocity_z + gravity * frametime).min(0.0)
    }
}

/// Fall speed that clears ground while rising fast.
pub const FALLING_CLEAR_SPEED: f64 = 180.0;
/// Landing thresholds and resulting timer values.
pub const LAND_TIME_THRESHOLD: f64 = 200.0;
pub const LAND_HARD_THRESHOLD: f64 = 400.0;
pub const LAND_TIME_SOFT: i32 = 18;
pub const LAND_TIME_HARD: i32 = 25;

/// Landing timer after touching down, or `None` when already grounded.
pub fn landing_time(velocity_z: f64, was_grounded: bool) -> Option<(i32, bool)> {
    if was_grounded {
        return None;
    }
    if velocity_z < -LAND_TIME_THRESHOLD {
        if velocity_z < -LAND_HARD_THRESHOLD {
            Some((LAND_TIME_HARD, true))
        } else {
            Some((LAND_TIME_SOFT, true))
        }
    } else {
        None
    }
}

/// Ground accept: an entity hit with a steep-enough plane, or start-solid.
pub fn ground_accepts(has_entity: bool, normal_z: f64, start_solid: bool) -> bool {
    if !has_entity {
        return false;
    }
    normal_z >= 0.7 || start_solid
}

/// Water sample heights: (sample1, sample2) from view height and mins z.
pub fn water_samples(view_height: f64, mins_z: f64) -> (i32, i32) {
    let sample2 = (view_height - mins_z).trunc() as i32;
    let sample1 = sample2 / 2;
    (sample1, sample2)
}

/// Water level from three contents samples (feet/mid/top), 0..=3.
pub fn water_level(
    feet_contents: i32,
    mid_contents: i32,
    top_contents: i32,
) -> (i32, i32) {
    if feet_contents & MASK_WATER == 0 {
        return (0, 0);
    }
    if mid_contents & MASK_WATER == 0 {
        return (1, feet_contents);
    }
    if top_contents & MASK_WATER == 0 {
        return (2, feet_contents);
    }
    (3, feet_contents)
}

/// Water-jump vertical speed by contents; `None` when sinking too fast.
pub fn water_jump_velocity(water_type: i32, velocity_z: f64) -> Option<f64> {
    if velocity_z <= -300.0 {
        return None;
    }
    if water_type == CONTENTS_WATER {
        Some(100.0)
    } else if water_type == CONTENTS_SLIME {
        Some(80.0)
    } else {
        Some(50.0)
    }
}

/// Jump gate outcome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JumpGate {
    Blocked,
    WaterJump(f64),
    GroundJump,
}

/// `PM_CheckJump` gate decision (timer/held/dead/water/ground order).
pub fn jump_gate(
    pm_flags: i32,
    up_move: i32,
    pm_type: i32,
    water_level: i32,
    water_type: i32,
    velocity_z: f64,
    has_ground: bool,
) -> JumpGate {
    if pm_flags & PMF_TIME_LAND != 0 {
        return JumpGate::Blocked;
    }
    if up_move < 10 {
        return JumpGate::Blocked;
    }
    if pm_flags & PMF_JUMP_HELD != 0 {
        return JumpGate::Blocked;
    }
    if pm_type == PM_DEAD {
        return JumpGate::Blocked;
    }
    if water_level >= 2 {
        match water_jump_velocity(water_type, velocity_z) {
            Some(v) => return JumpGate::WaterJump(v),
            None => return JumpGate::Blocked,
        }
    }
    if !has_ground {
        return JumpGate::Blocked;
    }
    JumpGate::GroundJump
}

/// Ground-jump velocity: impulse with a 270 floor.
pub fn ground_jump_velocity(velocity_z: f64) -> f64 {
    (velocity_z + JUMP_VELOCITY).max(JUMP_VELOCITY)
}

/// Water-jump exit velocity and timer from `PM_CheckSpecialMovement`.
/// Returns (velocity, pm_time) when the ledge check passes.
pub fn waterjump_exit(flat_forward: [f64; 3]) -> ([f64; 3], i32) {
    (
        [
            flat_forward[0] * 50.0,
            flat_forward[1] * 50.0,
            350.0,
        ],
        255,
    )
}

/// Whether the water-jump spot check can pass: solid at the shore, open above.
pub fn waterjump_spot(solid_at_shore: bool, clear_above: bool) -> bool {
    solid_at_shore && clear_above && CONTENTS_SOLID != 0
}

/// `TOUCH` helper: whether contents indicate solid (PM_CheckSpecialMovement).
pub fn is_solid(contents: i32) -> bool {
    contents & CONTENTS_SOLID != 0
}

#[cfg(test)]
mod q2_air_categorize_tests {
    use super::*;
    use crate::q2_masks::PM_NORMAL;

    #[test]
    fn wish_composition() {
        let wish = wish_velocity([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 100.0, 50.0);
        assert_eq!(wish, [100.0, 50.0, 0.0]);
        let (dir, speed) = wish_direction(wish);
        assert!((speed - 111.80339887498948).abs() < 1e-9);
        assert!((dir[0] - 100.0 / speed).abs() < 1e-9);
        assert_eq!(cap_wish_speed(500.0, false), PM_MAXSPEED);
        assert_eq!(cap_wish_speed(500.0, true), PM_DUCKSPEED);
        assert_eq!(cap_wish_speed(50.0, false), 50.0);
        assert_eq!(ladder_vertical(100.0, 800.0, 0.016), 87.2);
        assert_eq!(ladder_vertical(-100.0, 800.0, 0.016), -87.2);
        assert_eq!(ladder_vertical(-5.0, 800.0, 1.0), 0.0);
    }

    #[test]
    fn ground_and_water_sampling() {
        assert_eq!(landing_time(-300.0, false), Some((LAND_TIME_SOFT, true)));
        assert_eq!(landing_time(-500.0, false), Some((LAND_TIME_HARD, true)));
        assert_eq!(landing_time(-100.0, false), None);
        assert_eq!(landing_time(-500.0, true), None);
        assert!(ground_accepts(true, 0.9, false));
        assert!(ground_accepts(true, 0.5, true));
        assert!(!ground_accepts(true, 0.5, false));
        assert!(!ground_accepts(false, 0.9, true));
        assert_eq!(water_samples(56.0, -24.0), (40, 80));
        assert_eq!(water_level(CONTENTS_WATER, 5, CONTENTS_WATER), (1, CONTENTS_WATER));
        assert_eq!(water_level(CONTENTS_WATER, CONTENTS_WATER, 5), (2, CONTENTS_WATER));
        assert_eq!(water_level(CONTENTS_WATER, CONTENTS_WATER, CONTENTS_WATER), (3, CONTENTS_WATER));
        assert_eq!(water_level(5, CONTENTS_WATER, CONTENTS_WATER), (0, 0));
    }

    #[test]
    fn jump_gates() {
        // Landed recently: blocked even with intent.
        assert_eq!(
            jump_gate(PMF_TIME_LAND, 100, PM_NORMAL, 0, 0, 0.0, true),
            JumpGate::Blocked
        );
        // Weak upmove: blocked.
        assert_eq!(
            jump_gate(0, 5, PM_NORMAL, 0, 0, 0.0, true),
            JumpGate::Blocked
        );
        // Held: blocked.
        assert_eq!(
            jump_gate(PMF_JUMP_HELD, 100, PM_NORMAL, 0, 0, 0.0, true),
            JumpGate::Blocked
        );
        // Dead: blocked.
        assert_eq!(
            jump_gate(0, 100, PM_DEAD, 0, 0, 0.0, true),
            JumpGate::Blocked
        );
        // Swimming: contents pick the speed.
        assert_eq!(
            jump_gate(0, 100, PM_NORMAL, 2, CONTENTS_WATER, 0.0, false),
            JumpGate::WaterJump(100.0)
        );
        assert_eq!(
            jump_gate(0, 100, PM_NORMAL, 2, CONTENTS_SLIME, 0.0, false),
            JumpGate::WaterJump(80.0)
        );
        assert_eq!(water_jump_velocity(5, -400.0), None);
        // Airborne: blocked. Grounded: jump with floor.
        assert_eq!(
            jump_gate(0, 100, PM_NORMAL, 0, 0, 0.0, false),
            JumpGate::Blocked
        );
        assert_eq!(
            jump_gate(0, 100, PM_NORMAL, 0, 0, 0.0, true),
            JumpGate::GroundJump
        );
        assert_eq!(ground_jump_velocity(0.0), 270.0);
        assert_eq!(ground_jump_velocity(-100.0), 270.0);
    }

    #[test]
    fn waterjump() {
        let (v, t) = waterjump_exit([0.6, 0.8, 0.0]);
        assert_eq!(v, [30.0, 40.0, 350.0]);
        assert_eq!(t, 255);
        assert!(waterjump_spot(true, true));
        assert!(!waterjump_spot(true, false));
        assert!(!waterjump_spot(false, true));
        assert!(is_solid(CONTENTS_SOLID));
        assert!(!is_solid(0));
        assert_eq!((PMF_DUCKED, PMF_ON_GROUND, PMF_TIME_WATERJUMP), (1, 4, 8));
        assert_eq!(FALLING_CLEAR_SPEED, 180.0);
    }
}
