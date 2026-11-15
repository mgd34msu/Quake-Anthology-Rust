// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue gunner tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-gunner.ts`
//! (`createRogueGunnerDefinition`): flash/move tables from
//! `tables/rogue-gunner.ts` and grenade targeting rules.

/// Rogue gunner grenade flash frame.
pub const GRENADE_FLASH: i64 = 53;

/// Grenade burst decisions by frame.
pub fn gunner_grenade_burst(frame: i64) -> i32 {
    match frame {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 3,
    }
}

/// Grenade check minimum distance.
pub const GRENADE_MIN_DISTANCE: f64 = 100.0;

/// Blocked shot chance by skill.
pub fn blocked_shot_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

/// Head height when aiming high.
pub fn head_height(view_height: f64) -> f64 {
    view_height.max(22.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rogue_gunner() {
        assert_eq!(GRENADE_FLASH, 53);
        assert_eq!(gunner_grenade_burst(0), 0);
        assert_eq!(gunner_grenade_burst(2), 2);
        assert_eq!(GRENADE_MIN_DISTANCE, 100.0);
        assert_eq!(blocked_shot_chance(2), 0.35);
        assert_eq!(head_height(10.0), 22.0);
        assert_eq!(head_height(30.0), 30.0);
    }
}
