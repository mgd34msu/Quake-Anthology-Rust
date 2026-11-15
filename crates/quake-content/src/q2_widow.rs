// SPDX-License-Identifier: GPL-2.0-or-later
//! Widow summon constants.
//! Port of the constants in
//! `src/content/q2/missionpacks/monsters/widow/common.ts`:
//! stalker projection bounds and skill slot counts.

/// Stalker spawn bounds.
pub const STALKER_BOUNDS: ([f64; 3], [f64; 3]) = ([-28.0, -28.0, -18.0], [28.0, 28.0, 18.0]);

/// Summon task (base).
pub const SUMMON_TASK_BOUNDS: usize = 64;

/// Widow stalker health.
pub const SUMMON_HEALTH: i32 = 256;

/// `widowSlots`: monster slots by skill.
pub fn widow_slots(skill: i32, coop: bool, players: i32) -> i32 {
    let mut slots = if skill < 2 {
        3
    } else if skill == 2 {
        4
    } else {
        6
    };
    if coop {
        slots = (slots + skill * (players - 1)).min(6);
    }
    slots
}

/// `widowSlotsLeft`: remaining slots.
pub fn widow_slots_left(monster_slots: i32, monster_used: i32) -> i32 {
    monster_slots - monster_used
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widow_slot_counts() {
        assert_eq!(widow_slots(1, false, 1), 3);
        assert_eq!(widow_slots(2, false, 1), 4);
        assert_eq!(widow_slots(3, false, 1), 6);
        assert_eq!(widow_slots(1, true, 3), 5);
        assert_eq!(widow_slots(2, true, 5), 6);
        assert_eq!(widow_slots_left(6, 2), 4);
        assert_eq!(STALKER_BOUNDS.0, [-28.0, -28.0, -18.0]);
        assert_eq!(SUMMON_HEALTH, 256);
    }
}
