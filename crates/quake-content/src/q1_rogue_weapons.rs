// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 rogue weapon kernels. Pure core of
//! `src/content/q1/missionpacks/rogue-weapons.ts`.

/// Lava-nail damage: powered 30 else 15; player 18 else 9 (powered).
pub fn lava_nail_damage(powered: bool, player: bool) -> f64 {
    if player {
        if powered {
            18.0
        } else {
            9.0
        }
    } else if powered {
        30.0
    } else {
        15.0
    }
}
/// Multi-rocket damage: 60 + 15*rand, halved shambler/dragon.
pub fn multi_rocket_damage(rand: f64, halved: bool) -> f64 {
    let damage = 60.0 + rand * 15.0;
    if halved {
        damage * 0.5
    } else {
        damage
    }
}
/// Plasma wall damage: 50.
pub const PLASMA_WALL_DAMAGE: usize = 50;
/// Plasma flesh damage: 80 + 20*rand, halved shambler.
pub fn plasma_damage(rand: f64, shambler: bool) -> f64 {
    let damage = 80.0 + rand * 20.0;
    if shambler {
        damage * 0.5
    } else {
        damage
    }
}
/// Multi-grenade max hits: 5.
pub const MULTI_MAX_HITS: usize = 5;
/// Multi-grenade shots: (offset, frame).
pub const MULTI_SHOTS: [(f64, i32); 4] = [(-10.0, 2), (-5.0, 3), (5.0, 0), (10.0, 1)];
/// Plasma particles: count 200, color 225.
pub const PLASMA_PARTICLE_COUNT: usize = 200;
pub const PLASMA_PARTICLE_COLOR: i32 = 225;
/// Mini-grenade radius damage.
pub fn mini_grenade_damage(player: bool, mini: bool) -> f64 {
    if mini {
        if player { 90.0 } else { 60.0 }
    } else {
        120.0
    }
}
/// Plasma discharge: 35 * ammo.
pub fn plasma_discharge(ammo: f64) -> f64 {
    35.0 * ammo
}
/// Plasma explosion radius damage.
pub const PLASMA_RADIUS_DAMAGE: usize = 70;

/// Lava powered gate: lava-supernailgun with at least 2 nails.
pub fn lava_powered(weapon: &str, nails: i32) -> bool {
    weapon == "rogue:lava-supernailgun" && nails >= 2
}

/// Lava ammo cost.
pub fn lava_ammo_cost(powered: bool) -> i32 {
    if powered {
        2
    } else {
        1
    }
}

/// Mini-grenade split spread: forward 100, up 400; random
/// components forward 60, right 40, up 60.
pub fn mini_grenade_spread(r_forward: f64, r_right: f64, r_up: f64) -> (f64, f64, f64) {
    ((r_forward * 2.0 - 1.0) * 60.0 - 30.0, (r_right * 2.0 - 1.0) * 40.0 - 20.0, (r_up * 2.0 - 1.0) * 60.0 - 30.0)
}

/// Multi-rocket yaw offset factor.
pub const MULTI_YAW_FACTOR: f64 = 0.66;
/// Multi-rocket single-player velocity offset factor.
pub const MULTI_VELOCITY_FACTOR: f64 = 8.0;
/// Plasma lightning beam range and count.
pub const PLASMA_BEAM_RANGE: f64 = 320.0;
pub const PLASMA_BEAM_MAX: usize = 5;

#[cfg(test)]
mod q1_rogue_weapons_tests {
    use super::*;

    #[test]
    fn lava() {
        assert_eq!(lava_nail_damage(true, false), 30.0);
        assert_eq!(lava_nail_damage(false, false), 15.0);
        assert_eq!(lava_nail_damage(true, true), 18.0);
        assert_eq!(lava_nail_damage(false, true), 9.0);
    }

    #[test]
    fn multi() {
        assert_eq!(multi_rocket_damage(0.0, false), 60.0);
        assert_eq!(multi_rocket_damage(1.0, false), 75.0);
        assert_eq!(multi_rocket_damage(0.0, true), 30.0);
        assert_eq!(MULTI_MAX_HITS, 5);
        assert_eq!(MULTI_SHOTS.len(), 4);
        assert_eq!(MULTI_SHOTS[0], (-10.0, 2));
        assert_eq!(MULTI_SHOTS[3], (10.0, 1));
    }

    #[test]
    fn lava_powered_gate() {
        assert!(lava_powered("rogue:lava-supernailgun", 2));
        assert!(!lava_powered("rogue:lava-supernailgun", 1));
        assert!(!lava_powered("rogue:lava-nailgun", 5));
        assert_eq!(lava_ammo_cost(true), 2);
        assert_eq!(lava_ammo_cost(false), 1);
        assert_eq!(mini_grenade_spread(0.5, 0.5, 0.5), (-30.0, -20.0, -30.0));
        assert_eq!(mini_grenade_spread(1.0, 1.0, 1.0), (30.0, 20.0, 30.0));
        assert_eq!(MULTI_YAW_FACTOR, 0.66);
        assert_eq!(MULTI_VELOCITY_FACTOR, 8.0);
        assert_eq!(PLASMA_BEAM_RANGE, 320.0);
        assert_eq!(PLASMA_BEAM_MAX, 5);
    }

    #[test]
    fn plasma() {
        assert_eq!(PLASMA_WALL_DAMAGE, 50);
        assert_eq!(plasma_damage(0.0, false), 80.0);
        assert_eq!(plasma_damage(1.0, false), 100.0);
        assert_eq!(plasma_damage(0.0, true), 40.0);
        assert_eq!(PLASMA_PARTICLE_COUNT, 200);
        assert_eq!(PLASMA_PARTICLE_COLOR, 225);
    }
}
