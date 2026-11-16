// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 fog state and wire merges.
//! Pure core of `src/content/q2/rerelease/types.ts` (`createQ2Fog`),
//! `src/app/bootstrap/rerelease-presentation/fog.ts`
//! (`q2FogFromSource`, `q2FogFromWire`, `RereleaseFog`), and
//! `src/network/q2/fog.ts` (`SvcFogDataBitsT`): binary32 color
//! bytes, flagged component merges, and transition lerps. The
//! live-execution sections at the end port the `trigger_fog` /
//! `forceFog` legs of `src/content/q2/rerelease/entities.ts` (with
//! their `index.ts` call sites) and the rerelease world/falling
//! execution of `src/content/q2/rerelease/environment.ts`.

/// `SvcFogDataBitsT` bits.
pub const BIT_DENSITY: i32 = 1 << 0;
pub const BIT_R: i32 = 1 << 1;
pub const BIT_G: i32 = 1 << 2;
pub const BIT_B: i32 = 1 << 3;
pub const BIT_TIME: i32 = 1 << 4;
pub const BIT_HEIGHTFOG_FALLOFF: i32 = 1 << 5;
pub const BIT_HEIGHTFOG_DENSITY: i32 = 1 << 6;
pub const BIT_MORE_BITS: i32 = 1 << 7;
pub const BIT_HEIGHTFOG_START_R: i32 = 1 << 8;
pub const BIT_HEIGHTFOG_START_G: i32 = 1 << 9;
pub const BIT_HEIGHTFOG_START_B: i32 = 1 << 10;
pub const BIT_HEIGHTFOG_START_DIST: i32 = 1 << 11;
pub const BIT_HEIGHTFOG_END_R: i32 = 1 << 12;
pub const BIT_HEIGHTFOG_END_G: i32 = 1 << 13;
pub const BIT_HEIGHTFOG_END_B: i32 = 1 << 14;
pub const BIT_HEIGHTFOG_END_DIST: i32 = 1 << 15;

/// Q2 fog state (`Q2FogState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogState {
    pub density: f32,
    pub color: [f32; 3],
    pub sky_factor: f32,
    pub height_start_color: [f32; 3],
    pub height_start_distance: f64,
    pub height_end_color: [f32; 3],
    pub height_end_distance: f64,
    pub height_falloff: f32,
    pub height_density: f32,
}

impl Default for Q2FogState {
    fn default() -> Self {
        Self {
            density: 0.0,
            color: [0.0; 3],
            sky_factor: 0.0,
            height_start_color: [0.0; 3],
            height_start_distance: 0.0,
            height_end_color: [0.0; 3],
            height_end_distance: 0.0,
            height_falloff: 0.0,
            height_density: 0.0,
        }
    }
}

/// `createQ2Fog`.
pub fn create_q2_fog() -> Q2FogState {
    Q2FogState::default()
}

fn fraction(value: f32) -> f32 {
    let byte = (value * 255.0) as i32 & 0xff;
    byte as f32 / 255.0
}

/// `q2FogFromSource`: local event floats to native message form.
pub fn q2_fog_from_source(value: &Q2FogState) -> Q2FogState {
    Q2FogState {
        density: value.density,
        color: [fraction(value.color[0]), fraction(value.color[1]), fraction(value.color[2])],
        sky_factor: fraction(value.sky_factor),
        height_start_color: [
            fraction(value.height_start_color[0]),
            fraction(value.height_start_color[1]),
            fraction(value.height_start_color[2]),
        ],
        height_start_distance: value.height_start_distance.trunc(),
        height_end_color: [
            fraction(value.height_end_color[0]),
            fraction(value.height_end_color[1]),
            fraction(value.height_end_color[2]),
        ],
        height_end_distance: value.height_end_distance.trunc(),
        height_falloff: value.height_falloff,
        height_density: value.height_density,
    }
}

/// Wire fog value (`SvcFogDataT`).
#[derive(Clone, Debug, PartialEq)]
pub struct SvcFogData {
    pub bits: i32,
    pub density: f64,
    pub skyfactor: i32,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub time: i64,
    pub hf_falloff: f64,
    pub hf_density: f64,
    pub hf_start_r: i32,
    pub hf_start_g: i32,
    pub hf_start_b: i32,
    pub hf_start_dist: i64,
    pub hf_end_r: i32,
    pub hf_end_g: i32,
    pub hf_end_b: i32,
    pub hf_end_dist: i64,
}

/// `q2FogFromWire`: flagged components merge into the prior target.
pub fn q2_fog_from_wire(previous: &Q2FogState, value: &SvcFogData) -> Q2FogState {
    let has = |bit: i32| value.bits & bit != 0;
    Q2FogState {
        density: if has(BIT_DENSITY) { value.density as f32 } else { previous.density },
        sky_factor: if has(BIT_DENSITY) { value.skyfactor as f32 / 255.0 } else { previous.sky_factor },
        color: [
            if has(BIT_R) { value.red as f32 / 255.0 } else { previous.color[0] },
            if has(BIT_G) { value.green as f32 / 255.0 } else { previous.color[1] },
            if has(BIT_B) { value.blue as f32 / 255.0 } else { previous.color[2] },
        ],
        height_start_color: [
            if has(BIT_HEIGHTFOG_START_R) { value.hf_start_r as f32 / 255.0 } else { previous.height_start_color[0] },
            if has(BIT_HEIGHTFOG_START_G) { value.hf_start_g as f32 / 255.0 } else { previous.height_start_color[1] },
            if has(BIT_HEIGHTFOG_START_B) { value.hf_start_b as f32 / 255.0 } else { previous.height_start_color[2] },
        ],
        height_start_distance: if has(BIT_HEIGHTFOG_START_DIST) { value.hf_start_dist as f64 } else { previous.height_start_distance },
        height_end_color: [
            if has(BIT_HEIGHTFOG_END_R) { value.hf_end_r as f32 / 255.0 } else { previous.height_end_color[0] },
            if has(BIT_HEIGHTFOG_END_G) { value.hf_end_g as f32 / 255.0 } else { previous.height_end_color[1] },
            if has(BIT_HEIGHTFOG_END_B) { value.hf_end_b as f32 / 255.0 } else { previous.height_end_color[2] },
        ],
        height_end_distance: if has(BIT_HEIGHTFOG_END_DIST) { value.hf_end_dist as f64 } else { previous.height_end_distance },
        height_falloff: if has(BIT_HEIGHTFOG_FALLOFF) { value.hf_falloff as f32 } else { previous.height_falloff },
        height_density: if has(BIT_HEIGHTFOG_DENSITY) { value.hf_density as f32 } else { previous.height_density },
    }
}

/// Fog transition (`RereleaseFog`).
#[derive(Clone, Debug)]
pub struct RereleaseFog {
    start: Q2FogState,
    target: Q2FogState,
    starts: f64,
    duration: f64,
}

impl Default for RereleaseFog {
    fn default() -> Self {
        Self {
            start: Q2FogState::default(),
            target: Q2FogState::default(),
            starts: 0.0,
            duration: 0.0,
        }
    }
}

impl RereleaseFog {
    /// `receive`.
    pub fn receive(&mut self, value: &Q2FogState, duration_ms: f64, seconds: f64) {
        if duration_ms != 0.0 {
            self.start = self.target.clone();
            self.starts = seconds * 1000.0;
        }
        self.duration = duration_ms;
        self.target = q2_fog_from_source(value);
    }

    /// `current`.
    pub fn current(&self, seconds: f64) -> Q2FogState {
        let elapsed = seconds * 1000.0 - self.starts;
        let front = if self.duration == 0.0 || elapsed > self.duration {
            1.0
        } else {
            elapsed / self.duration
        };
        let back = 1.0 - front;
        let mix = |a: f64, b: f64| a * back + b * front;
        let mix_color = |a: &[f32; 3], b: &[f32; 3]| {
            [
                (mix(a[0] as f64, b[0] as f64)) as f32,
                (mix(a[1] as f64, b[1] as f64)) as f32,
                (mix(a[2] as f64, b[2] as f64)) as f32,
            ]
        };
        let a = &self.start;
        let b = &self.target;
        Q2FogState {
            density: mix(a.density as f64, b.density as f64) as f32,
            color: mix_color(&a.color, &b.color),
            sky_factor: mix(a.sky_factor as f64, b.sky_factor as f64) as f32,
            height_start_color: mix_color(&a.height_start_color, &b.height_start_color),
            height_start_distance: mix(a.height_start_distance, b.height_start_distance),
            height_end_color: mix_color(&a.height_end_color, &b.height_end_color),
            height_end_distance: mix(a.height_end_distance, b.height_end_distance),
            height_falloff: mix(a.height_falloff as f64, b.height_falloff as f64) as f32,
            height_density: mix(a.height_density as f64, b.height_density as f64) as f32,
        }
    }
}

#[cfg(test)]
mod q2_fog_tests {
    use super::*;

    #[test]
    fn bits() {
        assert_eq!((BIT_DENSITY, BIT_R, BIT_TIME), (1, 2, 16));
        assert_eq!((BIT_HEIGHTFOG_END_DIST), 1 << 15);
    }

    #[test]
    fn source_rounding() {
        let source = Q2FogState {
            density: 0.1,
            color: [1.0, 0.5, 0.0],
            sky_factor: 0.25,
            ..Q2FogState::default()
        };
        let native = q2_fog_from_source(&source);
        assert_eq!(native.color[0], 1.0);
        assert_eq!(native.color[1], (127.0 / 255.0) as f32);
    }

    #[test]
    fn wire_merge() {
        let previous = Q2FogState {
            density: 1.0,
            ..Q2FogState::default()
        };
        let wire = SvcFogData {
            bits: BIT_DENSITY | BIT_R,
            density: 2.0,
            skyfactor: 128,
            red: 255,
            green: 0,
            blue: 0,
            time: 0,
            hf_falloff: 0.0,
            hf_density: 0.0,
            hf_start_r: 0,
            hf_start_g: 0,
            hf_start_b: 0,
            hf_start_dist: 0,
            hf_end_r: 0,
            hf_end_g: 0,
            hf_end_b: 0,
            hf_end_dist: 0,
        };
        let merged = q2_fog_from_wire(&previous, &wire);
        assert_eq!(merged.density, 2.0);
        assert_eq!(merged.color[0], 1.0);
        assert_eq!(merged.color[1], 0.0);
    }

    #[test]
    fn transition_lerp() {
        let mut fog = RereleaseFog::default();
        let mut target = Q2FogState::default();
        target.density = 0.5;
        fog.receive(&target, 0.0, 0.0);
        assert_eq!(fog.current(10.0).density, 0.5);
    }
}

// ---------------------------------------------------------------------------
// Rerelease fog fields. Port of `src/content/q2/rerelease/fog.ts`
// (`q2RereleaseFogFields`, `interpolateQ2Fog`, `equalQ2Fog`).

use crate::q2_entities::{number_field, vector_field, Q2SpawnFields};

/// `q2RereleaseFogFields`: read spawn fog fields (`_off` suffix when off).
pub fn q2_rerelease_fog_fields(fields: &Q2SpawnFields, off: bool) -> Q2FogState {
    let suffix = if off { "_off" } else { "" };
    let number = |key: &str| -> f32 { number_field(fields, &format!("{key}{suffix}"), 0.0) as f32 };
    let vector = |key: &str| -> [f32; 3] {
        let v = vector_field(fields, &format!("{key}{suffix}"));
        [v[0] as f32, v[1] as f32, v[2] as f32]
    };
    Q2FogState {
        density: number("fog_density"),
        color: vector("fog_color"),
        sky_factor: number("fog_sky_factor"),
        height_start_color: vector("heightfog_start_color"),
        height_start_distance: number("heightfog_start_dist") as f64,
        height_end_color: vector("heightfog_end_color"),
        height_end_distance: number("heightfog_end_dist") as f64,
        height_falloff: number("heightfog_falloff"),
        height_density: number("heightfog_density"),
    }
}

/// `interpolateQ2Fog`: lerp between two fog states.
pub fn interpolate_q2_fog(off: &Q2FogState, on: &Q2FogState, fraction: f32) -> Q2FogState {
    let scalar = |first: f32, last: f32| first + (last - first) * fraction;
    let vector = |first: [f32; 3], last: [f32; 3]| {
        [
            scalar(first[0], last[0]),
            scalar(first[1], last[1]),
            scalar(first[2], last[2]),
        ]
    };
    Q2FogState {
        density: scalar(off.density, on.density),
        color: vector(off.color, on.color),
        sky_factor: scalar(off.sky_factor, on.sky_factor),
        height_start_color: vector(off.height_start_color, on.height_start_color),
        height_start_distance: off.height_start_distance + (on.height_start_distance - off.height_start_distance) * fraction as f64,
        height_end_color: vector(off.height_end_color, on.height_end_color),
        height_end_distance: off.height_end_distance + (on.height_end_distance - off.height_end_distance) * fraction as f64,
        height_falloff: scalar(off.height_falloff, on.height_falloff),
        height_density: scalar(off.height_density, on.height_density),
    }
}

/// `equalQ2Fog`.
pub fn equal_q2_fog(first: &Q2FogState, second: &Q2FogState) -> bool {
    first.density == second.density
        && first.sky_factor == second.sky_factor
        && first.color == second.color
        && first.height_density == second.height_density
        && first.height_falloff == second.height_falloff
        && first.height_start_distance == second.height_start_distance
        && first.height_end_distance == second.height_end_distance
        && first.height_start_color == second.height_start_color
        && first.height_end_color == second.height_end_color
}

#[cfg(test)]
mod fog_fields_tests {
    use super::*;

    fn fields() -> Q2SpawnFields {
        Q2SpawnFields {
            ordinal: 0,
            classname: "worldspawn".to_string(),
            values: vec![
                ("fog_density".to_string(), "0.5".to_string()),
                ("fog_color".to_string(), "1 2 3".to_string()),
                ("fog_density_off".to_string(), "0.1".to_string()),
            ],
        }
    }

    #[test]
    fn reads_fields_with_suffix() {
        let on = q2_rerelease_fog_fields(&fields(), false);
        assert_eq!(on.density, 0.5);
        assert_eq!(on.color, [1.0, 2.0, 3.0]);
        let off = q2_rerelease_fog_fields(&fields(), true);
        assert_eq!(off.density, 0.1);
        assert_eq!(off.color, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn interpolates_and_compares() {
        let off = Q2FogState::default();
        let on = Q2FogState {
            density: 1.0,
            color: [2.0, 4.0, 6.0],
            ..Default::default()
        };
        let mid = interpolate_q2_fog(&off, &on, 0.5);
        assert_eq!(mid.density, 0.5);
        assert_eq!(mid.color, [1.0, 2.0, 3.0]);
        assert!(equal_q2_fog(&off, &off));
        assert!(!equal_q2_fog(&off, &on));
    }
}

// ---------------------------------------------------------------------------
// Live execution: fog triggers. Port of the fog legs of
// `Q2RereleaseEntities` in `src/content/q2/rerelease/entities.ts`
// (`spawn` `worldspawn` / `trigger_fog` cases, `fogTouch`, `forceFog`,
// the `forceFog(actor, false)` head of `endPlayerFrame`, and the
// `rr.trigger_fog_touch` callback binding) with their call sites in
// `src/content/q2/rerelease/index.ts` (`admitted` / `spawned` set
// `wantedFog = worldFog` then `forceFog(actor, true)`; `capture` /
// `restore` clone `worldFog`). Decision kernels (`fog_fraction`,
// `fog_selection`, delays, transition clamp) stay in
// `q2_rerelease_entities`; this layer preserves the source order of
// the timestamp / transition writes and the emit.
// ---------------------------------------------------------------------------

use quake_contracts::identity::ActorId;

use crate::q2_rerelease_entities::{fog_fraction, fog_needs_diagnostic, fog_selection, fog_spawn_delay, fog_transition_ms};

/// `trigger_fog` classname.
pub const TRIGGER_FOG_CLASSNAME: &str = "trigger_fog";
/// Touch callback id bound to `fogTouch` (`callbacks.touch`).
pub const FOG_TOUCH_CALLBACK: &str = "rr.trigger_fog_touch";
/// `trigger_fog` spawnflag 1: the surface fog follows the trigger.
pub const FOG_SPAWNFLAG_FOG: i32 = 1;
/// `trigger_fog` spawnflag 2: the height fog follows the trigger.
pub const FOG_SPAWNFLAG_HEIGHT_FOG: i32 = 2;
/// `trigger_fog` spawnflag 4: apply with a zero transition.
pub const FOG_SPAWNFLAG_INSTANT: i32 = 4;
/// `trigger_fog` spawnflag 8: always select the on state.
pub const FOG_SPAWNFLAG_FORCED_ON: i32 = 8;
/// `trigger_fog` spawnflag 16: interpolate across the brush.
pub const FOG_SPAWNFLAG_INTERPOLATE: i32 = 16;
/// Spawn diagnostic when neither fog component is affected.
pub const FOG_NO_AFFECT_DIAGNOSTIC: &str = "trigger_fog does not affect fog or height fog";

/// Per-player fog extra (`Q2RereleasePlayerState` fog fields in
/// `rerelease/types.ts`): last emitted, wanted, and transition seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogPlayerExtra {
    pub fog: Q2FogState,
    pub wanted_fog: Q2FogState,
    pub fog_transition: f64,
}

impl Default for Q2FogPlayerExtra {
    fn default() -> Self {
        Self {
            fog: create_q2_fog(),
            wanted_fog: create_q2_fog(),
            fog_transition: 0.0,
        }
    }
}

/// Body snapshot `fogTouch` reads (`game.host.bodies.read` /
/// `game.body`): origin, velocity, and relative bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogBody {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
}

/// Entity subset whose spawn fields carry fog values (`values` in
/// `fogTouch`): the spawn record and the (already defaulted) `delay`.
#[derive(Clone, Debug, PartialEq)]
pub struct FogValuesEntity {
    pub spawn: Q2SpawnFields,
    pub delay: f64,
}

/// `trigger_fog` entity subset (`Q2Entity` fields the fog legs touch).
#[derive(Clone, Debug, PartialEq)]
pub struct FogTriggerEntity {
    pub actor: ActorId,
    pub spawnflags: i32,
    pub timestamp: f64,
    pub wait: f64,
    pub delay: f64,
    pub goal: Option<ActorId>,
    pub movedir: [f64; 3],
    pub spawn: Q2SpawnFields,
}

/// Host seam for fog execution (`Q2GameServices` + `Q2RereleaseHooks`
/// subset used by the fog legs of `entities.ts`).
pub trait Q2FogHost {
    /// `game.host.now()`.
    fn now(&self) -> f64;
    /// `game.host.isPlayer(actor)`.
    fn is_player(&self, actor: &ActorId) -> bool;
    /// `game.host.bodies.read(actor)`; the trigger's own body
    /// (`game.body`, present in TS) is read through the same seam.
    fn body(&self, actor: &ActorId) -> Option<FogBody>;
    /// `game.entity(actor)` as the fog-values subset.
    fn entity_values(&self, actor: &ActorId) -> Option<FogValuesEntity>;
    /// `game.pickTarget(target)?.actor.id`.
    fn pick_target(&self, target: &str) -> Option<ActorId>;
    /// `game.host.diagnostic(message)`.
    fn diagnostic(&mut self, message: &str);
    /// `hooks.emit({ kind: "fog", actor, value, transitionMilliseconds })`.
    fn emit_fog(&mut self, actor: &ActorId, value: &Q2FogState, transition_milliseconds: i32);
}

/// World fog holder (`Q2RereleaseEntities.worldFog`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2FogWorld {
    pub world_fog: Q2FogState,
}

impl Q2FogWorld {
    /// `spawn` `worldspawn` case: capture the world fog from the spawn
    /// fields. TS returns `false` (host falls through), preserved here.
    pub fn capture_worldspawn(&mut self, spawn: &Q2SpawnFields) -> bool {
        self.world_fog = q2_rerelease_fog_fields(spawn, false);
        false
    }

    /// `capture()` leg: `worldFog: structuredClone(this.worldFog)`.
    pub fn checkpoint_world_fog(&self) -> Q2FogState {
        self.world_fog.clone()
    }

    /// `restore()` leg: `this.worldFog = structuredClone(checkpoint.worldFog)`.
    pub fn restore_world_fog(&mut self, world_fog: &Q2FogState) {
        self.world_fog = world_fog.clone();
    }
}

/// `spawn` `trigger_fog` case, after the caller runs the generic
/// `trigger()` setup (movedir / hidden / solid / link) and binds the
/// touch to [`FOG_TOUCH_CALLBACK`] / [`fog_touch_exec`]: default the
/// delay, resolve `goal` from the target, and diagnose a trigger that
/// affects neither component. Returns `true` (handled), as in TS.
pub fn spawn_trigger_fog_exec(host: &mut dyn Q2FogHost, entity: &mut FogTriggerEntity, target: &str) -> bool {
    entity.delay = fog_spawn_delay(entity.delay);
    entity.goal = host.pick_target(target);
    if fog_needs_diagnostic(entity.spawnflags) {
        host.diagnostic(FOG_NO_AFFECT_DIAGNOSTIC);
    }
    true
}

/// `forceFog`: emit the wanted fog when it differs from the last
/// emitted one, then adopt it. `instant` zeroes the transition; the
/// non-instant milliseconds clamp `fogTransition` to `0..=65535`.
/// Call sites: `endPlayerFrame` (non-instant) and the `index.ts`
/// player-admission legs via [`fog_player_spawned_exec`] (instant).
pub fn force_fog_exec(host: &mut dyn Q2FogHost, actor: &ActorId, extra: &mut Q2FogPlayerExtra, instant: bool) {
    if equal_q2_fog(&extra.fog, &extra.wanted_fog) {
        return;
    }
    let transition_milliseconds = if instant { 0 } else { fog_transition_ms(extra.fog_transition) };
    host.emit_fog(actor, &extra.wanted_fog, transition_milliseconds);
    extra.fog = extra.wanted_fog.clone();
}

/// Player-admission fog leg (`admitted` / `spawned` in `index.ts`):
/// want the world fog and force it instantly.
pub fn fog_player_spawned_exec(host: &mut dyn Q2FogHost, actor: &ActorId, extra: &mut Q2FogPlayerExtra, world_fog: &Q2FogState) {
    extra.wanted_fog = world_fog.clone();
    force_fog_exec(host, actor, extra, true);
}

fn fog_hypot3(value: [f64; 3]) -> f64 {
    value[0].hypot(value[1]).hypot(value[2])
}

/// `normalize` (`normalize3DoubleHypot`): a zero vector returns itself.
fn fog_normalize(value: [f64; 3]) -> [f64; 3] {
    let magnitude = fog_hypot3(value);
    if magnitude == 0.0 {
        value
    } else {
        let scale = 1.0 / magnitude;
        [value[0] * scale, value[1] * scale, value[2] * scale]
    }
}

/// `fogTouch` (`rr.trigger_fog_touch`): players retarget their wanted
/// fog from the trigger's goal entity (or the trigger itself). The
/// timestamp is stamped before the body checks, so a missing body or
/// a too-slow crossing still consumes the `wait`; likewise the
/// transition write lands before the velocity early-out. The caller
/// resolves `extra` (`players.extra(other)`) for the touching player.
pub fn fog_touch_exec(host: &mut dyn Q2FogHost, entity: &mut FogTriggerEntity, other: &ActorId, extra: &mut Q2FogPlayerExtra) {
    let now = host.now();
    if !host.is_player(other) || entity.timestamp > now {
        return;
    }
    entity.timestamp = now + entity.wait;
    let (values_spawn, values_delay) = match &entity.goal {
        Some(goal) => match host.entity_values(goal) {
            Some(values) => (values.spawn, values.delay),
            None => (entity.spawn.clone(), entity.delay),
        },
        None => (entity.spawn.clone(), entity.delay),
    };
    let Some(body) = host.body(other) else {
        return;
    };
    extra.fog_transition = if (entity.spawnflags & FOG_SPAWNFLAG_INSTANT) != 0 {
        0.0
    } else {
        fog_spawn_delay(values_delay)
    };
    let value = if (entity.spawnflags & FOG_SPAWNFLAG_INTERPOLATE) != 0 {
        // TS `game.body(entity)` is non-null in `absoluteBounds`; a
        // bodyless trigger has no defined fraction, so skip then.
        let Some(trigger_body) = host.body(&entity.actor) else {
            return;
        };
        let fraction = fog_fraction(
            body.origin,
            trigger_body.origin,
            trigger_body.bounds_min,
            trigger_body.bounds_max,
            entity.movedir,
            body.bounds_min,
            body.bounds_max,
        );
        interpolate_q2_fog(&q2_rerelease_fog_fields(&values_spawn, true), &q2_rerelease_fog_fields(&values_spawn, false), fraction as f32)
    } else {
        let facing = if (entity.spawnflags & FOG_SPAWNFLAG_FORCED_ON) != 0 {
            // TS short-circuits `on` on flag 8 without the facing dot.
            0.0
        } else {
            let dir = fog_normalize(body.velocity);
            dir[0] * entity.movedir[0] + dir[1] * entity.movedir[1] + dir[2] * entity.movedir[2]
        };
        let Some(on) = fog_selection(entity.spawnflags, fog_hypot3(body.velocity), facing) else {
            return;
        };
        q2_rerelease_fog_fields(&values_spawn, !on)
    };
    if (entity.spawnflags & FOG_SPAWNFLAG_FOG) != 0 {
        extra.wanted_fog.density = value.density;
        extra.wanted_fog.color = value.color;
        extra.wanted_fog.sky_factor = value.sky_factor;
    }
    if (entity.spawnflags & FOG_SPAWNFLAG_HEIGHT_FOG) != 0 {
        extra.wanted_fog.height_start_color = value.height_start_color;
        extra.wanted_fog.height_start_distance = value.height_start_distance;
        extra.wanted_fog.height_end_color = value.height_end_color;
        extra.wanted_fog.height_end_distance = value.height_end_distance;
        extra.wanted_fog.height_falloff = value.height_falloff;
        extra.wanted_fog.height_density = value.height_density;
    }
}

// ---------------------------------------------------------------------------
// Live execution: rerelease environment. Port of
// `src/content/q2/rerelease/environment.ts`
// (`q2RereleaseWorldEffects`, `q2RereleaseFallingDamage`), invoked
// from `rerelease/players.ts` (`worldEffects` override and
// `afterClientThink`, which passes `game.host.frameSeconds()`).
// Damage lands through `context.environmentDamage`, the
// `base/player/index.ts` world-attack application already ported as
// `q2_environment::q2_environment_damage`; the event-returning
// sequencing in `q2_rerelease_environment` stays for plan consumers.
// Rerelease deltas from the base execution in `q2_environment`:
// health-gated gasps, the rounded-millisecond breather cycle, the
// `*drown1.wav` spelling, the wade-warning branch, the slime
// debounce on the player extra, and the pmove impact-delta fall
// (grapple guards, ladder footstep suppression, frame-relative
// `fallTime` / pain debounce, post-damage alive check for the noise).
// The noise seam is the character context hook: callers apply
// `q2_environment::character_noise_suppressed` around it, as
// `environment.ts` calls the hook unconditionally.
// ---------------------------------------------------------------------------

use crate::q2_environment::{q2_environment_damage, EnvironmentEntity, Q2WorldEffectsHost, FL_INWATER};
use crate::q2_items::Q2PowerupsLive;
use crate::q2_missionpack_state::{Q2RereleaseOptions, Q2RereleasePlayerState};
use crate::q2_player_rules::Q2PlayerState;
use crate::q2_port_absences::Q2PlayerMovement;

/// `q2RereleaseWorldEffects` execution: water transitions, drowning
/// (with the wade warning), and debounce-gated lava/slime damage,
/// with sound/noise/combat legs in source order. Host-random rolls
/// are drawn lazily at the TS roll points.
pub fn q2_rerelease_world_effects_exec(
    host: &mut dyn Q2WorldEffectsHost,
    entity: &mut EnvironmentEntity,
    state: &mut Q2PlayerState,
    movement: &Q2PlayerMovement,
    powerups: &Q2PowerupsLive,
    extra: &mut Q2RereleasePlayerState,
) {
    let now = host.now();
    if state.noclip || state.spectator {
        state.air_finished = now + 12.0;
        return;
    }
    let water = movement.water_level;
    let old = state.old_water_level;
    let breather = powerups.breather_until > now;
    let suit = powerups.enviro_until > now;
    state.old_water_level = water;
    let actor = entity.actor.clone();
    if old == 0 && water != 0 {
        let origin = host.body_origin(&actor);
        host.noise(&actor, origin);
        host.sound(&actor, if (movement.water_type & 8) != 0 { "player/lava_in.wav" } else { "player/watr_in.wav" }, 4);
        entity.flags |= FL_INWATER;
    }
    if old != 0 && water == 0 {
        let origin = host.body_origin(&actor);
        host.noise(&actor, origin);
        host.sound(&actor, "player/watr_out.wav", 4);
        entity.flags &= !FL_INWATER;
    }
    if old != 3 && water == 3 {
        host.sound(&actor, "player/watr_un.wav", 4);
    }
    if old == 3 && water != 3 && host.combat_health(&actor).unwrap_or(0.0) > 0.0 {
        if state.air_finished < now {
            host.sound(&actor, "player/gasp1.wav", 2);
            let origin = host.body_origin(&actor);
            host.noise(&actor, origin);
        } else if state.air_finished < now + 11.0 {
            host.sound(&actor, "player/gasp2.wav", 2);
        }
    }
    if water == 3 {
        if breather || suit {
            state.air_finished = now + 10.0;
            if (((powerups.breather_until - now) * 1000.0).round() as i64) % 2500 == 0 {
                host.sound(&actor, if state.breather_sound == 0 { "player/u_breath1.wav" } else { "player/u_breath2.wav" }, 0);
                state.breather_sound ^= 1;
                let origin = host.body_origin(&actor);
                host.noise(&actor, origin);
            }
        }
        let health = host.combat_health(&actor).unwrap_or(0.0);
        if state.air_finished < now && state.next_drown_time < now && health > 0.0 {
            state.next_drown_time = now + 1.0;
            state.drown_damage = (state.drown_damage + 2).min(15);
            let path = if health <= state.drown_damage as f64 {
                "*drown1.wav"
            } else if host.random() < 0.5 {
                "*gurp2.wav"
            } else {
                "*gurp1.wav"
            };
            host.sound(&actor, path, 2);
            state.pain_debounce = now;
            q2_environment_damage(host, &actor, state.drown_damage as f64, 17, 2);
        } else if state.air_finished <= now + 3.0 && state.next_drown_time < now {
            let path = format!("player/wade{}.wav", 1 + ((now.trunc() as i64) % 3));
            host.sound(&actor, &path, 2);
            state.next_drown_time = now + 1.0;
        }
    } else {
        state.air_finished = now + 12.0;
        state.drown_damage = 2;
    }
    if water != 0 && (movement.water_type & 24) != 0 && extra.slime_debounce <= now {
        if (movement.water_type & 8) != 0 {
            if host.combat_health(&actor).unwrap_or(0.0) > 0.0 && state.pain_debounce <= now && powerups.invuln_until < now {
                let path = if host.random() < 0.5 { "player/burn2.wav" } else { "player/burn1.wav" };
                host.sound(&actor, path, 2);
                state.pain_debounce = now + 1.0;
            }
            q2_environment_damage(host, &actor, ((if suit { 1 } else { 3 }) * water) as f64, 19, 0);
        }
        if (movement.water_type & 16) != 0 && !suit {
            q2_environment_damage(host, &actor, water as f64, 18, 0);
        }
        extra.slime_debounce = now + 0.1;
    }
}

/// `q2RereleaseFallingDamage` execution: consumes the pmove
/// `impactDelta` (written by `movementImpact` in `players.ts`) even
/// when a guard skips the fall, then runs the landmark cap, ladder
/// footstep, and short/heavy branches. `deathmatch` is
/// `game.options.mode === "deathmatch"`; heavy-fall damage (means 22)
/// applies unless deathmatch opts out via `deathmatchNoFallDamage`.
/// The closing noise re-reads health after any damage lands.
pub fn q2_rerelease_falling_damage_exec(
    host: &mut dyn Q2WorldEffectsHost,
    actor: &ActorId,
    state: &mut Q2PlayerState,
    movement: &Q2PlayerMovement,
    extra: &mut Q2RereleasePlayerState,
    options: &Q2RereleaseOptions,
    deathmatch: bool,
    frame_seconds: f64,
) {
    let now = host.now();
    let impact = extra.impact_delta;
    extra.impact_delta = 0.0;
    if state.dead
        || state.noclip
        || state.spectator
        || host.combat_health(actor).unwrap_or(0.0) <= 0.0
        || movement.water_level == 3
        || extra.grapple_released_until >= now
        || extra.grapple_attached
    {
        return;
    }
    let mut delta = impact * impact * 0.0001;
    if movement.water_level == 2 {
        delta *= 0.25;
    }
    if movement.water_level == 1 {
        delta *= 0.5;
    }
    if delta < 1.0 {
        return;
    }
    state.bob_time = 0.0;
    if state.landmark_free_fall {
        delta = delta.min(30.0);
        state.landmark_free_fall = false;
        state.landmark_noise_time = now + 0.1;
    }
    if delta < 15.0 {
        if !extra.on_ladder {
            state.event = "q2:footstep".to_string();
        }
        return;
    }
    state.fall_value = (delta * 0.5).min(40.0);
    state.fall_time = now + 0.3 + (0.1 - frame_seconds);
    if delta > 30.0 {
        state.event = if delta >= 55.0 { "q2:fall-far" } else { "q2:fall" }.to_string();
        state.pain_debounce = now + frame_seconds;
        if !deathmatch || !options.deathmatch_no_fall_damage {
            let amount = (((delta - 30.0) / 2.0).trunc() as i64).max(1);
            q2_environment_damage(host, actor, amount as f64, 22, 0);
        }
    } else {
        state.event = "q2:fall-short".to_string();
    }
    if host.combat_health(actor).unwrap_or(0.0) != 0.0 {
        let origin = host.body_origin(actor);
        host.noise(actor, origin);
    }
}
