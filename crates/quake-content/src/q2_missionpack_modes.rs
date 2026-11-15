// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack game modes. Pure core of
//! `src/content/q2/missionpacks/modes/deathball.ts` and `tag.ts`.
//! Entity wiring and scoring stay host-bound.

/// Deathball rules: stopSpeed 0 and extra deathmatch flags.
pub const DEATHBALL_FLAGS: i32 = 0x20000 | 0x80000 | 0x40000 | 256 | 64;
pub const DEATHBALL_STOP: f64 = 0.0;
/// Tag effects bit.
pub const TAG_EFFECTS: i32 = 0x20000000;
/// Tag quad at 5 consecutive holder kills.
pub const TAG_QUAD_FRAGS: i32 = 5;
/// Tag score: 3 for holder kills, 5 for killing the holder.
pub fn tag_score(attacker_is_holder: bool, victim_is_holder: bool, change: i32) -> i32 {
    if attacker_is_holder && change > 0 {
        3
    } else if victim_is_holder && !attacker_is_holder {
        5
    } else {
        change
    }
}
/// Tag incoming damage: 3/4 while owner holds (unless owner is attacker).
pub fn tag_damage(damage: f64, target_is_owner: bool, attacker_is_owner: bool) -> f64 {
    if target_is_owner && !attacker_is_owner {
        (damage * 3.0 / 4.0).trunc()
    } else {
        damage
    }
}
/// Tag bonus heal (200) and default max health (100).
pub const TAG_BONUS: f64 = 200.0;
pub const TAG_DEFAULT_MAX: f64 = 100.0;
/// Tag token drop: forward 24, z -16, velocity 100 forward + z 300.
pub const TAG_DROP_FWD: f64 = 24.0;
pub const TAG_DROP_DOWN: f64 = -16.0;
pub const TAG_DROP_SPEED: f64 = 100.0;
pub const TAG_DROP_POP: f64 = 300.0;
/// Tag water respawn delay: 3s in water, else 30s.
pub fn tag_respawn(water: bool) -> f64 {
    if water {
        3.0
    } else {
        30.0
    }
}
/// Tag forced-drop MODs (before friend masking).
pub const TAG_DROP_MODS: [i32; 4] = [49, 53, 54, 55];

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[test]
    fn deathball() {
        assert_eq!(DEATHBALL_FLAGS, 0x20000 | 0x80000 | 0x40000 | 256 | 64);
        assert_eq!(DEATHBALL_STOP, 0.0);
        assert_eq!(TAG_EFFECTS, 0x20000000);
        assert_eq!(TAG_QUAD_FRAGS, 5);
        assert_eq!(tag_score(true, false, 1), 3);
        assert_eq!(tag_score(false, true, 1), 5);
        assert_eq!(tag_score(false, false, 7), 7);
        assert_eq!(tag_damage(100.0, true, false), 75.0);
        assert_eq!(tag_damage(100.0, true, true), 100.0);
        assert_eq!(tag_damage(100.0, false, false), 100.0);
        assert_eq!(TAG_BONUS, 200.0);
        assert_eq!(TAG_DEFAULT_MAX, 100.0);
        assert_eq!(TAG_DROP_FWD, 24.0);
        assert_eq!(TAG_DROP_DOWN, -16.0);
        assert_eq!(TAG_DROP_SPEED, 100.0);
        assert_eq!(TAG_DROP_POP, 300.0);
        assert_eq!(tag_respawn(true), 3.0);
        assert_eq!(tag_respawn(false), 30.0);
        assert_eq!(TAG_DROP_MODS, [49, 53, 54, 55]);
    }
}
