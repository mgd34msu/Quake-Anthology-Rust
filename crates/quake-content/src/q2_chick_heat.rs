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

// ---------------------------------------------------------------------------
// Full `chick-heat.ts` fire/initialize behavior (pure kernels).
// HOST REMAINDER (documented, not faked): the `shot(57)` aim, the
// `fireHeatRocket` / `fireRocket` spawns and the `muzzle` flash stay
// host-bound. Skin select, pain timing and weapon selection are real
// TS logic below.
// ---------------------------------------------------------------------------

/// Classname of the heat variant.
pub const CHICK_HEAT_CLASSNAME: &str = "monster_chick_heat";
/// Initialize skin (`entity.skin = 3`).
pub const CHICK_HEAT_SKIN: i32 = 3;
/// Pain window (`painTime + 3`).
pub const CHICK_HEAT_PAIN_WINDOW: f64 = 3.0;
/// Rocket fire parameters (`50, 500, 70, 50`).
pub const CHICK_HEAT_DAMAGE: f64 = 50.0;
pub const CHICK_HEAT_SPEED: f64 = 500.0;
pub const CHICK_HEAT_RADIUS: f64 = 70.0;
pub const CHICK_HEAT_RADIUS_DAMAGE: f64 = 50.0;
/// Pain thresholds for the move leg (10 / 25).
pub const CHICK_HEAT_PAIN_LIGHT: f64 = 10.0;
pub const CHICK_HEAT_PAIN_HEAVY: f64 = 25.0;

/// Rocket weapon selected by skin (`skin > 1` heat-seeking).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChickHeatWeapon {
    HeatRocket,
    Rocket,
}

/// `ChickRocket` weapon choice.
pub fn chick_heat_weapon(skin: f64) -> ChickHeatWeapon {
    if heat_seeking(skin) {
        ChickHeatWeapon::HeatRocket
    } else {
        ChickHeatWeapon::Rocket
    }
}

/// Initialize outcome: the skin the host stamps.
pub fn chick_heat_initialize_skin() -> i32 {
    CHICK_HEAT_SKIN
}

/// `pain`: taken when the window has expired (`now >= painTime`).
pub fn chick_heat_pain_taken(now: f64, pain_time: f64) -> bool {
    now >= pain_time
}

/// `pain`: next `painTime` stamp.
pub fn chick_heat_pain_next(now: f64) -> f64 {
    now + CHICK_HEAT_PAIN_WINDOW
}

/// `pain` sound band index (`r < 0.33 / < 0.66 / else`).
pub fn chick_heat_pain_band(random: f64) -> u8 {
    if random < 0.33 {
        0
    } else if random < 0.66 {
        1
    } else {
        2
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
