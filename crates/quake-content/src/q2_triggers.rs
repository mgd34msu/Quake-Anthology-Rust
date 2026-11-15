// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 environmental triggers. Port of the pure core of
//! `src/content/q2/base/entities/triggers.ts` (g_trigger.c). Touch/use
//! callbacks are host wiring; the timing/default/velocity math is exact.

/// Default trigger_push speed when unset.
pub const PUSH_DEFAULT_SPEED: f64 = 1000.0;
/// Default trigger_hurt damage when unset.
pub const HURT_DEFAULT_DAMAGE: i32 = 5;
/// Default trigger_monsterjump speed and height when unset.
pub const JUMP_DEFAULT_SPEED: f64 = 200.0;
pub const JUMP_DEFAULT_HEIGHT: f64 = 200.0;
/// Hurt damage means of death (MOD_TRIGGER = 31, world flags 32).
pub const HURT_MEANS: i32 = 31;
pub const HURT_WORLD_FLAGS: i32 = 32;

/// Port of `movedir` from `src/content/q2/foundation/fields.ts`.
pub fn movedir(angles: [f64; 3]) -> [f64; 3] {
    if angles[0] == 0.0 && angles[1] == -1.0 && angles[2] == 0.0 {
        return [0.0, 0.0, 1.0];
    }
    if angles[0] == 0.0 && angles[1] == -2.0 && angles[2] == 0.0 {
        return [0.0, 0.0, -1.0];
    }
    let vectors = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: 0.0,
        },
        quake_core::math::AngleMathRule::Native,
    );
    [
        vectors.forward.x as f64,
        vectors.forward.y as f64,
        vectors.forward.z as f64,
    ]
}

/// InitTrigger: unrotated brushes keep zero movedir, else movedir(angles).
pub fn trigger_movedir(angles: [f64; 3]) -> [f64; 3] {
    if angles == [0.0, 0.0, 0.0] {
        [0.0, 0.0, 0.0]
    } else {
        movedir(angles)
    }
}

/// Hurt re-arm timestamp: spawnflag 16 gives 1s, else one frame.
pub fn hurt_rearm(spawnflags: i32, now: f64, frame: f64) -> f64 {
    now + if spawnflags & 16 != 0 { 1.0 } else { frame }
}

/// Electro sound gate: no flag 4 and the current frame is a multiple of 10.
pub fn hurt_electro_sound(spawnflags: i32, now: f64, frame: f64) -> bool {
    spawnflags & 4 == 0 && (now / frame).round() as i64 % 10 == 0
}

/// Hurt damage flags: world bit when spawnflag 8.
pub fn hurt_damage_flags(spawnflags: i32) -> i32 {
    if spawnflags & 8 != 0 {
        HURT_WORLD_FLAGS
    } else {
        0
    }
}

/// Push velocity: movedir * speed * 10.
pub fn push_velocity(movedir: [f64; 3], speed: f64) -> [f64; 3] {
    [
        movedir[0] * speed * 10.0,
        movedir[1] * speed * 10.0,
        movedir[2] * speed * 10.0,
    ]
}

/// Wind sound re-arm: 1.5s cooldown tracked per player.
pub fn wind_cooldown(now: f64) -> f64 {
    now + 1.5
}

/// Monsterjump velocity: x/y from movedir*speed, z from the body when
/// airborne (ground None), else movedir.z.
pub fn jump_velocity(
    movedir: [f64; 3],
    speed: f64,
    body_velocity_z: f64,
    ground_null: bool,
) -> [f64; 3] {
    [
        movedir[0] * speed,
        movedir[1] * speed,
        if ground_null {
            body_velocity_z
        } else {
            movedir[2]
        },
    ]
}

/// Jump usability: monster, not FL_ONGROUND/FL_SWIM flags, no server flag 2.
pub fn jump_allowed(is_monster: bool, flags: i32, server_flags: i32) -> bool {
    is_monster && flags & 3 == 0 && server_flags & 2 == 0
}

/// Hurt trigger starts solid unless spawnflag 1; use toggle unless flag 2.
pub fn hurt_defaults(spawnflags: i32) -> (bool, bool) {
    (spawnflags & 1 != 0, spawnflags & 2 != 0)
}

/// Monsterjump yaw: y 0 becomes 360 so movedir faces designers' intent.
pub fn jump_angles(angles: [f64; 3]) -> [f64; 3] {
    if angles[1] == 0.0 {
        [angles[0], 360.0, angles[2]]
    } else {
        angles
    }
}

#[cfg(test)]
mod trigger_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn defaults_cases() {
        assert_eq!(trigger_movedir([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        let m = trigger_movedir([0.0, 90.0, 0.0]);
        assert!(near(m[0], 0.0) && near(m[1], 1.0) && near(m[2], 0.0));
        assert_eq!(hurt_defaults(0), (false, false));
        assert_eq!(hurt_defaults(1), (true, false));
        assert_eq!(hurt_defaults(2), (false, true));
        assert_eq!(jump_angles([10.0, 0.0, 5.0]), [10.0, 360.0, 5.0]);
        assert_eq!(jump_angles([10.0, 90.0, 5.0]), [10.0, 90.0, 5.0]);
        assert_eq!(PUSH_DEFAULT_SPEED, 1000.0);
        assert_eq!(HURT_DEFAULT_DAMAGE, 5);
        assert_eq!(JUMP_DEFAULT_SPEED, 200.0);
        assert_eq!((HURT_MEANS, HURT_WORLD_FLAGS), (31, 32));
        assert_eq!(movedir([0.0, -1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(movedir([0.0, -2.0, 0.0]), [0.0, 0.0, -1.0]);
    }

    #[test]
    fn hurt_cases() {
        assert!(near(hurt_rearm(16, 10.0, 0.1), 11.0));
        assert!(near(hurt_rearm(0, 10.0, 0.1), 10.1));
        assert!(hurt_electro_sound(0, 1.0, 0.1));
        assert!(!hurt_electro_sound(4, 1.0, 0.1));
        assert!(!hurt_electro_sound(0, 1.05, 0.1));
        assert_eq!(hurt_damage_flags(8), 32);
        assert_eq!(hurt_damage_flags(0), 0);
    }

    #[test]
    fn velocity_cases() {
        let v = push_velocity([1.0, 0.0, 0.0], 1000.0);
        assert!(near(v[0], 10000.0));
        assert!(near(wind_cooldown(5.0), 6.5));
        let j = jump_velocity([0.0, 1.0, 0.5], 200.0, -50.0, true);
        assert!(near(j[2], -50.0));
        let j = jump_velocity([0.0, 1.0, 0.5], 200.0, -50.0, false);
        assert!(near(j[2], 0.5));
        assert!(jump_allowed(true, 0, 0));
        assert!(!jump_allowed(true, 1, 0));
        assert!(!jump_allowed(true, 0, 2));
        assert!(!jump_allowed(false, 0, 0));
    }
}
