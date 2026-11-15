// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player animation enum.
//! Pure core of the `PlayerAnimation` table in
//! `src/movement/q3/constants.ts`.

pub const BOTH_DEATH1: i32 = 0;
pub const BOTH_DEAD1: i32 = 1;
pub const BOTH_DEATH2: i32 = 2;
pub const BOTH_DEAD2: i32 = 3;
pub const BOTH_DEATH3: i32 = 4;
pub const BOTH_DEAD3: i32 = 5;
pub const TORSO_GESTURE: i32 = 6;
pub const TORSO_ATTACK: i32 = 7;
pub const TORSO_ATTACK2: i32 = 8;
pub const TORSO_DROP: i32 = 9;
pub const TORSO_RAISE: i32 = 10;
pub const TORSO_STAND: i32 = 11;
pub const TORSO_STAND2: i32 = 12;
pub const LEGS_WALKCR: i32 = 13;
pub const LEGS_WALK: i32 = 14;
pub const LEGS_RUN: i32 = 15;
pub const LEGS_BACK: i32 = 16;
pub const LEGS_SWIM: i32 = 17;
pub const LEGS_JUMP: i32 = 18;
pub const LEGS_LAND: i32 = 19;
pub const LEGS_JUMPB: i32 = 20;
pub const LEGS_LANDB: i32 = 21;
pub const LEGS_IDLE: i32 = 22;
pub const LEGS_IDLECR: i32 = 23;
pub const LEGS_TURN: i32 = 24;
pub const TORSO_GETFLAG: i32 = 25;
pub const TORSO_GUARDBASE: i32 = 26;
pub const TORSO_PATROL: i32 = 27;
pub const TORSO_FOLLOWME: i32 = 28;
pub const TORSO_AFFIRMATIVE: i32 = 29;
pub const TORSO_NEGATIVE: i32 = 30;
pub const LEGS_BACKCR: i32 = 32;
pub const LEGS_BACKWALK: i32 = 33;
pub const FLAG_RUN: i32 = 34;
pub const FLAG_STAND: i32 = 35;
pub const FLAG_STAND2RUN: i32 = 36;

/// Total animations (`FLAG_STAND2RUN + 1`).
pub const MAX_TOTAL_ANIMATIONS: i32 = FLAG_STAND2RUN + 1;

/// Whether a value names a playable animation slot (31 is a gap).
pub fn is_animation(value: i32) -> bool {
    (0..MAX_TOTAL_ANIMATIONS).contains(&value) && value != 31
}

#[cfg(test)]
mod player_animation_tests {
    use super::*;

    #[test]
    fn table_values() {
        assert_eq!((BOTH_DEATH1, BOTH_DEAD3), (0, 5));
        assert_eq!((TORSO_ATTACK, TORSO_RAISE), (7, 10));
        assert_eq!((LEGS_RUN, LEGS_IDLECR), (15, 23));
        assert_eq!((TORSO_NEGATIVE, LEGS_BACKCR), (30, 32));
        assert_eq!((FLAG_RUN, FLAG_STAND2RUN), (34, 36));
        assert_eq!(MAX_TOTAL_ANIMATIONS, 37);
    }

    #[test]
    fn validity_skips_gap() {
        assert!(is_animation(BOTH_DEATH1));
        assert!(is_animation(FLAG_STAND2RUN));
        assert!(!is_animation(31));
        assert!(!is_animation(37));
        assert!(!is_animation(-1));
    }
}
