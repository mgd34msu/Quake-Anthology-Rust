// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player dimensions.
//! Port of `src/movement/q2/dimensions.ts`:
//! player bounds and posture heights.

/// `Q2_PLAYER_BOUNDS` in `src/movement/q2/dimensions.ts`.
pub const Q2_PLAYER_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);

/// Source posture heights relative to the selected character's
/// standing body.
pub fn character_height(min_z: f64, max_z: f64, source_height: f64) -> f64 {
    min_z + ((source_height + 24.0) / 56.0) * (max_z - min_z)
}

/// Q2 standing height.
pub fn standing_height() -> f64 {
    character_height(Q2_PLAYER_BOUNDS.0[2], Q2_PLAYER_BOUNDS.1[2], 32.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q2_dimensions() {
        assert_eq!(Q2_PLAYER_BOUNDS.0, [-16.0, -16.0, -24.0]);
        assert_eq!(standing_height(), 32.0);
        assert_eq!(character_height(-24.0, 32.0, 0.0), -24.0 + 24.0 / 56.0 * 56.0);
    }
}
