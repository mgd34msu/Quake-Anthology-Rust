// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease guncmdr kernels. Pure core of
//! `src/content/q2/rerelease/monsters/guncmdr.ts`. AI wiring, trace, and
//! weapons stay host-bound.

/// Guncmdr species stats.
pub const GUNCMDR_HEALTH: f64 = 325.0;
pub const GUNCMDR_GIB: f64 = -175.0;
pub const GUNCMDR_MASS: f64 = 255.0;
pub const GUNCMDR_SCALE: f64 = 1.15;
pub const GUNCMDR_MODEL: &str = "models/monsters/gunner/tris.md2";
pub const GUNCMDR_CLASSNAME: &str = "monster_guncmdr";
pub const GUNCMDR_KIND: &str = "guncmdr";
pub const GUNCMDR_INITIAL_MOVE: &str = "guncmdr_move_stand";
/// Allptive mass bump (255 * 1.25).
pub const GUNCMDR_BUMP_MASS: f64 = 318.75;
/// Power armor power default (200).
pub const GUNCMDR_ARMOR_POWER: f64 = 200.0;
/// Kick within 80 units.
pub const KICK_RANGE: f64 = 80.0;
/// Chain shot within 100 units or 50% chance.
pub const CHAIN_RANGE: f64 = 100.0;
pub const CHAIN_CHANCE: f64 = 0.5;
/// Blocked jump heights (192 down, 40 up).
pub const JUMP_DOWN: f64 = 192.0;
pub const JUMP_UP: f64 = 40.0;
/// Dodge chance (0.3).
pub const DODGE_CHANCE: f64 = 0.3;
/// Pain: damage < 35 picks from pain3/2/1/7 by floor(random*4); else
/// behind -> pain6, else coin-flip pain4/pain5.
pub fn pain_move(damage: f64, random: f64, behind: bool) -> &'static str {
    if damage < 35.0 {
        let choice = (random * 4.0).floor() as i32;
        if choice == 0 {
            "guncmdr_move_pain3"
        } else if choice == 1 {
            "guncmdr_move_pain2"
        } else if choice == 2 {
            "guncmdr_move_pain1"
        } else {
            "guncmdr_move_pain7"
        }
    } else if behind {
        "guncmdr_move_pain6"
    } else if random < 0.5 {
        "guncmdr_move_pain4"
    } else {
        "guncmdr_move_pain5"
    }
}
/// Pain extra window (+1.5s).
pub const PAIN_EXTRA: f64 = 1.5;
/// Idle fidget chance (0.05).
pub const FIDGET_CHANCE: f64 = 0.05;
/// Grenade aim lead (0.3 * random).
pub const GRENADE_LEAD: f64 = 0.3;

#[cfg(test)]
mod guncmdr_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(GUNCMDR_HEALTH, 325.0);
        assert_eq!(GUNCMDR_GIB, -175.0);
        assert_eq!(GUNCMDR_MASS, 255.0);
        assert_eq!(GUNCMDR_SCALE, 1.15);
        assert_eq!(GUNCMDR_MODEL, "models/monsters/gunner/tris.md2");
        assert_eq!(GUNCMDR_CLASSNAME, "monster_guncmdr");
        assert_eq!(GUNCMDR_INITIAL_MOVE, "guncmdr_move_stand");
        assert_eq!(GUNCMDR_BUMP_MASS, 318.75);
        assert_eq!(GUNCMDR_ARMOR_POWER, 200.0);
        assert_eq!(KICK_RANGE, 80.0);
        assert_eq!(CHAIN_RANGE, 100.0);
        assert_eq!(CHAIN_CHANCE, 0.5);
        assert_eq!(JUMP_DOWN, 192.0);
        assert_eq!(JUMP_UP, 40.0);
        assert_eq!(DODGE_CHANCE, 0.3);
    }

    #[test]
    fn pain() {
        assert_eq!(pain_move(10.0, 0.0, false), "guncmdr_move_pain3");
        assert_eq!(pain_move(10.0, 0.5, false), "guncmdr_move_pain1");
        assert_eq!(pain_move(10.0, 0.9, false), "guncmdr_move_pain7");
        assert_eq!(pain_move(40.0, 0.0, true), "guncmdr_move_pain6");
        assert_eq!(pain_move(40.0, 0.4, false), "guncmdr_move_pain4");
        assert_eq!(pain_move(40.0, 0.9, false), "guncmdr_move_pain5");
        assert_eq!(PAIN_EXTRA, 1.5);
        assert_eq!(FIDGET_CHANCE, 0.05);
        assert_eq!(GRENADE_LEAD, 0.3);
    }
}
