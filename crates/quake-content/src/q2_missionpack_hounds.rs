// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack stalker/carrier/widow kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/stalker.ts`, `carrier.ts`, and
//! `widow.ts` / `widow2.ts`. AI wiring, trace, and weapons stay host-bound.

/// Stalker species stats.
pub const STALKER_HEALTH: f64 = 250.0;
pub const STALKER_GIB: f64 = -50.0;
pub const STALKER_MASS: f64 = 250.0;
pub const STALKER_SCALE: f64 = 1.0;
pub const STALKER_MODEL: &str = "models/monsters/stalker/tris.md2";
pub const STALKER_CLASSNAME: &str = "monster_stalker";
pub const STALKER_KIND: &str = "stalker";
pub const STALKER_INITIAL_MOVE: &str = "stalker_move_stand";
/// Stalker pounce beyond 256 units; jump chance tiers.
pub const STALKER_POUNCE: f64 = 256.0;
/// Stalker attack chances: `0.2 + 0.1 * skill`, `0.3 + 0.1 * skill`,
/// `0.4 + 0.1 * skill`.
pub fn stalker_chance(base: f64, skill: i32) -> f64 {
    base + 0.1 * skill as f64
}

/// Carrier species stats.
pub const CARRIER_HEALTH: f64 = 2000.0;
pub const CARRIER_GIB: f64 = -200.0;
pub const CARRIER_MASS: f64 = 1000.0;
pub const CARRIER_SCALE: f64 = 1.0;
pub const CARRIER_MODEL: &str = "models/monsters/carrier/tris.md2";
pub const CARRIER_CLASSNAME: &str = "monster_carrier";
pub const CARRIER_KIND: &str = "carrier";
pub const CARRIER_INITIAL_MOVE: &str = "carrier_move_stand";
/// Carrier spawn child mass (100).
pub const CARRER_CHILD_MASS: f64 = 100.0;
/// Carrier rail ranges: close 125 (80% mg), mid 600.
pub const CARRIER_CLOSE: f64 = 125.0;
pub const CARRIER_MID: f64 = 600.0;
/// Carrier melee within 80; jump chance tiers 0.4/0.8/0.5.
pub const CARRIER_MELEE: f64 = 80.0;

/// Widow species stats.
pub const WIDOW_HEALTH: f64 = 2000.0;
pub const WIDOW_GIB: f64 = -5000.0;
pub const WIDOW_MASS: f64 = 1500.0;
pub const WIDOW_SCALE: f64 = 1.0;
pub const WIDOW_MODEL: &str = "models/monsters/blackwidow/tris.md2";
pub const WIDOW_CLASSNAME: &str = "monster_widow";
pub const WIDOW_KIND: &str = "widow";
pub const WIDOW_INITIAL_MOVE: &str = "widow_move_stand";
/// Widow spawn slots gate (>= 2) and spawn range (> 150).
pub const WIDOW_SPAWN_SLOTS: i32 = 2;
pub const WIDOW_SPAWN_RANGE: f64 = 150.0;
/// Widow attack chance: standing 0.4, else 0.8/0.7/0.6/0.5 by range.
pub fn widow_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if distance < 80.0 {
        0.8
    } else if distance < 500.0 {
        0.7
    } else if distance < 1000.0 {
        0.6
    } else {
        0.5
    }
}
/// Widow pain check: damage < 75 -> 0.6 - 0.2*skill, else 0.75 - 0.1*skill.
pub fn widow_pain_chance(damage: f64, skill: i32) -> f64 {
    if damage < 75.0 {
        0.6 - 0.2 * skill as f64
    } else {
        0.75 - 0.1 * skill as f64
    }
}
/// Widow2 species stats.
pub const WIDOW2_HEALTH: f64 = 2800.0;
pub const WIDOW2_GIB: f64 = -900.0;
pub const WIDOW2_MASS: f64 = 2500.0;
pub const WIDOW2_SCALE: f64 = 1.0;
pub const WIDOW2_MODEL: &str = "models/monsters/blackwidow2/tris.md2";
pub const WIDOW2_CLASSNAME: &str = "monster_widow2";
pub const WIDOW2_KIND: &str = "widow2";
pub const WIDOW2_INITIAL_MOVE: &str = "widow2_move_stand";
/// Widow2 tongue range (300); pre-beam chance 0.75.
pub const WIDOW2_TONGUE_RANGE: f64 = 300.0;
pub const WIDOW2_BEAM_CHANCE: f64 = 0.75;

#[cfg(test)]
mod hound_tests {
    use super::*;

    #[test]
    fn stalker() {
        assert_eq!(STALKER_HEALTH, 250.0);
        assert_eq!(STALKER_GIB, -50.0);
        assert_eq!(STALKER_MASS, 250.0);
        assert_eq!(STALKER_MODEL, "models/monsters/stalker/tris.md2");
        assert_eq!(STALKER_CLASSNAME, "monster_stalker");
        assert_eq!(STALKER_INITIAL_MOVE, "stalker_move_stand");
        assert_eq!(STALKER_POUNCE, 256.0);
        assert!((stalker_chance(0.2, 2) - 0.4).abs() < 1e-9);
        assert!((stalker_chance(0.3, 1) - 0.4).abs() < 1e-9);
        assert_eq!(CARRIER_HEALTH, 2000.0);
        assert_eq!(CARRIER_GIB, -200.0);
        assert_eq!(CARRIER_MASS, 1000.0);
        assert_eq!(CARRIER_MODEL, "models/monsters/carrier/tris.md2");
        assert_eq!(CARRIER_CLASSNAME, "monster_carrier");
        assert_eq!(CARRIER_CLOSE, 125.0);
        assert_eq!(CARRIER_MID, 600.0);
        assert_eq!(CARRIER_MELEE, 80.0);
        assert_eq!(CARRER_CHILD_MASS, 100.0);
    }

    #[test]
    fn widow() {
        assert_eq!(WIDOW_HEALTH, 2000.0);
        assert_eq!(WIDOW_GIB, -5000.0);
        assert_eq!(WIDOW_MASS, 1500.0);
        assert_eq!(WIDOW_MODEL, "models/monsters/blackwidow/tris.md2");
        assert_eq!(WIDOW_CLASSNAME, "monster_widow");
        assert_eq!(WIDOW_SPAWN_SLOTS, 2);
        assert_eq!(WIDOW_SPAWN_RANGE, 150.0);
        assert_eq!(widow_chance(true, 50.0), 0.4);
        assert_eq!(widow_chance(false, 50.0), 0.8);
        assert_eq!(widow_chance(false, 300.0), 0.7);
        assert_eq!(widow_chance(false, 700.0), 0.6);
        assert_eq!(widow_chance(false, 2000.0), 0.5);
        assert!((widow_pain_chance(50.0, 1) - 0.4).abs() < 1e-9);
        assert!((widow_pain_chance(100.0, 1) - 0.65).abs() < 1e-9);
        assert_eq!(WIDOW2_HEALTH, 2800.0);
        assert_eq!(WIDOW2_GIB, -900.0);
        assert_eq!(WIDOW2_MASS, 2500.0);
        assert_eq!(WIDOW2_MODEL, "models/monsters/blackwidow2/tris.md2");
        assert_eq!(WIDOW2_CLASSNAME, "monster_widow2");
        assert_eq!(WIDOW2_TONGUE_RANGE, 300.0);
        assert_eq!(WIDOW2_BEAM_CHANCE, 0.75);
    }
}
