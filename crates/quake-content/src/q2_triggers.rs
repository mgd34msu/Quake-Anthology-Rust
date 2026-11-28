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

/// Push velocity: movedir * (speed * 10), matching TS
/// `scale(movedir, speed * 10)` evaluation order exactly.
pub fn push_velocity(movedir: [f64; 3], speed: f64) -> [f64; 3] {
    let scale = speed * 10.0;
    [movedir[0] * scale, movedir[1] * scale, movedir[2] * scale]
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
