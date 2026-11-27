// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base movers geometry and live state machines. Port of the pure core plus
//! the executable live layer of `src/content/q2/base/entities/movers.ts`
//! (`Q2BaseMoverEntities`: g_func.c platforms, secret doors and supporting
//! brush entities). Pure spawn geometry stays exact; think/use/touch/
//! blocked/die bodies run over `MoverLiveHost` (director/world seam) and the
//! `Q2LinearMotion` checkpoint. Checkpoint capture/restore round-trips the
//! live `PlatState`/`SecretState` tables.
//!
//! Related kernels: `q2_movers` / `q2_foundation_movers` (doors, trains,
//! `q2_motion` linear acceleration), `q2_base_entity_hooks` (classname
//! routing), `q2_runtime` (live `Q2Entity` table). Live dispatch is composed
//! by `q2_base_entities_live::BaseEntitiesLive`.

use std::collections::{HashMap, HashSet};

use crate::q2_monster_checkpoint::SavedActorId;
use crate::q2_motion::Q2LinearMotionCheckpoint;

/// Hashable actor key for live tables (`SavedActorId` lacks `Hash`/`Eq`).
type MoverActorKey = (i32, i32);
fn mover_key(actor: SavedActorId) -> MoverActorKey {
    (actor.slot, actor.generation)
}
fn mover_actor(key: MoverActorKey) -> SavedActorId {
    SavedActorId {
        slot: key.0,
        generation: key.1,
    }
}

// ---------------------------------------------------------------------------
// Constants mirroring TS literals in `base/entities/movers.ts`
// ---------------------------------------------------------------------------

/// Platform lips and heights.
pub const PLAT_LIP_DEFAULT: f64 = 8.0;
pub const PLAT_TRIGGER_INSET: f64 = 25.0;
pub const PLAT_TRIGGER_TOP_OFFSET: f64 = 8.0;
pub const PLAT_TOP_DELAY: f64 = 3.0;
pub const PLAT_TOUCH_DELAY: f64 = 1.0;

/// Platform base rates after `spawnPlatform` scaling (speed 20, accel 5,
/// decel 5 when authored zero, otherwise authored * 0.1).
pub const PLAT_SPEED_BASE: f64 = 20.0;
pub const PLAT_ACCEL_BASE: f64 = 5.0;
pub const PLAT_DECEL_BASE: f64 = 5.0;
pub const PLAT_RATE_SCALE: f64 = 0.1;
pub const PLAT_DAMAGE_DEFAULT: i32 = 2;

/// Secret door constants.
pub const SECRET_SPEED: f64 = 50.0;
pub const SECRET_ACCEL: f64 = 50.0;
pub const SECRET_DECEL: f64 = 50.0;
pub const SECRET_DAMAGE_DEFAULT: i32 = 2;
pub const SECRET_WAIT_DEFAULT: f64 = 5.0;
pub const SECRET_MESSAGE_INTERVAL: f64 = 5.0;
pub const SECRET_BLOCK_INTERVAL: f64 = 0.5;
pub const SECRET_RETURN_PAUSE: f64 = 1.0;
pub const SECRET_SECOND_PAUSE: f64 = 1.0;

/// Crush damage for non-player/monster obstructions.
pub const CRUSH_OBSTRUCTION_DAMAGE: i32 = 100000;
pub const CRUSH_DAMAGE_TYPE: i32 = 20;

/// Conveyor defaults.
pub const CONVEYOR_SPEED_DEFAULT: f64 = 100.0;

/// Object defaults.
pub const OBJECT_DAMAGE_DEFAULT: i32 = 100;
pub const OBJECT_BOUNDS_SHRINK: f64 = 1.0;
pub const OBJECT_EFFECT_A: i32 = 0x1000;
pub const OBJECT_EFFECT_B: i32 = 0x2000;
pub const OBJECT_CLIP_MASK: i32 = 0x2020003;

/// Killbox trace mask (`killQ2Box` in `foundation/scenery.ts`).
pub const KILLBOX_TRACE_MASK: i32 = 0x2010003;
/// Killbox damage amount / mod / flags (`game.damage(..., 100000, ..., 21, 32)`).
pub const KILLBOX_DAMAGE: i32 = 100000;
pub const KILLBOX_DAMAGE_TYPE: i32 = 21;
pub const KILLBOX_DAMAGE_FLAGS: i32 = 32;

/// Obstruction explosion effect (`crush` emits `q2:explosion1`).
pub const CRUSH_EXPLOSION_EFFECT: &str = "q2:explosion1";
/// Secret-touch talk sound (`door_secret_touch`).
pub const SECRET_TALK_SOUND: &str = "misc/talk1.wav";
/// Linear callback prefix (`new Q2LinearMotion("q2:base/linear")`); the five
/// linear think names are `q2_motion::linear_think_names(LINEAR_CALLBACK_PREFIX)`
/// and execute in the `q2_motion` engine, not in `MoverLiveState`.
pub const LINEAR_CALLBACK_PREFIX: &str = "q2:base/linear";

// ---------------------------------------------------------------------------
// Platform geometry / state
// ---------------------------------------------------------------------------

/// Platform phase (`Q2PlatformState["phase"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatPhase {
    Top,
    Bottom,
    Up,
    Down,
}

impl PlatPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            PlatPhase::Top => "top",
            PlatPhase::Bottom => "bottom",
            PlatPhase::Up => "up",
            PlatPhase::Down => "down",
        }
    }
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "top" => Some(PlatPhase::Top),
            "bottom" => Some(PlatPhase::Bottom),
            "up" => Some(PlatPhase::Up),
            "down" => Some(PlatPhase::Down),
            _ => None,
        }
    }
}

/// Platform state (`Q2PlatformState` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct PlatState {
    pub top: [f64; 3],
    pub bottom: [f64; 3],
    pub phase: PlatPhase,
}

/// Lip with default 8 (`numberField(entity.spawn, "lip") || 8`).
/// JS `||` treats `0`/`NaN` as missing; `Infinity` passes through.
pub fn plat_lip(lip_field: f64) -> f64 {
    if lip_field != 0.0 && !lip_field.is_nan() {
        lip_field
    } else {
        PLAT_LIP_DEFAULT
    }
}

/// Height: authored `height` field wins, otherwise `z-size - lip`.
/// JS `numberField(...) || fallback`: `0`/`NaN` select the fallback.
pub fn plat_height(
    height_field: f64,
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    lip_field: f64,
) -> f64 {
    if height_field != 0.0 && !height_field.is_nan() {
        height_field
    } else {
        let lip = plat_lip(lip_field);
        bounds_max[2] - bounds_min[2] - lip
    }
}

/// Top/bottom origins: top is the body origin, bottom is origin - height on z.
pub fn plat_top_bottom(origin: [f64; 3], height: f64) -> ([f64; 3], [f64; 3]) {
    let top = origin;
    let bottom = [origin[0], origin[1], origin[2] - height];
    (top, bottom)
}

/// Initial phase: named platforms start `up`, anonymous `bottom`.
pub fn plat_initial_phase(has_targetname: bool) -> PlatPhase {
    if has_targetname {
        PlatPhase::Up
    } else {
        PlatPhase::Bottom
    }
}

/// Spawn rates after TS scaling: speed/accel/decel zero -> base, otherwise *0.1.
pub fn plat_scaled_rates(speed: f64, accel: f64, decel: f64) -> (f64, f64, f64) {
    let s = if speed == 0.0 {
        PLAT_SPEED_BASE
    } else {
        speed * PLAT_RATE_SCALE
    };
    let a = if accel == 0.0 {
        PLAT_ACCEL_BASE
    } else {
        accel * PLAT_RATE_SCALE
    };
    let d = if decel == 0.0 {
        PLAT_DECEL_BASE
    } else {
        decel * PLAT_RATE_SCALE
    };
    (s, a, d)
}

/// Spawned plat damage default 2 (`entity.damage ||= 2`).
pub fn plat_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        PLAT_DAMAGE_DEFAULT
    }
}

/// Plat center-trigger bounds (25 inset, 8 top offset, flag 1 top thickness).
pub fn plat_trigger_bounds(
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    height: f64,
    lip_field: f64,
    spawnflags: i32,
) -> ([f64; 3], [f64; 3]) {
    let lip = plat_lip(lip_field);
    let mut min_x = bounds_min[0] + PLAT_TRIGGER_INSET;
    let mut max_x = bounds_max[0] - PLAT_TRIGGER_INSET;
    let mut min_y = bounds_min[1] + PLAT_TRIGGER_INSET;
    let mut max_y = bounds_max[1] - PLAT_TRIGGER_INSET;
    // Degenerate span collapses to center + 1.
    if max_x - min_x <= 0.0 {
        min_x = (bounds_min[0] + bounds_max[0]) * 0.5;
        max_x = min_x + 1.0;
    }
    if max_y - min_y <= 0.0 {
        min_y = (bounds_min[1] + bounds_max[1]) * 0.5;
        max_y = min_y + 1.0;
    }
    let min_z = bounds_max[2] + PLAT_TRIGGER_TOP_OFFSET - (height + lip);
    let max_z = if (spawnflags & 1) != 0 {
        min_z + 8.0
    } else {
        bounds_max[2] + PLAT_TRIGGER_TOP_OFFSET
    };
    ([min_x, min_y, min_z], [max_x, max_y, max_z])
}

/// Humanotype spawn convenience: build the whole `PlatState` from raw spawn.
pub fn plat_spawn_state(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    lip_field: f64,
    height_field: f64,
    has_targetname: bool,
) -> PlatState {
    let height = plat_height(height_field, bounds_min, bounds_max, lip_field);
    let (top, bottom) = plat_top_bottom(origin, height);
    let phase = plat_initial_phase(has_targetname);
    PlatState { top, bottom, phase }
}

/// `traversal` lock: `phase === "up"` while named, un-moved and un-thinking.
pub fn plat_traversal_locked(
    phase: PlatPhase,
    has_targetname: bool,
    has_destination: bool,
    think_active: bool,
) -> bool {
    phase == PlatPhase::Up && has_targetname && !has_destination && !think_active
}

/// Phase transitions driven by use/touch/blocked/think callbacks.
pub fn plat_touch_action(phase: PlatPhase) -> Option<&'static str> {
    // bottom -> immediate up; top -> delayed down (schedule 1).
    match phase {
        PlatPhase::Bottom => Some("up"),
        PlatPhase::Top => Some("down"),
        _ => None,
    }
}

pub fn plat_use_action(think_active: bool) -> Option<&'static str> {
    if think_active {
        None
    } else {
        Some("down")
    }
}

pub fn plat_blocked_action(phase: PlatPhase) -> Option<&'static str> {
    match phase {
        PlatPhase::Up => Some("down"),
        PlatPhase::Down => Some("up"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Secret door geometry / state
// ---------------------------------------------------------------------------

/// Secret door state (`SecretState` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct SecretState {
    pub first: [f64; 3],
    pub second: [f64; 3],
    pub home: [f64; 3],
    pub shootable: bool,
    pub blocked_time: f64,
    pub message_time: f64,
}

/// Zero home vector.
pub const SECRET_HOME: [f64; 3] = [0.0, 0.0, 0.0];

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Whether the secret axis is `up` (flag 4) rather than `right`.
pub fn secret_axis_is_up(spawnflags: i32) -> bool {
    (spawnflags & 4) != 0
}

/// Width/length projections of the brush size on the basis vectors.
/// `width = |(flag4 ? up : right) . size|`, `length = |forward . size|`.
pub fn secret_width_length(
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    spawnflags: i32,
) -> (f64, f64) {
    let size = [
        bounds_max[0] - bounds_min[0],
        bounds_max[1] - bounds_min[1],
        bounds_max[2] - bounds_min[2],
    ];
    let axis = if secret_axis_is_up(spawnflags) {
        up
    } else {
        right
    };
    let width = dot3(axis, size).abs();
    let length = dot3(forward, size).abs();
    (width, length)
}

/// First/second stops: `origin + axis * (-width | (1-flag2)*width)` then
/// `first + forward * length`. `home` is always zero (TS `home = zero`).
/// The TS factor is `(1 - (spawnflags & 2)) * width`; `spawnflags & 2` is
/// `0` or `2`, so the factor is `+width` (flag clear) or `-width` (set).
pub fn secret_stops(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    spawnflags: i32,
) -> ([f64; 3], [f64; 3]) {
    let (width, length) =
        secret_width_length(bounds_min, bounds_max, forward, right, up, spawnflags);
    let axis = if secret_axis_is_up(spawnflags) {
        up
    } else {
        right
    };
    let factor = if secret_axis_is_up(spawnflags) {
        -width
    } else {
        // `(1 - (flags & 2)) * width`: `flags & 2` is 0 or 2 -> +width / -width.
        let flag2 = (spawnflags & 2) != 0;
        (if flag2 { -1.0 } else { 1.0 }) * width
    };
    let first = add3(origin, scale3(axis, factor));
    let second = add3(first, scale3(forward, length));
    (first, second)
}

/// Angle-vectors seam: `angleVectorsRule(bodyAngles, "native")` as f64 triples.
/// Uses `quake_core` so the basis matches the TS native rule exactly.
pub fn secret_basis_from_angles(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let vectors = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        },
        quake_core::math::AngleMathRule::Native,
    );
    (
        [
            vectors.forward.x as f64,
            vectors.forward.y as f64,
            vectors.forward.z as f64,
        ],
        [
            vectors.right.x as f64,
            vectors.right.y as f64,
            vectors.right.z as f64,
        ],
        [
            vectors.up.x as f64,
            vectors.up.y as f64,
            vectors.up.z as f64,
        ],
    )
}

/// Spawned secret density: damage defaults 2, wait defaults 5, fixed rates 50.
pub fn secret_spawn_rates() -> (f64, f64, f64) {
    (SECRET_SPEED, SECRET_ACCEL, SECRET_DECEL)
}

pub fn secret_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        SECRET_DAMAGE_DEFAULT
    }
}

pub fn secret_wait(wait: f64) -> f64 {
    // `entity.wait ||= 5`: JS `||` treats 0/NaN as missing.
    if wait != 0.0 && !wait.is_nan() {
        wait
    } else {
        SECRET_WAIT_DEFAULT
    }
}

/// Shootable when anonymous or flag 1 set (`targetname === "" || flag1`).
pub fn secret_shootable(has_targetname: bool, spawnflags: i32) -> bool {
    !has_targetname || (spawnflags & 1) != 0
}

/// Whether a combat entry is created (`shootable || max_health != 0`) and
/// the health it starts with (0 when shootable, otherwise `max_health`).
pub fn secret_combat(shootable: bool, max_health: f64) -> Option<f64> {
    if shootable || max_health != 0.0 {
        Some(if shootable { 0.0 } else { max_health })
    } else {
        None
    }
}

/// Build the full `SecretState` from spawn-time inputs.
pub fn secret_spawn_state(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    spawnflags: i32,
    has_targetname: bool,
) -> SecretState {
    let (first, second) = secret_stops(
        origin, bounds_min, bounds_max, forward, right, up, spawnflags,
    );
    let shootable = secret_shootable(has_targetname, spawnflags);
    SecretState {
        first,
        second,
        home: SECRET_HOME,
        shootable,
        blocked_time: 0.0,
        message_time: 0.0,
    }
}

/// Whether the secret is at home (exact coordinate equality in TS).
pub fn secret_at_home(current: [f64; 3], state: &SecretState) -> bool {
    current[0] == state.home[0] && current[1] == state.home[1] && current[2] == state.home[2]
}

/// Secret move sequence targets (`moveTo` destinations).
pub fn secret_first_target(state: &SecretState) -> [f64; 3] {
    state.first
}
pub fn secret_second_target(state: &SecretState) -> [f64; 3] {
    state.second
}
pub fn secret_home_target(state: &SecretState) -> [f64; 3] {
    state.home
}

/// `door_secret_opened`: no return move while `wait === -1`.
pub fn secret_should_return(wait: f64) -> bool {
    wait != -1.0
}

/// Block throttling: `blockedTime = now + 0.5` gate.
pub fn secret_blocked_throttled(blocked_time: f64, now: f64) -> bool {
    blocked_time > now
}

/// Message throttling: `messageTime = now + 5` gate.
pub fn secret_message_throttled(message_time: f64, now: f64) -> bool {
    message_time > now
}

// ---------------------------------------------------------------------------
// Crush / portal / sound seam helpers
// ---------------------------------------------------------------------------

/// Outcome of `crush()` in TS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrushOutcome {
    /// Non-player/non-monster obstruction was damaged then removed.
    ObstructionKilled,
    /// Player/monster takes the entity damage; blocked logic may run.
    DamageVictim,
}

pub fn crush_outcome(is_player: bool, is_monster: bool, can_take_damage: bool) -> CrushOutcome {
    if !is_player && !is_monster {
        let _ = can_take_damage;
        CrushOutcome::ObstructionKilled
    } else {
        CrushOutcome::DamageVictim
    }
}

/// Whether the crush actually returns `false` (stops blocked dispatch).
pub const fn crush_returns_false(_outcome: CrushOutcome) -> bool {
    // In TS, `crush` returns false for non-person obstructions and true for
    // player/monster victims.
    matches!(_outcome, CrushOutcome::ObstructionKilled)
}

/// Portal targets: `func_areaportal` style integer decides open/close.
pub fn portal_style(style: i32) -> i32 {
    style
}

/// Platform sound start/stop choice (`plats/pt1_strt.wav` vs `pt1_end.wav`).
pub fn plat_sound_start(start: bool) -> &'static str {
    if start {
        "plats/pt1_strt.wav"
    } else {
        "plats/pt1_end.wav"
    }
}
pub const PLAT_LOOP_SOUND: &str = "plats/pt1_mid.wav";

/// `loop()` emit channel/volume (`channel: 2, volume: 1`).
pub const LOOP_SOUND_CHANNEL: i32 = 2;
pub const LOOP_SOUND_VOLUME: f64 = 1.0;
/// `loop()` emit attenuation (`rerelease ? 3 : 1`).
pub fn loop_attenuation(rerelease: bool) -> i32 {
    if rerelease {
        3
    } else {
        1
    }
}
/// `platformSound` one-shot call (`game.sound(entity, path, 2, 1, 3)`).
pub const PLAT_SOUND_CHANNEL: i32 = 2;
pub const PLAT_SOUND_VOLUME: f64 = 1.0;
pub const PLAT_SOUND_ATTENUATION: i32 = 3;
/// `door_secret_touch` talk sound volume (`game.sound(..., 0)`).
pub const SECRET_TALK_VOLUME: f64 = 0.0;

// ---------------------------------------------------------------------------
// Conveyor
// ---------------------------------------------------------------------------

/// Conveyor spawn: speed defaults 100; unless flag 1, `count = speed; speed = 0`.
/// TS `entity.speed ||= 100`: JS `||` treats 0/NaN as missing.
pub fn conveyor_spawn(speed_field: f64, spawnflags: i32) -> (f64, f64) {
    let mut speed = if speed_field != 0.0 && !speed_field.is_nan() {
        speed_field
    } else {
        CONVEYOR_SPEED_DEFAULT
    };
    let mut count = 0.0;
    if (spawnflags & 1) == 0 {
        count = speed;
        speed = 0.0;
    }
    (speed, count)
}

/// Conveyor use toggle: flag 1 sets/clears the running bit and swaps
/// speed/count; without flag 2 the count is zeroed after the toggle.
/// Returns `(new_speed, new_count, new_spawnflags)`.
pub fn conveyor_toggle(spawnflags: i32, speed: f64, count: f64) -> (f64, f64, i32) {
    let mut spawnflags = spawnflags;
    let _ = speed;
    let speed;
    let mut count = count;
    if (spawnflags & 1) != 0 {
        speed = 0.0;
        spawnflags &= !1;
    } else {
        speed = count;
        spawnflags |= 1;
    }
    if (spawnflags & 2) == 0 {
        count = 0.0;
    }
    (speed, count, spawnflags)
}

// ---------------------------------------------------------------------------
// Killbox
// ---------------------------------------------------------------------------

/// Killbox: invisible, solid none. Its use delegates to `killQ2Box`.
/// Returns `(visible, solid_is_none)`.
pub fn killbox_spawn() -> (bool, bool) {
    (false, true)
}

// ---------------------------------------------------------------------------
// Object
// ---------------------------------------------------------------------------

/// Spawned object damage default 100.
pub fn object_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        OBJECT_DAMAGE_DEFAULT
    }
}

/// Brush bounds are shrunk by one unit per side on spawn.
pub fn object_shrunk_bounds(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [
            bounds_min[0] + OBJECT_BOUNDS_SHRINK,
            bounds_min[1] + OBJECT_BOUNDS_SHRINK,
            bounds_min[2] + OBJECT_BOUNDS_SHRINK,
        ],
        [
            bounds_max[0] - OBJECT_BOUNDS_SHRINK,
            bounds_max[1] - OBJECT_BOUNDS_SHRINK,
            bounds_max[2] - OBJECT_BOUNDS_SHRINK,
        ],
    )
}

/// Effect bits: flag 2 -> 0x1000, flag 4 -> 0x2000.
pub fn object_effects(spawnflags: i32) -> i32 {
    let mut effects = 0;
    if (spawnflags & 2) != 0 {
        effects |= OBJECT_EFFECT_A;
    }
    if (spawnflags & 4) != 0 {
        effects |= OBJECT_EFFECT_B;
    }
    effects
}

/// Whether the object releases immediately (`spawnflags === 0`) or waits
/// hidden until used (otherwise visible false, solid none, `use` armed).
pub fn object_release_immediately(spawnflags: i32) -> bool {
    spawnflags == 0
}

/// Release delay when immediate: `2 * frameSeconds`.
pub fn object_release_delay(frame_seconds: f64) -> f64 {
    2.0 * frame_seconds
}

/// Contact plane gate: only upward surfaces (`normal.z >= 1`) crush.
pub fn object_touch_crushes(normal_z: f64, can_take_damage: bool) -> bool {
    normal_z >= 1.0 && can_take_damage
}

// ---------------------------------------------------------------------------
// Elevator
// ---------------------------------------------------------------------------

/// Elevator init validates the resolved train (`func_train`).
pub fn elevator_train_valid(train_classname: Option<&str>) -> bool {
    matches!(train_classname, Some("func_train"))
}

/// Pure diagnostic for an invalid train target.
pub fn elevator_train_diagnostic(target: &str) -> String {
    format!("trigger_elevator has invalid train {}", target)
}

/// Elevator use needs a non-thinking train and a valid `pathtarget` corner.
pub fn elevator_use_ready(
    train_present: bool,
    train_think_active: bool,
    corner_present: bool,
) -> bool {
    train_present && !train_think_active && corner_present
}

/// Pure diagnostic for an invalid pathtarget corner.
pub fn elevator_corner_diagnostic(pathtarget: &str) -> String {
    format!(
        "trigger_elevator used with invalid pathtarget {}",
        pathtarget
    )
}

// ---------------------------------------------------------------------------
// Capture / restore shape (matches the TS checkpoint contract)
// ---------------------------------------------------------------------------

/// Saved plat entry (`Q2BaseMoversCheckpoint["platforms"]`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlat {
    pub actor: SavedActorId,
    pub state: PlatState,
}

/// Saved secret entry (`Q2BaseMoversCheckpoint["secrets"]`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSecret {
    pub actor: SavedActorId,
    pub state: SecretState,
}

/// Base-mover checkpoint container (`Q2BaseMoversCheckpoint`).
/// `linear` is the `Q2LinearMotionCheckpoint` from `q2_motion`;
/// capture clones the live linear table, restore validates every
/// saved actor and `done` name before re-installing state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BaseMoversCheckpoint {
    pub platforms: Vec<SavedPlat>,
    pub secrets: Vec<SavedSecret>,
    pub linear: Q2LinearMotionCheckpoint,
}

/// Callback tables for the base module (think/use/touch/die/blocked names).
pub const BASE_MOVER_THINK: &[&str] = &[
    "plat_hit_bottom",
    "plat_hit_top",
    "plat_go_down",
    "plat_go_up",
    "door_secret_done",
    "door_secret_move6",
    "door_secret_move5",
    "door_secret_move4",
    "door_secret_move3",
    "door_secret_move2",
    "door_secret_move1",
    "trigger_elevator_init",
    "func_object_release",
];
pub const BASE_MOVER_USE: &[&str] = &[
    "plat_use",
    "door_secret_use",
    "trigger_elevator_use",
    "func_conveyor_use",
    "func_killbox_use",
    "func_object_use",
];
pub const BASE_MOVER_TOUCH: &[&str] = &[
    "Touch_Plat_Center",
    "door_secret_touch",
    "func_object_touch",
];
pub const BASE_MOVER_DIE: &[&str] = &["door_secret_die"];
pub const BASE_MOVER_BLOCKED: &[&str] = &["plat_blocked", "door_secret_blocked"];

/// Classnames served by this module (`spawn` switch in TS).
pub const BASE_MOVER_CLASSNAMES: &[&str] = &[
    "func_plat",
    "func_door_secret",
    "trigger_elevator",
    "func_conveyor",
    "func_killbox",
    "func_object",
];

/// Whether a classname is served here.
pub fn base_mover_serves(classname: &str) -> bool {
    BASE_MOVER_CLASSNAMES.contains(&classname)
}

// ---------------------------------------------------------------------------
// Live state machines (executable think/use/touch/blocked/die bodies).
//
// Pure geometry stays in the `plat_*` / `secret_*` / `conveyor_*` kernels
// above; this layer owns the live `HashMap<SavedActorId, _>` tables the TS
// `WeakMap<Q2Entity, _>`s provide, and drives them over the
// `MoverLiveHost` director/world seam. `Q2LiveCallbacks` registration stays
// the host's concern (see `q2_base_entities_live::register_base_entities_live`);
// these methods are the bodies the host dispatches to by name.
// ---------------------------------------------------------------------------

/// Director/world seam for the base-mover live layer.
///
/// Mirrors `Q2GameServices` entity lifecycle (`move`/`solid`/`motion`/
/// `show`/`schedule`/`remove`/`damage`/`sound`) and `Q2FoundationHost`
/// queries (`now`/`frameSeconds`/`isPlayer`/`isMonster`/`combat`/`actors`).
/// All methods default to honest no-ops so in-crate hosts keep compiling;
/// a real host overrides what it executes. The linear-motion leg
/// (`move_to`) is the `Q2LinearMotion::moveTo` seam.
pub trait MoverLiveHost {
    /// Host clock (`host.now()`).
    fn now(&self) -> f64 {
        0.0
    }
    /// Host frame delta (`host.frameSeconds()`).
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    /// Host random (`host.random()`).
    fn random(&mut self) -> f64 {
        0.5
    }
    /// Entity is player (`host.isPlayer`).
    fn is_player(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Entity is monster (`host.isMonster`).
    fn is_monster(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Combat `canTakeDamage`.
    fn can_take_damage(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Combat health.
    fn health(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Body origin.
    fn body_origin(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body bounds (min/max).
    fn body_bounds(&self, _actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    /// Damage authority (`game.damage`).
    fn damage(
        &mut self,
        _target: SavedActorId,
        _inflictor: SavedActorId,
        _attacker: SavedActorId,
        _amount: i32,
        _means: i32,
    ) {
    }
    /// Remove an entity (`game.remove`).
    fn remove(&mut self, _actor: SavedActorId) {}
    /// One-shot sound (`game.sound`).
    fn sound(&mut self, _actor: SavedActorId, _path: &str) {}
    /// Loop sound start/stop (`loop` helper in movers.ts).
    fn loop_sound(&mut self, _actor: SavedActorId, _path: &str, _start: bool) {}
    /// Area portal toggle (`portals` helper).
    fn set_area_portal(&mut self, _style: i32, _open: bool) {}
    /// `game.targets(targetname)`.
    fn targets(&self, _targetname: &str) -> Vec<SavedActorId> {
        Vec::new()
    }
    /// Entity classname (`entity.classname`).
    fn classname(&self, _actor: SavedActorId) -> Option<String> {
        None
    }
    /// Schedule a think (`game.schedule`).
    fn schedule(&mut self, _actor: SavedActorId, _think: &str, _delay: f64) {}
    /// Linear move (`linear.moveTo`).
    fn move_to(&mut self, _actor: SavedActorId, _dest: [f64; 3], _done: &str) {}
    /// Set combat health.
    fn set_health(&mut self, _actor: SavedActorId, _health: f64) {}
    /// Set combat `canTakeDamage`.
    fn set_can_take_damage(&mut self, _actor: SavedActorId, _can: bool) {}
    /// Diagnostic log.
    fn diagnostic(&mut self, _msg: String) {}
    /// Solid type (`game.solid`).
    fn set_solid(&mut self, _actor: SavedActorId, _solid: &str) {}
    /// Motion kind (`game.motion`).
    fn set_motion(&mut self, _actor: SavedActorId, _kind: &str) {}
    /// Visibility.
    fn set_visible(&mut self, _actor: SavedActorId, _visible: bool) {}
    /// Presentation show.
    fn show(&mut self, _actor: SavedActorId) {}
    /// Move origin (`game.move`).
    fn set_origin(&mut self, _actor: SavedActorId, _origin: [f64; 3]) {}
    /// Train resume (`hooks.movers.resumeTrainAt`).
    fn resume_train_at(&mut self, _train: SavedActorId, _corner: SavedActorId) -> bool {
        false
    }
    /// Train direction (`hooks.movers.getTrainDirection`).
    fn get_train_direction(&self, _train: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// `game.pickTarget(targetname)`.
    fn pick_target(&self, _targetname: &str) -> Option<SavedActorId> {
        None
    }
    /// Create a trigger entity (`game.create`).
    fn create_trigger(&mut self, _classname: &str) -> Option<SavedActorId> {
        None
    }
    /// Actor link queries for elevator spawn validation.
    fn link_alive(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Set enemy link (`trigger.enemy = ...`).
    fn set_enemy(&mut self, _actor: SavedActorId, _enemy: Option<SavedActorId>) {}
    /// Set use callback handle.
    fn set_use(&mut self, _actor: SavedActorId, _use: Option<&str>) {}
    /// Set blocked callback handle.
    fn set_blocked(&mut self, _actor: SavedActorId, _blocked: Option<&str>) {}
    /// Set touch callback handle.
    fn set_touch(&mut self, _actor: SavedActorId, _touch: Option<&str>) {}
    /// Whether think is currently active.
    fn think_active(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Body exists (`host.bodies.read(other) !== null` in `crush`).
    fn has_body(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Live entity exists (`game.entity(other) !== null`).
    fn has_entity(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Combat entry exists (`host.combat.read(victim) !== null` in `killQ2Box`).
    fn has_combat(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Solid type is `none` (`live.solid === "none"` in `killQ2Box`).
    fn solid_is_none(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Box trace (`host.trace` with the entity's origin/bounds, ignoring the
    /// entity itself, mask `KILLBOX_TRACE_MASK`).
    fn trace_box(&self, _actor: SavedActorId) -> MoverBoxTrace {
        MoverBoxTrace::default()
    }
    /// Effect emission (`host.emit({ kind: "effect", ... })`).
    fn emit_effect(&mut self, _effect: &str, _origin: [f64; 3]) {}
    /// Centerprint (`host.emit({ kind: "centerprint", actor, text })`).
    fn centerprint(&mut self, _actor: SavedActorId, _text: &str) {}
    /// Spawn string field (`entity.spawn.values.get(key)`, e.g. `pathtarget`).
    fn spawn_text(&self, _actor: SavedActorId, _key: &str) -> String {
        String::new()
    }
    /// Spawn integer field (`integerField(entity.spawn, key)`, e.g. portal `style`).
    fn spawn_int(&self, _actor: SavedActorId, _key: &str) -> i32 {
        0
    }
    /// Enemy link (`entity.enemy`, the plat behind a `plat_trigger`).
    fn enemy_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    /// Body angles (`game.body(entity).angles`).
    fn body_angles(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Set angles (`game.move(entity, { angles })`).
    fn set_angles(&mut self, _actor: SavedActorId, _angles: [f64; 3]) {}
    /// Set bounds (`game.move(entity, { bounds })`).
    fn set_bounds(&mut self, _actor: SavedActorId, _min: [f64; 3], _max: [f64; 3]) {}
    /// Set die callback handle.
    fn set_die(&mut self, _actor: SavedActorId, _die: Option<&str>) {}
    /// Set entity speed (`entity.speed`).
    fn set_speed(&mut self, _actor: SavedActorId, _speed: f64) {}
    /// Set entity accel (`entity.accel`).
    fn set_accel(&mut self, _actor: SavedActorId, _accel: f64) {}
    /// Set entity decel (`entity.decel`).
    fn set_decel(&mut self, _actor: SavedActorId, _decel: f64) {}
    /// Set entity damage (`entity.damage`).
    fn set_damage(&mut self, _actor: SavedActorId, _damage: i32) {}
    /// Set entity effects (`entity.effects`).
    fn set_effects(&mut self, _actor: SavedActorId, _effects: i32) {}
    /// Set entity clip mask (`entity.clipMask`).
    fn set_clip_mask(&mut self, _actor: SavedActorId, _mask: i32) {}
    /// Set entity wait (`entity.wait`).
    fn set_wait(&mut self, _actor: SavedActorId, _wait: f64) {}
    /// Spawn float field (`numberField(entity.spawn, key)`, e.g. `lip`/`height`/`wait`).
    fn spawn_float(&self, _actor: SavedActorId, _key: &str) -> f64 {
        0.0
    }
    /// Entity speed (`entity.speed`).
    fn speed_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Entity accel (`entity.accel`).
    fn accel_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Entity decel (`entity.decel`).
    fn decel_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Entity damage (`entity.damage`).
    fn damage_field(&self, _actor: SavedActorId) -> i32 {
        0
    }
    /// Entity wait (`entity.wait`).
    fn wait_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Entity effects (`entity.effects`).
    fn effects_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    /// Entity clip mask (`entity.clipMask`).
    fn clip_mask_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    /// Create combat (`host.combat.create` with `canTakeDamage: true`).
    fn create_combat(&mut self, actor: SavedActorId, health: f64) {
        self.set_health(actor, health);
        self.set_can_take_damage(actor, true);
    }
}

/// One `killQ2Box` box-trace result (`host.trace` over the entity box).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoverBoxTrace {
    /// Actor hit (`trace.hit.kind === "actor"`), if any.
    pub hit: Option<SavedActorId>,
    pub start_solid: bool,
    pub all_solid: bool,
}

/// Shared `portals()` helper: toggle every `func_areaportal` among
/// `targets(target)` by its spawn `style`.
fn mover_portals(host: &mut dyn MoverLiveHost, target: &str, open: bool) {
    for portal in host.targets(target) {
        if host.classname(portal).as_deref() == Some("func_areaportal") {
            let style = portal_style(host.spawn_int(portal, "style"));
            host.set_area_portal(style, open);
        }
    }
}

/// Shared `crush()` helper. Returns `false` after destroying a
/// non-player/monster obstruction (blocked dispatch stops), `true` after
/// damaging a player/monster victim for `entity_damage`.
fn mover_crush(
    actor: SavedActorId,
    other: SavedActorId,
    entity_damage: i32,
    host: &mut dyn MoverLiveHost,
) -> bool {
    if !host.has_body(other) {
        return false;
    }
    let origin = host.body_origin(other);
    let outcome = crush_outcome(
        host.is_player(other),
        host.is_monster(other),
        host.can_take_damage(other),
    );
    if crush_returns_false(outcome) {
        if host.can_take_damage(other) {
            host.damage(
                other,
                actor,
                actor,
                CRUSH_OBSTRUCTION_DAMAGE,
                CRUSH_DAMAGE_TYPE,
            );
        }
        if host.has_entity(other) {
            host.emit_effect(CRUSH_EXPLOSION_EFFECT, origin);
            host.remove(other);
        }
        return false;
    }
    host.damage(other, actor, actor, entity_damage, CRUSH_DAMAGE_TYPE);
    true
}

/// Live conveyor state (`func_conveyor` speed/count/spawnflags).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveConveyor {
    pub speed: f64,
    pub count: f64,
    pub spawnflags: i32,
}

/// Live elevator state (`trigger_elevator`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveElevator {
    pub target: String,
    pub enemy: Option<SavedActorId>,
    pub visible: bool,
    pub spawnflags: i32,
}

/// Live object state (`func_object`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveObject {
    pub damage: i32,
    pub spawnflags: i32,
    pub visible: bool,
    pub solid_is_none: bool,
    pub effects: i32,
    pub clip_mask: i32,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
}

/// Live plat runtime beyond `PlatState` (spawn rates + damage + links).
#[derive(Clone, Debug, PartialEq)]
pub struct PlatLive {
    pub state: PlatState,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: i32,
    pub spawnflags: i32,
    pub has_targetname: bool,
    pub think_active: bool,
}

/// Live secret runtime beyond `SecretState`.
#[derive(Clone, Debug, PartialEq)]
pub struct SecretLive {
    pub state: SecretState,
    pub damage: i32,
    pub wait: f64,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub target: String,
    pub targetname: String,
    pub message: String,
}

/// Spawn plan for `func_plat` (`spawnPlatform`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlatSpawnPlan {
    pub state: PlatState,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: i32,
    pub trigger_min: [f64; 3],
    pub trigger_max: [f64; 3],
    pub needs_origin_move: bool,
    pub phase: PlatPhase,
}

/// Spawn plan for `func_door_secret` (`spawnSecret`).
#[derive(Clone, Debug, PartialEq)]
pub struct SecretSpawnPlan {
    pub state: SecretState,
    pub shootable: bool,
    pub damage: i32,
    pub wait: f64,
    pub combat_health: Option<f64>,
}

/// Spawn-file inputs for the unified `spawn` dispatch
/// (`Q2BaseMoverEntities::spawn` reads these off `entity.spawn` and the
/// entity fields). `MoverLiveHost` exposes no float spawn-field getters,
/// so the host supplies authored values here and the switch only
/// sequences the existing `spawn_*` bodies in TS order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoverSpawnFields {
    /// `entity.spawnflags`.
    pub spawnflags: i32,
    /// `entity.target` (elevator train / secret portals).
    pub target: String,
    /// `entity.targetname` (empty = anonymous).
    pub targetname: String,
    /// `entity.message` (secret touch centerprint).
    pub message: String,
    /// `lip` spawn field (plat lip).
    pub lip: f64,
    /// `height` spawn field (plat travel height).
    pub height: f64,
    /// `speed` spawn field (plat / conveyor).
    pub speed: f64,
    /// `accel` spawn field (plat).
    pub accel: f64,
    /// `decel` spawn field (plat).
    pub decel: f64,
    /// `damage` spawn field.
    pub damage: i32,
    /// `wait` spawn field (secret).
    pub wait: f64,
    /// `entity.maxHealth` (secret combat).
    pub max_health: f64,
}

/// Executable mover state (`WeakMap` -> `HashMap` in Rust).
///
/// Owns the live platform/secret/conveyor/elevator/object tables the TS
/// `Q2BaseMoverEntities` keeps for `capture`/`restore` and for the
/// `traversal` query. All methods are the runnable bodies for the
/// `BASE_MOVER_*` callback names; the host resolves the name via
/// `crate::q2_live_callbacks::Q2LiveCallbacks` and then calls the method.
#[derive(Clone, Debug, Default)]
pub struct MoverLiveState {
    pub platforms: HashMap<MoverActorKey, PlatLive>,
    pub secrets: HashMap<MoverActorKey, SecretLive>,
    pub conveyors: HashMap<MoverActorKey, LiveConveyor>,
    pub elevators: HashMap<MoverActorKey, LiveElevator>,
    pub objects: HashMap<MoverActorKey, LiveObject>,
    pub killboxes: HashSet<MoverActorKey>,
    /// Live linear-motion checkpoint (host linear table snapshot).
    pub linear: Q2LinearMotionCheckpoint,
}

impl MoverLiveState {
    /// Empty live table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Platform state lookup (TS `platformState`).
    pub fn platform_state(&self, actor: SavedActorId) -> Option<&PlatState> {
        self.platforms.get(&mover_key(actor)).map(|p| &p.state)
    }

    /// Traversal query (`Q2BaseMoverEntities::traversal`):
    /// locked when phase is `up` while named and un-moved and un-thinking.
    pub fn traversal(
        &self,
        actor: SavedActorId,
        has_destination: bool,
        think_active: bool,
    ) -> Option<(bool, Option<[f64; 3]>)> {
        let plat = self.platforms.get(&mover_key(actor));
        let is_secret = self.secrets.contains_key(&mover_key(actor));
        if plat.is_none() && !is_secret {
            return None;
        }
        // `linear.destination(entity)`: the live linear entry for this actor.
        // The checkpoint snapshot is the stored leg; `has_destination` lets
        // the host supply live destination presence when the snapshot lags.
        let dest = self
            .linear
            .iter()
            .find(|entry| {
                entry.actor.slot == actor.slot && entry.actor.generation == actor.generation
            })
            .map(|entry| entry.destination);
        let locked = plat
            .map(|p| {
                // `entity.think === null`: host think or live move flag.
                plat_traversal_locked(
                    p.state.phase,
                    p.has_targetname,
                    has_destination || dest.is_some(),
                    think_active || p.think_active,
                )
            })
            .unwrap_or(false);
        Some((locked, dest))
    }

    // -- spawn plans --------------------------------------------------------

    /// `spawnPlatform` plan (pure; host stamps solid/motion + creates the
    /// center trigger).
    pub fn spawn_plat_plan(
        origin: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        lip_field: f64,
        height_field: f64,
        speed: f64,
        accel: f64,
        decel: f64,
        damage: i32,
        has_targetname: bool,
        spawnflags: i32,
    ) -> PlatSpawnPlan {
        let state = plat_spawn_state(
            origin,
            bounds_min,
            bounds_max,
            lip_field,
            height_field,
            has_targetname,
        );
        let (sp, ac, dc) = plat_scaled_rates(speed, accel, decel);
        let dmg = plat_damage(damage);
        let height = plat_height(height_field, bounds_min, bounds_max, lip_field);
        let (trigger_min, trigger_max) =
            plat_trigger_bounds(bounds_min, bounds_max, height, lip_field, spawnflags);
        let needs_origin_move = !has_targetname;
        PlatSpawnPlan {
            state: state.clone(),
            speed: sp,
            accel: ac,
            decel: dc,
            damage: dmg,
            trigger_min,
            trigger_max,
            needs_origin_move,
            phase: state.phase,
        }
    }

    /// Insert a spawned plat (host does solid/motion/trigger synchronously).
    /// Pushes rates/damage to host entity fields (`entity.speed`/`accel`/
    /// `decel`/`damage` in TS `spawnPlatform`).
    pub fn spawn_plat(
        &mut self,
        actor: SavedActorId,
        plan: PlatSpawnPlan,
        spawnflags: i32,
        has_targetname: bool,
        host: &mut dyn MoverLiveHost,
    ) {
        let live = PlatLive {
            state: plan.state.clone(),
            speed: plan.speed,
            accel: plan.accel,
            decel: plan.decel,
            damage: plan.damage,
            spawnflags,
            has_targetname,
            think_active: false,
        };
        host.set_angles(actor, [0.0, 0.0, 0.0]);
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        host.set_speed(actor, plan.speed);
        host.set_accel(actor, plan.accel);
        host.set_decel(actor, plan.decel);
        host.set_damage(actor, plan.damage);
        self.platforms.insert(mover_key(actor), live);
        host.set_use(actor, Some("plat_use"));
        host.set_blocked(actor, Some("plat_blocked"));
        if let Some(trigger) = host.create_trigger("plat_trigger") {
            host.set_enemy(trigger, Some(actor));
            host.set_visible(trigger, false);
            host.set_bounds(trigger, plan.trigger_min, plan.trigger_max);
            host.set_touch(trigger, Some("Touch_Plat_Center"));
            host.set_solid(trigger, "trigger");
        }
        if plan.needs_origin_move {
            host.set_origin(actor, plan.state.bottom);
        }
        host.show(actor);
    }

    /// `spawnSecret` plan (authored damage/wait default via `secret_damage` /
    /// `secret_wait`; zero fields select the TS defaults 2 / 5).
    pub fn spawn_secret_plan_full(
        origin: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        forward: [f64; 3],
        right: [f64; 3],
        up: [f64; 3],
        spawnflags: i32,
        has_targetname: bool,
        max_health: f64,
        damage: i32,
        wait: f64,
    ) -> SecretSpawnPlan {
        let state = secret_spawn_state(
            origin,
            bounds_min,
            bounds_max,
            forward,
            right,
            up,
            spawnflags,
            has_targetname,
        );
        let shootable = state.shootable;
        SecretSpawnPlan {
            state,
            shootable,
            damage: secret_damage(damage),
            wait: secret_wait(wait),
            combat_health: secret_combat(shootable, max_health),
        }
    }

    /// `spawnSecret` plan.
    pub fn spawn_secret_plan(
        origin: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        forward: [f64; 3],
        right: [f64; 3],
        up: [f64; 3],
        spawnflags: i32,
        has_targetname: bool,
        max_health: f64,
    ) -> SecretSpawnPlan {
        Self::spawn_secret_plan_full(
            origin,
            bounds_min,
            bounds_max,
            forward,
            right,
            up,
            spawnflags,
            has_targetname,
            max_health,
            0,
            0.0,
        )
    }

    /// Insert a spawned secret door.
    /// Pushes damage/wait/rates to host entity fields (`entity.damage`/
    /// `wait`/`speed`/`accel`/`decel` in TS `spawnSecret`).
    pub fn spawn_secret(
        &mut self,
        actor: SavedActorId,
        plan: SecretSpawnPlan,
        target: String,
        targetname: String,
        message: String,
        host: &mut dyn MoverLiveHost,
    ) {
        let (sp, ac, dc) = secret_spawn_rates();
        let combat_health = plan.combat_health;
        let has_targetname = !targetname.is_empty();
        let has_message = !message.is_empty();
        let damage = plan.damage;
        let wait = plan.wait;
        let live = SecretLive {
            state: plan.state,
            damage,
            wait,
            speed: sp,
            accel: ac,
            decel: dc,
            target,
            targetname,
            message,
        };
        host.set_angles(actor, [0.0, 0.0, 0.0]);
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        host.set_damage(actor, damage);
        host.set_wait(actor, wait);
        host.set_speed(actor, sp);
        host.set_accel(actor, ac);
        host.set_decel(actor, dc);
        if let Some(health) = combat_health {
            host.create_combat(actor, health);
        }
        self.secrets.insert(mover_key(actor), live);
        host.set_use(actor, Some("door_secret_use"));
        if combat_health.is_some() {
            host.set_die(actor, Some("door_secret_die"));
        } else if has_targetname && has_message {
            host.set_touch(actor, Some("door_secret_touch"));
        }
        host.set_blocked(actor, Some("door_secret_blocked"));
        host.show(actor);
    }

    /// `func_conveyor` spawn (`conveyor_spawn`).
    /// Pushes speed to host (`entity.speed` in TS `func_conveyor` spawn).
    pub fn spawn_conveyor(
        &mut self,
        actor: SavedActorId,
        speed_field: f64,
        spawnflags: i32,
        host: &mut dyn MoverLiveHost,
    ) {
        let (speed, count) = conveyor_spawn(speed_field, spawnflags);
        self.conveyors.insert(
            mover_key(actor),
            LiveConveyor {
                speed,
                count,
                spawnflags,
            },
        );
        host.set_speed(actor, speed);
        host.set_solid(actor, "brush");
        host.show(actor);
        host.set_use(actor, Some("func_conveyor_use"));
    }

    /// `func_killbox` spawn.
    pub fn spawn_killbox(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        self.killboxes.insert(mover_key(actor));
        host.set_visible(actor, false);
        host.set_solid(actor, "none");
        host.set_use(actor, Some("func_killbox_use"));
    }

    /// `func_object` spawn.
    /// Pushes damage/effects/clip to host (`entity.damage`/
    /// `effects`/`clipMask` in TS `func_object` spawn).
    pub fn spawn_object(
        &mut self,
        actor: SavedActorId,
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        damage: i32,
        spawnflags: i32,
        frame_seconds: f64,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        let dmg = object_damage(damage);
        let (shrunk_min, shrunk_max) = object_shrunk_bounds(bounds_min, bounds_max);
        let effects = object_effects(spawnflags);
        let release_immediately = object_release_immediately(spawnflags);
        let mut live = LiveObject {
            damage: dmg,
            spawnflags,
            visible: true,
            solid_is_none: false,
            effects,
            clip_mask: OBJECT_CLIP_MASK,
            bounds_min: shrunk_min,
            bounds_max: shrunk_max,
        };
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        host.set_damage(actor, dmg);
        host.set_effects(actor, effects);
        host.set_clip_mask(actor, OBJECT_CLIP_MASK);
        if release_immediately {
            host.schedule(
                actor,
                "func_object_release",
                object_release_delay(frame_seconds),
            );
        } else {
            live.visible = false;
            live.solid_is_none = true;
            host.set_visible(actor, false);
            host.set_solid(actor, "none");
            host.set_use(actor, Some("func_object_use"));
        }
        self.objects.insert(mover_key(actor), live);
        host.set_bounds(actor, shrunk_min, shrunk_max);
        host.show(actor);
        true
    }

    /// `trigger_elevator` spawn (schedules `trigger_elevator_init`).
    pub fn spawn_elevator(
        &mut self,
        actor: SavedActorId,
        target: String,
        spawnflags: i32,
        host: &mut dyn MoverLiveHost,
    ) {
        self.elevators.insert(
            mover_key(actor),
            LiveElevator {
                target,
                enemy: None,
                visible: true,
                spawnflags,
            },
        );
        host.schedule(actor, "trigger_elevator_init", host.frame_seconds());
    }

    /// Unified spawn dispatch (`Q2BaseMoverEntities::spawn` switch).
    /// Origin/bounds/angles come from the host body; `fields` carries
    /// the spawn-file inputs TS reads off `entity.spawn` / entity fields.
    /// Returns `true` when the classname is served here, `false`
    /// otherwise (TS `default: return false`). Follow the sibling
    /// `TriggersLive::spawn(actor, classname, host)` signature, augmented
    /// with the pre-read `fields`: `MoverLiveHost` exposes no float
    /// spawn-field getters, so the host supplies authored values and this
    /// switch only sequences the existing `spawn_*` bodies in TS order.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        fields: &MoverSpawnFields,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        let has_targetname = !fields.targetname.is_empty();
        match classname {
            "func_plat" => {
                let origin = host.body_origin(actor);
                let (bounds_min, bounds_max) = host.body_bounds(actor);
                let plan = Self::spawn_plat_plan(
                    origin,
                    bounds_min,
                    bounds_max,
                    fields.lip,
                    fields.height,
                    fields.speed,
                    fields.accel,
                    fields.decel,
                    fields.damage,
                    has_targetname,
                    fields.spawnflags,
                );
                self.spawn_plat(actor, plan, fields.spawnflags, has_targetname, host);
                true
            }
            "func_door_secret" => {
                let origin = host.body_origin(actor);
                let (bounds_min, bounds_max) = host.body_bounds(actor);
                let (forward, right, up) = secret_basis_from_angles(host.body_angles(actor));
                let plan = Self::spawn_secret_plan_full(
                    origin,
                    bounds_min,
                    bounds_max,
                    forward,
                    right,
                    up,
                    fields.spawnflags,
                    has_targetname,
                    fields.max_health,
                    fields.damage,
                    fields.wait,
                );
                self.spawn_secret(
                    actor,
                    plan,
                    fields.target.clone(),
                    fields.targetname.clone(),
                    fields.message.clone(),
                    host,
                );
                true
            }
            "trigger_elevator" => {
                self.spawn_elevator(actor, fields.target.clone(), fields.spawnflags, host);
                true
            }
            "func_conveyor" => {
                self.spawn_conveyor(actor, fields.speed, fields.spawnflags, host);
                true
            }
            "func_killbox" => {
                self.spawn_killbox(actor, host);
                true
            }
            "func_object" => {
                let (bounds_min, bounds_max) = host.body_bounds(actor);
                self.spawn_object(
                    actor,
                    bounds_min,
                    bounds_max,
                    fields.damage,
                    fields.spawnflags,
                    host.frame_seconds(),
                    host,
                )
            }
            _ => false,
        }
    }

    // -- platform think/use/touch/blocked ----------------------------------

    /// `plat_hit_bottom` (`bottom` in TS).
    /// TS `platform(entity)` throws without state; Rust returns before any
    /// side effect (no sound/schedule), matching the throw's ordering.
    pub fn plat_hit_bottom(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        if let Some(live) = self.platforms.get_mut(&mover_key(actor)) {
            live.state.phase = PlatPhase::Bottom;
            live.think_active = false;
        } else {
            return;
        }
        host.sound(actor, plat_sound_start(false));
        host.loop_sound(actor, PLAT_LOOP_SOUND, false);
    }

    /// `plat_hit_top` (`top` in TS).
    /// Arms the 3s `plat_go_down` schedule, so think stays active across
    /// the wait (`self.think !== null` blocks `plat_use` until then).
    pub fn plat_hit_top(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        if let Some(live) = self.platforms.get_mut(&mover_key(actor)) {
            live.state.phase = PlatPhase::Top;
            live.think_active = true;
        } else {
            return;
        }
        host.sound(actor, plat_sound_start(false));
        host.loop_sound(actor, PLAT_LOOP_SOUND, false);
        host.schedule(actor, "plat_go_down", PLAT_TOP_DELAY);
    }

    /// `plat_go_down` (`down` in TS).
    pub fn plat_go_down(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let bottom = match self.platforms.get_mut(&mover_key(actor)) {
            Some(live) => {
                live.state.phase = PlatPhase::Down;
                live.think_active = true;
                live.state.bottom
            }
            None => return,
        };
        host.sound(actor, plat_sound_start(true));
        host.loop_sound(actor, PLAT_LOOP_SOUND, true);
        host.move_to(actor, bottom, "plat_hit_bottom");
    }

    /// `plat_go_up` (`up` in TS).
    pub fn plat_go_up(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let top = match self.platforms.get_mut(&mover_key(actor)) {
            Some(live) => {
                live.state.phase = PlatPhase::Up;
                live.think_active = true;
                live.state.top
            }
            None => return,
        };
        host.sound(actor, plat_sound_start(true));
        host.loop_sound(actor, PLAT_LOOP_SOUND, true);
        host.move_to(actor, top, "plat_hit_top");
    }

    /// `plat_use` (`self.think !== null ? undefined : down`).
    pub fn plat_use(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let think_active = self
            .platforms
            .get(&mover_key(actor))
            .map(|p| p.think_active)
            .unwrap_or(false)
            || host.think_active(actor);
        if plat_use_action(think_active).is_some() {
            self.plat_go_down(actor, host);
        }
    }

    /// `Touch_Plat_Center`.
    pub fn plat_touch(
        &mut self,
        trigger_actor: SavedActorId,
        other: SavedActorId,
        platform_actor: Option<SavedActorId>,
        host: &mut dyn MoverLiveHost,
    ) {
        if !host.is_player(other) || host.health(other) <= 0.0 {
            return;
        }
        // `game.entity(self.enemy)`: caller-resolved platform wins, else the
        // trigger's enemy link (set by `spawn_plat`).
        let Some(platform) = platform_actor.or_else(|| host.enemy_of(trigger_actor)) else {
            return;
        };
        let phase = self
            .platforms
            .get(&mover_key(platform))
            .map(|p| p.state.phase);
        match phase {
            Some(PlatPhase::Bottom) => self.plat_go_up(platform, host),
            Some(PlatPhase::Top) => {
                // `game.schedule(platform, 1, down)` sets think until it fires.
                if let Some(live) = self.platforms.get_mut(&mover_key(platform)) {
                    live.think_active = true;
                }
                host.schedule(platform, "plat_go_down", PLAT_TOUCH_DELAY);
            }
            _ => {}
        }
    }

    /// `plat_blocked` (`crush` + reverse).
    pub fn plat_blocked(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) {
        let dmg = self
            .platforms
            .get(&mover_key(actor))
            .map(|p| p.damage)
            .unwrap_or(PLAT_DAMAGE_DEFAULT);
        if !mover_crush(actor, other, dmg, host) {
            return;
        }
        let phase = self.platforms.get(&mover_key(actor)).map(|p| p.state.phase);
        match phase.and_then(plat_blocked_action) {
            Some("down") => self.plat_go_down(actor, host),
            Some("up") => self.plat_go_up(actor, host),
            _ => {}
        }
    }

    // -- secret think/use/touch/blocked/die --------------------------------

    /// `door_secret_done`.
    pub fn secret_done(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let Some(live) = self.secrets.get(&mover_key(actor)) else {
            return;
        };
        let (shootable, target) = (live.state.shootable, live.target.clone());
        if shootable {
            host.set_health(actor, 0.0);
            host.set_can_take_damage(actor, true);
        }
        mover_portals(host, &target, false);
    }

    /// `door_secret_move6` (`secretHome`).
    pub fn secret_home(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let home = self.secrets.get(&mover_key(actor)).map(|s| s.state.home);
        let Some(home) = home else { return };
        host.move_to(actor, home, "door_secret_done");
    }

    /// `door_secret_move5` (`secretReturnPause`).
    pub fn secret_return_pause(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        host.schedule(actor, "door_secret_move6", SECRET_RETURN_PAUSE);
    }

    /// `door_secret_move4` (`secretReturn`).
    pub fn secret_return(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let first = self.secrets.get(&mover_key(actor)).map(|s| s.state.first);
        let Some(first) = first else { return };
        host.move_to(actor, first, "door_secret_move5");
    }

    /// `door_secret_move3` (`secretOpened`).
    pub fn secret_opened(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let wait = self
            .secrets
            .get(&mover_key(actor))
            .map(|s| s.wait)
            .unwrap_or(SECRET_WAIT_DEFAULT);
        if secret_should_return(wait) {
            host.schedule(actor, "door_secret_move4", wait);
        }
    }

    /// `door_secret_move2` (`secretSecond`).
    pub fn secret_second(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let second = self.secrets.get(&mover_key(actor)).map(|s| s.state.second);
        let Some(second) = second else { return };
        host.move_to(actor, second, "door_secret_move3");
    }

    /// `door_secret_move1` (`secretPause`).
    pub fn secret_pause(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        host.schedule(actor, "door_secret_move2", SECRET_SECOND_PAUSE);
    }

    /// `door_secret_use`.
    pub fn secret_use(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let origin = host.body_origin(actor);
        let (first, at_home, target) = match self.secrets.get(&mover_key(actor)) {
            Some(live) => (
                live.state.first,
                secret_at_home(origin, &live.state),
                live.target.clone(),
            ),
            None => return,
        };
        if !at_home {
            return;
        }
        host.move_to(actor, first, "door_secret_move1");
        mover_portals(host, &target, true);
    }

    /// `door_secret_die`.
    pub fn secret_die(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        host.set_can_take_damage(actor, false);
        // `self.use?.(self, game, reaction.attacker, reaction.attacker)` — re-arm use.
        self.secret_use(actor, host);
    }

    /// `door_secret_touch`.
    pub fn secret_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) {
        if !host.is_player(other) {
            return;
        }
        let now = host.now();
        let Some(live) = self.secrets.get(&mover_key(actor)) else {
            return;
        };
        if secret_message_throttled(live.state.message_time, now) {
            return;
        }
        let message = live.message.clone();
        if let Some(live) = self.secrets.get_mut(&mover_key(actor)) {
            live.state.message_time = now + SECRET_MESSAGE_INTERVAL;
        }
        host.centerprint(other, &message);
        // `game.sound(game.entity(contact.other) ?? self, ...)`.
        let sound_actor = if host.has_entity(other) { other } else { actor };
        host.sound(sound_actor, SECRET_TALK_SOUND);
    }

    /// `door_secret_blocked`.
    pub fn secret_blocked(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) {
        let dmg = self
            .secrets
            .get(&mover_key(actor))
            .map(|s| s.damage)
            .unwrap_or(SECRET_DAMAGE_DEFAULT);
        // Non-person obstructions crush immediately, without the throttle.
        if !host.is_player(other) && !host.is_monster(other) {
            mover_crush(actor, other, dmg, host);
            return;
        }
        let now = host.now();
        let throttled = self
            .secrets
            .get(&mover_key(actor))
            .map(|s| secret_blocked_throttled(s.state.blocked_time, now))
            .unwrap_or(true);
        if throttled {
            return;
        }
        if let Some(live) = self.secrets.get_mut(&mover_key(actor)) {
            live.state.blocked_time = now + SECRET_BLOCK_INTERVAL;
        }
        mover_crush(actor, other, dmg, host);
    }

    // -- elevator / conveyor / killbox / object -----------------------------

    /// `trigger_elevator_init`.
    pub fn elevator_init(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        let target = self
            .elevators
            .get(&mover_key(actor))
            .map(|e| e.target.clone());
        let Some(target) = target else { return };
        let train = host.pick_target(&target);
        match train {
            Some(t) if elevator_train_valid(host.classname(t).as_deref()) => {
                if let Some(live) = self.elevators.get_mut(&mover_key(actor)) {
                    live.enemy = Some(t);
                    live.visible = false;
                }
                host.set_enemy(actor, Some(t));
                host.set_visible(actor, false);
                host.set_use(actor, Some("trigger_elevator_use"));
            }
            _ => {
                host.diagnostic(elevator_train_diagnostic(&target));
            }
        }
    }

    /// `trigger_elevator_use`.
    pub fn elevator_use(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) {
        let train = self.elevators.get(&mover_key(actor)).and_then(|e| e.enemy);
        let Some(train) = train else { return };
        // `train.nextThink !== null` keeps the elevator idle.
        if host.think_active(train) {
            return;
        }
        let path = host.spawn_text(other, "pathtarget");
        match host.pick_target(&path) {
            Some(corner) => {
                host.resume_train_at(train, corner);
            }
            None => {
                host.diagnostic(elevator_corner_diagnostic(&path));
            }
        }
    }

    /// `func_conveyor_use`.
    /// Pushes speed to host (`entity.speed` toggle in TS `conveyorUse`).
    pub fn conveyor_use(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        if let Some(live) = self.conveyors.get_mut(&mover_key(actor)) {
            let (speed, count, flags) = conveyor_toggle(live.spawnflags, live.speed, live.count);
            live.speed = speed;
            live.count = count;
            live.spawnflags = flags;
            host.set_speed(actor, speed);
        }
    }

    /// `killQ2Box` (`foundation/scenery.ts`): damage every combat actor the
    /// box trace holds until the box is clear. Returns whether it cleared.
    pub fn kill_q2_box(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) -> bool {
        loop {
            let trace = host.trace_box(actor);
            let Some(victim) = trace.hit else {
                return !trace.start_solid && !trace.all_solid;
            };
            if !host.has_combat(victim) {
                return false;
            }
            host.damage(victim, actor, actor, KILLBOX_DAMAGE, KILLBOX_DAMAGE_TYPE);
            if !host.has_entity(victim) {
                // Foreign actors retain solid state; requery instead of
                // assuming death unlinked them.
                let next = host.trace_box(actor);
                return next.hit != Some(victim);
            }
            if !host.solid_is_none(victim) {
                return false;
            }
        }
    }

    /// `func_killbox_use` (`killQ2Box(self, game)`; result discarded in TS).
    pub fn killbox_use(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        self.kill_q2_box(actor, host);
    }

    /// `func_object_touch` (plane-aware: `contact.plane === null` returns).
    pub fn object_touch_plane(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        plane_normal_z: Option<f64>,
        host: &mut dyn MoverLiveHost,
    ) {
        let Some(normal_z) = plane_normal_z else {
            return;
        };
        self.object_touch(actor, other, normal_z, host);
    }

    /// `func_object_touch`.
    pub fn object_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        normal_z: f64,
        host: &mut dyn MoverLiveHost,
    ) {
        if !object_touch_crushes(normal_z, host.can_take_damage(other)) {
            return;
        }
        let dmg = self
            .objects
            .get(&mover_key(actor))
            .map(|o| o.damage)
            .unwrap_or(OBJECT_DAMAGE_DEFAULT);
        host.damage(other, actor, actor, dmg, CRUSH_DAMAGE_TYPE);
    }

    /// `func_object_release`.
    pub fn object_release(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        host.set_motion(actor, "toss");
        host.set_touch(actor, Some("func_object_touch"));
    }

    /// `func_object_use`.
    pub fn object_use(&mut self, actor: SavedActorId, host: &mut dyn MoverLiveHost) {
        if let Some(live) = self.objects.get_mut(&mover_key(actor)) {
            live.visible = true;
            live.solid_is_none = false;
        }
        host.set_visible(actor, true);
        host.set_use(actor, None);
        host.set_solid(actor, "brush");
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        host.set_bounds(actor, bounds_min, bounds_max);
        self.kill_q2_box(actor, host);
        host.show(actor);
        self.object_release(actor, host);
    }

    // -- name dispatch (`Q2BaseMoverEntities::callbacks`) -------------------
    //
    // Each dispatcher returns `true` when the name belongs to this module
    // (the `BASE_MOVER_*` tables). The five linear think names spread from
    // `linear.callbacks.think` in TS execute in the `q2_motion` engine under
    // `LINEAR_CALLBACK_PREFIX`, so `dispatch_think` leaves them unhandled.

    /// Dispatch a think callback by name (`callbacks.think` minus linear).
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        match name {
            "plat_hit_bottom" => self.plat_hit_bottom(actor, host),
            "plat_hit_top" => self.plat_hit_top(actor, host),
            "plat_go_down" => self.plat_go_down(actor, host),
            "plat_go_up" => self.plat_go_up(actor, host),
            "door_secret_done" => self.secret_done(actor, host),
            "door_secret_move6" => self.secret_home(actor, host),
            "door_secret_move5" => self.secret_return_pause(actor, host),
            "door_secret_move4" => self.secret_return(actor, host),
            "door_secret_move3" => self.secret_opened(actor, host),
            "door_secret_move2" => self.secret_second(actor, host),
            "door_secret_move1" => self.secret_pause(actor, host),
            "trigger_elevator_init" => self.elevator_init(actor, host),
            "func_object_release" => self.object_release(actor, host),
            _ => return false,
        }
        true
    }

    /// Dispatch a use callback by name (`callbacks.use`).
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        match name {
            "plat_use" => self.plat_use(actor, host),
            "door_secret_use" => self.secret_use(actor, host),
            "trigger_elevator_use" => self.elevator_use(actor, other, host),
            "func_conveyor_use" => self.conveyor_use(actor, host),
            "func_killbox_use" => self.killbox_use(actor, host),
            "func_object_use" => self.object_use(actor, host),
            _ => return false,
        }
        true
    }

    /// Dispatch a touch callback by name (`callbacks.touch`).
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        platform_actor: Option<SavedActorId>,
        plane_normal_z: Option<f64>,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        match name {
            "Touch_Plat_Center" => self.plat_touch(actor, other, platform_actor, host),
            "door_secret_touch" => self.secret_touch(actor, other, host),
            "func_object_touch" => self.object_touch_plane(actor, other, plane_normal_z, host),
            _ => return false,
        }
        true
    }

    /// Dispatch a die callback by name (`callbacks.die`).
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        match name {
            "door_secret_die" => self.secret_die(actor, host),
            _ => return false,
        }
        true
    }

    /// Dispatch a blocked callback by name (`callbacks.blocked`).
    pub fn dispatch_blocked(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MoverLiveHost,
    ) -> bool {
        match name {
            "plat_blocked" => self.plat_blocked(actor, other, host),
            "door_secret_blocked" => self.secret_blocked(actor, other, host),
            _ => return false,
        }
        true
    }

    // -- checkpoint capture/restore ----------------------------------------

    /// Capture (`Q2BaseMoversCheckpoint::capture`).
    pub fn capture(&self, linear: Q2LinearMotionCheckpoint) -> BaseMoversCheckpoint {
        let mut platforms: Vec<SavedPlat> = self
            .platforms
            .iter()
            .map(|(key, live)| SavedPlat {
                actor: mover_actor(*key),
                state: live.state.clone(),
            })
            .collect();
        platforms.sort_by_key(|p| (p.actor.slot, p.actor.generation));
        let mut secrets: Vec<SavedSecret> = self
            .secrets
            .iter()
            .map(|(key, live)| SavedSecret {
                actor: mover_actor(*key),
                state: live.state.clone(),
            })
            .collect();
        secrets.sort_by_key(|s| (s.actor.slot, s.actor.generation));
        BaseMoversCheckpoint {
            platforms,
            secrets,
            linear,
        }
    }

    /// Restore (`Q2BaseMoversCheckpoint::restore`).
    /// Resets the `WeakMap` leg (platforms/secrets) after host validation.
    /// TS keeps entity fields (`speed`/`damage`/`targetname`/`target`/`wait`)
    /// on the entity across restore, so existing `PlatLive`/`SecretLive`
    /// runtime fields are preserved and only `state` is replaced. Fresh
    /// actors (no prior live entry) synthesize spawn defaults; the
    /// checkpoint carries only `state`, so authored rates cannot be
    /// recovered there (TS re-reads them from the live entity).
    /// `resolve_actor` must confirm every saved actor is still live
    /// (TS `restoreQ2Actor`); `resolve_done` must confirm every linear
    /// `done` name resolves in `sourceCallbacks.think`.
    pub fn restore(
        &mut self,
        checkpoint: &BaseMoversCheckpoint,
        resolve_actor: &impl Fn(&SavedActorId) -> bool,
        resolve_done: &impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        for saved in &checkpoint.platforms {
            if !resolve_actor(&saved.actor) {
                return Err("Missing saved Q2 base mover".to_string());
            }
        }
        for saved in &checkpoint.secrets {
            if !resolve_actor(&saved.actor) {
                return Err("Missing saved Q2 base mover".to_string());
            }
        }
        // Linear checkpoint validation mirrors `q2_motion::restore_linear_motion`.
        crate::q2_motion::restore_linear_motion(
            &checkpoint.linear,
            &|a| {
                resolve_actor(&SavedActorId {
                    slot: a.slot,
                    generation: a.generation,
                })
            },
            resolve_done,
        )?;
        let old_platforms = std::mem::take(&mut self.platforms);
        let old_secrets = std::mem::take(&mut self.secrets);
        for saved in &checkpoint.platforms {
            let key = mover_key(saved.actor);
            let live = match old_platforms.get(&key) {
                Some(old) => PlatLive {
                    state: saved.state.clone(),
                    speed: old.speed,
                    accel: old.accel,
                    decel: old.decel,
                    damage: old.damage,
                    spawnflags: old.spawnflags,
                    has_targetname: old.has_targetname,
                    think_active: old.think_active,
                },
                None => PlatLive {
                    state: saved.state.clone(),
                    speed: PLAT_SPEED_BASE,
                    accel: PLAT_ACCEL_BASE,
                    decel: PLAT_DECEL_BASE,
                    damage: PLAT_DAMAGE_DEFAULT,
                    spawnflags: 0,
                    has_targetname: true,
                    think_active: false,
                },
            };
            self.platforms.insert(key, live);
        }
        for saved in &checkpoint.secrets {
            let key = mover_key(saved.actor);
            let live = match old_secrets.get(&key) {
                Some(old) => SecretLive {
                    state: saved.state.clone(),
                    damage: old.damage,
                    wait: old.wait,
                    speed: old.speed,
                    accel: old.accel,
                    decel: old.decel,
                    target: old.target.clone(),
                    targetname: old.targetname.clone(),
                    message: old.message.clone(),
                },
                None => SecretLive {
                    state: saved.state.clone(),
                    damage: SECRET_DAMAGE_DEFAULT,
                    wait: SECRET_WAIT_DEFAULT,
                    speed: SECRET_SPEED,
                    accel: SECRET_ACCEL,
                    decel: SECRET_DECEL,
                    target: String::new(),
                    targetname: String::new(),
                    message: String::new(),
                },
            };
            self.secrets.insert(key, live);
        }
        self.linear = checkpoint.linear.clone();
        Ok(())
    }

    /// Host-aware restore (`Q2BaseMoversCheckpoint::restore` with live
    /// entity re-read).
    /// Like [`Self::restore`], but fresh actors (no prior live entry)
    /// re-read rates/damage/wait from host entity fields
    /// (`entity.speed`/`accel`/`decel`/`damage`/`wait` in TS) instead of
    /// synthesizing spawn defaults. Zero host values fall back to the
    /// TS defaults (`||` semantics), matching `spawnPlatform`/
    /// `spawnSecret` when the host never pushed authored rates.
    /// `resolve_actor` must confirm every saved actor is still live;
    /// `resolve_done` must confirm every linear `done` name resolves.
    pub fn restore_with_host(
        &mut self,
        checkpoint: &BaseMoversCheckpoint,
        host: &dyn MoverLiveHost,
        resolve_actor: &impl Fn(&SavedActorId) -> bool,
        resolve_done: &impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        for saved in &checkpoint.platforms {
            if !resolve_actor(&saved.actor) {
                return Err("Missing saved Q2 base mover".to_string());
            }
        }
        for saved in &checkpoint.secrets {
            if !resolve_actor(&saved.actor) {
                return Err("Missing saved Q2 base mover".to_string());
            }
        }
        crate::q2_motion::restore_linear_motion(
            &checkpoint.linear,
            &|a| {
                resolve_actor(&SavedActorId {
                    slot: a.slot,
                    generation: a.generation,
                })
            },
            resolve_done,
        )?;
        let old_platforms = std::mem::take(&mut self.platforms);
        let old_secrets = std::mem::take(&mut self.secrets);
        for saved in &checkpoint.platforms {
            let key = mover_key(saved.actor);
            let live = match old_platforms.get(&key) {
                Some(old) => PlatLive {
                    state: saved.state.clone(),
                    speed: old.speed,
                    accel: old.accel,
                    decel: old.decel,
                    damage: old.damage,
                    spawnflags: old.spawnflags,
                    has_targetname: old.has_targetname,
                    think_active: old.think_active,
                },
                None => {
                    let raw_speed = host.speed_of(saved.actor);
                    let raw_accel = host.accel_of(saved.actor);
                    let raw_decel = host.decel_of(saved.actor);
                    let raw_damage = host.damage_field(saved.actor);
                    PlatLive {
                        state: saved.state.clone(),
                        speed: if raw_speed != 0.0 {
                            raw_speed
                        } else {
                            PLAT_SPEED_BASE
                        },
                        accel: if raw_accel != 0.0 {
                            raw_accel
                        } else {
                            PLAT_ACCEL_BASE
                        },
                        decel: if raw_decel != 0.0 {
                            raw_decel
                        } else {
                            PLAT_DECEL_BASE
                        },
                        damage: if raw_damage != 0 {
                            raw_damage
                        } else {
                            PLAT_DAMAGE_DEFAULT
                        },
                        spawnflags: 0,
                        has_targetname: true,
                        think_active: false,
                    }
                }
            };
            self.platforms.insert(key, live);
        }
        for saved in &checkpoint.secrets {
            let key = mover_key(saved.actor);
            let live = match old_secrets.get(&key) {
                Some(old) => SecretLive {
                    state: saved.state.clone(),
                    damage: old.damage,
                    wait: old.wait,
                    speed: old.speed,
                    accel: old.accel,
                    decel: old.decel,
                    target: old.target.clone(),
                    targetname: old.targetname.clone(),
                    message: old.message.clone(),
                },
                None => {
                    let raw_damage = host.damage_field(saved.actor);
                    let raw_wait = host.wait_of(saved.actor);
                    let raw_speed = host.speed_of(saved.actor);
                    let raw_accel = host.accel_of(saved.actor);
                    let raw_decel = host.decel_of(saved.actor);
                    SecretLive {
                        state: saved.state.clone(),
                        damage: if raw_damage != 0 {
                            raw_damage
                        } else {
                            SECRET_DAMAGE_DEFAULT
                        },
                        wait: if raw_wait != 0.0 && !raw_wait.is_nan() {
                            raw_wait
                        } else {
                            SECRET_WAIT_DEFAULT
                        },
                        speed: if raw_speed != 0.0 {
                            raw_speed
                        } else {
                            SECRET_SPEED
                        },
                        accel: if raw_accel != 0.0 {
                            raw_accel
                        } else {
                            SECRET_ACCEL
                        },
                        decel: if raw_decel != 0.0 {
                            raw_decel
                        } else {
                            SECRET_DECEL
                        },
                        target: String::new(),
                        targetname: String::new(),
                        message: String::new(),
                    }
                }
            };
            self.secrets.insert(key, live);
        }
        self.linear = checkpoint.linear.clone();
        Ok(())
    }
}
