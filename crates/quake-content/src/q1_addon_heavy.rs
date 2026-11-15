// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon heavy monster kernels. Pure core of
//! `src/content/q1/addons/monsters/heavy/*.ts` (non-generated logic).

/// Lavaman health.
pub const LAVAMAN_HEALTH: usize = 1500;
/// Lavaman default yaw speed.
pub const LAVAMAN_YAW_SPEED: f64 = 20.0;
/// Lavaman crush damage vs shambler / others.
pub const LAVAMAN_CRUSH_SHAMBLER: usize = 20;
pub const LAVAMAN_CRUSH_OTHER: usize = 40;
/// Lavaman pain chance gate.
pub const LAVAMAN_PAIN_CHANCE: f64 = 0.05;
/// Rknight health.
pub const RKNIGHT_HEALTH: usize = 250;
/// Rknight nail ammo: floor(rand*8+0.5).
pub fn rknight_nails(rand: f64) -> i32 {
    (rand * 8.0 + 0.5).floor() as i32
}
/// Rknight ranged threshold: dz > 100 -> 0.7 else 0.5.
pub fn rknight_magic_threshold(dz: f64) -> f64 {
    if dz > 100.0 {
        0.7
    } else {
        0.5
    }
}
/// Rknight ranged gate: random >= 0.2 skips.
pub const RKNIGHT_RANGED_GATE: f64 = 0.2;
/// Rknight pain gate: rand*30 > damage skips.
pub const RKNIGHT_PAIN_SCALE: f64 = 30.0;
/// Rknight gib threshold.
pub const RKNIGHT_GIB_HEALTH: f64 = -40.0;
/// Supershambler aim offset law. rand in -1..1.
pub fn supershambler_offset_y(dz: f64, range: f64, rand: f64) -> f64 {
    if dz > 30.0 {
        100.0 + rand * 50.0
    } else if dz < -30.0 {
        -100.0 + rand * 50.0
    } else if range > 300.0 {
        50.0 + rand * 25.0
    } else if range < 150.0 {
        -50.0 + rand * 25.0
    } else {
        0.0
    }
}
/// Supershambler melee cap: 3 + floor(rand*2+0.5).
pub fn supershambler_cap(rand: f64) -> i32 {
    3 + (rand * 2.0 + 0.5).floor() as i32
}
/// Supershambler close-range smash chance.
pub const SUPERSHAMBLER_SMASH_CHANCE: f64 = 0.8;
/// Supershambler close range.
pub const SUPERSHAMBLER_CLOSE: f64 = 110.0;
/// Supershambler missile speeds: hands 500 else 400 (+100/125 z).
pub fn supershambler_speed(hands: bool) -> f64 {
    if hands {
        500.0
    } else {
        400.0
    }
}
/// Supershambler z velocity base.
pub fn supershambler_z(hands: bool) -> f64 {
    if hands {
        100.0
    } else {
        125.0
    }
}

#[cfg(test)]
mod q1_addon_heavy_tests {
    use super::*;

    #[test]
    fn lavaman() {
        assert_eq!(LAVAMAN_HEALTH, 1500);
        assert_eq!(LAVAMAN_YAW_SPEED, 20.0);
        assert_eq!(LAVAMAN_CRUSH_SHAMBLER, 20);
        assert_eq!(LAVAMAN_CRUSH_OTHER, 40);
        assert_eq!(LAVAMAN_PAIN_CHANCE, 0.05);
    }

    #[test]
    fn rknight() {
        assert_eq!(RKNIGHT_HEALTH, 250);
        assert_eq!(rknight_nails(0.0), 0);
        assert_eq!(rknight_nails(0.999), 8);
        assert_eq!(rknight_magic_threshold(101.0), 0.7);
        assert_eq!(rknight_magic_threshold(50.0), 0.5);
        assert_eq!(RKNIGHT_RANGED_GATE, 0.2);
        assert_eq!(RKNIGHT_PAIN_SCALE, 30.0);
        assert_eq!(RKNIGHT_GIB_HEALTH, -40.0);
    }

    #[test]
    fn supershambler() {
        assert_eq!(supershambler_offset_y(40.0, 200.0, 0.5), 125.0);
        assert_eq!(supershambler_offset_y(-40.0, 200.0, 0.5), -75.0);
        assert_eq!(supershambler_offset_y(0.0, 400.0, 1.0), 75.0);
        assert_eq!(supershambler_offset_y(0.0, 100.0, 1.0), -25.0);
        assert_eq!(supershambler_offset_y(0.0, 200.0, 1.0), 0.0);
        assert_eq!(supershambler_cap(0.6), 4);
        assert_eq!(SUPERSHAMBLER_SMASH_CHANCE, 0.8);
        assert_eq!(SUPERSHAMBLER_CLOSE, 110.0);
        assert_eq!(supershambler_speed(true), 500.0);
        assert_eq!(supershambler_speed(false), 400.0);
        assert_eq!(supershambler_z(true), 100.0);
        assert_eq!(supershambler_z(false), 125.0);
    }
}
