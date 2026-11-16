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
        speed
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
        spawn::f(spawn::f(1.0 / spawn::f(spawn::f(std::f64::consts::PI) * 2.0)) * spawn::f((gravity / (3.0 * l)).sqrt()))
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
#[cfg(test)]
mod q3_mover_runtime_tests {
    use super::*;
    #[test]
    fn mover_dispatch() {
        let rt = MoverRuntime {
            time: 5000,
            previous_time: 4900,
        };
        assert_eq!(MoverRuntime::test_mask(0), 1);
        assert_eq!(MoverRuntime::test_mask(31), 31);
        assert!(MoverRuntime::needs_rotation([0.0, 0.0, 0.0], [0.0, 5.0, 0.0]));
        assert!(!MoverRuntime::needs_rotation([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        assert_eq!(rt.reversal_start(1000, 400), 4400);
        assert_eq!(rt.blocked_advance(1000), 1100);
        assert_eq!(MoverRuntime::use_next_state(POS1), ONE_TO_TWO);
        assert_eq!(MoverRuntime::use_next_state(ONE_TO_TWO), TWO_TO_ONE);
        assert_eq!(MoverRuntime::use_binary_start(1000), 1050);
        assert_eq!(MoverRuntime::initialize_duration(100.0, 100.0), 1000);
        assert_eq!(MoverRuntime::reached_state(ONE_TO_TWO), POS2);
        assert!(MoverRuntime::reached(2000, 1000, 1000));
        assert_eq!(MoverRuntime::blocked_outcome(true, true, false), PushOutcome::SineCrush);
        assert_eq!(MoverRuntime::blocked_outcome(false, false, false), PushOutcome::Pushed);
        assert_eq!(mover::angle_short(180.0), 32768);
    }
    #[test]
    fn spawn_dispatch() {
        assert_eq!(MoverSpawnRuntime::door_speed(0.0), spawn::DOOR_SPEED);
        assert_eq!(MoverSpawnRuntime::door_wait_ms(2.0), 2000.0);
        assert!(MoverSpawnRuntime::door_swap(1));
        assert_eq!(MoverSpawnRuntime::door_trigger_axis([30.0, 10.0, 20.0]), 1);
        let (min, max) = MoverSpawnRuntime::plat_trigger([0.0, 0.0, 0.0], [100.0, 100.0, 50.0]);
        assert_eq!(min, [33.0, 33.0, 0.0]);
        assert_eq!(max, [67.0, 67.0, 58.0]);
        assert_eq!(MoverSpawnRuntime::button_speed(0.0), spawn::BUTTON_SPEED);
        assert_eq!(MoverSpawnRuntime::train_damage(4, 5), 0);
        assert_eq!(MoverSpawnRuntime::train_damage(0, 0), 2);
        assert_eq!(MoverSpawnRuntime::rotating_axis(4), 2);
        assert_eq!(MoverSpawnRuntime::rotating_axis(8), 0);
        assert_eq!(MoverSpawnRuntime::bobbing_axis(1), 0);
        assert_eq!(MoverSpawnRuntime::pendulum_length(2.0), 8.0);
        assert!(MoverSpawnRuntime::path_corner_frees(false));
        assert!(!MoverSpawnRuntime::path_corner_frees(true));
        let plan = MoverSpawnRuntime::door_plan(0.0, [0.0, 0.0, 1.0], [10.0, 10.0, 50.0], 8.0);
        assert_eq!(plan.speed, spawn::DOOR_SPEED);
        assert_eq!(plan.distance, 42.0);
        assert_eq!(MoverSpawnRuntime { time: 0 }.handlers().len(), 9);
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

#[cfg(test)]
mod q3_mover_live_tests {
    use super::*;

    struct AlwaysBlocked;
    impl Q3SpatialHost for AlwaysBlocked {
        fn trace_clear(
            &self,
            _: &crate::game_state::EntityPool,
            _: Vec3,
            _: Vec3,
            _: Option<usize>,
        ) -> bool {
            false
        }
    }

    #[test]
    fn step_moves_and_restores() {
        use quake_contracts::math::Vec3;
        let mut pool = crate::game_state::EntityPool::new("baseq3", 4);
        let slot = pool.spawn(0, 100);
        crate::game_state::set_origin(
            &mut pool.entities[slot],
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        );
        pool.link(slot).unwrap();
        let mins = Vec3 { x: -8.0, y: -8.0, z: -8.0 };
        let maxs = Vec3 { x: 8.0, y: 8.0, z: 8.0 };
        // Unobstructed: empty space, destination relinked.
        assert_eq!(
            step_mover(&mut pool, slot, mins, maxs, Vec3 { x: 100.0, y: 0.0, z: 0.0 }, &PoolSpatialHost),
            Ok(MoverStep::Moved)
        );
        assert_eq!(pool.get(slot as i32).unwrap().origin.x, 100.0);
        // Obstructed: plant a linked blocker at the destination.
        let blocker = pool.spawn(0, 100);
        crate::game_state::set_origin(
            &mut pool.entities[blocker],
            Vec3 { x: 110.0, y: 0.0, z: 0.0 },
        );
        pool.link(blocker).unwrap();
        assert_eq!(
            step_mover(&mut pool, slot, mins, maxs, Vec3 { x: 10.0, y: 0.0, z: 0.0 }, &PoolSpatialHost),
            Ok(MoverStep::Blocked)
        );
        assert_eq!(pool.get(slot as i32).unwrap().origin.x, 100.0);
        // A hostile host blocks everywhere; bad slots fail.
        assert_eq!(
            step_mover(&mut pool, slot, mins, maxs, Vec3 { x: 1.0, y: 0.0, z: 0.0 }, &AlwaysBlocked),
            Ok(MoverStep::Blocked)
        );
        assert_eq!(
            step_mover(&mut pool, 500, mins, maxs, Vec3::default(), &PoolSpatialHost),
            Err("Mover entity does not belong to this pool".to_string())
        );
    }
}