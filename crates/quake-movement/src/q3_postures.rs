// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 postures.
//! Pure core of `src/movement/q3/postures.ts`.

/// Source standing bounds min/max.
pub const STANDING_MIN: [f64; 3] = [-15.0, -15.0, -24.0];
pub const STANDING_MAX: [f64; 3] = [15.0, 15.0, 32.0];
/// Standing view height.
pub const STANDING_VIEW_HEIGHT: f64 = 26.0;
/// Crouched bounds max and view height.
pub const CROUCHED_MAX: [f64; 3] = [15.0, 15.0, 16.0];
pub const CROUCHED_VIEW_HEIGHT: f64 = 12.0;
/// Dead bounds max and view height.
pub const DEAD_MAX: [f64; 3] = [15.0, 15.0, -8.0];
pub const DEAD_VIEW_HEIGHT: f64 = -16.0;
/// Invulnerability expanded sphere min/max.
pub const INVULN_MIN: [f64; 3] = [-42.0, -42.0, -42.0];
pub const INVULN_MAX: [f64; 3] = [42.0, 42.0, 42.0];

/// Invulnerability pose: expanded sphere when admitted, else crouched.
/// Always crouched with the crouched view height.
pub fn q3_invulnerability_pose(expanded: bool) -> ([f64; 3], [f64; 3], f64, bool) {
    if expanded {
        (INVULN_MIN, INVULN_MAX, CROUCHED_VIEW_HEIGHT, true)
    } else {
        (STANDING_MIN, CROUCHED_MAX, CROUCHED_VIEW_HEIGHT, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posture_tables() {
        assert_eq!(STANDING_MIN, [-15.0, -15.0, -24.0]);
        assert_eq!(STANDING_MAX, [15.0, 15.0, 32.0]);
        assert_eq!(STANDING_VIEW_HEIGHT, 26.0);
        assert_eq!(CROUCHED_VIEW_HEIGHT, 12.0);
        assert_eq!(DEAD_VIEW_HEIGHT, -16.0);
        assert_eq!(INVULN_MAX, [42.0, 42.0, 42.0]);
    }

    #[test]
    fn invulnerability_pose_selects() {
        assert_eq!(q3_invulnerability_pose(true), (INVULN_MIN, INVULN_MAX, 12.0, true));
        assert_eq!(q3_invulnerability_pose(false), (STANDING_MIN, CROUCHED_MAX, 12.0, true));
    }
}
