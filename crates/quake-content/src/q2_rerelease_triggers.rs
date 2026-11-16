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

// ---------------------------------------------------------------------------
// Live spawn/think/use/touch detail (`rerelease/triggers.ts`
// `Q2RereleaseTriggers` + `rerelease/killbox.ts` `killQ2RereleaseBox`):
// push/hurt/gravity/monsterjump/killbox plus the complete linked
// overlap loop. Pure decision kernels; the host owns mutation,
// scheduling, and emission.
// ---------------------------------------------------------------------------

/// Push active/inactive phase step (seconds).
pub const PUSH_STEP: f64 = 0.1;
/// Tunnel-spark direction: zero vector.
pub const SPARK_DIRECTION: [f64; 3] = [0.0, 0.0, 0.0];
/// Kill-box victim damage.
pub const KILLBOX_DAMAGE: i32 = 100000;
/// Kill-box means while spawning.
pub const KILLBOX_MEANS_SPAWN: i32 = 57;
/// Kill-box means otherwise.
pub const KILLBOX_MEANS: i32 = 21;
/// Kill-box damage flags.
pub const KILLBOX_FLAGS: i32 = 32;
/// Coop player-collision clipmask clear.
pub const COOP_CLIP_CLEAR: i32 = 0x40000000;

/// Trigger init hidden flag (`serverFlags |= 1`).
pub fn trigger_init_flags(server_flags: i32) -> i32 {
    server_flags | 1
}

/// Trigger init movedir-zero when angles are zero and `angle` is absent.
pub fn trigger_movedir_zero(angles: [f64; 3], has_angle: bool) -> bool {
    angles[0] == 0.0 && angles[1] == 0.0 && angles[2] == 0.0 && !has_angle
}

/// `toggleUse` solid target from the current solid.
pub fn toggle_solid(is_none: bool) -> &'static str {
    if is_none {
        "trigger"
    } else {
        "none"
    }
}

/// `trigger_push` speed default (`speed ||= 1000`).
pub fn push_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        PUSH_DEFAULT_SPEED as f64
    } else {
        speed
    }
}

/// `trigger_push` wait default (`wait ||= 10`).
pub fn push_wait(wait: f64) -> f64 {
    if wait == 0.0 {
        PUSH_WAIT
    } else {
        wait
    }
}

/// Push phase deadline (`now + 0.1 + wait`).
pub fn push_delay_next(now: f64, wait: f64) -> f64 {
    now + PUSH_STEP + wait
}

/// Push brush-mover solid.
pub fn push_brush_solid() -> &'static str {
    "brush"
}

/// Push brush-mover server flags (cleared).
pub fn push_brush_server_flags() -> i32 {
    0
}

/// Push brush-mover visibility (shown).
pub fn push_brush_visible() -> bool {
    true
}

/// Push think phase center: `origin + (min + max) * 0.5`.
pub fn push_center(origin: [f64; 3], min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + (min[0] + max[0]) * 0.5,
        origin[1] + (min[1] + max[1]) * 0.5,
        origin[2] + (min[2] + max[2]) * 0.5,
    ]
}

/// Push touch clip gate (`spawnflags & 16 && !clipTrigger` blocks).
pub fn push_clip_gated(spawnflags: i32, clip_ok: bool) -> bool {
    (spawnflags & 16) != 0 && !clip_ok
}

/// Push touch victim gate: owned, bodied, and grenade or alive.
pub fn push_touch_victim(
    has_owner: bool,
    has_body: bool,
    is_grenade: bool,
    health: f64,
) -> bool {
    has_owner && has_body && (is_grenade || health > 0.0)
}

/// Push wind-sound gate (`spawnflags & 4 == 0 && windSoundTime < now`).
pub fn push_wind_sound_ok(spawnflags: i32, wind_time: f64, now: f64) -> bool {
    (spawnflags & 4) == 0 && wind_time < now
}

/// Push wind-sound next time (`now + 1.5`).
pub fn push_wind_next_time(now: f64) -> f64 {
    now + WIND_DEBOUNCE
}

/// Push touch self-remove gate (`spawnflags & 1`).
pub fn push_remove_after(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// `trigger_hurt` damage default (`damage ||= 5`).
pub fn hurt_damage(damage: i32) -> i32 {
    if damage == 0 {
        HURT_DEFAULT_DAMAGE
    } else {
        damage
    }
}

/// `trigger_hurt` solid-`none` gate (`spawnflags & 1`).
pub fn hurt_solid_none(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// `trigger_hurt` `use` binding gate (`spawnflags & 2`).
pub fn hurt_use_bound(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// `hurtUse` clears `use` when spawnflag 2 is absent.
pub fn hurt_use_clears(spawnflags: i32) -> bool {
    (spawnflags & 2) == 0
}

/// Hurt touch victim gate: bodied, damageable, and a player, monster,
/// damageable target, or explobox.
pub fn hurt_touch_victim(
    has_body: bool,
    can_take_damage: bool,
    is_player: bool,
    is_monster: bool,
    damageable_target: bool,
    is_explobox: bool,
) -> bool {
    has_body && can_take_damage && (is_player || is_monster || damageable_target || is_explobox)
}

/// Hurt touch clip gate (`spawnflags & 128 && !clipTrigger` blocks).
pub fn hurt_clip_gated(spawnflags: i32, clip_ok: bool) -> bool {
    (spawnflags & 128) != 0 && !clip_ok
}

/// Hurt touch sound gate (`spawnflags & 4 == 0 && soundTimes < now`).
pub fn hurt_sound_ok(spawnflags: i32, sound_time: f64, now: f64) -> bool {
    (spawnflags & 4) == 0 && sound_time < now
}

/// Hurt touch next sound time (`now + 1`).
pub fn hurt_sound_next_time(now: f64) -> f64 {
    now + HURT_SOUND_DEBOUNCE
}

/// `trigger_gravity` / `trigger_monsterjump` toggle-`use` gate (`& 3`).
pub fn gravity_toggle_use(spawnflags: i32) -> bool {
    (spawnflags & 3) != 0
}

/// `trigger_gravity` / `trigger_monsterjump` solid-`none` gate (`& 2`).
pub fn gravity_solid_none(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// `trigger_gravity` touch clip gate (`& 4 && !clipTrigger` blocks).
pub fn gravity_clip_gated(spawnflags: i32, clip_ok: bool) -> bool {
    (spawnflags & 4) != 0 && !clip_ok
}

/// `trigger_monsterjump` speed default (`speed ||= 200`).
pub fn monsterjump_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        MONSTERJUMP_SPEED as f64
    } else {
        speed
    }
}

/// `trigger_monsterjump` height default (`height || 200`).
pub fn monsterjump_height(height: f64) -> f64 {
    if height == 0.0 {
        MONSTERJUMP_HEIGHT as f64
    } else {
        height
    }
}

/// `trigger_monsterjump` spawn yaw fix: `y == 0` becomes `360`.
pub fn monsterjump_yaw_fix(y: f64) -> f64 {
    if y == 0.0 {
        360.0
    } else {
        y
    }
}

/// Monster-jump touch victim gate: monster without ground flags.
pub fn monsterjump_victim(is_monster: bool, flags: i32, server_flags: i32) -> bool {
    is_monster && (flags & 3) == 0 && (server_flags & 2) == 0
}

/// Monster-jump touch full velocity (`movedir * speed`, grounded z).
pub fn monsterjump_velocity(
    movedir: [f64; 3],
    speed: f64,
    grounded: bool,
    current_z: f64,
) -> [f64; 3] {
    [
        movedir[0] * speed,
        movedir[1] * speed,
        if grounded { movedir[2] } else { current_z },
    ]
}

/// `target_soundfx` volume default (`volume ||= 1`).
pub fn soundfx_volume(volume: f64) -> f64 {
    if volume == 0.0 {
        1.0
    } else {
        volume
    }
}

/// `target_soundfx` attenuation: `-1 -> 0`, `0 -> 1`, else verbatim.
pub fn soundfx_attenuation(attenuation: f64) -> f64 {
    if attenuation == -1.0 {
        0.0
    } else if attenuation == 0.0 {
        1.0
    } else {
        attenuation
    }
}

/// `target_soundfx` `use` schedules the think after `delay`.
pub fn soundfx_delay(delay: f64) -> f64 {
    delay
}

/// Kill-box absolute minimum from body origin and bounds.
pub fn killbox_absolute_min(origin: [f64; 3], min: [f64; 3]) -> [f64; 3] {
    [origin[0] + min[0], origin[1] + min[1], origin[2] + min[2]]
}

/// Kill-box absolute maximum from body origin and bounds.
pub fn killbox_absolute_max(origin: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [origin[0] + max[0], origin[1] + max[1], origin[2] + max[2]]
}

/// `killQ2RereleaseBox` axis-overlap test between the kill-box absolute
/// bounds `(min, max)` and one linked observation's absolute bounds.
pub fn killbox_overlap(min: [f64; 3], max: [f64; 3], omin: [f64; 3], omax: [f64; 3]) -> bool {
    !(omax[0] < min[0]
        || omin[0] > max[0]
        || omax[1] < min[1]
        || omin[1] > max[1]
        || omax[2] < min[2]
        || omin[2] > max[2])
}

/// Kill-box noclip early return (`players.states` noclip skips the loop).
pub fn killbox_noclip_skip(noclip: bool) -> bool {
    noclip
}

/// Kill-box spawn victim skip: cooperative spawning with player
/// collision disabled skips players.
pub fn killbox_skip_coop_player(
    spawning: bool,
    is_coop: bool,
    coop_collision: bool,
    is_player: bool,
) -> bool {
    spawning && is_coop && !coop_collision && is_player
}

/// Kill-box exact-brush gate (`exact && brush model && !clipTrigger` skips).
pub fn killbox_exact_skip(exact: bool, is_brush_model: bool, clip_ok: bool) -> bool {
    exact && is_brush_model && !clip_ok
}

/// Kill-box coop teammate gate: cooperative player-player pairs clear
/// the collision clip and skip damage.
pub fn killbox_coop_collision(is_coop: bool, entity_is_player: bool, target_is_player: bool) -> bool {
    is_coop && entity_is_player && target_is_player
}

/// Kill-box means of death by spawn state.
pub fn killbox_means(spawning: bool) -> i32 {
    if spawning {
        KILLBOX_MEANS_SPAWN
    } else {
        KILLBOX_MEANS
    }
}

/// Kill-box victim scan gate: linked, damageable, and not a box solid.
pub fn killbox_victim_gate(has_linked: bool, can_take_damage: bool, is_box_solid: bool) -> bool {
    has_linked && can_take_damage && !is_box_solid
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
