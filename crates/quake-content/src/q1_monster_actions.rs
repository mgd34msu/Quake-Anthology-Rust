// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 monster action kernels. Pure core of
//! `src/content/q1/base/monster-actions.ts`.

/// Chainsaw charge time.
pub const CHAINSAW_CHARGE: i32 = 10;
/// Chainsaw max distance.
pub const CHAINSAW_RANGE: f64 = 100.0;
/// Melee triple: (damage, x, y).
pub const MELEE_TRIPLE: [usize; 3] = [100, 4, 3];
/// Jump forward velocity.
pub const JUMP_FORWARD: f64 = 600.0;
/// Jump z (non-tar).
pub const JUMP_Z: f64 = 250.0;
/// Jump touch speed gate.
pub const JUMP_TOUCH_GATE: f64 = 400.0;

/// Jump touch damage: tar 10+10r else 40+10r.
pub fn jump_touch_damage(tar: bool, rand: f64) -> f64 {
    (if tar { 10.0 } else { 40.0 }) + 10.0 * rand
}
/// Tar jump z: 200 + 150*rand.
pub fn tar_jump_z(rand: f64) -> f64 {
    200.0 + rand * 150.0
}
/// Wizard shots: (side, delay).
pub const WIZARD_SHOTS: [(i32, f64); 2] = [(1, 0.8), (-1, 0.3)];
/// Wizard shot offsets.
pub const WIZARD_FORWARD: f64 = 14.0;
pub const WIZARD_UP: f64 = 30.0;
/// Hellknight spike speed: bloody 500 else 300.
pub fn hellknight_speed(bloody: bool) -> f64 {
    if bloody {
        500.0
    } else {
        300.0
    }
}
/// Hellknight yaw offset step.
pub const HELLKNIGHT_OFFSET: f64 = 6.0;

#[cfg(test)]
mod q1_monster_actions_tests {
    use super::*;

    #[test]
    fn jumps() {
        assert_eq!(CHAINSAW_CHARGE, 10);
        assert_eq!(CHAINSAW_RANGE, 100.0);
        assert_eq!(MELEE_TRIPLE, [100, 4, 3]);
        assert_eq!(JUMP_FORWARD, 600.0);
        assert_eq!(JUMP_Z, 250.0);
        assert_eq!(tar_jump_z(0.5), 275.0);
        assert_eq!(jump_touch_damage(false, 0.5), 45.0);
        assert_eq!(jump_touch_damage(true, 0.5), 15.0);
        assert_eq!(JUMP_TOUCH_GATE, 400.0);
    }

    #[test]
    fn shots() {
        assert_eq!(WIZARD_SHOTS, [(1, 0.8), (-1, 0.3)]);
        assert_eq!(WIZARD_FORWARD, 14.0);
        assert_eq!(WIZARD_UP, 30.0);
        assert_eq!(hellknight_speed(true), 500.0);
        assert_eq!(hellknight_speed(false), 300.0);
        assert_eq!(HELLKNIGHT_OFFSET, 6.0);
    }
}
