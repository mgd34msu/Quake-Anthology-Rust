// SPDX-License-Identifier: GPL-2.0-or-later
//! Chick heat variant.
//! Port of `src/content/q2/missionpacks/monsters/chick-heat.ts`
//! (`createChickHeatDefinition`): skin select and pain moves.

/// `createChickHeatDefinition` pain leg.
pub fn chick_heat_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "chick_move_pain1"
    } else if damage <= 25.0 {
        "chick_move_pain2"
    } else {
        "chick_move_pain3"
    }
}

/// Heat rocket muzzle frame.
pub const HEAT_MUZZLE_FRAME: i64 = 57;

/// Heat rocket fire gate: skin above 1 uses heat-seeking.
pub fn heat_seeking(skin: f64) -> bool {
    skin > 1.0
}

/// Pain sound selection.
pub fn pain_sound(random: f64) -> &'static str {
    if random < 0.33 {
        "chick/chkpain1.wav"
    } else if random < 0.66 {
        "chick/chkpain2.wav"
    } else {
        "chick/chkpain3.wav"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chick_heat() {
        assert_eq!(chick_heat_pain_move(5.0), "chick_move_pain1");
        assert_eq!(chick_heat_pain_move(15.0), "chick_move_pain2");
        assert_eq!(chick_heat_pain_move(30.0), "chick_move_pain3");
        assert_eq!(HEAT_MUZZLE_FRAME, 57);
        assert!(heat_seeking(2.0));
        assert!(!heat_seeking(1.0));
        assert_eq!(pain_sound(0.1), "chick/chkpain1.wav");
        assert_eq!(pain_sound(0.5), "chick/chkpain2.wav");
        assert_eq!(pain_sound(0.9), "chick/chkpain3.wav");
    }
}
