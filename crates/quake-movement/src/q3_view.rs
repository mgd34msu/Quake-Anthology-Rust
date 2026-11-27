// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 view-angle update.
//! Pure core of `src/movement/q3/view.ts` (`q3ViewAngles`).

/// Word value of the 65536-angle unit.
pub const Q3_ANGLE_SCALE: f64 = 360.0 / 65536.0;

/// Pitch limit in source angle units.
pub const Q3_PITCH_LIMIT: f64 = 16000.0;

/// Port of `q3ViewAngles`: quantizes the command+delta words, clamps pitch,
/// and returns new angles plus the (possibly adjusted) delta.
pub fn q3_view_angles(
    command: [f64; 3],
    delta: [f64; 3],
    previous: [f64; 3],
    health: f64,
    movement_type: i32,
    intermission: &[i32],
) -> ([f64; 3], [f64; 3]) {
    if intermission.contains(&movement_type) || (movement_type != 2 && health <= 0.0) {
        return (previous, delta);
    }
    let mut delta = delta;
    let mut pitch = ((command[0] + delta[0]) as i32 as i16) as f64;
    if pitch > Q3_PITCH_LIMIT {
        delta[0] = (Q3_PITCH_LIMIT - command[0]) as i32 as f64;
        pitch = Q3_PITCH_LIMIT;
    } else if pitch < -Q3_PITCH_LIMIT {
        delta[0] = (-Q3_PITCH_LIMIT - command[0]) as i32 as f64;
        pitch = -Q3_PITCH_LIMIT;
    }
    let yaw = ((command[1] + delta[1]) as i32 as i16) as f64 * Q3_ANGLE_SCALE;
    let roll = ((command[2] + delta[2]) as i32 as i16) as f64 * Q3_ANGLE_SCALE;
    ([pitch * Q3_ANGLE_SCALE, yaw, roll], delta)
}
