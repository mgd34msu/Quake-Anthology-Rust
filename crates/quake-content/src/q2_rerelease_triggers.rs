// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease trigger kernels. Pure core of
//! `src/content/q2/rerelease/triggers.ts`: spawn defaults, touch
//! formulas, and sound tables.

/// Push default speed.
pub const PUSH_DEFAULT_SPEED: i32 = 1000;
/// Hurt default damage.
pub const HURT_DEFAULT_DAMAGE: i32 = 5;
/// Monster-jump default speed and height.
pub const MONSTERJUMP_SPEED: i32 = 200;
pub const MONSTERJUMP_HEIGHT: i32 = 200;
/// Push toggle wait.
pub const PUSH_WAIT: f64 = 10.0;
/// Push active/inactive think interval.
pub const PUSH_THINK: f64 = 0.1;
/// Wind sound debounce.
pub const WIND_DEBOUNCE: f64 = 1.5;
/// Hurt sound debounce.
pub const HURT_SOUND_DEBOUNCE: f64 = 1.0;
/// Hurt touch timestamp with flag 16.
pub const HURT_TIMESTAMP_LONG: f64 = 1.0;
/// Hurt touch timestamp default.
pub const HURT_TIMESTAMP: f64 = 0.1;
/// Hurt means of death.
pub const HURT_MEANS: i32 = 31;
/// Hurt flags with spawnflag 8.
pub const HURT_FLAG: i32 = 32;
/// Hurt noise.
pub const HURT_NOISE: &str = "world/electro.wav";
/// Wind sound.
pub const WIND_SOUND: &str = "misc/windfly.wav";
/// Tunnel sparks count.
pub const SPARK_COUNT: i32 = 10;
/// Tunnel spark color base.
pub const SPARK_COLOR_BASE: i32 = 0x74;
/// Tunnel spark color range.
pub const SPARK_COLOR_RANGE: f64 = 8.0;

/// Soundfx table by noise key.
pub fn soundfx(noise: i32) -> Option<&'static str> {
    match noise {
        1 => Some("world/x_alarm.wav"),
        2 => Some("world/flyby1.wav"),
        4 => Some("world/amb12.wav"),
        5 => Some("world/amb17.wav"),
        7 => Some("world/bigpump2.wav"),
        _ => None,
    }
}

/// Origin spawnflag validation (zeroes when absent).
pub fn spawnflag_default(value: Option<i32>) -> i32 {
    value.unwrap_or(0)
}

/// Push velocity: movedir * speed * 10.
pub fn push_velocity(movedir: [f64; 3], speed: f64) -> [f64; 3] {
    [
        movedir[0] * speed * 10.0,
        movedir[1] * speed * 10.0,
        movedir[2] * speed * 10.0,
    ]
}

/// Push active-phase origin step: speed * 0.01 * (index + random).
pub fn spark_origin(origin: [f64; 3], speed: f64, index: i32, random: f64) -> [f64; 3] {
    [
        origin[0],
        origin[1],
        origin[2] + speed * 0.01 * (index as f64 + random),
    ]
}

/// Spark color: 0x74 + floor(random * 8).
pub fn spark_color(random: f64) -> i32 {
    SPARK_COLOR_BASE + (random * SPARK_COLOR_RANGE).floor() as i32
}

/// Hurt timestamp after a touch.
pub fn hurt_timestamp(now: f64, long: bool) -> f64 {
    now + if long {
        HURT_TIMESTAMP_LONG
    } else {
        HURT_TIMESTAMP
    }
}

/// Hurt gating: players only (32), monsters only (64), or timestamp.
pub fn hurt_gated(
    spawnflags: i32,
    is_player: bool,
    is_monster: bool,
    timestamp: f64,
    now: f64,
) -> bool {
    ((spawnflags & 32) != 0 && is_player)
        || ((spawnflags & 64) != 0 && is_monster)
        || timestamp > now
}

/// Hurt damage flags: 32 with spawnflag 8.
pub fn hurt_flags(spawnflags: i32) -> i32 {
    if (spawnflags & 8) != 0 {
        HURT_FLAG
    } else {
        0
    }
}

/// Killbox deadly flag: spawnflag 2.
pub fn killbox_deadly(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// Killbox exact-toe flag: spawnflag 4.
pub fn killbox_exact(spawnflags: i32) -> bool {
    (spawnflags & 4) != 0
}

/// Monster-jump grounded velocity z from movedir.
pub fn monster_jump_z(movedir: [f64; 3], _speed: f64, grounded: bool, current_z: f64) -> f64 {
    if grounded {
        movedir[2]
    } else {
        current_z
    }
}

// ---------------------------------------------------------------------------
// Live dispatch: `Q2RereleaseTriggers::spawn` switch and its callback
// table (`rerelease/triggers.ts`). Kernels above supply the formulas;
// this layer owns registration and fail-closed spawn dispatch.
// ---------------------------------------------------------------------------

/// Spawn classnames handled by `Q2RereleaseTriggers::spawn`.
pub const TRIGGER_CLASSNAMES: &[&str] = &[
    "func_killbox",
    "trigger_push",
    "trigger_hurt",
    "trigger_gravity",
    "trigger_monsterjump",
    "target_gravity",
    "target_soundfx",
];

/// Trigger think callbacks (`rr.*` names from TS `callbacks`).
pub const TRIGGER_THINK: &[&str] = &[
    "rr.trigger_push_active",
    "rr.trigger_push_inactive",
    "rr.update_target_soundfx",
];
/// Trigger touch callbacks.
pub const TRIGGER_TOUCH: &[&str] = &[
    "rr.trigger_push_touch",
    "rr.hurt_touch",
    "rr.trigger_gravity_touch",
    "rr.trigger_monsterjump_touch",
];
/// Trigger use callbacks.
pub const TRIGGER_USE: &[&str] = &[
    "rr.trigger_gravity_use",
    "rr.hurt_use",
    "rr.use_target_gravity",
    "rr.use_target_soundfx",
    "rr.use_killbox",
];

/// Whether the trigger module handles a classname (host falls through on false).
pub fn trigger_spawn(classname: &str) -> bool {
    TRIGGER_CLASSNAMES.contains(&classname)
}

/// Spawn sound gate for `target_soundfx`: valid noise keys only.
pub fn soundfx_spawn(noise: i32) -> bool {
    soundfx(noise).is_some()
}

/// `trigger_gravity` spawn requires a `gravity` spawnfield (else removed).
pub fn gravity_spawn(has_gravity: bool) -> bool {
    has_gravity
}

/// `trigger_push` spawnflag 8 without a targetname becomes a brush mover.
pub fn push_brush(spawnflags: i32, has_targetname: bool) -> bool {
    !has_targetname && (spawnflags & 8) != 0
}

#[cfg(test)]
mod q2_rerelease_triggers_tests {
    use super::*;

    #[test]
    fn defaults_and_tables() {
        assert_eq!(PUSH_DEFAULT_SPEED, 1000);
        assert_eq!(HURT_DEFAULT_DAMAGE, 5);
        assert_eq!(MONSTERJUMP_SPEED, 200);
        assert_eq!(MONSTERJUMP_HEIGHT, 200);
        assert_eq!(soundfx(1), Some("world/x_alarm.wav"));
        assert_eq!(soundfx(7), Some("world/bigpump2.wav"));
        assert_eq!(soundfx(3), None);
        assert_eq!(spawnflag_default(None), 0);
        assert_eq!(spawnflag_default(Some(5)), 5);
        assert_eq!(HURT_NOISE, "world/electro.wav");
        assert_eq!(WIND_SOUND, "misc/windfly.wav");
    }

    #[test]
    fn live_dispatch() {
        assert_eq!(TRIGGER_CLASSNAMES.len(), 7);
        assert!(trigger_spawn("trigger_push"));
        assert!(trigger_spawn("func_killbox"));
        assert!(!trigger_spawn("misc_flare"));
        assert_eq!(TRIGGER_THINK.len(), 3);
        assert_eq!(TRIGGER_TOUCH.len(), 4);
        assert_eq!(TRIGGER_USE.len(), 5);
        assert!(soundfx_spawn(1));
        assert!(!soundfx_spawn(3));
        assert!(gravity_spawn(true));
        assert!(!gravity_spawn(false));
        assert!(push_brush(8, false));
        assert!(!push_brush(8, true));
        assert!(!push_brush(0, false));
    }

    #[test]
    fn formulas() {
        assert_eq!(push_velocity([0.0, 0.0, 1.0], 100.0), [0.0, 0.0, 1000.0]);
        assert_eq!(spark_color(0.5), 0x74 + 4);
        assert_eq!(spark_color(0.0), 0x74);
        let origin = spark_origin([1.0, 2.0, 3.0], 1000.0, 1, 0.5);
        assert_eq!(origin, [1.0, 2.0, 18.0]);
        assert_eq!(hurt_timestamp(10.0, true), 11.0);
        assert_eq!(hurt_timestamp(10.0, false), 10.1);
        assert!(hurt_gated(32, true, false, 0.0, 10.0));
        assert!(!hurt_gated(32, false, false, 0.0, 10.0));
        assert!(hurt_gated(64, false, true, 0.0, 10.0));
        assert!(hurt_gated(0, false, false, 11.0, 10.0));
        assert!(!hurt_gated(0, false, false, 9.0, 10.0));
        assert_eq!(hurt_flags(8), 32);
        assert_eq!(hurt_flags(0), 0);
        assert!(killbox_deadly(2));
        assert!(!killbox_deadly(1));
        assert!(killbox_exact(4));
        assert_eq!(monster_jump_z([0.0, 0.0, 200.0], 200.0, true, 50.0), 200.0);
        assert_eq!(monster_jump_z([0.0, 0.0, 200.0], 200.0, false, 50.0), 50.0);
        assert_eq!(HURT_MEANS, 31);
    }
}
