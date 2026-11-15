// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot prediction probes.
//! Port of `src/app/bootstrap/simulation/bot-prediction.ts`:
//! the gap/liquid probes from `AAS_PredictClientMovement`.

/// Maximum player step.
pub const PHYS_MAXSTEP: f64 = 18.0;

/// Maximum barrier.
pub const PHYS_MAXBARRIER: f64 = 32.0;

/// `SE_GAP` event bit.
pub const SE_GAP: i32 = 64;

/// `SE_HITBOUNDINGBOX` event bit.
pub const SE_HITBOUNDINGBOX: i32 = 2048;

/// `atGap`: a crouch-box trace below the origin that finds no
/// floor within one step.
pub fn at_gap(start_solid: bool, end_z: f64, origin_z: f64, liquid_below: bool) -> bool {
    !start_solid && end_z < origin_z - PHYS_MAXSTEP - 1.0 && !liquid_below
}

/// `liquidBelow`: Q1 uses contents == -3; Q2 and Q3 use bit 32.
pub fn liquid_below(kind: &str, contents: i32, merged: Option<i32>) -> bool {
    if kind == "q1" {
        contents == -3
    } else {
        let value = if kind == "q2" { merged.unwrap_or(0) } else { contents };
        value & 32 != 0
    }
}

/// Presence pose override: presence 4 forces sail pose z.
pub fn presence_pose_z(presence: i32, command_z: f64) -> f64 {
    if presence == 4 {
        -400.0
    } else {
        command_z
    }
}

/// `boxesOverlap`: AABB overlap test.
pub fn boxes_overlap(a_min: [f64; 3], a_max: [f64; 3], b_min: [f64; 3], b_max: [f64; 3]) -> bool {
    a_min[0] <= b_max[0]
        && a_max[0] >= b_min[0]
        && a_min[1] <= b_max[1]
        && a_max[1] >= b_min[1]
        && a_min[2] <= b_max[2]
        && a_max[2] >= b_min[2]
}

/// Frame milliseconds for a prediction.
pub fn frame_milliseconds(frame_seconds: f64) -> i64 {
    (frame_seconds * 1000.0).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prediction_probes() {
        assert_eq!(PHYS_MAXSTEP, 18.0);
        assert_eq!(SE_GAP, 64);
        assert!(at_gap(false, -25.0, 0.0, false));
        assert!(!at_gap(false, -25.0, 0.0, true));
        assert!(!at_gap(true, -25.0, 0.0, false));
        assert!(!at_gap(false, -5.0, 0.0, false));
        assert!(boxes_overlap([0.0; 3], [1.0; 3], [0.5; 3], [2.0; 3]));
        assert!(!boxes_overlap([0.0; 3], [1.0; 3], [2.0; 3], [3.0; 3]));
        assert!(liquid_below("q1", -3, None));
        assert!(!liquid_below("q1", -2, None));
        assert!(liquid_below("q2", 0, Some(32)));
        assert!(!liquid_below("q2", 32, Some(0)));
        assert!(liquid_below("q3", 32, None));
        assert!(!liquid_below("q3", 0, None));
        assert_eq!(presence_pose_z(4, 0.0), -400.0);
        assert_eq!(presence_pose_z(0, 12.5), 12.5);
        assert_eq!(frame_milliseconds(0.016), 16);
    }
}
