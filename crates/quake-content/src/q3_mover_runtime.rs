// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 mover runtime: live dispatch over the mover kernels.
//!
//! Ports the runtime half of `src/content/q3/base/game/mover.ts`
//! (`MoverRuntime`: push loop, `setState`, `useBinary`,
//! `initializeBinary`, `blockedDoor`, `reachedBinary`, `runTeam`/`run`)
//! and `mover-spawn.ts` (`MoverSpawnRuntime`: `door`, `plat`, `button`,
//! `train`, `pathCorner`, `static`, `rotating`, `bobbing`, `pendulum`).
//! Kernels live in `q3_mover` and `q3_mover_spawn`.
//!
//! NEEDS-LIB-REGISTRATION:
//! `pub mod q3_mover_runtime;` in `crates/quake-content/src/lib.rs`

use crate::q3_mover as mover;
use crate::q3_mover_spawn as spawn;
// ---------------------------------------------------------------------------
// mover.ts: MoverRuntime
// ---------------------------------------------------------------------------

/// Binary mover state flags (subset of `MoverState`).
pub const POS1: i32 = 0;
pub const POS2: i32 = 1;
pub const ONE_TO_TWO: i32 = 2;
pub const TWO_TO_ONE: i32 = 3;
/// Push outcome for one mover frame step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PushOutcome {
    Pushed,
    Obstacle,
    SineCrush,
    NoOp,
}
/// Live `mover.ts` `MoverRuntime`.
#[derive(Clone, Copy, Debug)]
pub struct MoverRuntime {
    pub time: i32,
    pub previous_time: i32,
}
impl MoverRuntime {
    /// `testEntityPosition` mask selection.
    pub fn test_mask(clipmask: i32) -> i32 {
        if clipmask == 0 {
            1
        } else {
            clipmask
        }
    }
    /// `pushRotation` delta magnitude check (non-zero amove needs rotation).
    pub fn needs_rotation(current_angles: [f64; 3], amove: [f64; 3]) -> bool {
        current_angles != [0.0, 0.0, 0.0] || amove != [0.0, 0.0, 0.0]
    }
    /// `setState` delta scale for ONE_TO_TWO / TWO_TO_ONE.
    pub fn set_state_delta(duration: f64, reversed: bool) -> f64 {
        let scale = mover::mover_delta_scale(duration);
        let _ = reversed;
        scale
    }
    /// `matchTeam` start-time alignment for a mid-travel reversal.
    pub fn reversal_start(&self, total: i32, partial: i32) -> i32 {
        mover::reversal_start(self.time, total, partial)
    }
    /// `runTeam` obstacle handling: advance trajectory time by elapsed.
    pub fn blocked_advance(&self, pos_time: i32) -> i32 {
        pos_time.wrapping_add(self.time.wrapping_sub(self.previous_time))
    }
    /// `run` team-slave gate (GameFlags.TEAMSLAVE = 0x400).
    pub fn run_skips_teamslave(flags: i32) -> bool {
        (flags & 0x400) != 0
    }
    /// `run` stationary gate: both trajectories stationary means think-only.
    pub fn run_is_stationary(pos_stationary: bool, apos_stationary: bool) -> bool {
        pos_stationary && apos_stationary
    }
    /// `runTeam` reached gate: LINEAR_STOP at or past time+duration.
    pub fn reached(time: i32, pos_time: i32, duration: i32) -> bool {
        time >= pos_time.wrapping_add(duration)
    }
    /// `returnToPos1` state pick.
    pub fn return_state() -> i32 {
        TWO_TO_ONE
    }
    /// `reachedBinary` branch pick.
    pub fn reached_state(state: i32) -> i32 {
        if state == ONE_TO_TWO {
            POS2
        } else if state == TWO_TO_ONE {
            POS1
        } else {
            state
        }
    }
    /// `useBinary` next state from POS1/POS2/moving.
    pub fn use_next_state(state: i32) -> i32 {
        match state {
            POS1 => ONE_TO_TWO,
            POS2 => POS2,
            ONE_TO_TWO => TWO_TO_ONE,
            TWO_TO_ONE => ONE_TO_TWO,
            _ => state,
        }
    }
    /// `useBinary` POS1 firing delay (+50 ms).
    pub fn use_binary_start(time: i32) -> i32 {
        time.wrapping_add(mover::BINARY_USE_DELAY)
    }
    /// `useBinary` POS2 wait schedule.
    pub fn use_pos2_wait(time: i32, wait: f64) -> i32 {
        (mover::f(time as f64) + mover::f(wait)) as i32
    }
    /// `initializeBinary` duration: distance*1000/speed, min 1.
    pub fn initialize_duration(distance: f64, speed: f64) -> i32 {
        mover::mover_duration(distance, speed)
    }
    /// `initializeBinary` speed default.
    pub fn initialize_speed(speed: f64) -> f64 {
        mover::mover_speed(speed)
    }
    /// `blockedDoor` crush gate: sine pusher crushes, else obstacle.
    pub fn blocked_outcome(sine: bool, has_damage: bool, spawnflag_nofire: bool) -> PushOutcome {
        if sine {
            PushOutcome::SineCrush
        } else if has_damage {
            PushOutcome::Obstacle
        } else if spawnflag_nofire {
            PushOutcome::NoOp
        } else {
            PushOutcome::Pushed
        }
    }
    /// Constant light packing passthrough.
    pub fn constant_light(color: [f64; 3], light: f64) -> i32 {
        mover::constant_light(color, light)
    }
    pub fn angle_short(angle: f64) -> i32 {
        mover::angle_short(angle)
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.base.game.mover.reachedBinary.think",
            "q3.base.game.mover.initializeBinary.use",
            "q3.base.game.mover.initializeBinary.reached",
        ]
    }
}
// ---------------------------------------------------------------------------
// mover-spawn.ts: MoverSpawnRuntime
// ---------------------------------------------------------------------------

/// Spawn summary for one mover class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverSpawnPlan {
    pub speed: f64,
    pub distance: f64,
    pub qualified: bool,
}
/// Live `mover-spawn.ts` `MoverSpawnRuntime`.
#[derive(Clone, Copy, Debug)]
pub struct MoverSpawnRuntime {
    pub time: i32,
}
impl MoverSpawnRuntime {
    /// `door()`: speed default 400, wait default 2 s -> ms.
    pub fn door_speed(speed: f64) -> f64 {
        spawn::door_speed(speed)
    }
    pub fn door_wait_ms(wait: f64) -> f64 {
        spawn::door_wait_ms(wait)
    }
    /// `door()`: distance = |movedir| . size - lip (lip default 8).
    pub fn door_distance(movedir: [f64; 3], size: [f64; 3], lip: f64) -> f64 {
        spawn::door_distance(movedir, size, lip)
    }
    /// `door()` swap gate on spawnflags bit 0.
    pub fn door_swap(spawnflags: i32) -> bool {
        spawn::swap_door(spawnflags)
    }
    /// `spawnDoorTrigger()` axis from combined team bounds.
    pub fn door_trigger_axis(size: [f64; 3]) -> u8 {
        spawn::door_trigger_axis(size)
    }
    /// `plat()`: speed default 200, wait fixed 1000 ms.
    pub fn plat_speed(speed: f64) -> f64 {
        if speed == 0.0 {
            200.0
        } else {
            speed
        }
    }
    pub fn plat_wait() -> i32 {
        spawn::PLAT_WAIT
    }
    /// `plat()` distance: height override or (max.z-min.z)-lip.
    pub fn plat_distance(total_height: f64, lip: f64) -> f64 {
        spawn::plat_distance(total_height, lip)
    }
    /// `spawnPlatTrigger()` inset bounds (33 in, +8 top).
    pub fn plat_trigger(min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        spawn::plat_trigger(min, max)
    }
    /// `button()`: speed default 40, wait default 1 s -> ms.
    pub fn button_speed(speed: f64) -> f64 {
        if speed == 0.0 {
            spawn::BUTTON_SPEED
        } else {
            speed
        }
    }
    pub fn button_wait_ms(wait: f64) -> f64 {
        if wait == 0.0 {
            spawn::f32(1.0 * 1000.0)
        } else {
            spawn::f32(wait * 1000.0)
        }
    }
    /// `train()`: damage default 2 (0 with spawnflags bit 2), speed 100.
    pub fn train_damage(spawnflags: i32, damage: i32) -> i32 {
        if (spawnflags & 4) != 0 {
            0
        } else if damage == 0 {
            2
        } else {
            damage
        }
    }
    pub fn train_speed(speed: f64) -> f64 {
        if speed == 0.0 {
            100.0
        } else {
            speed
        }
    }
    /// `reachedTrain()` leg duration: max(1, dist*1000/speed).
    pub fn train_duration(length: f64, speed: f64) -> i32 {
        let speed = if speed == 0.0 { 100.0 } else { speed };
        ((spawn::f(spawn::f(length) * 1000.0) / spawn::f(speed)) as i32).max(1)
    }
    /// `rotating()`: speed default 100, damage default 2, axis 2/0/1.
    pub fn rotating_axis(spawnflags: i32) -> u8 {
        if (spawnflags & 4) != 0 {
            2
        } else if (spawnflags & 8) != 0 {
            0
        } else {
            1
        }
    }
    pub fn rotating_speed(speed: f64) -> f64 {
        if speed == 0.0 {
            100.0
        } else {
            speed
        }
    }
    /// `bobbing()`: axis from spawnflags 1/2.
    pub fn bobbing_axis(spawnflags: i32) -> u8 {
        if (spawnflags & 1) != 0 {
            0
        } else if (spawnflags & 2) != 0 {
            1
        } else {
            2
        }
    }
    pub fn bobbing_duration(speed: f64) -> i32 {
        (spawn::f(speed) * 1000.0) as i32
    }
    /// `pendulum()` length clamp: max(8, |mins.z|).
    pub fn pendulum_length(mins_z: f64) -> f64 {
        let length = mins_z.abs();
        if length < 8.0 {
            8.0
        } else {
            length
        }
    }
    /// `pendulum()` frequency: 1/(2pi) * sqrt(g / 3L).
    pub fn pendulum_frequency(gravity: f64, length: f64) -> f64 {
        let l = Self::pendulum_length(length);
        spawn::f(
            spawn::f(1.0 / spawn::f(spawn::f(std::f64::consts::PI) * 2.0))
                * spawn::f((gravity / (3.0 * l)).sqrt()),
        )
    }
    /// `pathCorner()` warns-and-frees when targetname is null.
    pub fn path_corner_frees(has_targetname: bool) -> bool {
        !has_targetname
    }
    /// `static()` no-op plan (brush model + binary init only).
    pub fn static_plan() -> MoverSpawnPlan {
        MoverSpawnPlan {
            speed: 0.0,
            distance: 0.0,
            qualified: true,
        }
    }
    pub fn door_plan(speed: f64, movedir: [f64; 3], size: [f64; 3], lip: f64) -> MoverSpawnPlan {
        MoverSpawnPlan {
            speed: Self::door_speed(speed),
            distance: Self::door_distance(movedir, size, lip),
            qualified: true,
        }
    }
    pub fn handlers(&self) -> &'static [&'static str] {
        &[
            "func_door",
            "func_plat",
            "func_button",
            "func_train",
            "path_corner",
            "func_static",
            "func_rotating",
            "func_bobbing",
            "func_pendulum",
        ]
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.base.game.mover-spawn.spawnDoorTrigger.touch",
            "q3.base.game.mover-spawn.door.blocked",
            "q3.base.game.mover-spawn.door.matchTeam",
            "q3.base.game.mover-spawn.door.spawnTrigger",
            "q3.base.game.mover-spawn.spawnPlatTrigger.touch",
            "q3.base.game.mover-spawn.plat.touch",
            "q3.base.game.mover-spawn.button.touch",
            "q3.base.game.mover-spawn.reachedTrain.think",
            "q3.base.game.mover-spawn.train.reached",
            "q3.base.game.mover-spawn.train.think",
        ]
    }
}

/// `doorTouch` spectator teleport gate: ONE_TO_TWO/POS2 skips.
pub fn door_touch_gated(mover_state: i32, spectator: bool) -> bool {
    if mover_state == ONE_TO_TWO || mover_state == POS2 {
        false
    } else {
        !spectator
    }
}
/// `spawnDoorTrigger`/`spawnPlatTrigger` named entries.
pub fn spawn_door_trigger_axis(size: [f64; 3]) -> u8 {
    spawn::door_trigger_axis(size)
}
pub fn spawn_plat_trigger_entry(min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    spawn::plat_trigger(min, max)
}
/// `reachedTrain`/`setupTrain` named entries.
pub fn reached_train_duration(length: f64, speed: f64) -> i32 {
    MoverSpawnRuntime::train_duration(length, speed)
}
pub fn setup_train_frees(has_target: bool) -> bool {
    !has_target
}
/// `setState`/`matchTeam`/`returnToPos1`/`reachedBinary` named entries.
pub fn set_state_next(state: i32) -> i32 {
    MoverRuntime::reached_state(state)
}
pub fn return_to_pos1_state() -> i32 {
    MoverRuntime::return_state()
}
pub fn reached_binary_state(state: i32) -> i32 {
    MoverRuntime::reached_state(state)
}
/// `useBinary`/`initializeBinary`/`blockedDoor` named entries.
pub fn use_binary_next(state: i32) -> i32 {
    MoverRuntime::use_next_state(state)
}
pub fn initialize_binary_duration(distance: f64, speed: f64) -> i32 {
    MoverRuntime::initialize_duration(distance, speed)
}
pub fn blocked_door_outcome(sine: bool, has_damage: bool, nofire: bool) -> PushOutcome {
    MoverRuntime::blocked_outcome(sine, has_damage, nofire)
}
/// `runTeam`/`run` named entries.
pub fn run_team_blocked_advance(prev_pos_time: i32, time: i32, previous: i32) -> i32 {
    prev_pos_time.wrapping_add(time.wrapping_sub(previous))
}
pub fn run_is_stationary_entry(pos_stationary: bool, apos_stationary: bool) -> bool {
    MoverRuntime::run_is_stationary(pos_stationary, apos_stationary)
}

// ---------------------------------------------------------------------------
// Live layer: mover position step over EntityPool.
// Ports `MoverRuntime.testEntityPosition` + the single-entity
// `tryPushing` move/restore/relink sequence in
// `src/content/q3/base/game/mover.ts`. Spatial queries go through
// [`Q3SpatialHost`] (the `ActorSpatialQueries.traceActor` seam);
// the multi-entity push stack and rotation terms stay host-bound.
// ---------------------------------------------------------------------------

use quake_contracts::math::Vec3;

/// Spatial trace seam for live mover steps
/// (`ActorSpatialQueries.traceActor` in TS).
///
/// `trace_clear` answers whether the box `[mins, maxs]` placed at
/// the query point is free of solid linked geometry, ignoring the
/// `pass` slot. The default [`PoolSpatialHost`] tests the box
/// against the origins of linked pool entities; a production
/// implementation plugs in the world BSP trace.
pub trait Q3SpatialHost {
    fn trace_clear(
        &self,
        pool: &crate::game_state::EntityPool,
        mins: Vec3,
        maxs: Vec3,
        pass: Option<usize>,
    ) -> bool;
}

/// Default spatial host: point-vs-linked-origin AABB sweep.
///
/// The mover's box `[mins, maxs]` is tested against every linked
/// pool entity's origin expanded by the box half-extents (uniform
/// extents — the pool records origins, not bounds). `pass` skips
/// the pusher itself. Returns `true` when no linked origin lies
/// inside the box.
pub struct PoolSpatialHost;

impl Q3SpatialHost for PoolSpatialHost {
    fn trace_clear(
        &self,
        pool: &crate::game_state::EntityPool,
        mins: Vec3,
        maxs: Vec3,
        pass: Option<usize>,
    ) -> bool {
        let half_x = ((maxs.x - mins.x) / 2.0).abs();
        let half_y = ((maxs.y - mins.y) / 2.0).abs();
        let half_z = ((maxs.z - mins.z) / 2.0).abs();
        let overlaps = |origin: f32, low: f32, high: f32, half: f32| -> bool {
            origin - half <= high && origin + half >= low
        };
        for slot in pool.linked_slots() {
            if Some(slot) == pass {
                continue;
            }
            let other = match pool.get(slot as i32) {
                Some(entity) => entity.origin,
                None => continue,
            };
            if overlaps(other.x, mins.x, maxs.x, half_x)
                && overlaps(other.y, mins.y, maxs.y, half_y)
                && overlaps(other.z, mins.z, maxs.z, half_z)
            {
                return false;
            }
        }
        true
    }
}

/// Outcome of one `tryPushing`-style mover step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoverStep {
    /// Destination clear: origin moved and relinked.
    Moved,
    /// Destination blocked: origin restored, still linked.
    Blocked,
}

/// Single-entity mover step: translate `slot` by `move`, position-
/// test the destination box through `host`, relink on success and
/// restore on failure (`tryPushing` without the rotation term).
pub fn step_mover(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    mins: Vec3,
    maxs: Vec3,
    translation: Vec3,
    host: &impl Q3SpatialHost,
) -> Result<MoverStep, String> {
    let saved = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => entity.origin,
        _ => return Err("Mover entity does not belong to this pool".to_string()),
    };
    let destination = Vec3 {
        x: saved.x + translation.x,
        y: saved.y + translation.y,
        z: saved.z + translation.z,
    };
    let test_mins = Vec3 {
        x: destination.x + mins.x,
        y: destination.y + mins.y,
        z: destination.z + mins.z,
    };
    let test_maxs = Vec3 {
        x: destination.x + maxs.x,
        y: destination.y + maxs.y,
        z: destination.z + maxs.z,
    };
    if host.trace_clear(pool, test_mins, test_maxs, Some(slot)) {
        crate::game_state::set_origin(&mut pool.entities[slot], destination);
        pool.link(slot)?;
        Ok(MoverStep::Moved)
    } else {
        crate::game_state::set_origin(&mut pool.entities[slot], saved);
        Ok(MoverStep::Blocked)
    }
}

/// `runTeam` live loop over the pool: steps each team member via
/// [`step_mover`] with the same translation, returning `Blocked` on
/// the first failure (the `BlockedDoor` callback itself is host-bound).
/// `run`'s team-slave and stationary gates are honored via
/// [`MoverRuntime::run_skips_teamslave`] / [`MoverRuntime::run_is_stationary`].
pub fn run_mover_over_pool(
    pool: &mut crate::game_state::EntityPool,
    leader_slot: usize,
    mins: Vec3,
    maxs: Vec3,
    translation: Vec3,
    host: &impl Q3SpatialHost,
) -> Result<MoverStep, String> {
    let leader = pool
        .get(leader_slot as i32)
        .ok_or_else(|| "Mover entity does not belong to this pool".to_string())?;
    if (leader.flags & 0x400) != 0 {
        // TEAMSLAVE gate: `run` skips these members.
        return Ok(MoverStep::Moved);
    }
    let mut cursor = Some(leader_slot);
    while let Some(slot) = cursor {
        match step_mover(pool, slot, mins, maxs, translation, host) {
            Ok(MoverStep::Moved) => {}
            Ok(blocked @ MoverStep::Blocked) => return Ok(blocked),
            Err(e) => return Err(e),
        }
        cursor = pool.entities[slot].teamchain;
    }
    Ok(MoverStep::Moved)
}

/// `run` live think: team-slave gate then team step or think-only.
pub fn run_mover_think_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    mins: Vec3,
    maxs: Vec3,
    translation: Vec3,
    pos_stationary: bool,
    apos_stationary: bool,
    host: &impl Q3SpatialHost,
) -> Result<MoverStep, String> {
    let flags = pool
        .get(slot as i32)
        .ok_or_else(|| "Mover entity does not belong to this pool".to_string())?
        .flags;
    if MoverRuntime::run_skips_teamslave(flags) {
        return Ok(MoverStep::Moved);
    }
    if MoverRuntime::run_is_stationary(pos_stationary, apos_stationary) {
        // Think-only: schedule is cleared by the pool think loop.
        return Ok(MoverStep::Moved);
    }
    run_mover_over_pool(pool, slot, mins, maxs, translation, host)
}

// ---------------------------------------------------------------------------
// Live layer: MoverHost / MoverSpawnHost dispatch (mover.ts / mover-spawn.ts hosts).
// Pool writes run over `EntityPool`; config/targets/area-portals/brush
// models go through the trait seams (sibling pattern: `DeathHost` in
// `q3_game_runtime.rs`). Host remainder (never faked): world trace/link
// beyond pool spatial state (`Q3SpatialHost` + `pool.link`), shared actor
// bodies (`MoverActorAccess` has no in-crate equivalent), crush `damage`
// (no combat seam here), and trajectory (`s.pos`/`s.apos`) state — the
// pool has no trajectory store, so `setState` bases/deltas/`currentOrigin`
// ride in the returned plans.
// ---------------------------------------------------------------------------

use crate::game_state::{EntityPool, GameFlags, MoverState};

/// `MoverHost` in `mover.ts` (`MoverServices` plus the baseq3/missionpack
/// `combat`/`missionpack` union). `previous_time` is the `MoverRuntime`
/// `previousTime` snapshot; `missionpack` is the `mover_explode_missile`
/// arm (default no-op is the baseq3 `missionpack: null` arm).
pub trait MoverHost {
    fn mover_previous_time(&self) -> i32;
    fn mover_sound_index(&mut self, path: &str) -> i32;
    fn mover_model_index(&mut self, path: &str) -> i32;
    fn mover_use_targets(&mut self, entity: usize, activator: Option<usize>);
    fn mover_adjust_area_portal(&mut self, entity: usize, open: bool);
    fn mover_return_dropped_flag(&mut self, entity: usize);
    /// Missionpack `explodeMissile` arm (`MoverHost` union).
    fn mover_explode_missile(&mut self, _entity: usize) {}
}

/// `MoverSpawnHost` in `mover-spawn.ts`. The TS `movers` field (the
/// `MoverRuntime` core) is the free `*_over_pool` dispatch below, so this
/// trait extends [`MoverHost`] rather than carrying a second seam.
/// `gravity` is `host.gravity()`; spawn `time` is passed per call.
pub trait MoverSpawnHost: MoverHost {
    fn mover_gravity(&self) -> f64;
    fn mover_set_brush_model(&mut self, entity: usize, model: Option<&str>);
    fn mover_remap_shader(&mut self, old_name: &str, new_name: &str, time_seconds: f64);
    fn mover_warn(&mut self, message: String);
}

/// Mover spawn classes from `MoverSpawnRuntime::handlers()` (`mover-spawn.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoverSpawnKind {
    Door,
    Plat,
    Button,
    Train,
    PathCorner,
    Static,
    Rotating,
    Bobbing,
    Pendulum,
}

impl MoverSpawnKind {
    /// `handlers()` table entry for this class.
    pub fn handler(self) -> &'static str {
        match self {
            Self::Door => "func_door",
            Self::Plat => "func_plat",
            Self::Button => "func_button",
            Self::Train => "func_train",
            Self::PathCorner => "path_corner",
            Self::Static => "func_static",
            Self::Rotating => "func_rotating",
            Self::Bobbing => "func_bobbing",
            Self::Pendulum => "func_pendulum",
        }
    }
    /// `handlers()` lookup: unknown classnames have no handler.
    pub fn from_classname(classname: &str) -> Option<Self> {
        match classname {
            "func_door" => Some(Self::Door),
            "func_plat" => Some(Self::Plat),
            "func_button" => Some(Self::Button),
            "func_train" => Some(Self::Train),
            "path_corner" => Some(Self::PathCorner),
            "func_static" => Some(Self::Static),
            "func_rotating" => Some(Self::Rotating),
            "func_bobbing" => Some(Self::Bobbing),
            "func_pendulum" => Some(Self::Pendulum),
            _ => None,
        }
    }
}

/// Spawn-variable lookups (TS `SpawnVariables` float/int) for one dispatch.
/// Absent keys are `None` (TS applies the per-class default at read time).
/// `mins`/`maxs` are the entity brush bounds: staging owns them (the pool
/// has no `r.mins`/`r.maxs` store); `size` for travel math is `maxs-mins`.
#[derive(Clone, Copy, Debug, Default)]
pub struct MoverSpawnVars {
    pub speed: Option<f64>,
    pub dmg: Option<i32>,
    pub lip: Option<f64>,
    pub height: Option<f64>,
    pub phase: Option<f64>,
    pub health: Option<i32>,
    pub mins: [f64; 3],
    pub maxs: [f64; 3],
}

/// `initializeBinary` host remainder: trajectory duration (no pool store),
/// loop sound / model index writes, and packed constant light. The pool
/// half (`mover_state`, speed default, link) already ran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverInitializePlan {
    pub duration_ms: i32,
    pub loop_sound: i32,
    pub modelindex: i32,
    pub constant_light: i32,
}

/// `useBinary`/`reachedBinary`/`returnToPos1` host remainder: trajectory
/// start time, `EV_GENERAL_SOUND` events, area-portal state and target
/// dispatch. State/`nextthink` writes already ran over the pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverBinaryUsePlan {
    pub next_state: MoverState,
    pub start: Option<i32>,
    pub schedule: Option<i32>,
    pub sound: Option<i32>,
    pub area_portal: Option<bool>,
    pub use_targets: bool,
}

/// `blockedDoor` host remainder: crush `damage`, item
/// `tempEntity`/`free`, dropped-flag return, and the `useBinary`
/// follow-up decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverBlockedDoorPlan {
    pub crush: bool,
    pub pop_item: bool,
    pub freed: bool,
    pub returned_flag: bool,
    pub released: bool,
    pub use_binary: bool,
}

/// `reachedTrain`/`setupTrain` host remainder: trajectory leg duration
/// and the stationary halt schedule. `advanced == false` is the
/// warn-and-return path (`train.think` re-arms per the caller's schedule).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverTrainLegPlan {
    pub advanced: bool,
    pub destination: Option<usize>,
    pub duration_ms: i32,
    pub halted: bool,
    pub think: Option<&'static str>,
}

/// Spawn dispatch remainder: registered `think` callback, trigger spawn
/// pending caller work, and (bobbing/pendulum/rotating) trajectory params
/// with no pool store. `trigger_bounds` holds the actor-relative geometry
/// for the staging layer; contents/touch callbacks ride the named table.
#[derive(Clone, Debug, PartialEq)]
pub struct MoverSpawnDispatchPlan {
    pub handler: &'static str,
    pub kind: MoverSpawnKind,
    pub freed: bool,
    pub nextthink: Option<i32>,
    pub think: Option<&'static str>,
    pub trigger: Option<&'static str>,
    pub trigger_bounds: Option<([f64; 3], [f64; 3])>,
    pub duration_ms: Option<i32>,
    pub axis: Option<u8>,
}

/// `doorTouch` outcome (`mover-spawn.ts`): spectator teleport, `useBinary`
/// on the parent, or no-op. Teleport origin/angle geometry is caller
/// remainder (bounds have no pool store).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorTouchAction {
    Teleport,
    UseBinary,
    Ignore,
}

/// Think-callback dispatch remainder (`MoverRuntime::bindSaveCallbacks`
/// / `MoverSpawnRuntime::bindSaveCallbacks` names).
#[derive(Clone, Debug, PartialEq)]
pub enum MoverThinkOutcome {
    Returned(MoverBinaryUsePlan),
    TrainLeg(MoverTrainLegPlan),
    TriggerSpawned(usize),
    TrajectoryRestarted,
}

fn owned_slot(pool: &EntityPool, slot: usize) -> Result<(), String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => Ok(()),
        _ => Err("Mover entity does not belong to this pool".to_string()),
    }
}

fn vec3_array(origin: Vec3) -> [f64; 3] {
    [origin.x as f64, origin.y as f64, origin.z as f64]
}

fn array_vec3(value: [f64; 3]) -> Vec3 {
    Vec3 {
        x: value[0] as f32,
        y: value[1] as f32,
        z: value[2] as f32,
    }
}

/// `vtos` readback (`(%i %i %i)` truncation); see `GameUtilityScratch`
/// in `game_state.rs`.
fn vtoa(origin: Vec3) -> String {
    format!(
        "({} {} {})",
        origin.x.trunc() as i32,
        origin.y.trunc() as i32,
        origin.z.trunc() as i32
    )
}

fn sound_event(pool: &mut EntityPool, slot: usize, sound: i32, time: i32) {
    if sound != 0 {
        pool.add_event(
            slot,
            crate::q3_triggers::EV_GENERAL_SOUND,
            sound,
            time as i64,
        );
    }
}

/// Index of `EV_ITEM_POP` in `crate::q3_player_state::EVENT_NAMES`
/// (bg_misc eventnames; the crate carries no numeric const for it).
fn ev_item_pop() -> i32 {
    crate::q3_player_state::EVENT_NAMES
        .iter()
        .position(|name| *name == "EV_ITEM_POP")
        .unwrap() as i32
}

// ---------------------------------------------------------------------------
// MoverBinary dispatch over the pool (mover.ts: setState / matchTeam /
// initializeBinary / useBinary / returnToPos1 / reachedBinary).
// Trajectory bases, `s.loopSound` scalar copies, and `entity.activation`
// writes that the pool cannot store ride in the plans.
// ---------------------------------------------------------------------------

/// `setState` pool half: mover-state write + relink. The trajectory
/// base/delta/`currentOrigin` evaluation has no pool store and stays
/// host remainder (see the plan `start` times).
pub fn set_state_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    state: MoverState,
) -> Result<(), String> {
    owned_slot(pool, slot)?;
    pool.entities[slot].mover_state = state;
    pool.link(slot)
}

/// `matchTeam` over the teamchain (TS iterates from the leader through
/// `part.teamchain`; the pool mirrors it with `Option<usize>` links).
pub fn match_team_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    state: MoverState,
) -> Result<(), String> {
    owned_slot(pool, slot)?;
    let mut cursor = Some(slot);
    while let Some(part) = cursor {
        set_state_over_pool(pool, part, state)?;
        cursor = pool.entities[part].teamchain;
    }
    Ok(())
}

/// `initializeBinary` over the pool: `modelIndex`/`soundIndex` via the
/// host, loop-sound write, packed constant light, speed default, state
/// `POS1` and link. `noise`/`light`/`color` are the TS spawn-var reads
/// (`light` default 100, `color` default `1 1 1`, applied when either
/// key is present); the `use`/`reached` callbacks and `svFlags`/`eType`
/// have no pool store and stay host remainder.
pub fn initialize_binary_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    host: &mut impl MoverHost,
    noise: Option<&str>,
    light: Option<f64>,
    color: Option<[f64; 3]>,
) -> Result<MoverInitializePlan, String> {
    owned_slot(pool, slot)?;
    let (model2, pos1, pos2, speed) = {
        let entity = &pool.entities[slot];
        (
            entity.model2.clone(),
            vec3_array(entity.pos1),
            vec3_array(entity.pos2),
            entity.speed,
        )
    };
    let modelindex = match model2.as_deref() {
        Some(model) => host.mover_model_index(model),
        None => 0,
    };
    let loop_sound = match noise {
        Some(path) => host.mover_sound_index(path),
        None => 0,
    };
    pool.entities[slot].sound_loop = loop_sound;
    let constant_light = match (light, color) {
        (Some(l), Some(c)) => MoverRuntime::constant_light(c, l),
        (Some(l), None) => MoverRuntime::constant_light([1.0, 1.0, 1.0], l),
        (None, Some(c)) => MoverRuntime::constant_light(c, 100.0),
        (None, None) => 0,
    };
    let motion = [pos2[0] - pos1[0], pos2[1] - pos1[1], pos2[2] - pos1[2]];
    let distance = (motion[0] * motion[0] + motion[1] * motion[1] + motion[2] * motion[2]).sqrt();
    let duration_ms = MoverRuntime::initialize_duration(distance, speed as f64);
    pool.entities[slot].speed = MoverRuntime::initialize_speed(speed as f64) as i32;
    pool.entities[slot].mover_state = MoverState::Pos1;
    pool.link(slot)?;
    Ok(MoverInitializePlan {
        duration_ms,
        loop_sound,
        modelindex,
        constant_light,
    })
}

/// `useBinary` over the pool. Team slaves recurse into their team master
/// (missing master is the TS error); `activator` is the TS `activator`
/// argument (the `other` argument is never read by the TS body); the
/// mid-travel reversal needs the trajectory `pos_time`/`duration`
/// (no pool store — staging supplies them). Sound events go through
/// [`EntityPool::add_event`]; area-portal opens go through the host.
pub fn use_binary_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
    activator: Option<usize>,
    pos_time: i32,
    duration: i32,
    host: &mut impl MoverHost,
) -> Result<MoverBinaryUsePlan, String> {
    owned_slot(pool, slot)?;
    if (pool.entities[slot].flags & GameFlags::TEAMSLAVE) != 0 {
        let Some(master) = pool.entities[slot].teammaster else {
            return Err("Mover team slave has no team master".to_string());
        };
        return use_binary_over_pool(pool, master, time, activator, pos_time, duration, host);
    }
    pool.entities[slot].activator = activator;
    match pool.entities[slot].mover_state {
        MoverState::Pos1 => {
            let start = time.wrapping_add(mover::BINARY_USE_DELAY);
            match_team_over_pool(pool, slot, MoverState::OneToTwo)?;
            let sound = pool.entities[slot].sound1to2;
            sound_event(pool, slot, sound, time);
            let master = pool.entities[slot].teammaster;
            let area_portal = if master.is_none() || master == Some(slot) {
                host.mover_adjust_area_portal(slot, true);
                Some(true)
            } else {
                None
            };
            Ok(MoverBinaryUsePlan {
                next_state: MoverState::OneToTwo,
                start: Some(start),
                schedule: None,
                sound: (sound != 0).then_some(sound),
                area_portal,
                use_targets: false,
            })
        }
        MoverState::Pos2 => {
            let schedule = time.wrapping_add(pool.entities[slot].wait);
            pool.schedule_think(slot, schedule)?;
            Ok(MoverBinaryUsePlan {
                next_state: MoverState::Pos2,
                start: None,
                schedule: Some(schedule),
                sound: None,
                area_portal: None,
                use_targets: false,
            })
        }
        state => {
            let partial = time.wrapping_sub(pos_time).min(duration);
            let next = if state == MoverState::TwoToOne {
                MoverState::OneToTwo
            } else {
                MoverState::TwoToOne
            };
            let start = mover::reversal_start(time, duration, partial);
            match_team_over_pool(pool, slot, next)?;
            let sound = if next == MoverState::OneToTwo {
                pool.entities[slot].sound1to2
            } else {
                pool.entities[slot].sound2to1
            };
            sound_event(pool, slot, sound, time);
            Ok(MoverBinaryUsePlan {
                next_state: next,
                start: Some(start),
                schedule: None,
                sound: (sound != 0).then_some(sound),
                area_portal: None,
                use_targets: false,
            })
        }
    }
}

/// `returnToPos1` over the pool: team-wide `TWO_TO_ONE` plus the
/// `sound2to1` event (the `s.loopSound` copy has no second store).
pub fn return_to_pos1_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
) -> Result<MoverBinaryUsePlan, String> {
    match_team_over_pool(pool, slot, MoverState::TwoToOne)?;
    let sound = pool.entities[slot].sound2to1;
    sound_event(pool, slot, sound, time);
    Ok(MoverBinaryUsePlan {
        next_state: MoverState::TwoToOne,
        start: Some(time),
        schedule: None,
        sound: (sound != 0).then_some(sound),
        area_portal: None,
        use_targets: false,
    })
}

/// `reachedBinary` over the pool. The `reachedBinary.think` schedule is
/// written through [`EntityPool::schedule_think`]; the callback itself
/// (TR_LINEAR_STOP arming) is host remainder. A non-`ONE_TO_TWO` /
/// non-`TWO_TO_ONE` state is the TS "bad moverState" throw.
pub fn reached_binary_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
    host: &mut impl MoverHost,
) -> Result<MoverBinaryUsePlan, String> {
    owned_slot(pool, slot)?;
    match pool.entities[slot].mover_state {
        MoverState::OneToTwo => {
            set_state_over_pool(pool, slot, MoverState::Pos2)?;
            let sound = pool.entities[slot].sound_pos2;
            sound_event(pool, slot, sound, time);
            let schedule = time.wrapping_add(pool.entities[slot].wait);
            pool.schedule_think(slot, schedule)?;
            if pool.entities[slot].activator.is_none() {
                pool.entities[slot].activator = Some(slot);
            }
            let activator = pool.entities[slot].activator;
            host.mover_use_targets(slot, activator);
            Ok(MoverBinaryUsePlan {
                next_state: MoverState::Pos2,
                start: None,
                schedule: Some(schedule),
                sound: (sound != 0).then_some(sound),
                area_portal: None,
                use_targets: true,
            })
        }
        MoverState::TwoToOne => {
            set_state_over_pool(pool, slot, MoverState::Pos1)?;
            let sound = pool.entities[slot].sound_pos1;
            sound_event(pool, slot, sound, time);
            let master = pool.entities[slot].teammaster;
            let area_portal = if master.is_none() || master == Some(slot) {
                host.mover_adjust_area_portal(slot, false);
                Some(false)
            } else {
                None
            };
            Ok(MoverBinaryUsePlan {
                next_state: MoverState::Pos1,
                start: None,
                schedule: None,
                sound: (sound != 0).then_some(sound),
                area_portal,
                use_targets: false,
            })
        }
        _ => Err("Reached_BinaryMover: bad moverState".to_string()),
    }
}

// ---------------------------------------------------------------------------
// blockedDoor + touch gates (mover.ts blockedDoor; mover-spawn.ts touch
// callbacks). The `sine` flag is the pusher SINE-trajectory test from
// `pushPart` (no pool store — staging supplies it). The shared-actor
// half needs `MoverActorAccess` (absent in-crate): use
// [`blocked_shared_plan`] with the observed body kind.
// ---------------------------------------------------------------------------

/// `blockedDoor` over the pool (native `other` slot arm): IT_TEAM flag
/// return via the host, else `tempEntity` + `free`, then the crush /
/// `useBinary` decision from [`MoverRuntime::blocked_outcome`] (sine
/// crush, damage crush, no-fire suppression via spawnflags bit 2+).
/// Crush `damage` itself is host remainder. (The TS ET_ITEM-with-null
/// item throw is not representable: the pool has no `eType` store; the
/// `item` field carries the IT_TEAM test.)
pub fn blocked_door_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    other: usize,
    time: i32,
    sine: bool,
    pos_time: i32,
    duration: i32,
    host: &mut impl MoverHost,
) -> Result<MoverBlockedDoorPlan, String> {
    owned_slot(pool, slot)?;
    owned_slot(pool, other)?;
    let mut plan = MoverBlockedDoorPlan {
        crush: false,
        pop_item: false,
        freed: false,
        returned_flag: false,
        released: false,
        use_binary: false,
    };
    let is_team_flag = pool.entities[other]
        .item
        .as_ref()
        .is_some_and(|def| def.item_type == crate::ItemType::Team);
    if is_team_flag {
        host.mover_return_dropped_flag(other);
        plan.returned_flag = true;
        return Ok(plan);
    }
    let origin = pool.entities[other].origin;
    pool.temp_entity(time, time as i64, origin, ev_item_pop());
    pool.free(other, time as i64);
    plan.pop_item = true;
    plan.freed = true;
    let (damage, nofire) = {
        let entity = &pool.entities[slot];
        (entity.damage, (entity.spawnflags & 4) != 0)
    };
    match MoverRuntime::blocked_outcome(sine, damage != 0, nofire) {
        PushOutcome::SineCrush | PushOutcome::Obstacle => plan.crush = true,
        PushOutcome::Pushed => {
            plan.use_binary = true;
            let _ = use_binary_over_pool(pool, slot, time, Some(other), pos_time, duration, host)?;
        }
        PushOutcome::NoOp => {}
    }
    Ok(plan)
}

/// `blockedDoor` decision for a shared (non-native) body: unobserved
/// bodies do nothing; non-player bodies pop + release; player bodies
/// mirror the native damage/`useBinary` decision. The `tempEntity` /
/// `release` calls themselves go through the actor seam (absent).
pub fn blocked_shared_plan(
    observed: bool,
    is_player: bool,
    sine: bool,
    has_damage: bool,
    nofire: bool,
) -> MoverBlockedDoorPlan {
    let mut plan = MoverBlockedDoorPlan {
        crush: false,
        pop_item: false,
        freed: false,
        returned_flag: false,
        released: false,
        use_binary: false,
    };
    if !observed {
        return plan;
    }
    if !is_player {
        plan.pop_item = true;
        plan.released = true;
        return plan;
    }
    match MoverRuntime::blocked_outcome(sine, has_damage, nofire) {
        PushOutcome::SineCrush | PushOutcome::Obstacle => plan.crush = true,
        PushOutcome::Pushed => plan.use_binary = true,
        PushOutcome::NoOp => {}
    }
    plan
}

/// `doorTouch` (`mover-spawn.ts`): spectator teleport only outside
/// `ONE_TO_TWO`/`POS2`; otherwise `useBinary` unless the parent is
/// `ONE_TO_TWO`.
pub fn door_touch_action(mover_state: i32, spectator: bool) -> DoorTouchAction {
    if spectator && mover_state != ONE_TO_TWO && mover_state != POS2 {
        DoorTouchAction::Teleport
    } else if mover_state != ONE_TO_TWO {
        DoorTouchAction::UseBinary
    } else {
        DoorTouchAction::Ignore
    }
}

/// `spawnPlatTrigger.touch` gate: client touching the trigger uses the
/// parent only when the parent is `POS1`.
pub fn plat_trigger_touch_on(mover_state: i32, has_client: bool) -> bool {
    has_client && mover_state == POS1
}

/// `plat.touch` gate: client with positive health standing on a `POS2`
/// plat holds it (TS sets `nextthink = time + 1000`).
pub fn plat_touch_holds(mover_state: i32, has_client: bool, health: i32) -> bool {
    has_client && health > 0 && mover_state == POS2
}

/// `button.touch` gate: client touching a `POS1` button uses it.
pub fn button_touch_on(mover_state: i32, has_client: bool) -> bool {
    has_client && mover_state == POS1
}

// ---------------------------------------------------------------------------
// Spawn dispatch over the pool (mover-spawn.ts `MoverSpawnRuntime`
// `handlers()` loop): `door`, `plat`, `button`, `train`, `path_corner`,
// `static`, `rotating`, `bobbing`, `pendulum`.
// Conventions: `vars` carries the map spawn-var reads with TS defaults
// resolved at read time; the pool `wait` at stage time is seconds and
// door/button convert it to ms here (TS `wait = f32(wait * 1000)`);
// `movedir` is pre-staged (TS `setDirection`/`moveDirection` runs at
// map load; see `q3_triggers::init_trigger`). Brush-model publish,
// `world.link` contents/touch callbacks, and trajectory arms
// (`s.pos`/`s.apos`) stay host remainder behind the plan.
// ---------------------------------------------------------------------------

/// Handler dispatch over the pool (TS `MoverSpawnRuntime::handler` +
/// `handlers()`): unknown classnames fail; `train`/`path_corner` without
/// a target warn-and-free (plan `freed == true`).
pub fn dispatch_mover_spawn_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
    vars: &MoverSpawnVars,
    host: &mut impl MoverSpawnHost,
) -> Result<MoverSpawnDispatchPlan, String> {
    owned_slot(pool, slot)?;
    let kind = match pool.entities[slot].classname.as_deref() {
        Some(name) => MoverSpawnKind::from_classname(name)
            .ok_or_else(|| format!("Unknown mover spawn class {name}"))?,
        None => return Err("Mover spawn entity has no classname".to_string()),
    };
    let mut plan = MoverSpawnDispatchPlan {
        handler: kind.handler(),
        kind,
        freed: false,
        nextthink: None,
        think: None,
        trigger: None,
        trigger_bounds: None,
        duration_ms: None,
        axis: None,
    };
    match kind {
        MoverSpawnKind::Door => {
            let start_sound = host.mover_sound_index("sound/movers/doors/dr1_strt.wav");
            let end_sound = host.mover_sound_index("sound/movers/doors/dr1_end.wav");
            pool.entities[slot].sound1to2 = start_sound;
            pool.entities[slot].sound2to1 = start_sound;
            pool.entities[slot].sound_pos1 = end_sound;
            pool.entities[slot].sound_pos2 = end_sound;
            let wait_secs = if pool.entities[slot].wait == 0 {
                2.0
            } else {
                pool.entities[slot].wait as f64
            };
            pool.entities[slot].wait = MoverSpawnRuntime::door_wait_ms(wait_secs) as i32;
            let speed = MoverSpawnRuntime::door_speed(pool.entities[slot].speed as f64);
            pool.entities[slot].speed = speed as i32;
            pool.entities[slot].damage = vars.dmg.unwrap_or(2);
            let origin = vec3_array(pool.entities[slot].origin);
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let movedir = vec3_array(pool.entities[slot].movedir);
            let size = [
                vars.maxs[0] - vars.mins[0],
                vars.maxs[1] - vars.mins[1],
                vars.maxs[2] - vars.mins[2],
            ];
            let distance = MoverSpawnRuntime::door_distance(movedir, size, vars.lip.unwrap_or(8.0));
            let pos1 = origin;
            let pos2 = [
                origin[0] + movedir[0] * distance,
                origin[1] + movedir[1] * distance,
                origin[2] + movedir[2] * distance,
            ];
            if pool.entities[slot].spawnflags & 1 != 0 {
                pool.entities[slot].pos1 = array_vec3(pos2);
                pool.entities[slot].pos2 = array_vec3(pos1);
            } else {
                pool.entities[slot].pos1 = array_vec3(pos1);
                pool.entities[slot].pos2 = array_vec3(pos2);
            }
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
            let nextthink = time.wrapping_add(spawn::FRAMETIME);
            pool.schedule_think(slot, nextthink)?;
            plan.nextthink = Some(nextthink);
            if pool.entities[slot].flags & GameFlags::TEAMSLAVE == 0 {
                let health = vars.health.unwrap_or(0);
                if health != 0 {
                    pool.entities[slot].takedamage = true;
                }
                let has_target = pool.entities[slot].targetname.is_some();
                plan.think = Some(if has_target || health != 0 {
                    "q3.base.game.mover-spawn.door.matchTeam"
                } else {
                    plan.trigger = Some("door_trigger");
                    "q3.base.game.mover-spawn.door.spawnTrigger"
                });
            }
        }
        MoverSpawnKind::Plat => {
            let start_sound = host.mover_sound_index("sound/movers/plats/pt1_strt.wav");
            let end_sound = host.mover_sound_index("sound/movers/plats/pt1_end.wav");
            pool.entities[slot].sound1to2 = start_sound;
            pool.entities[slot].sound2to1 = start_sound;
            pool.entities[slot].sound_pos1 = end_sound;
            pool.entities[slot].sound_pos2 = end_sound;
            pool.entities[slot].angle = 0;
            pool.entities[slot].speed = vars.speed.unwrap_or(spawn::PLAT_SPEED) as i32;
            pool.entities[slot].damage = vars.dmg.unwrap_or(2);
            pool.entities[slot].wait = spawn::PLAT_WAIT;
            let origin = vec3_array(pool.entities[slot].origin);
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let total_height = vars.maxs[2] - vars.mins[2];
            let distance = match vars.height {
                Some(height) => height,
                None => MoverSpawnRuntime::plat_distance(total_height, vars.lip.unwrap_or(8.0)),
            };
            pool.entities[slot].pos2 = array_vec3(origin);
            pool.entities[slot].pos1 = array_vec3([origin[0], origin[1], origin[2] - distance]);
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
            pool.entities[slot].parent = Some(slot);
            if pool.entities[slot].targetname.is_none() {
                let trigger = pool.spawn(time, time as i64);
                pool.entities[trigger].classname = Some("plat_trigger".to_string());
                pool.entities[trigger].parent = Some(slot);
                pool.link(trigger)?;
                let (rel_min, rel_max) = MoverSpawnRuntime::plat_trigger(vars.mins, vars.maxs);
                let pos1 = vec3_array(pool.entities[slot].pos1);
                plan.trigger = Some("plat_trigger");
                plan.trigger_bounds = Some((
                    [
                        pos1[0] + rel_min[0],
                        pos1[1] + rel_min[1],
                        pos1[2] + rel_min[2],
                    ],
                    [
                        pos1[0] + rel_max[0],
                        pos1[1] + rel_max[1],
                        pos1[2] + rel_max[2],
                    ],
                ));
            }
        }
        MoverSpawnKind::Button => {
            let sound = host.mover_sound_index("sound/movers/switches/butn2.wav");
            pool.entities[slot].sound1to2 = sound;
            pool.entities[slot].sound2to1 = sound;
            let speed = MoverSpawnRuntime::button_speed(pool.entities[slot].speed as f64);
            pool.entities[slot].speed = speed as i32;
            pool.entities[slot].wait =
                MoverSpawnRuntime::button_wait_ms(pool.entities[slot].wait as f64) as i32;
            let origin = vec3_array(pool.entities[slot].origin);
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let movedir = vec3_array(pool.entities[slot].movedir);
            let size = [
                vars.maxs[0] - vars.mins[0],
                vars.maxs[1] - vars.mins[1],
                vars.maxs[2] - vars.mins[2],
            ];
            let distance = MoverSpawnRuntime::door_distance(movedir, size, vars.lip.unwrap_or(4.0));
            pool.entities[slot].pos1 = array_vec3(origin);
            pool.entities[slot].pos2 = array_vec3([
                origin[0] + movedir[0] * distance,
                origin[1] + movedir[1] * distance,
                origin[2] + movedir[2] * distance,
            ]);
            if pool.entities[slot].health != 0 {
                pool.entities[slot].takedamage = true;
            }
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
        }
        MoverSpawnKind::Train => {
            pool.entities[slot].angle = 0;
            let damage = MoverSpawnRuntime::train_damage(
                pool.entities[slot].spawnflags,
                pool.entities[slot].damage,
            );
            pool.entities[slot].damage = damage;
            let speed = MoverSpawnRuntime::train_speed(pool.entities[slot].speed as f64);
            pool.entities[slot].speed = speed as i32;
            if pool.entities[slot].target.is_none() {
                let origin = pool.entities[slot].origin;
                host.mover_warn(format!("func_train without a target at {}\n", vtoa(origin)));
                pool.free(slot, time as i64);
                plan.freed = true;
                return Ok(plan);
            }
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
            let nextthink = time.wrapping_add(spawn::FRAMETIME);
            pool.schedule_think(slot, nextthink)?;
            plan.nextthink = Some(nextthink);
            plan.think = Some("q3.base.game.mover-spawn.train.think");
        }
        MoverSpawnKind::PathCorner => {
            if pool.entities[slot].targetname.is_none() {
                let origin = pool.entities[slot].origin;
                host.mover_warn(format!(
                    "path_corner with no targetname at {}\n",
                    vtoa(origin)
                ));
                pool.free(slot, time as i64);
                plan.freed = true;
            }
        }
        MoverSpawnKind::Static => {
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
        }
        MoverSpawnKind::Rotating => {
            let speed = MoverSpawnRuntime::rotating_speed(pool.entities[slot].speed as f64);
            pool.entities[slot].speed = speed as i32;
            if pool.entities[slot].damage == 0 {
                pool.entities[slot].damage = 2;
            }
            let axis = MoverSpawnRuntime::rotating_axis(pool.entities[slot].spawnflags);
            plan.axis = Some(axis);
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
            pool.link(slot)?;
        }
        MoverSpawnKind::Bobbing => {
            let speed = vars.speed.unwrap_or(4.0);
            pool.entities[slot].speed = speed as i32;
            pool.entities[slot].damage = vars.dmg.unwrap_or(2);
            let axis = MoverSpawnRuntime::bobbing_axis(pool.entities[slot].spawnflags);
            plan.axis = Some(axis);
            plan.duration_ms = Some(MoverSpawnRuntime::bobbing_duration(speed));
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
        }
        MoverSpawnKind::Pendulum => {
            pool.entities[slot].damage = vars.dmg.unwrap_or(2);
            let model = pool.entities[slot].model.clone();
            host.mover_set_brush_model(slot, model.as_deref());
            let frequency =
                MoverSpawnRuntime::pendulum_frequency(host.mover_gravity(), vars.mins[2]);
            let duration = spawn::f(1000.0 / frequency) as i32;
            plan.duration_ms = Some(duration);
            plan.axis = Some(2);
            let _ = initialize_binary_over_pool(pool, slot, host, None, None, None)?;
        }
    }
    Ok(plan)
}

// ---------------------------------------------------------------------------
// Train path resolution + think dispatch (mover-spawn.ts setupTrain /
// reachedTrain / bindSaveCallbacks think arms).
// ---------------------------------------------------------------------------

/// `setupTrain` over the pool: links the `path_corner` loop starting at
/// the entity found by `targetname == train.target` (reusing
/// `game_state::find_entity`), then runs one `reachedTrain` leg. Missing
/// targets warn-and-return (`advanced == false`); cycles are the TS
/// throw. The train-origin warn spells the origin where TS spells
/// `r.absmin` (no pool store).
pub fn setup_train_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
    host: &mut impl MoverSpawnHost,
) -> Result<MoverTrainLegPlan, String> {
    let empty = MoverTrainLegPlan {
        advanced: false,
        destination: None,
        duration_ms: 0,
        halted: false,
        think: None,
    };
    owned_slot(pool, slot)?;
    let Some(train_target) = pool.entities[slot].target.clone() else {
        let origin = pool.entities[slot].origin;
        host.mover_warn(format!(
            "func_train at {} with an unfound target\n",
            vtoa(origin)
        ));
        return Ok(empty);
    };
    let Some(start) = crate::game_state::find_entity(
        pool,
        None,
        |entity| entity.targetname.as_deref(),
        Some(&train_target),
    ) else {
        let origin = pool.entities[slot].origin;
        host.mover_warn(format!(
            "func_train at {} with an unfound target\n",
            vtoa(origin)
        ));
        return Ok(empty);
    };
    pool.entities[slot].next_train = Some(start);
    let mut visited: Vec<usize> = Vec::new();
    let mut path = start;
    loop {
        if visited.contains(&path) {
            return Err("Train path cycle does not return to its first corner".to_string());
        }
        visited.push(path);
        let Some(corner_target) = pool.entities[path].target.clone() else {
            let origin = pool.entities[path].origin;
            host.mover_warn(format!(
                "Train corner at {} without a target\n",
                vtoa(origin)
            ));
            return Ok(empty);
        };
        let mut after: Option<usize> = None;
        let next = loop {
            match crate::game_state::find_entity(
                pool,
                after,
                |entity| entity.targetname.as_deref(),
                Some(&corner_target),
            ) {
                None => {
                    let origin = pool.entities[path].origin;
                    host.mover_warn(format!(
                        "Train corner at {} without a target path_corner\n",
                        vtoa(origin)
                    ));
                    return Ok(empty);
                }
                Some(candidate)
                    if pool.entities[candidate].classname.as_deref() != Some("path_corner") =>
                {
                    after = Some(candidate);
                }
                Some(candidate) => break candidate,
            }
        };
        pool.entities[path].next_train = Some(next);
        path = next;
        if path == start {
            break;
        }
    }
    reached_train_over_pool(pool, slot, time, host)
}

/// `reachedTrain` over the pool: fires `next` targets via the host,
/// advances `nextTrain` by one corner, re-stages `pos1`/`pos2`,
/// re-times the leg and runs toward `ONE_TO_TWO`. A non-zero corner
/// `wait` (stage-time seconds, as in TS) halts at the corner for
/// `wait * 1000` ms. Target removal mid-dispatch is the TS throw.
pub fn reached_train_over_pool(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
    host: &mut impl MoverSpawnHost,
) -> Result<MoverTrainLegPlan, String> {
    let idle = MoverTrainLegPlan {
        advanced: false,
        destination: None,
        duration_ms: 0,
        halted: false,
        think: None,
    };
    owned_slot(pool, slot)?;
    let Some(next) = pool.entities[slot].next_train else {
        return Ok(idle);
    };
    if pool.entities[next].next_train.is_none() {
        return Ok(idle);
    }
    host.mover_use_targets(next, None);
    let destination = pool.entities[next].next_train;
    if !pool.entities[next].inuse || destination.is_none() {
        return Err("Train path was removed during target dispatch".to_string());
    }
    let destination = destination.unwrap();
    pool.entities[slot].next_train = Some(destination);
    let next_origin = pool.entities[next].origin;
    let dest_origin = pool.entities[destination].origin;
    pool.entities[slot].pos1 = next_origin;
    pool.entities[slot].pos2 = dest_origin;
    let next_speed = pool.entities[next].speed;
    let next_wait = pool.entities[next].wait;
    let next_sound = pool.entities[next].sound_loop;
    let entity_speed = pool.entities[slot].speed;
    let speed = (if next_speed != 0 {
        next_speed
    } else {
        entity_speed
    } as f64)
        .max(1.0);
    let delta = [
        dest_origin.x as f64 - next_origin.x as f64,
        dest_origin.y as f64 - next_origin.y as f64,
        dest_origin.z as f64 - next_origin.z as f64,
    ];
    let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let duration_ms = MoverSpawnRuntime::train_duration(distance, speed);
    pool.entities[slot].sound_loop = next_sound;
    set_state_over_pool(pool, slot, MoverState::OneToTwo)?;
    let mut plan = MoverTrainLegPlan {
        advanced: true,
        destination: Some(destination),
        duration_ms,
        halted: false,
        think: None,
    };
    if next_wait != 0 {
        let schedule = time.wrapping_add(next_wait.wrapping_mul(1000));
        pool.schedule_think(slot, schedule)?;
        plan.halted = true;
        plan.think = Some("q3.base.game.mover-spawn.reachedTrain.think");
    }
    Ok(plan)
}

/// Think-callback dispatch over the pool (`bindSaveCallbacks` names).
/// `trigger_axis` is the `spawnDoorTrigger` arm's `count` input (the
/// combined-team-bounds axis — staging owns bounds, see the kernel
/// `door_trigger_axis`). The `reachedTrain.think` arm is trajectory
/// restart only (no pool store).
pub fn dispatch_mover_think(
    pool: &mut EntityPool,
    slot: usize,
    time: i32,
    callback: &str,
    trigger_axis: u8,
    host: &mut impl MoverSpawnHost,
) -> Result<MoverThinkOutcome, String> {
    owned_slot(pool, slot)?;
    match callback {
        "q3.base.game.mover.reachedBinary.think" => Ok(MoverThinkOutcome::Returned(
            return_to_pos1_over_pool(pool, slot, time)?,
        )),
        "q3.base.game.mover-spawn.door.matchTeam" => {
            let state = pool.entities[slot].mover_state;
            match_team_over_pool(pool, slot, state)?;
            Ok(MoverThinkOutcome::Returned(MoverBinaryUsePlan {
                next_state: state,
                start: Some(time),
                schedule: None,
                sound: None,
                area_portal: None,
                use_targets: false,
            }))
        }
        "q3.base.game.mover-spawn.door.spawnTrigger" => {
            let mut cursor = Some(slot);
            while let Some(part) = cursor {
                pool.entities[part].takedamage = true;
                cursor = pool.entities[part].teamchain;
            }
            let trigger = pool.spawn(time, time as i64);
            pool.entities[trigger].classname = Some("door_trigger".to_string());
            pool.entities[trigger].parent = Some(slot);
            pool.entities[trigger].count = trigger_axis as i32;
            pool.link(trigger)?;
            let state = pool.entities[slot].mover_state;
            match_team_over_pool(pool, slot, state)?;
            Ok(MoverThinkOutcome::TriggerSpawned(trigger))
        }
        "q3.base.game.mover-spawn.reachedTrain.think" => Ok(MoverThinkOutcome::TrajectoryRestarted),
        "q3.base.game.mover-spawn.train.think" => Ok(MoverThinkOutcome::TrainLeg(
            setup_train_over_pool(pool, slot, time, host)?,
        )),
        other => Err(format!("Unknown mover think callback {other}")),
    }
}

// ---------------------------------------------------------------------------
// Concrete host: pool-backed `MoverHost` / `MoverSpawnHost` (mover.ts /
// mover-spawn.ts hosts; sibling pattern: `PoolSpatialHost` above and
// `PoolHitscanHost` in `q3_game_runtime.rs`).
//
// This is the in-file implementation the `*_over_pool` dispatch seam
// expects, mirroring the TS game-host construction in
// `src/app/bootstrap/simulation/q3/runtime.ts` (`new MoverRuntime` /
// `new MoverSpawnRuntime`, `moverServices()`, `setBrushModel`,
// `remapShader`, `adjustAreaPortalState`): the `previousTime` snapshot,
// the `modelIndex`/`soundIndex` config lookups, `useTargets`,
// `adjustAreaPortalState`, `returnDroppedFlag`, `gravity`,
// `setBrushModel`, `remapShader`, `warn`, and the missionpack
// `explodeMissile` arm. Sound/model indices are live (delegated to
// [`ConfigStringRegistry`](crate::game_state::ConfigStringRegistry));
// target/portal/flag/brush/shader/missile effects are recorded for the
// owning game host to apply — targets dispatch, scene portals, team flag
// return, BSP brush-model publish, and missile explosion live outside
// the pool, exactly as the plans returned by the dispatch functions do.
// A production game host may substitute its own live impl for this one.
// ---------------------------------------------------------------------------

/// In-file concrete [`MoverHost`] / [`MoverSpawnHost`] implementation.
/// `previous_time` is the TS `level.previousTime` snapshot and
/// `gravity` the `g_gravity` cvar read; `missionpack` selects the
/// `explodeMissile` arm (TS `MoverHost` union: baseq3 has no arm).
pub struct PoolMoverHost {
    pub previous_time: i32,
    pub gravity: f64,
    pub missionpack: bool,
    pub config: crate::game_state::ConfigStringRegistry,
    pub use_targets: Vec<(usize, Option<usize>)>,
    pub area_portals: Vec<(usize, bool)>,
    pub returned_flags: Vec<usize>,
    pub exploded: Vec<usize>,
    pub brush_models: Vec<(usize, Option<String>)>,
    pub shader_remaps: Vec<(String, String, f64)>,
    pub warnings: Vec<String>,
}

impl PoolMoverHost {
    pub fn new(previous_time: i32, gravity: f64) -> Self {
        Self {
            previous_time,
            gravity,
            missionpack: false,
            config: crate::game_state::ConfigStringRegistry::new(),
            use_targets: Vec::new(),
            area_portals: Vec::new(),
            returned_flags: Vec::new(),
            exploded: Vec::new(),
            brush_models: Vec::new(),
            shader_remaps: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

impl MoverHost for PoolMoverHost {
    fn mover_previous_time(&self) -> i32 {
        self.previous_time
    }
    fn mover_sound_index(&mut self, path: &str) -> i32 {
        self.config.sound_index(Some(path))
    }
    fn mover_model_index(&mut self, path: &str) -> i32 {
        self.config.model_index(Some(path))
    }
    fn mover_use_targets(&mut self, entity: usize, activator: Option<usize>) {
        self.use_targets.push((entity, activator));
    }
    fn mover_adjust_area_portal(&mut self, entity: usize, open: bool) {
        self.area_portals.push((entity, open));
    }
    fn mover_return_dropped_flag(&mut self, entity: usize) {
        self.returned_flags.push(entity);
    }
    fn mover_explode_missile(&mut self, entity: usize) {
        if self.missionpack {
            self.exploded.push(entity);
        }
    }
}

impl MoverSpawnHost for PoolMoverHost {
    fn mover_gravity(&self) -> f64 {
        self.gravity
    }
    fn mover_set_brush_model(&mut self, entity: usize, model: Option<&str>) {
        self.brush_models
            .push((entity, model.map(|m| m.to_string())));
    }
    fn mover_remap_shader(&mut self, old_name: &str, new_name: &str, time_seconds: f64) {
        self.shader_remaps
            .push((old_name.to_string(), new_name.to_string(), time_seconds));
    }
    fn mover_warn(&mut self, message: String) {
        self.warnings.push(message);
    }
}
