// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon hand grip.
//! Port of `src/content/q3/foundation/held-weapons.ts`:
//! the authored grip transform for Q3 guns.

/// `Q3_WEAPON_HAND_GRIP` in
/// `src/content/q3/foundation/held-weapons.ts`.
/// Sarge TORSO_STAND frame 151 upper.md3 vertices 65..96,
/// centroid of 13 unique right-hand points, in tag_weapon
/// coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandGrip {
    pub origin: [f64; 3],
    pub axis: [[f64; 3]; 3],
    pub scale: [f64; 3],
}

pub const Q3_WEAPON_HAND_GRIP: HandGrip = HandGrip {
    origin: [-2.9841071642362156, -0.7671715473899474, -2.208833547738882],
    axis: [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ],
    scale: [1.0, 1.0, 1.0],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_grip() {
        assert_eq!(Q3_WEAPON_HAND_GRIP.origin[0], -2.9841071642362156);
        assert_eq!(Q3_WEAPON_HAND_GRIP.axis[2], [0.0, 0.0, 1.0]);
        assert_eq!(Q3_WEAPON_HAND_GRIP.scale, [1.0, 1.0, 1.0]);
    }
}
