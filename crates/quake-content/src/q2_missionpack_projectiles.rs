// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack projectiles. Pure core of
//! `src/content/q2/missionpacks/projectiles/common.ts`, `bolts.ts`,
//! `mines.ts`, and `trap.ts`. Entity wiring and trace stay host-bound.

/// Shared shot trace mask.
pub const SHOT_MASK: i32 = 0x6000003;
/// Bolt lifetime: 8000 / speed.
pub fn bolt_lifetime(speed: f64) -> f64 {
    8000.0 / speed
}
/// Ion ripper damage radius (100) and render flag (8).
pub const RIPPER_RADIUS: f64 = 100.0;
pub const BOLT_RENDER_FLAGS: i32 = 8;
/// Green blast: damage * (2 rerelease, 3 classic) - 0.5 * distance; MOD 5/1.
pub fn green_points(damage: f64, distance: f64, rerelease: bool) -> f64 {
    damage * if rerelease { 2.0 } else { 3.0 } - 0.5 * distance
}
/// Green blast gate: entity damage >= 5.
pub const GREEN_GATE: f64 = 5.0;
/// Green blast MODs and direct MODs.
pub const GREEN_MOD_RERELEASE: i32 = 5;
pub const GREEN_MOD_CLASSIC: i32 = 1;
/// Homing dot gate (0.3).
pub const HOMING_DOT: f64 = 0.3;
/// Plasma effects mask (0x1000000 | 0x2000).
pub const PLASMA_EFFECTS: i32 = 0x1000000 | 0x2000;
/// Flechette effects (0).
pub const FLECHETTE_EFFECTS: i32 = 0;
/// Blue blaster flash: rerelease 58, classic 1.
pub fn blue_blaster_flash(rerelease: bool) -> i32 {
    if rerelease {
        58
    } else {
        1
    }
}

/// Prox mine damage (90 * multiplier) and kill radius 192.
pub const PROX_DAMAGE: f64 = 90.0;
pub const PROX_RADIUS: f64 = 192.0;
/// Prox knife multiplier (+50 damage, radius 200).
pub const KNIFE_MULTIPLIER: f64 = 50.0;
pub const KNIFE_RADIUS: f64 = 200.0;
/// Knife sound gate (damage > 150).
pub const KNIFE_SOUND: f64 = 150.0;
/// Mine lifetime: damage / 90 (45 for strong mines).
pub fn mine_life(damage: f64, strong: bool) -> f64 {
    if strong {
        45.0
    } else {
        damage / 90.0
    }
}
/// Mine lob: 200 + (2r - 1) * 10 vertical pop.
pub fn mine_pop(random: f64) -> f64 {
    200.0 + (random * 2.0 - 1.0) * 10.0
}
/// Mine sound gate (damage > 90).
pub const MINE_SOUND: f64 = 90.0;
/// Trap damage (100000) and spin rate (150 deg/s).
pub const TRAP_DAMAGE: f64 = 100000.0;
pub const TRAP_SPIN: f64 = 150.0;

#[cfg(test)]
mod projectile_tests {
    use super::*;

    #[test]
    fn bolts() {
        assert_eq!(SHOT_MASK, 0x6000003);
        assert_eq!(bolt_lifetime(800.0), 10.0);
        assert_eq!(RIPPER_RADIUS, 100.0);
        assert_eq!(BOLT_RENDER_FLAGS, 8);
        assert_eq!(green_points(30.0, 20.0, true), 50.0);
        assert_eq!(green_points(30.0, 20.0, false), 80.0);
        assert_eq!(GREEN_GATE, 5.0);
        assert_eq!(GREEN_MOD_RERELEASE, 5);
        assert_eq!(GREEN_MOD_CLASSIC, 1);
        assert_eq!(HOMING_DOT, 0.3);
        assert_eq!(PLASMA_EFFECTS, 0x1000000 | 0x2000);
        assert_eq!(FLECHETTE_EFFECTS, 0);
        assert_eq!(blue_blaster_flash(true), 58);
        assert_eq!(blue_blaster_flash(false), 1);
    }

    #[test]
    fn mines() {
        assert_eq!(PROX_DAMAGE, 90.0);
        assert_eq!(PROX_RADIUS, 192.0);
        assert_eq!(KNIFE_MULTIPLIER, 50.0);
        assert_eq!(KNIFE_RADIUS, 200.0);
        assert_eq!(KNIFE_SOUND, 150.0);
        assert_eq!(mine_life(180.0, false), 2.0);
        assert_eq!(mine_life(180.0, true), 45.0);
        assert_eq!(mine_pop(0.5), 200.0);
        assert_eq!(mine_pop(1.0), 210.0);
        assert_eq!(MINE_SOUND, 90.0);
        assert_eq!(TRAP_DAMAGE, 100000.0);
        assert_eq!(TRAP_SPIN, 150.0);
    }
}
