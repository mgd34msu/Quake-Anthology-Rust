// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack gekk kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/gekk.ts`. AI wiring, trace, and
//! weapons stay host-bound.

/// Gekk species stats.
pub const GEKK_HEALTH: f64 = 125.0;
pub const GEKK_GIB: f64 = -30.0;
pub const GEKK_MASS: f64 = 300.0;
pub const GEKK_SCALE: f64 = 1.0;
pub const GEKK_MODEL: &str = "models/monsters/gekk/tris.md2";
pub const GEKK_CLASSNAME: &str = "monster_gekk";
pub const GEKK_KIND: &str = "gekk";
pub const GEKK_INITIAL_MOVE: &str = "gekk_move_stand";
/// Gekk swim flags.
pub const FL_SWIM: i32 = 2;
/// Gekk attack ranges: near 440, mid 940.
pub const RANGE_NEAR: f64 = 440.0;
pub const RANGE_MID: f64 = 940.0;
/// Gekk acid impulse: xz 100, z 200 + 100r, scaled 0.7 below 50 damage else 1.2.
pub fn acid_scale(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}
/// Gekk loot velocity scale: head 0.5, else 3.
pub fn loot_scale(head: bool) -> f64 {
    if head {
        0.5
    } else {
        3.0
    }
}
/// Gekk swim exit roll (0.7) and idle-regen roll (0.75).
pub const SWIM_EXIT: f64 = 0.7;
pub const IDLE_REGEN: f64 = 0.75;
/// Gekk regen tick: +10 + 10r, capped at max health.
pub fn regen(health: f64, max: f64, random: f64) -> f64 {
    (health + 10.0 + 10.0 * random).min(max)
}
/// Gekk dodge: 25% chance; skill-0 duck coin-flip; skill<3 duck thresholds.
pub const DODGE_CHANCE: f64 = 0.25;
/// Gekk death pick: >0.66 death1, >0.33 death3, else death4.
pub fn death_move(random: f64) -> &'static str {
    if random > 0.66 {
        "gekk_move_death1"
    } else if random > 0.33 {
        "gekk_move_death3"
    } else {
        "gekk_move_death4"
    }
}
/// Gekk swim depth probe leg (18 rerelease, 24 classic).
pub fn swim_probe(rerelease: bool) -> f64 {
    if rerelease {
        18.0
    } else {
        24.0
    }
}
/// Gekk jump heights.
pub const JUMP_DOWN: f64 = 256.0;
pub const JUMP_UP: f64 = 68.0;

#[cfg(test)]
mod gekk_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(GEKK_HEALTH, 125.0);
        assert_eq!(GEKK_GIB, -30.0);
        assert_eq!(GEKK_MASS, 300.0);
        assert_eq!(GEKK_SCALE, 1.0);
        assert_eq!(GEKK_MODEL, "models/monsters/gekk/tris.md2");
        assert_eq!(GEKK_CLASSNAME, "monster_gekk");
        assert_eq!(GEKK_INITIAL_MOVE, "gekk_move_stand");
        assert_eq!(FL_SWIM, 2);
        assert_eq!(RANGE_NEAR, 440.0);
        assert_eq!(RANGE_MID, 940.0);
    }

    #[test]
    fn combat() {
        assert_eq!(acid_scale(20.0), 0.7);
        assert_eq!(acid_scale(60.0), 1.2);
        assert_eq!(loot_scale(true), 0.5);
        assert_eq!(loot_scale(false), 3.0);
        assert_eq!(SWIM_EXIT, 0.7);
        assert_eq!(IDLE_REGEN, 0.75);
        assert_eq!(regen(100.0, 125.0, 0.5), 115.0);
        assert_eq!(regen(120.0, 125.0, 0.9), 125.0);
        assert_eq!(DODGE_CHANCE, 0.25);
        assert_eq!(death_move(0.9), "gekk_move_death1");
        assert_eq!(death_move(0.5), "gekk_move_death3");
        assert_eq!(death_move(0.1), "gekk_move_death4");
        assert_eq!(swim_probe(true), 18.0);
        assert_eq!(swim_probe(false), 24.0);
        assert_eq!(JUMP_DOWN, 256.0);
        assert_eq!(JUMP_UP, 68.0);
    }
}
