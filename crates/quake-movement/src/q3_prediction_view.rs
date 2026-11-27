// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 prediction view update.
//! Pure core of `src/movement/q3/prediction.ts` (`updateQ3PredictionView`).

/// PM_SPECTATOR movement type.
pub const PM_SPECTATOR: i32 = 2;
/// PM_INTERMISSION movement type.
pub const PM_INTERMISSION: i32 = 5;
/// PM_SPINTERMISSION movement type.
pub const PM_SPINTERMISSION: i32 = 6;

/// Angle unit scale.
pub const ANGLE_SCALE: f64 = 360.0 / 65536.0;

/// Prediction view update: quantizes command+delta words and clamps pitch.
/// Returns the (possibly unchanged) delta words plus view angles.
pub fn update_q3_prediction_view(
    movement_type: i32,
    delta_words: [i32; 3],
    view_angles: [f64; 3],
    health: f64,
    command_words: [i32; 3],
) -> ([i32; 3], [f64; 3]) {
    if movement_type == PM_INTERMISSION
        || movement_type == PM_SPINTERMISSION
        || (movement_type != PM_SPECTATOR && health <= 0.0)
    {
        return (delta_words, view_angles);
    }
    let mut delta_pitch = delta_words[0];
    let mut pitch = (command_words[0].wrapping_add(delta_pitch) as i16) as i64;
    if pitch > 16000 {
        delta_pitch = 16000i32.wrapping_sub(command_words[0]);
        pitch = 16000;
    } else if pitch < -16000 {
        delta_pitch = (-16000i32).wrapping_sub(command_words[0]);
        pitch = -16000;
    }
    let yaw = (command_words[1].wrapping_add(delta_words[1]) as i16) as i64;
    let roll = (command_words[2].wrapping_add(delta_words[2]) as i16) as i64;
    (
        [delta_pitch, delta_words[1], delta_words[2]],
        [
            pitch as f64 * ANGLE_SCALE,
            yaw as f64 * ANGLE_SCALE,
            roll as f64 * ANGLE_SCALE,
        ],
    )
}
