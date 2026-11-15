// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 monster pure decisions (PF_changeyaw / PF_walkmove).
//! Pure core of `src/movement/q1/monsters.ts`: quantized-angle wrap,
//! changeyaw step, close-enough box test, swim destination adjust,
//! walk gates, and the chase-direction table.
//!
//! Trace/write/link orchestration stays host-side.

use crate::constants::{
    Q1_CONTENTS_EMPTY, Q1_FLAG_FLY, Q1_FLAG_ONGROUND, Q1_FLAG_SWIM, Q1_STEP_HEIGHT,
};
use crate::hull::Bounds;

/// Partial-ground flag set when a chase step is abandoned over a gap.
pub const Q1_FLAG_PARTIALGROUND: i32 = 1024;

/// `angleMod`: 65536-quantized angle wrapped to [0, 360).
pub fn angle_mod(angle: f64) -> f64 {
    (360.0 / 65536.0) * (((angle * 65536.0 / 360.0) as i32 & 65535) as f64)
}

/// `PF_changeyaw` step toward the ideal yaw, clamped to `yaw_speed`.
pub fn change_yaw_step(current: f64, ideal: f64, yaw_speed: f64) -> f64 {
    if current == ideal {
        return 0.0;
    }
    let mut movement = ideal - current;
    if ideal > current {
        if movement >= 180.0 {
            movement -= 360.0;
        }
    } else if movement <= -180.0 {
        movement += 360.0;
    }
    if movement > 0.0 {
        movement.min(yaw_speed)
    } else {
        movement.max(-yaw_speed)
    }
}

/// New yaw after a changeyaw step (caller stores it).
pub fn change_yaw_target(current: f64, ideal: f64, yaw_speed: f64) -> f64 {
    angle_mod(current + change_yaw_step(current, ideal, yaw_speed))
}

/// `closeEnough`: target box within `distance` of the self box on all axes.
pub fn close_enough(self_bounds: &Bounds, target_bounds: &Bounds, distance: f64) -> bool {
    target_bounds.min[0] <= self_bounds.max[0] + distance
        && target_bounds.max[0] >= self_bounds.min[0] - distance
        && target_bounds.min[1] <= self_bounds.max[1] + distance
        && target_bounds.max[1] >= self_bounds.min[1] - distance
        && target_bounds.min[2] <= self_bounds.max[2] + distance
        && target_bounds.max[2] >= self_bounds.min[2] - distance
}

/// Swim/fly destination z adjust from vertical error (first attempt only).
/// Returns the adjusted destination z offset applied to the base move.
pub fn swim_z_offset(vertical_error: f64) -> f64 {
    if vertical_error > 40.0 {
        -8.0
    } else if vertical_error < 30.0 {
        8.0
    } else {
        0.0
    }
}

/// Whether the step destination is a swim bail-out (contents EMPTY).
pub fn is_swim_bailout(contents: i32) -> bool {
    contents == Q1_CONTENTS_EMPTY
}

/// `walkMove`/`moveToGoal` gate: onground, fly, or swim.
pub fn is_walk_gated(flags: i32) -> bool {
    flags & (Q1_FLAG_ONGROUND as i32 | Q1_FLAG_FLY as i32 | Q1_FLAG_SWIM as i32) != 0
}

/// Swim/fly step branch flag.
pub fn is_swim_or_fly(flags: i32) -> bool {
    flags & (Q1_FLAG_SWIM as i32 | Q1_FLAG_FLY as i32) != 0
}

/// Diagonal chase direction from grid axes (southwest is 215, not 225).
pub fn chase_diagonal(first: i32, second: i32) -> i32 {
    if first == 0 {
        if second == 90 {
            45
        } else {
            315
        }
    } else if second == 90 {
        135
    } else {
        215
    }
}

/// Primary/secondary chase axes from horizontal error.
pub fn chase_axes(dx: f64, dy: f64) -> (i32, i32) {
    let first = if dx > 10.0 {
        0
    } else if dx < -10.0 {
        180
    } else {
        -1
    };
    let second = if dy < -10.0 {
        270
    } else if dy > 10.0 {
        90
    } else {
        -1
    };
    (first, second)
}

/// Whether a missed step must roll back: partial-ground keeps the move,
/// otherwise the origin is restored. Returns `true` when to keep the move.
pub fn keep_move_on_bottom_fail(partial_ground: bool) -> bool {
    partial_ground
}

/// `stepDirection` revert window: misalignment beyond 45 but inside 315.
pub fn is_misaligned(delta: f64) -> bool {
    delta > 45.0 && delta < 315.0
}

#[cfg(test)]
mod q1_monster_decisions_tests {
    use super::*;

    fn bounds(min: f64, max: f64) -> Bounds {
        Bounds {
            min: [min, min, min],
            max: [max, max, max],
        }
    }

    #[test]
    fn angle_wrap() {
        assert!((angle_mod(0.0) - 0.0).abs() < 0.01);
        assert!((angle_mod(90.0) - 90.0).abs() < 0.01);
        assert!((angle_mod(360.0) - 0.0).abs() < 0.01);
        assert!((angle_mod(450.0) - 90.0).abs() < 0.01);
        assert!((angle_mod(-90.0) - 270.0).abs() < 0.01);
    }

    #[test]
    fn yaw_step_shortest_path() {
        assert_eq!(change_yaw_step(0.0, 90.0, 100.0), 90.0);
        assert_eq!(change_yaw_step(0.0, 90.0, 30.0), 30.0);
        // 200 degrees the long way wraps to -160.
        assert_eq!(change_yaw_step(0.0, 200.0, 1000.0), -160.0);
        assert_eq!(change_yaw_step(10.0, 10.0, 5.0), 0.0);
        let target = change_yaw_target(0.0, 90.0, 30.0);
        assert!((target - 30.0).abs() < 0.01);
    }

    #[test]
    fn close_enough_box() {
        assert!(close_enough(&bounds(0.0, 10.0), &bounds(20.0, 30.0), 15.0));
        assert!(!close_enough(&bounds(0.0, 10.0), &bounds(100.0, 110.0), 15.0));
        assert!(close_enough(&bounds(0.0, 10.0), &bounds(10.0, 20.0), 0.0));
    }

    #[test]
    fn swim_and_gates() {
        assert_eq!(swim_z_offset(50.0), -8.0);
        assert_eq!(swim_z_offset(10.0), 8.0);
        assert_eq!(swim_z_offset(35.0), 0.0);
        assert!(is_swim_bailout(Q1_CONTENTS_EMPTY));
        assert!(is_walk_gated(Q1_FLAG_ONGROUND as i32));
        assert!(is_walk_gated(Q1_FLAG_FLY as i32));
        assert!(!is_walk_gated(0));
        assert!(is_swim_or_fly(Q1_FLAG_SWIM as i32));
        assert!(!is_swim_or_fly(Q1_FLAG_ONGROUND as i32));
        assert_eq!(Q1_STEP_HEIGHT, 18.0);
    }

    #[test]
    fn chase_table() {
        assert_eq!(chase_axes(20.0, 0.0), (0, -1));
        assert_eq!(chase_axes(0.0, 20.0), (-1, 90));
        assert_eq!(chase_axes(-20.0, -20.0), (180, 270));
        assert_eq!(chase_diagonal(0, 90), 45);
        assert_eq!(chase_diagonal(0, 270), 315);
        assert_eq!(chase_diagonal(180, 90), 135);
        assert_eq!(chase_diagonal(180, 270), 215);
        assert!(keep_move_on_bottom_fail(true));
        assert!(!keep_move_on_bottom_fail(false));
        assert!(is_misaligned(100.0));
        assert!(!is_misaligned(45.0));
        assert!(!is_misaligned(315.0));
    }
}
