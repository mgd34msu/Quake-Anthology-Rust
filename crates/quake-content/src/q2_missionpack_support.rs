// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack fixbot/turret/medic kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/fixbot.ts`, `turret.ts`, and
//! `medic.ts`. AI wiring, trace, and weapons stay host-bound.

/// Fixbot species stats.
pub const FIXBOT_HEALTH: f64 = 150.0;
pub const FIXBOT_GIB: f64 = 0.0;
pub const FIXBOT_MASS: f64 = 150.0;
pub const FIXBOT_SCALE: f64 = 1.0;
pub const FIXBOT_MODEL: &str = "models/monsters/fixbot/tris.md2";
pub const FIXBOT_CLASSNAME: &str = "monster_fixbot";
pub const FIXBOT_KIND: &str = "fixbot";
pub const FIXBOT_INITIAL_MOVE: &str = "fixbot_move_stand";
/// Fixbot bounds (min/max) and locomotion.
pub const FIXBOT_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 24.0]);
/// Fixbot landing trace lengths: long 8096, short 128.
pub const FIXBOT_DROP_LONG: f64 = 8096.0;
pub const FIXBOT_DROP_SHORT: f64 = 128.0;
/// Fixbot patient scan radius (1024) and weld range (32).
pub const FIXBOT_SCAN: f64 = 1024.0;
pub const FIXBOT_WELD: f64 = 32.0;
/// Fixbot pain: <=10 pain3, <=25 painb, else paina.
pub fn fixbot_pain(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "fixbot_move_pain3"
    } else if damage <= 25.0 {
        "fixbot_move_painb"
    } else {
        "fixbot_move_paina"
    }
}

/// Turret species stats.
pub const TURRET_HEALTH: f64 = 240.0;
pub const TURRET_GIB: f64 = -100.0;
pub const TURRET_MASS: f64 = 250.0;
pub const TURRET_SCALE: f64 = 1.0;
pub const TURRET_MODEL: &str = "models/monsters/turret/tris.md2";
pub const TURRET_CLASSNAME: &str = "monster_turret";
pub const TURRET_KIND: &str = "turret";
pub const TURRET_INITIAL_MOVE: &str = "turret_move_stand";
/// Turret aim lead: within 512 and `random + (3 - skill) * 0.1 < 0.8`,
/// lead = distance / 1000.
pub const TURRET_LEAD_RANGE: f64 = 512.0;
pub fn turret_lead(distance: f64, random: f64, skill: i32) -> bool {
    distance < TURRET_LEAD_RANGE && random + (3 - skill) as f64 * 0.1 < 0.8
}
/// Turret flag-32 trace slack (72).
pub const TURRET_TRACE_SLACK: f64 = 72.0;

/// Medic missionpack species stats (base + commander).
pub const MP_MEDIC_HEALTH: f64 = 300.0;
pub const MP_MEDIC_GIB: f64 = -130.0;
pub const MP_MEDIC_MASS: f64 = 400.0;
pub const MP_MEDIC_SCALE: f64 = 1.0;
pub const MP_MEDIC_MODEL: &str = "models/monsters/medic/tris.md2";
pub const MP_MEDIC_CLASSNAME: &str = "monster_medic";
pub const MP_MEDIC_KIND: &str = "medic";
pub const MP_MEDIC_COMMANDER_HEALTH: f64 = 600.0;
pub const MP_MEDIC_COMMANDER_MASS: f64 = 600.0;
pub const MP_MEDIC_COMMANDER_YAW: f64 = 40.0;
/// Medic blocked-shot chance: 0.25 + 0.05 * skill.
pub fn medic_blocked(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

#[cfg(test)]
mod support_tests {
    use super::*;

    #[test]
    fn fixbot() {
        assert_eq!(FIXBOT_HEALTH, 150.0);
        assert_eq!(FIXBOT_GIB, 0.0);
        assert_eq!(FIXBOT_MASS, 150.0);
        assert_eq!(FIXBOT_BOUNDS, ([-32.0, -32.0, -24.0], [32.0, 32.0, 24.0]));
        assert_eq!(FIXBOT_DROP_LONG, 8096.0);
        assert_eq!(FIXBOT_DROP_SHORT, 128.0);
        assert_eq!(FIXBOT_SCAN, 1024.0);
        assert_eq!(FIXBOT_WELD, 32.0);
        assert_eq!(fixbot_pain(5.0), "fixbot_move_pain3");
        assert_eq!(fixbot_pain(20.0), "fixbot_move_painb");
        assert_eq!(fixbot_pain(50.0), "fixbot_move_paina");
        assert_eq!(FIXBOT_CLASSNAME, "monster_fixbot");
        assert_eq!(FIXBOT_INITIAL_MOVE, "fixbot_move_stand");
    }

    #[test]
    fn turret_and_medic() {
        assert_eq!(TURRET_HEALTH, 240.0);
        assert_eq!(TURRET_GIB, -100.0);
        assert_eq!(TURRET_MASS, 250.0);
        assert_eq!(TURRET_MODEL, "models/monsters/turret/tris.md2");
        assert_eq!(TURRET_CLASSNAME, "monster_turret");
        assert!(turret_lead(400.0, 0.5, 1));
        assert!(!turret_lead(600.0, 0.5, 1));
        assert!(!turret_lead(400.0, 0.9, 0));
        assert_eq!(TURRET_TRACE_SLACK, 72.0);
        assert_eq!(MP_MEDIC_HEALTH, 300.0);
        assert_eq!(MP_MEDIC_GIB, -130.0);
        assert_eq!(MP_MEDIC_MASS, 400.0);
        assert_eq!(MP_MEDIC_COMMANDER_HEALTH, 600.0);
        assert_eq!(MP_MEDIC_COMMANDER_MASS, 600.0);
        assert_eq!(MP_MEDIC_COMMANDER_YAW, 40.0);
        assert!((medic_blocked(1) - 0.3).abs() < 1e-9);
        assert!((medic_blocked(3) - 0.4).abs() < 1e-9);
    }
}
