// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 bounds kernels. Pure core of
//! `src/movement/q2/dimensions.ts`.

/// Player bounds min/max.
pub const PLAYER_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const PLAYER_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Standing height source.
pub const STANDING_HEIGHT: f64 = 56.0;
/// Standing min source.
pub const STANDING_MIN: f64 = -24.0;

/// Character height: min + (source+24)/56 * (max-min).
pub fn character_height(min: f64, max: f64, source_height: f64) -> f64 {
    min + (source_height + 24.0) / 56.0 * (max - min)
}
/// Player height for the default bounds.
pub fn player_height(source_height: f64) -> f64 {
    character_height(PLAYER_MIN[2], PLAYER_MAX[2], source_height)
}
/// Default body height: source 56 -> 32.
pub fn standing_height() -> f64 {
    player_height(STANDING_HEIGHT)
}

#[cfg(test)]
mod q2_bounds_tests {
    use super::*;

    #[test]
    fn bounds() {
        assert_eq!(PLAYER_MIN, [-16.0, -16.0, -24.0]);
        assert_eq!(PLAYER_MAX, [16.0, 16.0, 32.0]);
        assert_eq!(STANDING_HEIGHT, 56.0);
        assert_eq!(player_height(56.0), 56.0);
        assert_eq!(player_height(20.0), 20.0);
        assert_eq!(
            character_height(-24.0, 32.0, 0.0),
            -24.0 + 24.0 / 56.0 * 56.0
        );
        assert_eq!(standing_height(), 56.0);
    }
}
