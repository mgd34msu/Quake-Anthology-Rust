// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 eel monster.
//! Port of `src/content/q1/missionpacks/monsters/eel.ts`
//! (`eelDefinition`): spec constants and pitch logic kernels.

/// `eelDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EelSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub health: i32,
    pub gib_health: i32,
    pub gibs: &'static [&'static str],
    pub melee: bool,
    pub movement: &'static str,
}

pub const EEL_SPEC: EelSpec = EelSpec {
    species: "eel",
    classnames: &["monster_eel"],
    health: 60,
    gib_health: -12,
    gibs: &["gib1", "gib1", "gib1"],
    melee: true,
    movement: "swim",
};

/// `pitch` weapon wrap: above 10 wraps to -10.
pub fn eel_weapon_wrap(weapon: i32) -> i32 {
    if weapon > 10 {
        -10
    } else {
        weapon
    }
}

/// Pitch change: angle modifier by weapon sign.
pub fn eel_pitch_change(angles_x: f64, weapon: i32) -> f64 {
    if weapon == 0 {
        angles_x
    } else if weapon < 0 {
        angles_x - 1.5
    } else {
        angles_x + 1.5
    }
}

/// Out-of-water damage.
pub const OUT_OF_WATER_DAMAGE: i32 = 6;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eel_definition() {
        assert_eq!(EEL_SPEC.species, "eel");
        assert_eq!(EEL_SPEC.health, 60);
        assert_eq!(EEL_SPEC.gib_health, -12);
        assert_eq!(eel_weapon_wrap(11), -10);
        assert_eq!(eel_weapon_wrap(5), 5);
        assert_eq!(eel_pitch_change(10.0, -3), 8.5);
        assert_eq!(eel_pitch_change(10.0, 3), 11.5);
        assert_eq!(eel_pitch_change(10.0, 0), 10.0);
        assert_eq!(OUT_OF_WATER_DAMAGE, 6);
    }
}
