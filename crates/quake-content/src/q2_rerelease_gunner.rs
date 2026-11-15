// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease gunner/shambler/guardian kernels. Pure core of
//! `src/content/q2/rerelease/monsters/gunner.ts`, `shambler.ts`, and
//! `guardian.ts`. AI wiring, trace, and weapons stay host-bound.

/// Gunner species stats.
pub const GUNNER_HEALTH: f64 = 175.0;
pub const GUNNER_GIB: f64 = -70.0;
pub const GUNNER_MASS: f64 = 200.0;
pub const GUNNER_SCALE: f64 = 1.15;
pub const GUNNER_MODEL: &str = "models/monsters/gunner/tris.md2";
pub const GUNNER_CLASSNAME: &str = "monster_gunner";
pub const GUNNER_KIND: &str = "gunner";
pub const GUNNER_INITIAL_MOVE: &str = "gunner_move_stand";
/// Gunner grenade z window (+/-64) beyond 512 units.
pub const GUNNER_GRENADE_RANGE: f64 = 512.0;
pub const GUNNER_GRENADE_Z: f64 = 64.0;
/// Gunner pain: <=10 pain3, <=25 pain2, else pain1.
pub fn gunner_pain(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "gunner_move_pain3"
    } else if damage <= 25.0 {
        "gunner_move_pain2"
    } else {
        "gunner_move_pain1"
    }
}
/// Gunner grenade check: 50% chance.
pub const GUNNER_GRENADE_CHANCE: f64 = 0.5;
/// Gunner fidget chance (0.05).
pub const GUNNER_FIDGET: f64 = 0.05;

/// Shambler species stats.
pub const SHAMBLER_HEALTH: f64 = 600.0;
pub const SHAMBLER_GIB: f64 = -60.0;
pub const SHAMBLER_MASS: f64 = 500.0;
pub const SHAMBLER_SCALE: f64 = 1.0;
pub const SHAMBLER_MODEL: &str = "models/monsters/shambler/tris.md2";
pub const SHAMBLER_CLASSNAME: &str = "monster_shambler";
pub const SHAMBLER_KIND: &str = "shambler";
pub const SHAMBLER_INITIAL_MOVE: &str = "shambler_move_stand";
/// Shambler swing range (80) and chance (0.5).
pub const SHAMBLER_SWING: f64 = 80.0;
pub const SHAMBLER_SWING_CHANCE: f64 = 0.5;
/// Shambler pain gate: damage <= 30 ignored unless random <= 0.2.
pub fn shambler_pain_ok(chainfist: bool, damage: f64, random: f64) -> bool {
    chainfist || damage > 30.0 || random <= 0.2
}

/// Guardian species stats.
pub const GUARDIAN_HEALTH: f64 = 2500.0;
pub const GUARDIAN_GIB: f64 = -200.0;
pub const GUARDIAN_MASS: f64 = 850.0;
pub const GUARDIAN_SCALE: f64 = 1.0;
pub const GUARDIAN_MODEL: &str = "models/monsters/guardian/tris.md2";
pub const GUARDIAN_CLASSNAME: &str = "monster_guardian";
pub const GUARDIAN_KIND: &str = "guardian";
pub const GUARDIAN_INITIAL_MOVE: &str = "guardian_move_stand";
/// Guardian pain gate: damage <= 10 ignored; <= 75 needs random <= 0.2.
pub fn guardian_pain_ok(chainfist: bool, damage: f64, random: f64) -> bool {
    chainfist || damage > 10.0 && (damage > 75.0 || random <= 0.2)
}

#[cfg(test)]
mod gunner_tests {
    use super::*;

    #[test]
    fn gunner() {
        assert_eq!(GUNNER_HEALTH, 175.0);
        assert_eq!(GUNNER_GIB, -70.0);
        assert_eq!(GUNNER_MASS, 200.0);
        assert_eq!(GUNNER_SCALE, 1.15);
        assert_eq!(GUNNER_MODEL, "models/monsters/gunner/tris.md2");
        assert_eq!(GUNNER_CLASSNAME, "monster_gunner");
        assert_eq!(GUNNER_INITIAL_MOVE, "gunner_move_stand");
        assert_eq!(GUNNER_GRENADE_RANGE, 512.0);
        assert_eq!(GUNNER_GRENADE_Z, 64.0);
        assert_eq!(gunner_pain(5.0), "gunner_move_pain3");
        assert_eq!(gunner_pain(20.0), "gunner_move_pain2");
        assert_eq!(gunner_pain(50.0), "gunner_move_pain1");
        assert_eq!(GUNNER_GRENADE_CHANCE, 0.5);
        assert_eq!(GUNNER_FIDGET, 0.05);
        assert_eq!(SHAMBLER_HEALTH, 600.0);
        assert_eq!(SHAMBLER_GIB, -60.0);
        assert_eq!(SHAMBLER_SWING, 80.0);
        assert_eq!(SHAMBLER_SWING_CHANCE, 0.5);
        assert!(shambler_pain_ok(false, 40.0, 0.9));
        assert!(shambler_pain_ok(false, 20.0, 0.1));
        assert!(!shambler_pain_ok(false, 20.0, 0.9));
        assert!(shambler_pain_ok(true, 20.0, 0.9));
    }

    #[test]
    fn guardian() {
        assert_eq!(GUARDIAN_HEALTH, 2500.0);
        assert_eq!(GUARDIAN_GIB, -200.0);
        assert_eq!(GUARDIAN_MASS, 850.0);
        assert_eq!(GUARDIAN_SCALE, 1.0);
        assert_eq!(GUARDIAN_MODEL, "models/monsters/guardian/tris.md2");
        assert_eq!(GUARDIAN_CLASSNAME, "monster_guardian");
        assert_eq!(GUARDIAN_INITIAL_MOVE, "guardian_move_stand");
        assert!(guardian_pain_ok(false, 100.0, 0.9));
        assert!(guardian_pain_ok(false, 50.0, 0.1));
        assert!(!guardian_pain_ok(false, 50.0, 0.9));
        assert!(!guardian_pain_ok(false, 5.0, 0.0));
        assert!(guardian_pain_ok(true, 5.0, 0.9));
    }
}
