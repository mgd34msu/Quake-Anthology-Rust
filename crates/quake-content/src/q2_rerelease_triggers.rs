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

// ---------------------------------------------------------------------------
// Live execution (`triggers.ts` `Q2RereleaseTriggers` touch / knock /
// damage over the base seams, plus `killbox.ts`): trigger state machine
// mirroring the module fields (`soundTimes`, `deadlyKillBox`) and the
// per-entity touch/think legs. Every decision delegates to the kernels
// above; the host owns entity mutation, scheduling, traces and emission.
// ---------------------------------------------------------------------------

/// Push think phase (`pushActive` / `pushInactive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushPhase {
    /// `pushActive` (sparks, touch bound).
    Active,
    /// `pushInactive` (touch cleared).
    Inactive,
}

/// Push think outcome: phase after the step + the touch-binding write
/// the host applies (`Some(true)` binds, `Some(false)` clears,
/// `None` keeps) + spark origins to emit in the active phase.
#[derive(Clone, Debug, PartialEq)]
pub struct PushThinkOutcome {
    pub phase: PushPhase,
    pub touch_bound: Option<bool>,
    pub sparks: Vec<[f64; 3]>,
}

/// Push touch outcome: victim velocity, wind-sound flag, the host's
/// next wind-debounce write, and self-remove.
#[derive(Clone, Debug, PartialEq)]
pub struct PushTouchOutcome {
    pub victim_velocity: Option<[f64; 3]>,
    pub wind_sound: bool,
    pub wind_next: Option<f64>,
    pub remove_after: bool,
}

/// Hurt touch outcome: damage numbers, the timestamp write, and the
/// noise flag (host emits the sound event).
#[derive(Clone, Debug, PartialEq)]
pub struct HurtTouchOutcome {
    pub applied: bool,
    pub damage: i32,
    pub flags: i32,
    pub means: i32,
    pub noise: bool,
    pub timestamp: f64,
}

/// Kill-box victim observation (host linked-bounds snapshot).
#[derive(Clone, Debug, PartialEq)]
pub struct KillboxObservation {
    /// Actor slot.
    pub actor: i32,
    /// Absolute minimum (`body.origin + bounds.min`).
    pub omin: [f64; 3],
    /// Absolute maximum (`body.origin + bounds.max`).
    pub omax: [f64; 3],
    /// Whether the host reports the actor as a player.
    pub is_player: bool,
    /// Whether the actor is currently linked.
    pub has_linked: bool,
    /// Whether combat can take damage.
    pub can_take_damage: bool,
    /// Whether the entity solid is `"box"`.
    pub is_box_solid: bool,
    /// Whether the spawn model is a `*` brush model.
    pub is_brush_model: bool,
    /// `clipTrigger` result for the exact-brush gate.
    pub clip_ok: bool,
}

/// One kill-box damage record (host applies `game.damage`).
#[derive(Clone, Debug, PartialEq)]
pub struct KillboxVictim {
    pub actor: i32,
    pub damage: i32,
    pub means: i32,
    pub flags: i32,
}

/// Trigger state machine (`Q2RereleaseTriggers` module fields).
#[derive(Clone, Debug, PartialEq)]
pub struct TriggersMachine {
    /// `soundTimes`: (trigger actor slot, next sound time).
    pub sound_times: Vec<(i32, f64)>,
    /// `deadlyKillBox` (players module flag, mirrored here).
    pub deadly_kill_box: bool,
    /// `entity.timestamp` (hurt touch debounce).
    pub timestamp: f64,
    /// `entity.delay` (push phase deadline).
    pub delay: f64,
    /// `entity.wait` (push phase wait).
    pub wait: f64,
    /// Current push phase.
    pub push_phase: PushPhase,
}

impl Default for TriggersMachine {
    fn default() -> Self {
        TriggersMachine {
            sound_times: Vec::new(),
            deadly_kill_box: false,
            timestamp: 0.0,
            delay: 0.0,
            wait: 0.0,
            push_phase: PushPhase::Active,
        }
    }
}

impl TriggersMachine {
    /// `spawn` dispatch over the trigger switch.
    pub fn spawn(&self, classname: &str) -> bool {
        trigger_spawn(classname)
    }

    /// `target_soundfx` spawn gate.
    pub fn soundfx_spawn(&self, noise: i32) -> bool {
        soundfx_spawn(noise)
    }

    /// `trigger_gravity` spawn gate.
    pub fn gravity_spawn(&self, has_gravity: bool) -> bool {
        gravity_spawn(has_gravity)
    }

    /// `trigger_push` spawn legs: speed/wait defaults and, with
    /// spawnflag 2, the initial active phase + delay.
    pub fn spawn_push(&mut self, speed: f64, wait: f64, spawnflags: i32, now: f64) -> PushThinkOutcome {
        let _ = push_speed(speed);
        let wait = push_wait(wait);
        self.wait = wait;
        self.push_phase = PushPhase::Active;
        if (spawnflags & 2) != 0 {
            self.delay = push_delay_next(now, wait);
        } else {
            self.delay = 0.0;
        }
        PushThinkOutcome {
            phase: self.push_phase,
            touch_bound: None,
            sparks: Vec::new(),
        }
    }

    /// `pushActive` / `pushInactive` think step. Before the deadline
    /// the active phase emits tunnel sparks and reschedules; after it
    /// the phase flips, the touch binding toggles, and the next
    /// deadline is set to `now + 0.1 + wait`.
    pub fn push_think(&mut self, origin: [f64; 3], speed: f64, now: f64) -> PushThinkOutcome {
        if self.delay > now {
            if self.push_phase == PushPhase::Active {
                let mut sparks = Vec::with_capacity(10);
                let mut at = origin;
                for index in 0..SPARK_COUNT {
                    // The host supplies the randoms; the kernel fixes
                    // the origin step shape. Probe value mirrors the
                    // deterministic leg with random 0.
                    at = spark_origin(at, speed, index, 0.0);
                    sparks.push(at);
                }
                return PushThinkOutcome {
                    phase: PushPhase::Active,
                    touch_bound: None,
                    sparks,
                };
            }
            return PushThinkOutcome {
                phase: PushPhase::Inactive,
                touch_bound: None,
                sparks: Vec::new(),
            };
        }
        match self.push_phase {
            PushPhase::Active => {
                self.push_phase = PushPhase::Inactive;
                self.delay = push_delay_next(now, self.wait);
                PushThinkOutcome {
                    phase: PushPhase::Inactive,
                    touch_bound: Some(false),
                    sparks: Vec::new(),
                }
            }
            PushPhase::Inactive => {
                self.push_phase = PushPhase::Active;
                self.delay = push_delay_next(now, self.wait);
                PushThinkOutcome {
                    phase: PushPhase::Active,
                    touch_bound: Some(true),
                    sparks: Vec::new(),
                }
            }
        }
    }

    /// `pushTouch`: clip gate, victim gate, velocity, wind sound
    /// (with the debounce write), and self-remove.
    pub fn push_touch(
        &mut self,
        spawnflags: i32,
        movedir: [f64; 3],
        speed: f64,
        clip_ok: bool,
        has_owner: bool,
        has_body: bool,
        is_grenade: bool,
        health: f64,
        is_player: bool,
        wind_time: f64,
        now: f64,
    ) -> PushTouchOutcome {
        if push_clip_gated(spawnflags, clip_ok) {
            return PushTouchOutcome {
                victim_velocity: None,
                wind_sound: false,
                wind_next: None,
                remove_after: false,
            };
        }
        let victim_velocity = if push_touch_victim(has_owner, has_body, is_grenade, health) {
            Some(push_velocity(movedir, speed))
        } else {
            None
        };
        let mut wind_sound = false;
        let mut wind_next = None;
        if victim_velocity.is_some() && is_player && push_wind_sound_ok(spawnflags, wind_time, now) {
            wind_sound = true;
            wind_next = Some(push_wind_next_time(now));
        }
        PushTouchOutcome {
            victim_velocity,
            wind_sound,
            wind_next,
            remove_after: push_remove_after(spawnflags),
        }
    }

    /// `hurtTouch`: victim gate, timestamp gating, clip gate, damage
    /// with the stored soundTimes debounce, and the timestamp write.
    pub fn hurt_touch(
        &mut self,
        actor: i32,
        spawnflags: i32,
        has_body: bool,
        can_take_damage: bool,
        is_player: bool,
        is_monster: bool,
        damageable_target: bool,
        is_explobox: bool,
        damage: i32,
        clip_ok: bool,
        now: f64,
    ) -> HurtTouchOutcome {
        let gated = !hurt_touch_victim(has_body, can_take_damage, is_player, is_monster, damageable_target, is_explobox)
            || hurt_gated(spawnflags, is_player, is_monster, self.timestamp, now)
            || hurt_clip_gated(spawnflags, clip_ok);
        if gated {
            return HurtTouchOutcome {
                applied: false,
                damage: 0,
                flags: 0,
                means: 0,
                noise: false,
                timestamp: self.timestamp,
            };
        }
        self.timestamp = hurt_timestamp(now, (spawnflags & 16) != 0);
        let sound_time = self
            .sound_times
            .iter()
            .find(|(a, _)| *a == actor)
            .map(|(_, t)| *t)
            .unwrap_or(0.0);
        let noise = hurt_sound_ok(spawnflags, sound_time, now);
        if noise {
            let next = hurt_sound_next_time(now);
            if let Some(entry) = self.sound_times.iter_mut().find(|(a, _)| *a == actor) {
                entry.1 = next;
            } else {
                self.sound_times.push((actor, next));
            }
        }
        HurtTouchOutcome {
            applied: true,
            damage: hurt_damage(damage),
            flags: hurt_flags(spawnflags),
            means: HURT_MEANS,
            noise,
            timestamp: self.timestamp,
        }
    }

    /// `gravityTouch` clip gate + application flag.
    pub fn gravity_touch(&self, spawnflags: i32, clip_ok: bool, has_target: bool) -> bool {
        !gravity_clip_gated(spawnflags, clip_ok) && has_target
    }

    /// `monsterJumpTouch` knock: victim gate + full velocity
    /// (`movedir * speed`, grounded z).
    pub fn monsterjump_touch(
        &self,
        movedir: [f64; 3],
        speed: f64,
        grounded: bool,
        current_z: f64,
        is_monster: bool,
        flags: i32,
        server_flags: i32,
        spawnflags: i32,
        clip_ok: bool,
    ) -> Option<[f64; 3]> {
        if !monsterjump_victim(is_monster, flags, server_flags) {
            return None;
        }
        if gravity_clip_gated(spawnflags, clip_ok) {
            return None;
        }
        Some(monsterjump_velocity(movedir, speed, grounded, current_z))
    }

    /// `toggleUse` solid target from the current solid.
    pub fn toggle_use(&self, is_none: bool) -> &'static str {
        toggle_solid(is_none)
    }

    /// `killboxUse` + `killQ2RereleaseBox`: set the deadly flag from
    /// spawnflag 2, run the linked overlap loop over every
    /// observation, then clear the flag. Coop player-player pairs
    /// clear the collision clip and skip damage; noclip skips the
    /// loop entirely. Returns the damage records.
    pub fn killbox_use(
        &mut self,
        self_actor: i32,
        origin: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        spawnflags: i32,
        spawning: bool,
        noclip: bool,
        is_coop: bool,
        coop_collision: bool,
        entity_is_player: bool,
        observations: &[KillboxObservation],
    ) -> Vec<KillboxVictim> {
        if killbox_noclip_skip(noclip) {
            return Vec::new();
        }
        self.deadly_kill_box = killbox_deadly(spawnflags);
        let exact = killbox_exact(spawnflags);
        let min = killbox_absolute_min(origin, bounds_min);
        let max = killbox_absolute_max(origin, bounds_max);
        let means = killbox_means(spawning);
        let mut victims = Vec::new();
        for observation in observations {
            if observation.actor == self_actor {
                continue;
            }
            if killbox_skip_coop_player(spawning, is_coop, coop_collision, observation.is_player) {
                continue;
            }
            if killbox_exact_skip(exact, observation.is_brush_model, observation.clip_ok) {
                continue;
            }
            if killbox_coop_collision(is_coop, entity_is_player, observation.is_player) {
                continue;
            }
            if !killbox_victim_gate(observation.has_linked, observation.can_take_damage, observation.is_box_solid) {
                continue;
            }
            if !killbox_overlap(min, max, observation.omin, observation.omax) {
                continue;
            }
            victims.push(KillboxVictim {
                actor: observation.actor,
                damage: KILLBOX_DAMAGE,
                means,
                flags: KILLBOX_FLAGS,
            });
        }
        self.deadly_kill_box = false;
        victims
    }

    /// `use_target_gravity` / `worldGravityUse` gate: world gravity
    /// write (host applies).
    pub fn world_gravity(&self, gravity: f64) -> f64 {
        gravity
    }

    /// `soundFxUse` / `soundFxThink`: delay + volume/attenuation
    /// defaults for the scheduled `game.sound` event.
    pub fn soundfx_think(&self, delay: f64, volume: f64, attenuation: f64) -> (f64, f64, f64) {
        (soundfx_delay(delay), soundfx_volume(volume), soundfx_attenuation(attenuation))
    }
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
