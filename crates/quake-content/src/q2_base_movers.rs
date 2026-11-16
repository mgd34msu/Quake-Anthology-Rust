// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base movers geometry and state kernels. Port of the pure core of
//! `src/content/q2/base/entities/movers.ts` (g_func.c platforms, secret
//! doors and supporting brush entities). Think/use/touch host wiring stays
//! host-owned; spawn geometry and state transitions are exact.
//!
//! Related kernels: `q2_movers` / `q2_foundation_movers` (doors, trains,
//! `q2_motion` linear acceleration), `q2_base_entity_hooks` (classname
//! routing), `q2_runtime` (live `Q2Entity` table).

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
pub fn plat_lip(lip_field: f64) -> f64 {
    if lip_field != 0.0 {
        lip_field
    } else {
        PLAT_LIP_DEFAULT
    }
}

/// Height: authored `height` field wins, otherwise `z-size - lip`.
pub fn plat_height(
    height_field: f64,
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    lip_field: f64,
) -> f64 {
    if height_field != 0.0 {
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
    (
        [min_x, min_y, min_z],
        [max_x, max_y, max_z],
    )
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
pub fn secret_stops(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    spawnflags: i32,
) -> ([f64; 3], [f64; 3]) {
    let (width, length) = secret_width_length(
        bounds_min,
        bounds_max,
        forward,
        right,
        up,
        spawnflags,
    );
    let axis = if secret_axis_is_up(spawnflags) {
        up
    } else {
        right
    };
    let factor = if secret_axis_is_up(spawnflags) {
        -width
    } else {
        let flag2 = (spawnflags & 2) != 0;
        (if flag2 { 0.0 } else { 1.0 }) * width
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
        [vectors.up.x as f64, vectors.up.y as f64, vectors.up.z as f64],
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
    if wait != 0.0 {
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
pub fn secret_combat(
    shootable: bool,
    max_health: f64,
) -> Option<f64> {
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
        origin,
        bounds_min,
        bounds_max,
        forward,
        right,
        up,
        spawnflags,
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
    current[0] == state.home[0]
        && current[1] == state.home[1]
        && current[2] == state.home[2]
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

pub fn crush_outcome(
    is_player: bool,
    is_monster: bool,
    can_take_damage: bool,
) -> CrushOutcome {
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

// ---------------------------------------------------------------------------
// Conveyor
// ---------------------------------------------------------------------------

/// Conveyor spawn: speed defaults 100; unless flag 1, `count = speed; speed = 0`.
pub fn conveyor_spawn(speed_field: f64, spawnflags: i32) -> (f64, f64) {
    let mut speed = if speed_field != 0.0 {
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
pub fn conveyor_toggle(
    spawnflags: i32,
    speed: f64,
    count: f64,
) -> (f64, f64, i32) {
    let mut spawnflags = spawnflags;
    let mut speed = speed;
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
pub fn object_shrunk_bounds(
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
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
    format!("trigger_elevator used with invalid pathtarget {}", pathtarget)
}

// ---------------------------------------------------------------------------
// Capture / restore shape (matches the TS checkpoint contract)
// ---------------------------------------------------------------------------

/// Saved plat entry (`Q2BaseMoversCheckpoint["platforms"]`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlat {
    pub actor: u32,
    pub state: PlatState,
}

/// Saved secret entry (`Q2BaseMoversCheckpoint["secrets"]`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSecret {
    pub actor: u32,
    pub state: SecretState,
}

/// Base-mover checkpoint container. The linear-motion checkpoint is the
/// `Q2LinearMotionCheckpoint` from `q2_motion`; captured here as a count.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BaseMoversCheckpoint {
    pub platforms: Vec<SavedPlat>,
    pub secrets: Vec<SavedSecret>,
    pub linear_entries: Vec<(u32, [f64; 3])>,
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
