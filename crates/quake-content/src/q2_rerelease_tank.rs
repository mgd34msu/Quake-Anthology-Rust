// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease tank kernels. Pure core of
//! `src/content/q2/rerelease/monsters/tank.ts` over the base tank definition.
//! AI wiring, trace, and weapons stay host-bound.

/// Base tank species stats.
pub const TANK_HEALTH: f64 = 750.0;
pub const TANK_GIB: f64 = -200.0;
pub const TANK_MASS: f64 = 500.0;
pub const TANK_SCALE: f64 = 1.0;
pub const TANK_MODEL: &str = "models/monsters/tank/tris.md2";
pub const TANK_CLASSNAME: &str = "monster_tank";
pub const TANK_KIND: &str = "tank";
/// Tank commander override.
pub const COMMANDER_HEALTH: f64 = 1000.0;
pub const COMMANDER_GIB: f64 = -225.0;
pub const COMMANDER_CLASSNAME: &str = "monster_tank_commander";
/// Tank commander mass under spawnflags bit 8.
pub const COMMANDER_MASS: f64 = 750.0;
/// Blind fire delay tiers: <1 sure, <7.5 0.4, else 0.1.
pub fn blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}
/// Blind aim side offsets (0, -20, 20) and trace mask.
pub const BLIND_SIDES: [f64; 3] = [0.0, -20.0, 20.0];
pub const BLIND_MASK: i32 = 0x46004003;
/// Blind aim clear fraction (0.5).
pub const BLIND_FRACTION: f64 = 0.5;
/// Attack ranges: close chain 250, chain tiers 125.
pub const CHAIN_RANGE: f64 = 250.0;
pub const CHAIN_CLOSE: f64 = 125.0;
/// Machinegun damage per bullet (fireBullet args 20/4/300/500/0).
pub const MG_DAMAGE: f64 = 20.0;
pub const MG_SPREAD: f64 = 4.0;
pub const MG_SPEED: f64 = 300.0;
pub const MG_RANGE: f64 = 500.0;
/// Machinegun sweep: 8 degrees per frame.
pub const MG_SWEEP: f64 = 8.0;
/// Pain thresholds: <=10 ignored (non-chainfist), <=30 pain1, <=60 pain2, else pain3.
pub const PAIN_SMALL: f64 = 10.0;
pub const PAIN_MID: f64 = 30.0;
pub const PAIN_LARGE: f64 = 60.0;
/// Pain kind: 0 ignore, 1 pain1, 2 pain2, 3 pain3.
pub fn pain_kind(chainfist: bool, damage: f64, in_window: bool) -> i32 {
    if (!chainfist && damage <= PAIN_SMALL) || in_window {
        0
    } else if damage <= PAIN_MID {
        1
    } else if damage <= PAIN_LARGE {
        2
    } else {
        3
    }
}
/// Tank stand figure: think 0.1s, scale default 1.5, bounds +/-32/64.
pub const STAND_THINK: f64 = 0.1;
pub const STAND_SCALE: f64 = 1.5;
pub const STAND_BOUNDS_XY: f64 = 32.0;
pub const STAND_BOUNDS_Z_LOW: f64 = -16.0;
pub const STAND_BOUNDS_Z_HIGH: f64 = 64.0;

#[cfg(test)]
mod tank_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(TANK_HEALTH, 750.0);
        assert_eq!(TANK_GIB, -200.0);
        assert_eq!(TANK_MASS, 500.0);
        assert_eq!(TANK_SCALE, 1.0);
        assert_eq!(TANK_MODEL, "models/monsters/tank/tris.md2");
        assert_eq!(TANK_CLASSNAME, "monster_tank");
        assert_eq!(COMMANDER_HEALTH, 1000.0);
        assert_eq!(COMMANDER_GIB, -225.0);
        assert_eq!(COMMANDER_CLASSNAME, "monster_tank_commander");
        assert_eq!(COMMANDER_MASS, 750.0);
        assert_eq!(blind_chance(0.5), 1.0);
        assert_eq!(blind_chance(5.0), 0.4);
        assert_eq!(blind_chance(10.0), 0.1);
        assert_eq!(BLIND_SIDES, [0.0, -20.0, 20.0]);
        assert_eq!(BLIND_MASK, 0x46004003);
        assert_eq!(BLIND_FRACTION, 0.5);
        assert_eq!(CHAIN_RANGE, 250.0);
        assert_eq!(CHAIN_CLOSE, 125.0);
        assert_eq!(MG_DAMAGE, 20.0);
        assert_eq!(MG_SPREAD, 4.0);
        assert_eq!(MG_SPEED, 300.0);
        assert_eq!(MG_RANGE, 500.0);
        assert_eq!(MG_SWEEP, 8.0);
    }

    #[test]
    fn pain() {
        assert_eq!(pain_kind(false, 5.0, false), 0);
        assert_eq!(pain_kind(false, 20.0, false), 1);
        assert_eq!(pain_kind(false, 45.0, false), 2);
        assert_eq!(pain_kind(false, 100.0, false), 3);
        assert_eq!(pain_kind(false, 100.0, true), 0);
        assert_eq!(pain_kind(true, 5.0, false), 1);
        assert_eq!(STAND_THINK, 0.1);
        assert_eq!(STAND_SCALE, 1.5);
        assert_eq!(STAND_BOUNDS_XY, 32.0);
        assert_eq!(STAND_BOUNDS_Z_LOW, -16.0);
        assert_eq!(STAND_BOUNDS_Z_HIGH, 64.0);
    }
}
