// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon fire parameters. Port of the pure parameter math in
//! `src/content/q2/foundation/weapons/player.ts` fire implementations
//! (blaster through BFG). Host damage/emit wiring stays out.

/// Blaster: damage by edition/mode, base speed, classic frame advance.
pub fn blaster_damage(rerelease: bool, deathmatch: bool) -> i32 {
    if rerelease || deathmatch {
        15
    } else {
        10
    }
}
pub const BLASTER_SPEED: f64 = 1000.0;
pub const BLASTER_RERELEASE_SPEED: f64 = 1500.0;
/// Hyperblaster damage by mode.
pub fn hyperblaster_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        15
    } else {
        20
    }
}
/// Hyperblaster spin offset at a firing frame (`p_weapon.c`: X/Z plane, Y=0).
pub fn hyperblaster_offset(frame: i32) -> [f64; 3] {
    let rotation = ((frame - 5) as f64 * 2.0 * std::f64::consts::PI) / 6.0;
    [-4.0 * rotation.sin(), 0.0, 4.0 * rotation.cos()]
}
/// Hyperblaster effects bit (`p_weapon.c`: `EF_HYPERBLASTER` on frames 6 and 9).
pub fn hyperblaster_effects(frame: i32) -> i32 {
    if frame == 6 || frame == 9 {
        64
    } else {
        0
    }
}
/// Chaingun shots per firing frame by phase (9/5/remaining).
pub fn chaingun_shots(frame: i32, continues: bool) -> i32 {
    if frame <= 9 {
        1
    } else if frame <= 14 {
        if continues {
            2
        } else {
            1
        }
    } else {
        3
    }
}
/// Chaingun bullet damage by mode.
pub fn chaingun_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        6
    } else {
        8
    }
}
/// Shotgun parameters: `(pellets, damage, knockback, hspread)`
/// (`DEFAULT_SHOTGUN_COUNT = 12` for Shotgun; `DEFAULT_SSHOTGUN_COUNT = 20`
/// total across both barrels for Super Shotgun, per Q2 `g_local.h`/`p_weapon.c`).
pub fn shotgun_params(super_shotgun: bool) -> (i32, i32, i32, i32) {
    if super_shotgun {
        (20, 6, 12, 1000)
    } else {
        (12, 4, 8, 500)
    }
}
/// Yaw offsets (degrees) for the two Super Shotgun barrels (`10` pellets each).
pub const SUPER_SHOTGUN_YAWS: [f64; 2] = [-5.0, 5.0];
/// Railgun damage by edition/mode: (damage, knockback).
pub fn railgun_damage(rerelease: bool, deathmatch: bool) -> (i32, i32) {
    if deathmatch {
        (100, 200)
    } else if rerelease {
        (125, 225)
    } else {
        (150, 250)
    }
}
/// Rocket damage: 100 + [0, 20).
pub fn rocket_damage(random: f64) -> i32 {
    100 + (random * 20.0).floor() as i32
}
/// BFG: minimum 50 cells, damage by mode.
pub const BFG_MIN_AMMO: i32 = 50;
pub fn bfg_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        200
    } else {
        500
    }
}
/// BFG kick pitch kick z jitter amplitude.
pub const BFG_KICK_JITTER: f64 = 8.0;
/// Grenade launcher: damage 120, speed 600, fuse 2.5, radius 160.
pub const GRENADE_LAUNCHER: (i32, f64, f64, i32) = (120, 600.0, 2.5, 160);
/// Rerelease grenade spread: right +-10, up 200 +-10.
pub fn grenade_spread(rx: f64, ry: f64) -> (f64, f64) {
    (
        (-0.9999999403953552 + rx * 1.9999999403953552) * 10.0,
        200.0 + (-0.9999999403953552 + ry * 1.9999999403953552) * 10.0,
    )
}
/// Machinegun/chaingun bullet falloff: damage 8/knockback 2, range 300/500.
pub const BULLET_NEAR: f64 = 300.0;
pub const BULLET_FAR: f64 = 500.0;
/// Blaster offset base (shared by hyperblaster).
pub const BLASTER_OFFSET: [f64; 3] = [24.0, 8.0, -8.0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q2_shotgun_params_match_12_sg_and_20_ssg_pellets() {
        assert_eq!(shotgun_params(false), (12, 4, 8, 500));
        assert_eq!(shotgun_params(true), (20, 6, 12, 1000));

        let sg = crate::q2_weapons::weapon_fire("shotgun", false, false, 0.0, 8, false)
            .expect("shotgun fire");
        assert_eq!(sg.pellets, 12);
        assert_eq!(sg.damage, 4);
        assert_eq!(sg.knockback, 8);
        assert_eq!(sg.direction_spread, [500.0, 500.0]);

        let ssg = crate::q2_weapons::weapon_fire("supershotgun", false, false, 0.0, 7, false)
            .expect("supershotgun fire");
        assert_eq!(ssg.pellets * SUPER_SHOTGUN_YAWS.len() as i32, 20);
        assert_eq!(ssg.damage, 6);
        assert_eq!(ssg.knockback, 12);
        assert_eq!(ssg.direction_spread, [1000.0, 500.0]);
    }
}
