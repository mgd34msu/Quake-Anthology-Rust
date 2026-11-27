// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base-entity live dispatch. Port of the live layer of
//! `src/content/q2/base/entities/index.ts` (`Q2BaseEntityModule`:
//! `Q2BaseMoverEntities`, `Q2BaseScenery`, `Q2BaseTargets`,
//! `Q2EnvironmentalTriggers`, `Q2TurretEntities`) — think/use/touch/
//! blocked/die registration, spawn dispatch and checkpoint
//! capture/restore over the existing `Q2LiveCallbacks` / `Q2Host` seams.
//! Pure kernels stay in their `q2_base_*` / `q2_targets_live` / `q2_triggers`
//! modules; this module composes them without duplicating math.
//!
//! Related: `q2_base_entity_hooks` (classname routing),
//! `q2_base_movers` / `q2_base_scenery` / `q2_turrets` / `q2_triggers`
//! / `q2_targets_live` (pure geometry), `q2_live_callbacks` (host
//! `Q2SourceCallbacks` registry), `q2_runtime::Q2Foundation` (live entity
//! table), `q2_checkpoint` / `q2_monster_checkpoint` (saved-actor shapes).

use std::collections::HashMap;

use crate::q2_base_entity_hooks::{base_entity_claims, base_entity_group, BaseEntityGroup};
use crate::q2_base_movers::{self, MoverLiveState, MoverSpawnFields};
use crate::q2_base_scenery;
use crate::q2_checkpoint::SavedActor;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_monster_checkpoint::SavedActorId;
use crate::q2_motion::Q2LinearMotionCheckpoint;
use crate::q2_targets_live;
use crate::q2_triggers;
use crate::q2_turrets;

// ---------------------------------------------------------------------------
// `index.ts` re-exports (`export type` / `export`): the hooks seam, the
// platform state type, clock text and turret snap live in their owning
// modules; re-exported here so index consumers keep one import site, as in
// TS.
// ---------------------------------------------------------------------------

/// `Q2BaseEntityHooks` (`types.ts` via `index.ts`).
pub use crate::q2_base_entity_hooks::BaseEntityHooks;
/// `Q2PlatformState` (`movers.ts` via `index.ts`).
pub use crate::q2_base_movers::PlatState;
/// `q2ClockText` (`scenery.ts` via `index.ts`).
pub use crate::q2_base_scenery::q2_clock_text;
/// `snapQ2TurretEighth` (`turrets.ts` via `index.ts`).
pub use crate::q2_turrets::snap_q2_turret_eighth;

// ---------------------------------------------------------------------------
// Aggregated callback tables (`Q2BaseEntityModule::callbacks` merges the
// five sub-module getters; `Object.fromEntries` over all families).
// Parenthesized source: which base file owns each name.
// ---------------------------------------------------------------------------

/// Mover think callbacks (`movers.ts` `callbacks.think` + linear `q2:base/linear/*`).
pub const BASE_ENTITY_THINK: &[&str] = &[
    // movers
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
    // linear motion (Q2LinearMotion `q2:base/linear/*`)
    "q2:base/linear/Move_Done",
    "q2:base/linear/Move_Final",
    "q2:base/linear/Move_Begin",
    "q2:base/linear/Think_AccelMove",
    "q2:base/linear/Move_Accel_Curve",
    // scenery
    "q2_base_scenery_animate",
    "func_clock_think",
    "misc_viper_bomb_prethink",
    "commander_body_think",
    "commander_body_drop",
    "q2_base_scenery_remove",
    // targets
    "target_laser_think",
    "target_laser_start",
    "target_laser_on",
    "target_laser_off",
    "target_lightramp_think",
    "target_crosslevel_target_think",
    "target_earthquake_think",
    // turrets
    "turret_breach_think",
    "turret_breach_finish_init",
    "turret_driver_think",
    "turret_driver_link",
];

/// Base-entity use callbacks.
pub const BASE_ENTITY_USE: &[&str] = &[
    // movers
    "plat_use",
    "door_secret_use",
    "trigger_elevator_use",
    "func_conveyor_use",
    "func_killbox_use",
    "func_object_use",
    // scenery
    "func_clock_use",
    "misc_viper_bomb_use",
    "commander_body_use",
    "misc_blackhole_use",
    "target_string_use",
    // targets
    "target_laser_use",
    "target_lightramp_use",
    "Use_Target_Tent",
    "use_target_spawner",
    "use_target_blaster",
    "target_crosslevel_trigger_use",
    "target_earthquake_use",
    // triggers
    "hurt_use",
];

/// Base-entity touch callbacks.
pub const BASE_ENTITY_TOUCH: &[&str] = &[
    // movers
    "Touch_Plat_Center",
    "door_secret_touch",
    "func_object_touch",
    // scenery
    "teleporter_touch",
    "misc_viper_bomb_touch",
    // triggers
    "trigger_push_touch",
    "hurt_touch",
    "trigger_gravity_touch",
    "trigger_monsterjump_touch",
];

/// Base-entity die callbacks.
pub const BASE_ENTITY_DIE: &[&str] = &[
    // movers
    "door_secret_die",
    // scenery
    "q2_base_scenery_die",
    // turrets
    "turret_driver_die",
];

/// Base-entity blocked callbacks.
pub const BASE_ENTITY_BLOCKED: &[&str] = &[
    // movers
    "plat_blocked",
    "door_secret_blocked",
    // turrets
    "turret_blocked",
];

// ---------------------------------------------------------------------------
// Spawn dispatch (`Q2BaseEntityModule::spawn` tries movers, triggers,
// targets, scenery, turrets in order).
// ---------------------------------------------------------------------------

/// Route a classname to its owning base module. Delegates to
/// `q2_base_entity_hooks::base_entity_group` so there is exactly one
/// routing table.
pub fn base_entity_spawn_route(classname: &str) -> Option<BaseEntityGroup> {
    base_entity_group(classname)
}

/// Whether the base module claims the classname at all.
pub fn base_entity_live_claims(classname: &str) -> bool {
    base_entity_claims(classname)
}

/// Ordered spawn try-list (movers → triggers → targets → scenery → turrets).
/// Returns the first group that serves the classname, `None` when
/// `base_entity_live_claims` is false.
pub fn base_spawn_dispatch(classname: &str) -> Option<BaseEntityGroup> {
    // Order is the source dispatch order: movers, triggers, targets, scenery,
    // turrets. Delegating to the single routing table preserves it.
    base_entity_spawn_route(classname)
}

// ---------------------------------------------------------------------------
// Callback registration over the live seam (`Q2LiveCallbacks`).
// ---------------------------------------------------------------------------

/// Register every base-entity callback name into the live registry.
/// Mirrors `Q2BaseEntityModule::callbacks` (merged getter). Duplicate
/// names fail closed via the underlying `SourceCallbacks` guard.
pub fn register_base_entities_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    use crate::q2_callbacks::CallbackFamily;
    // Helper: register a family slice one name at a time so the host
    // closure names match the TS handles directly.
    for name in BASE_ENTITY_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in BASE_ENTITY_USE {
        registry.register_family(CallbackFamily::Use, &[(*name, *name)])?;
    }
    for name in BASE_ENTITY_TOUCH {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    for name in BASE_ENTITY_DIE {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    for name in BASE_ENTITY_BLOCKED {
        registry.register_family(CallbackFamily::Blocked, &[(*name, *name)])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Checkpoint capture/restore (`Q2BaseEntitiesCheckpoint` version 1).
// Capture walks live entities via the host actor table; restore resolves
// saved actors through the host. Types reuse the existing pure shapes.
// ---------------------------------------------------------------------------

/// Checkpoint version (`Q2BaseEntitiesCheckpoint.version`).
pub const Q2_BASE_ENTITIES_CHECKPOINT_VERSION: i32 = 1;

/// Saved scenery animation entry (`Q2BaseSceneryCheckpoint.animations`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSceneryAnimation {
    pub actor: SavedActorId,
    pub first: i32,
    pub end: i32,
}

/// Saved scenery clock entry (`Q2BaseSceneryCheckpoint.clocks`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSceneryClock {
    pub actor: SavedActorId,
    pub value: i64,
}

/// Saved turret breach (`Q2TurretsCheckpoint.breaches`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTurretBreach {
    pub actor: SavedActorId,
    pub goal: [f64; 3],
    pub muzzle: [f64; 3],
    pub pitch_max: f64,
    pub pitch_min: f64,
    pub yaw_min: f64,
    pub yaw_max: f64,
}

/// Saved turret driver (`Q2TurretsCheckpoint.drivers`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTurretDriver {
    pub actor: SavedActorId,
    pub breach: Option<SavedActorId>,
    pub radius: f64,
    pub yaw_offset: f64,
    pub height: f64,
    pub monster_die: String,
}

/// Saved wind entry (`Q2EnvironmentalTriggers` windTimes).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedWindTime {
    pub actor: SavedActorId,
    pub until: f64,
}

/// Top-level live checkpoint (`Q2BaseEntitiesCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2BaseEntitiesLiveCheckpoint {
    pub version: i32,
    pub movers: q2_base_movers::BaseMoversCheckpoint,
    pub scenery_animations: Vec<SavedSceneryAnimation>,
    pub scenery_clocks: Vec<SavedSceneryClock>,
    pub turret_breaches: Vec<SavedTurretBreach>,
    pub turret_drivers: Vec<SavedTurretDriver>,
    pub wind_times: Vec<SavedWindTime>,
}

/// Version gate: only 1 restores.
pub fn base_entities_version_valid(version: i32) -> bool {
    version == Q2_BASE_ENTITIES_CHECKPOINT_VERSION
}

/// Capture shape: aggregate counts without consulting the world.
/// Live hosts supply the real actor sets; this is the pure container
/// check that mirrors `Q2BaseEntitiesCheckpoint` assembly.
pub fn base_entities_checkpoint_empty() -> Q2BaseEntitiesLiveCheckpoint {
    Q2BaseEntitiesLiveCheckpoint {
        version: Q2_BASE_ENTITIES_CHECKPOINT_VERSION,
        movers: q2_base_movers::BaseMoversCheckpoint::default(),
        scenery_animations: Vec::new(),
        scenery_clocks: Vec::new(),
        turret_breaches: Vec::new(),
        turret_drivers: Vec::new(),
        wind_times: Vec::new(),
    }
}

/// Saved-actor conversion for the `q2_checkpoint::SavedActor` shape
/// (used by the foundation checkpoint seam).
pub fn saved_actor_from_checkpoint(saved: &SavedActorId) -> SavedActor {
    SavedActor {
        slot: saved.slot,
        generation: saved.generation,
    }
}

/// Saved-actor conversion back to the monster-checkpoint shape.
pub fn saved_actor_to_checkpoint(saved: &SavedActor) -> SavedActorId {
    SavedActorId {
        slot: saved.slot,
        generation: saved.generation,
    }
}

/// Traverse helper for `Q2BaseMoverEntities::traversal`: lock when the
/// platform phase is `up` on a named platform with no destination and
/// no think. Reuses `q2_base_movers::plat_traversal_locked`.
pub fn mover_traversal_locked(
    phase: q2_base_movers::PlatPhase,
    has_targetname: bool,
    has_destination: bool,
    think_active: bool,
) -> bool {
    q2_base_movers::plat_traversal_locked(phase, has_targetname, has_destination, think_active)
}

/// Who owns a spawn group (owner file), for host diagnostics.
pub fn base_group_owner(group: BaseEntityGroup) -> &'static str {
    match group {
        BaseEntityGroup::Movers => "movers.ts",
        BaseEntityGroup::Triggers => "triggers.ts",
        BaseEntityGroup::Targets => "targets.ts",
        BaseEntityGroup::Scenery => "scenery.ts",
        BaseEntityGroup::Turrets => "turrets.ts",
        BaseEntityGroup::Misc => "misc",
    }
}

// ---------------------------------------------------------------------------
// Executable live state machines (think/use/touch/blocked/die bodies).
//
// Pure geometry stays in `q2_base_movers` / `q2_base_scenery` /
// `q2_targets_live` / `q2_triggers` / `q2_turrets`; this layer owns the
// live tables (`HashMap<(slot,generation), _>`) the TS `WeakMap`s provide
// and drives them over `BaseEntityLiveHost` (director/world seam). The
// `Q2LiveCallbacks` registry is the dispatch key (`BASE_ENTITY_*`
// tables); the host resolves a name there and then calls the method
// below. Checkpoint capture/restore round-trips the live tables.
// ---------------------------------------------------------------------------

/// Hashable actor key (`SavedActorId` lacks `Hash`).
type LiveActorKey = (i32, i32);
fn live_key(actor: SavedActorId) -> LiveActorKey {
    (actor.slot, actor.generation)
}
fn live_actor(key: LiveActorKey) -> SavedActorId {
    SavedActorId {
        slot: key.0,
        generation: key.1,
    }
}

/// Director/world seam for the base-entity live layer.
///
/// Mirrors `Q2GameServices` (`move`/`solid`/`motion`/`show`/`schedule`/
/// `remove`/`damage`/`sound`/`emit`/`useTargets`/`pickTarget`/`spawn`/
/// `link`) and `Q2FoundationHost` (`now`/`frameSeconds`/`random`/
/// `isPlayer`/`isMonster`/`combat`/`actors`/`trace`/`players`/
/// `setAreaPortal`/`edition`/`mode`/`skill`). All methods default to
/// honest no-ops so in-crate hosts compile; a real host overrides what it
/// executes. Linear motion (`move_to`) is `Q2LinearMotion::moveTo`.
pub trait BaseEntityLiveHost {
    fn now(&self) -> f64 {
        0.0
    }
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    fn random(&mut self) -> f64 {
        0.5
    }
    fn is_player(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn is_monster(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn is_live(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn health(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn can_take_damage(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn max_health(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn body_origin(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_angles(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_bounds(&self, _actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    fn body_velocity(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_ground(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn view_height(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn damage(
        &mut self,
        _target: SavedActorId,
        _inflictor: SavedActorId,
        _attacker: SavedActorId,
        _amount: i32,
        _means: i32,
    ) {
    }
    fn radius_damage(
        &mut self,
        _origin: [f64; 3],
        _inflictor: SavedActorId,
        _amount: i32,
        _attacker: SavedActorId,
        _means: i32,
    ) {
    }
    fn remove(&mut self, _actor: SavedActorId) {}
    fn sound(&mut self, _actor: SavedActorId, _path: &str) {}
    fn emit(&mut self, _event: &str) {}
    fn schedule(&mut self, _actor: SavedActorId, _think: &str, _delay: f64) {}
    fn cancel(&mut self, _actor: SavedActorId) {}
    fn move_to(&mut self, _actor: SavedActorId, _dest: [f64; 3], _done: &str) {}
    fn set_solid(&mut self, _actor: SavedActorId, _solid: &str) {}
    fn set_motion(&mut self, _actor: SavedActorId, _kind: &str) {}
    fn set_visible(&mut self, _actor: SavedActorId, _visible: bool) {}
    fn show(&mut self, _actor: SavedActorId) {}
    fn set_origin(&mut self, _actor: SavedActorId, _origin: [f64; 3]) {}
    fn set_velocity(&mut self, _actor: SavedActorId, _velocity: [f64; 3]) {}
    fn set_angles(&mut self, _actor: SavedActorId, _angles: [f64; 3]) {}
    fn set_angular_velocity(&mut self, _actor: SavedActorId, _vel: [f64; 3]) {}
    fn set_frame(&mut self, _actor: SavedActorId, _frame: i32) {}
    fn set_health(&mut self, _actor: SavedActorId, _health: f64) {}
    fn set_can_take_damage(&mut self, _actor: SavedActorId, _can: bool) {}
    fn set_enemy(&mut self, _actor: SavedActorId, _enemy: Option<SavedActorId>) {}
    fn set_activator(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    fn set_owner(&mut self, _actor: SavedActorId, _owner: Option<SavedActorId>) {}
    fn set_targetname(&mut self, _actor: SavedActorId, _name: &str) {}
    fn set_message(&mut self, _actor: SavedActorId, _msg: String) {}
    fn set_movedir(&mut self, _actor: SavedActorId, _movedir: [f64; 3]) {}
    fn set_timestamp(&mut self, _actor: SavedActorId, _ts: f64) {}
    fn set_wait(&mut self, _actor: SavedActorId, _wait: f64) {}
    fn set_speed(&mut self, _actor: SavedActorId, _speed: f64) {}
    fn set_damage(&mut self, _actor: SavedActorId, _damage: i32) {}
    fn set_spawnflags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_gravity(&mut self, _actor: SavedActorId, _gravity: f64) {}
    fn set_effects(&mut self, _actor: SavedActorId, _effects: i32) {}
    fn set_skin(&mut self, _actor: SavedActorId, _skin: i32) {}
    fn set_use(&mut self, _actor: SavedActorId, _use: Option<&str>) {}
    fn set_touch(&mut self, _actor: SavedActorId, _touch: Option<&str>) {}
    fn set_blocked(&mut self, _actor: SavedActorId, _blocked: Option<&str>) {}
    fn set_think(&mut self, _actor: SavedActorId, _think: Option<&str>) {}
    fn diagnostic(&mut self, _msg: String) {}
    fn set_area_portal(&mut self, _portal: i32, _open: bool) {}
    fn targets(&self, _targetname: &str) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn pick_target(&self, _targetname: &str) -> Option<SavedActorId> {
        None
    }
    fn classname(&self, _actor: SavedActorId) -> Option<String> {
        None
    }
    fn spawnflags(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn damage_field(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn targetname(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn local_time(&self) -> (i32, i32, i32) {
        (12, 0, 0)
    }
    fn teleport_player(&mut self, _player: SavedActorId, _origin: [f64; 3], _angles: [f64; 3]) {}
    fn player_push(&mut self, _player: SavedActorId, _velocity: [f64; 3]) {}
    fn set_actor_gravity(&mut self, _actor: SavedActorId, _gravity: f64) {}
    fn use_targets(&mut self, _actor: SavedActorId, _activator: SavedActorId) {}
    /// Callback use (`host.callbacks.use(actor, other, activator)`,
    /// e.g. the clock display use in `scenery.ts`). Defaults to a
    /// no-op; a host that models registered callbacks overrides it
    /// to dispatch through them.
    fn use_actor(&mut self, _actor: SavedActorId, _other: SavedActorId, _activator: SavedActorId) {}
    fn spawn_entity(&mut self, _classname: &str) -> Option<SavedActorId> {
        None
    }
    fn edition_rerelease(&self) -> bool {
        false
    }
    fn deathmatch(&self) -> bool {
        false
    }
    fn skill(&self) -> i32 {
        0
    }
    fn server_flags(&self) -> i32 {
        0
    }
    fn set_server_flags(&mut self, _flags: i32) {}
    fn resume_train_at(&mut self, _train: SavedActorId, _corner: SavedActorId) -> bool {
        false
    }
    fn get_train_direction(&self, _train: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn fire_blaster(
        &mut self,
        _actor: SavedActorId,
        _origin: [f64; 3],
        _movedir: [f64; 3],
        _damage: i32,
        _speed: f64,
        _effects: i32,
        _hyper: bool,
        _means: i32,
    ) {
    }
    fn fire_rocket(
        &mut self,
        _actor: SavedActorId,
        _origin: [f64; 3],
        _forward: [f64; 3],
        _damage: i32,
        _speed: f64,
        _radius: f64,
        _radius_damage: f64,
    ) {
    }
    fn monster_context(&self, _actor: SavedActorId) -> Option<()> {
        None
    }
    fn resume_monster(&mut self, _actor: SavedActorId) {}
    // -- Entity-field reads/writes for the environmental triggers
    // (`triggers.ts` reads `movedir`/`speed`/`timestamp`/`gravity`/
    // `solid`/`flags`/`serverFlags` and spawn values directly). All
    // defaulted so existing hosts keep compiling; a stateful host
    // overrides what it models.
    fn movedir_of(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn speed_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn timestamp_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn gravity_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn solid_is_none(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn flags_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn actor_server_flags(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn has_body(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn has_entity(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn motion_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn set_ground(&mut self, _actor: SavedActorId, _ground: Option<SavedActorId>) {}
    fn spawn_has(&self, _actor: SavedActorId, _key: &str) -> bool {
        false
    }
    fn spawn_int(&self, _actor: SavedActorId, _key: &str) -> i32 {
        0
    }
    fn spawn_float(&self, _actor: SavedActorId, _key: &str) -> f64 {
        0.0
    }
    /// Entity `target` (`entity.target`: elevator train, laser/lightramp).
    fn target_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    /// Entity `message` (`entity.message`: secret touch, lightramp pattern).
    fn message_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    /// Entity `accel` (`entity.accel`, plat rate scaling).
    fn accel_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Entity `decel` (`entity.decel`, plat rate scaling).
    fn decel_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Set bounds (`game.move(entity, { bounds })`, plat trigger / object shrink).
    fn set_bounds(&mut self, _actor: SavedActorId, _min: [f64; 3], _max: [f64; 3]) {}
    /// Damage with source flags (`hurt_touch` world bit); defaults to
    /// plain `damage` for hosts that do not model flags.
    fn damage_flagged(
        &mut self,
        target: SavedActorId,
        inflictor: SavedActorId,
        attacker: SavedActorId,
        amount: i32,
        means: i32,
        _flags: i32,
    ) {
        self.damage(target, inflictor, attacker, amount, means);
    }
    // -- Entity-field seam for the scenery/targets adapters
    // (`q2_base_scenery::BaseSceneryLive` and
    // `q2_targets_live::TargetsLive` read `frame`/`skin`/
    // `renderFlags`/`enemy`/`activator`/`owner`/`count`/`wait`/
    // `effects`, per-actor server flags, the model path, string
    // spawn values, owned-body resolution and entity/player
    // enumerations). All defaulted so existing hosts keep compiling.
    fn frame_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn skin_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn render_flags_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn set_render_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn enemy_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn activator_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn owner_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn count_of(&self, _actor: SavedActorId) -> i64 {
        0
    }
    fn set_count(&mut self, _actor: SavedActorId, _count: i64) {}
    fn wait_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn set_target(&mut self, _actor: SavedActorId, _target: &str) {}
    fn spawn_value(&self, _actor: SavedActorId, _key: &str) -> Option<String> {
        None
    }
    fn effects_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn set_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_actor_server_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_die(&mut self, _actor: SavedActorId, _die: Option<&str>) {}
    fn resolve_owned(&self, _player: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn set_model(&mut self, _actor: SavedActorId, _path: &str) {}
    fn entities(&self) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn players(&self) -> Vec<SavedActorId> {
        Vec::new()
    }
    // -- Mover support seam (`q2_base_movers::MoverLiveHost` queries
    // the movers adapter forwards: bound think, combat entry, killbox
    // trace, centerprint). All defaulted so existing hosts keep
    // compiling; a stateful host overrides what it models.
    /// Whether the actor has a bound think (`entity.think !== null`:
    /// plat/elevator gates). Defaults to inactive.
    fn think_active(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Combat entry exists (`host.combat.read(victim) !== null` in
    /// `killQ2Box`). Defaults to present, as in `MoverLiveHost`.
    fn has_combat(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Killbox box trace (`host.trace` over the entity box, as in
    /// `MoverLiveHost::trace_box`). Defaults to no hit; hosts
    /// without a trace primitive keep the default.
    fn trace_box(&self, _actor: SavedActorId) -> q2_base_movers::MoverBoxTrace {
        q2_base_movers::MoverBoxTrace::default()
    }
    /// Centerprint (`host.emit({ kind: "centerprint", actor, text })`).
    /// Defaults to the coarse `emit` channel in the presentation-line
    /// format (`q2_runtime`); a stateful host overrides.
    fn centerprint(&mut self, actor: SavedActorId, text: &str) {
        self.emit(&format!("centerprint {} {}", actor.slot, text));
    }
}

/// Adapter: `BaseEntityLiveHost` -> `MoverLiveHost` (superset forwards).
/// `emit_effect` collapses to the coarse `emit` channel by name
/// (origin dropped), as in the scenery adapter; `spawn_text` maps
/// `spawn_value` onto `""`.
struct MoverHostAdapter<'a> {
    host: &'a mut dyn BaseEntityLiveHost,
}

impl<'a> q2_base_movers::MoverLiveHost for MoverHostAdapter<'a> {
    fn now(&self) -> f64 {
        self.host.now()
    }
    fn frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }
    fn random(&mut self) -> f64 {
        self.host.random()
    }
    fn is_player(&self, actor: SavedActorId) -> bool {
        self.host.is_player(actor)
    }
    fn is_monster(&self, actor: SavedActorId) -> bool {
        self.host.is_monster(actor)
    }
    fn can_take_damage(&self, actor: SavedActorId) -> bool {
        self.host.can_take_damage(actor)
    }
    fn health(&self, actor: SavedActorId) -> f64 {
        self.host.health(actor)
    }
    fn body_origin(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.body_origin(actor)
    }
    fn body_bounds(&self, actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        self.host.body_bounds(actor)
    }
    fn damage(&mut self, t: SavedActorId, i: SavedActorId, a: SavedActorId, amt: i32, means: i32) {
        self.host.damage(t, i, a, amt, means)
    }
    fn remove(&mut self, actor: SavedActorId) {
        self.host.remove(actor)
    }
    fn sound(&mut self, actor: SavedActorId, path: &str) {
        self.host.sound(actor, path)
    }
    fn loop_sound(&mut self, actor: SavedActorId, path: &str, start: bool) {
        // `loop` helper emits a loop sound; host has no dedicated loop seam
        // beyond `sound` — encode as diagnostic when needed, but forward:
        let _ = (path, start);
        self.host.sound(actor, path);
    }
    fn set_area_portal(&mut self, style: i32, open: bool) {
        self.host.set_area_portal(style, open)
    }
    fn targets(&self, targetname: &str) -> Vec<SavedActorId> {
        self.host.targets(targetname)
    }
    fn classname(&self, actor: SavedActorId) -> Option<String> {
        self.host.classname(actor)
    }
    fn schedule(&mut self, actor: SavedActorId, think: &str, delay: f64) {
        self.host.schedule(actor, think, delay)
    }
    fn move_to(&mut self, actor: SavedActorId, dest: [f64; 3], done: &str) {
        self.host.move_to(actor, dest, done)
    }
    fn set_health(&mut self, actor: SavedActorId, health: f64) {
        self.host.set_health(actor, health)
    }
    fn set_can_take_damage(&mut self, actor: SavedActorId, can: bool) {
        self.host.set_can_take_damage(actor, can)
    }
    fn diagnostic(&mut self, msg: String) {
        self.host.diagnostic(msg)
    }
    fn set_solid(&mut self, actor: SavedActorId, solid: &str) {
        self.host.set_solid(actor, solid)
    }
    fn set_motion(&mut self, actor: SavedActorId, kind: &str) {
        self.host.set_motion(actor, kind)
    }
    fn set_visible(&mut self, actor: SavedActorId, visible: bool) {
        self.host.set_visible(actor, visible)
    }
    fn show(&mut self, actor: SavedActorId) {
        self.host.show(actor)
    }
    fn set_origin(&mut self, actor: SavedActorId, origin: [f64; 3]) {
        self.host.set_origin(actor, origin)
    }
    fn resume_train_at(&mut self, train: SavedActorId, corner: SavedActorId) -> bool {
        self.host.resume_train_at(train, corner)
    }
    fn get_train_direction(&self, train: SavedActorId) -> [f64; 3] {
        self.host.get_train_direction(train)
    }
    fn pick_target(&self, targetname: &str) -> Option<SavedActorId> {
        self.host.pick_target(targetname)
    }
    fn create_trigger(&mut self, classname: &str) -> Option<SavedActorId> {
        self.host.spawn_entity(classname)
    }
    fn set_enemy(&mut self, actor: SavedActorId, enemy: Option<SavedActorId>) {
        self.host.set_enemy(actor, enemy)
    }
    fn set_bounds(&mut self, actor: SavedActorId, min: [f64; 3], max: [f64; 3]) {
        self.host.set_bounds(actor, min, max)
    }
    fn create_combat(&mut self, actor: SavedActorId, health: f64) {
        self.host.set_health(actor, health);
        self.host.set_can_take_damage(actor, true);
    }
    fn set_use(&mut self, actor: SavedActorId, use_name: Option<&str>) {
        self.host.set_use(actor, use_name)
    }
    fn set_blocked(&mut self, actor: SavedActorId, blocked: Option<&str>) {
        self.host.set_blocked(actor, blocked)
    }
    fn set_touch(&mut self, actor: SavedActorId, touch: Option<&str>) {
        self.host.set_touch(actor, touch)
    }
    fn set_die(&mut self, actor: SavedActorId, die: Option<&str>) {
        self.host.set_die(actor, die)
    }
    fn think_active(&self, actor: SavedActorId) -> bool {
        self.host.think_active(actor)
    }
    fn trace_box(&self, actor: SavedActorId) -> q2_base_movers::MoverBoxTrace {
        self.host.trace_box(actor)
    }
    fn emit_effect(&mut self, effect: &str, _origin: [f64; 3]) {
        self.host.emit(effect)
    }
    fn centerprint(&mut self, actor: SavedActorId, text: &str) {
        self.host.centerprint(actor, text)
    }
    fn spawn_text(&self, actor: SavedActorId, key: &str) -> String {
        self.host.spawn_value(actor, key).unwrap_or_default()
    }
    fn spawn_int(&self, actor: SavedActorId, key: &str) -> i32 {
        self.host.spawn_int(actor, key)
    }
    fn enemy_of(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.host.enemy_of(actor)
    }
    fn body_angles(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.body_angles(actor)
    }
    fn set_angles(&mut self, actor: SavedActorId, angles: [f64; 3]) {
        self.host.set_angles(actor, angles)
    }
    fn has_body(&self, actor: SavedActorId) -> bool {
        self.host.has_body(actor)
    }
    fn has_entity(&self, actor: SavedActorId) -> bool {
        self.host.has_entity(actor)
    }
    fn has_combat(&self, actor: SavedActorId) -> bool {
        self.host.has_combat(actor)
    }
    fn solid_is_none(&self, actor: SavedActorId) -> bool {
        self.host.solid_is_none(actor)
    }
}

/// Adapter: `BaseEntityLiveHost` -> `BaseSceneryLiveHost` (superset
/// forwards). Lossy mappings: effect events carry the name only,
/// radius/point/flags extras are dropped, combat creation keeps
/// health + takedamage, and a missing `useTargets` activator falls
/// back to the actor itself. Methods the scenery trait defaults
/// (body unlink/link, kill box, trace, link) keep those defaults.
struct SceneryHostAdapter<'a> {
    host: &'a mut dyn BaseEntityLiveHost,
}

impl<'a> q2_base_scenery::BaseSceneryLiveHost for SceneryHostAdapter<'a> {
    fn now(&self) -> f64 {
        self.host.now()
    }
    fn frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }
    fn random(&mut self) -> f64 {
        self.host.random()
    }
    fn is_player(&self, actor: SavedActorId) -> bool {
        self.host.is_player(actor)
    }
    fn is_live(&self, actor: SavedActorId) -> bool {
        self.host.is_live(actor)
    }
    fn has_entity(&self, actor: SavedActorId) -> bool {
        self.host.has_entity(actor)
    }
    fn has_body(&self, actor: SavedActorId) -> bool {
        self.host.has_body(actor)
    }
    fn diagnostic(&mut self, msg: String) {
        self.host.diagnostic(msg)
    }
    fn remove(&mut self, actor: SavedActorId) {
        self.host.remove(actor)
    }
    fn show(&mut self, actor: SavedActorId) {
        self.host.show(actor)
    }
    fn schedule(&mut self, actor: SavedActorId, think: &str, delay: f64) {
        self.host.schedule(actor, think, delay)
    }
    fn frame(&self, actor: SavedActorId) -> i32 {
        self.host.frame_of(actor)
    }
    fn set_frame(&mut self, actor: SavedActorId, frame: i32) {
        self.host.set_frame(actor, frame)
    }
    fn body_origin(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.body_origin(actor)
    }
    fn body_angles(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.body_angles(actor)
    }
    fn body_bounds(&self, actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        self.host.body_bounds(actor)
    }
    fn set_origin(&mut self, actor: SavedActorId, origin: [f64; 3]) {
        self.host.set_origin(actor, origin)
    }
    fn set_angles(&mut self, actor: SavedActorId, angles: [f64; 3]) {
        self.host.set_angles(actor, angles)
    }
    fn set_ground(&mut self, actor: SavedActorId, ground: Option<SavedActorId>) {
        self.host.set_ground(actor, ground)
    }
    fn set_velocity(&mut self, actor: SavedActorId, velocity: [f64; 3]) {
        self.host.set_velocity(actor, velocity)
    }
    fn set_angular_velocity(&mut self, actor: SavedActorId, vel: [f64; 3]) {
        self.host.set_angular_velocity(actor, vel)
    }
    fn set_model(&mut self, actor: SavedActorId, path: &str) {
        self.host.set_model(actor, path)
    }
    fn set_bounds(&mut self, actor: SavedActorId, min: [f64; 3], max: [f64; 3]) {
        self.host.set_bounds(actor, min, max)
    }
    fn set_solid(&mut self, actor: SavedActorId, solid: &str) {
        self.host.set_solid(actor, solid)
    }
    fn set_motion(&mut self, actor: SavedActorId, kind: &str) {
        self.host.set_motion(actor, kind)
    }
    fn set_visible(&mut self, actor: SavedActorId, visible: bool) {
        self.host.set_visible(actor, visible)
    }
    fn sound(&mut self, actor: SavedActorId, path: &str) {
        self.host.sound(actor, path)
    }
    fn emit_effect(&mut self, effect: &str, _origin: [f64; 3]) {
        self.host.emit(effect)
    }
    fn radius_damage(
        &mut self,
        actor: SavedActorId,
        attacker: SavedActorId,
        damage: i32,
        _radius: i32,
        means: i32,
    ) {
        self.host
            .radius_damage(self.host.body_origin(actor), actor, damage, attacker, means)
    }
    fn damage(
        &mut self,
        target: SavedActorId,
        inflictor: SavedActorId,
        attacker: SavedActorId,
        amount: i32,
        means: i32,
        _flags: i32,
        _point: [f64; 3],
    ) {
        self.host.damage(target, inflictor, attacker, amount, means)
    }
    fn use_targets(&mut self, actor: SavedActorId, activator: Option<SavedActorId>) {
        self.host.use_targets(actor, activator.unwrap_or(actor))
    }
    fn use_actor(&mut self, actor: SavedActorId, other: SavedActorId, activator: SavedActorId) {
        self.host.use_actor(actor, other, activator)
    }
    fn targets(&self, targetname: &str) -> Vec<SavedActorId> {
        self.host.targets(targetname)
    }
    fn entities(&self) -> Vec<SavedActorId> {
        self.host.entities()
    }
    fn classname(&self, actor: SavedActorId) -> Option<String> {
        self.host.classname(actor)
    }
    fn spawnflags(&self, actor: SavedActorId) -> i32 {
        self.host.spawnflags(actor)
    }
    fn count(&self, actor: SavedActorId) -> i64 {
        self.host.count_of(actor)
    }
    fn set_count(&mut self, actor: SavedActorId, count: i64) {
        self.host.set_count(actor, count)
    }
    fn wait(&self, actor: SavedActorId) -> i64 {
        self.host.wait_of(actor) as i64
    }
    fn set_wait(&mut self, actor: SavedActorId, wait: i64) {
        self.host.set_wait(actor, wait as f64)
    }
    fn target(&self, actor: SavedActorId) -> String {
        self.host.target_of(actor)
    }
    fn set_target(&mut self, actor: SavedActorId, target: &str) {
        self.host.set_target(actor, target)
    }
    fn message(&self, actor: SavedActorId) -> String {
        self.host.message_of(actor)
    }
    fn set_message(&mut self, actor: SavedActorId, message: String) {
        self.host.set_message(actor, message)
    }
    fn enemy(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.host.enemy_of(actor)
    }
    fn set_enemy(&mut self, actor: SavedActorId, enemy: Option<SavedActorId>) {
        self.host.set_enemy(actor, enemy)
    }
    fn activator(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.host.activator_of(actor)
    }
    fn set_activator(&mut self, actor: SavedActorId, activator: Option<SavedActorId>) {
        self.host.set_activator(actor, activator)
    }
    fn owner(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.host.owner_of(actor)
    }
    fn set_owner(&mut self, actor: SavedActorId, owner: Option<SavedActorId>) {
        self.host.set_owner(actor, owner)
    }
    fn damage_field(&self, actor: SavedActorId) -> i32 {
        self.host.damage_field(actor)
    }
    fn set_damage(&mut self, actor: SavedActorId, damage: i32) {
        self.host.set_damage(actor, damage)
    }
    fn speed(&self, actor: SavedActorId) -> f64 {
        self.host.speed_of(actor)
    }
    fn movedir(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.movedir_of(actor)
    }
    fn set_movedir(&mut self, actor: SavedActorId, movedir: [f64; 3]) {
        self.host.set_movedir(actor, movedir)
    }
    fn timestamp(&self, actor: SavedActorId) -> f64 {
        self.host.timestamp_of(actor)
    }
    fn set_timestamp(&mut self, actor: SavedActorId, timestamp: f64) {
        self.host.set_timestamp(actor, timestamp)
    }
    fn spawn_int(&self, actor: SavedActorId, key: &str) -> i32 {
        self.host.spawn_int(actor, key)
    }
    fn spawn_value(&self, actor: SavedActorId, key: &str) -> Option<String> {
        self.host.spawn_value(actor, key)
    }
    fn set_use(&mut self, actor: SavedActorId, use_name: Option<&str>) {
        self.host.set_use(actor, use_name)
    }
    fn set_touch(&mut self, actor: SavedActorId, touch: Option<&str>) {
        self.host.set_touch(actor, touch)
    }
    fn set_die(&mut self, actor: SavedActorId, die: Option<&str>) {
        self.host.set_die(actor, die)
    }
    fn set_prethink(&mut self, actor: SavedActorId, prethink: Option<&str>) {
        self.host.set_think(actor, prethink)
    }
    fn set_skin(&mut self, actor: SavedActorId, skin: i32) {
        self.host.set_skin(actor, skin)
    }
    fn set_effects(&mut self, actor: SavedActorId, effects: i32) {
        self.host.set_effects(actor, effects)
    }
    fn or_effects(&mut self, actor: SavedActorId, bits: i32) {
        self.host
            .set_effects(actor, self.host.effects_of(actor) | bits)
    }
    fn set_render_flags(&mut self, actor: SavedActorId, flags: i32) {
        self.host.set_render_flags(actor, flags)
    }
    fn or_render_flags(&mut self, actor: SavedActorId, bits: i32) {
        self.host
            .set_render_flags(actor, self.host.render_flags_of(actor) | bits)
    }
    fn or_flags(&mut self, actor: SavedActorId, bits: i32) {
        self.host.set_flags(actor, self.host.flags_of(actor) | bits)
    }
    fn or_server_flags(&mut self, actor: SavedActorId, bits: i32) {
        self.host
            .set_actor_server_flags(actor, self.host.actor_server_flags(actor) | bits)
    }
    fn create_entity(&mut self, classname: &str) -> Option<SavedActorId> {
        self.host.spawn_entity(classname)
    }
    fn local_time(&self) -> (i32, i32, i32) {
        self.host.local_time()
    }
    fn teleport_player(&mut self, player: SavedActorId, origin: [f64; 3], angles: [f64; 3]) {
        self.host.teleport_player(player, origin, angles)
    }
    fn get_train_direction(&self, train: SavedActorId) -> [f64; 3] {
        self.host.get_train_direction(train)
    }
    fn edition_rerelease(&self) -> bool {
        self.host.edition_rerelease()
    }
    fn resolve_owned(&self, player: SavedActorId) -> Option<SavedActorId> {
        self.host.resolve_owned(player)
    }
    fn write_body(
        &mut self,
        actor: SavedActorId,
        origin: [f64; 3],
        velocity: [f64; 3],
        angles: [f64; 3],
    ) {
        self.host.set_origin(actor, origin);
        self.host.set_velocity(actor, velocity);
        self.host.set_angles(actor, angles);
    }
    fn create_combat(&mut self, actor: SavedActorId, health: f64, _mass: f64, _invulnerable: bool) {
        self.host.set_health(actor, health);
        self.host.set_can_take_damage(actor, true);
    }
}

/// Adapter: `BaseEntityLiveHost` -> `TargetsLiveHost` (superset
/// forwards). Structured events collapse to the coarse `emit`
/// channel by name; damage extras are dropped with a missing
/// attacker falling back to the inflictor. The laser trace keeps
/// the trait default (no hit): this host seam has no trace
/// primitive to forward to.
struct TargetsHostAdapter<'a> {
    host: &'a mut dyn BaseEntityLiveHost,
}

impl<'a> q2_targets_live::TargetsLiveHost for TargetsHostAdapter<'a> {
    fn now(&self) -> f64 {
        self.host.now()
    }
    fn frame_seconds(&self) -> f64 {
        self.host.frame_seconds()
    }
    fn random(&mut self) -> f64 {
        self.host.random()
    }
    fn body_origin(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.body_origin(actor)
    }
    fn body_angles(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.body_angles(actor)
    }
    fn target_body(&self, actor: SavedActorId) -> Option<q2_targets_live::LaserTargetBody> {
        if !self.host.has_body(actor) {
            None
        } else {
            let (min, max) = self.host.body_bounds(actor);
            Some(q2_targets_live::LaserTargetBody {
                origin: self.host.body_origin(actor),
                min,
                max,
            })
        }
    }
    fn movedir_of(&self, actor: SavedActorId) -> [f64; 3] {
        self.host.movedir_of(actor)
    }
    fn spawnflags_of(&self, actor: SavedActorId) -> i32 {
        self.host.spawnflags(actor)
    }
    fn damage_of(&self, actor: SavedActorId) -> i32 {
        self.host.damage_field(actor)
    }
    fn frame_of(&self, actor: SavedActorId) -> i32 {
        self.host.frame_of(actor)
    }
    fn skin_of(&self, actor: SavedActorId) -> i32 {
        self.host.skin_of(actor)
    }
    fn render_flags_of(&self, actor: SavedActorId) -> i32 {
        self.host.render_flags_of(actor)
    }
    fn speed_of(&self, actor: SavedActorId) -> f64 {
        self.host.speed_of(actor)
    }
    fn timestamp_of(&self, actor: SavedActorId) -> f64 {
        self.host.timestamp_of(actor)
    }
    fn wait_of(&self, actor: SavedActorId) -> f64 {
        self.host.wait_of(actor)
    }
    fn count_of(&self, actor: SavedActorId) -> i32 {
        self.host.count_of(actor) as i32
    }
    fn delay_of(&self, actor: SavedActorId) -> f64 {
        self.host.spawn_float(actor, "delay")
    }
    fn enemy_of(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.host.enemy_of(actor)
    }
    fn activator_of(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.host.activator_of(actor)
    }
    fn target_of(&self, actor: SavedActorId) -> String {
        self.host.target_of(actor)
    }
    fn message_of(&self, actor: SavedActorId) -> String {
        self.host.message_of(actor)
    }
    fn spawn_style_of(&self, actor: SavedActorId) -> i32 {
        self.host.spawn_int(actor, "style")
    }
    fn classname_of(&self, actor: SavedActorId) -> Option<String> {
        self.host.classname(actor)
    }
    fn motion_of(&self, actor: SavedActorId) -> String {
        self.host.motion_of(actor)
    }
    fn has_entity(&self, actor: SavedActorId) -> bool {
        self.host.has_entity(actor)
    }
    fn is_monster(&self, actor: SavedActorId) -> bool {
        self.host.is_monster(actor)
    }
    fn is_player(&self, actor: SavedActorId) -> bool {
        self.host.is_player(actor)
    }
    fn can_take_damage(&self, actor: SavedActorId) -> bool {
        self.host.can_take_damage(actor)
    }
    fn targets(&self, targetname: &str) -> Vec<SavedActorId> {
        self.host.targets(targetname)
    }
    fn players(&self) -> Vec<SavedActorId> {
        self.host.players()
    }
    fn player_body_velocity(&self, player: SavedActorId) -> Option<[f64; 3]> {
        if self.host.has_body(player) {
            Some(self.host.body_velocity(player))
        } else {
            None
        }
    }
    fn player_ground(&self, player: SavedActorId) -> Option<SavedActorId> {
        self.host.body_ground(player)
    }
    fn resolve_owned(&self, player: SavedActorId) -> Option<SavedActorId> {
        self.host.resolve_owned(player)
    }
    fn edition_classic(&self) -> bool {
        !self.host.edition_rerelease()
    }
    fn deathmatch(&self) -> bool {
        self.host.deathmatch()
    }
    fn server_flags(&self) -> i32 {
        self.host.server_flags()
    }
    fn set_movedir(&mut self, actor: SavedActorId, movedir: [f64; 3]) {
        self.host.set_movedir(actor, movedir)
    }
    fn set_spawnflags(&mut self, actor: SavedActorId, flags: i32) {
        self.host.set_spawnflags(actor, flags)
    }
    fn set_visible(&mut self, actor: SavedActorId, visible: bool) {
        self.host.set_visible(actor, visible)
    }
    fn set_frame(&mut self, actor: SavedActorId, frame: i32) {
        self.host.set_frame(actor, frame)
    }
    fn set_skin(&mut self, actor: SavedActorId, skin: i32) {
        self.host.set_skin(actor, skin)
    }
    fn set_render_flags(&mut self, actor: SavedActorId, flags: i32) {
        self.host.set_render_flags(actor, flags)
    }
    fn set_damage(&mut self, actor: SavedActorId, damage: i32) {
        self.host.set_damage(actor, damage)
    }
    fn set_speed(&mut self, actor: SavedActorId, speed: f64) {
        self.host.set_speed(actor, speed)
    }
    fn set_use(&mut self, actor: SavedActorId, use_name: Option<&str>) {
        self.host.set_use(actor, use_name)
    }
    fn set_angles(&mut self, actor: SavedActorId, angles: [f64; 3]) {
        self.host.set_angles(actor, angles)
    }
    fn set_bounds(&mut self, actor: SavedActorId, min: [f64; 3], max: [f64; 3]) {
        self.host.set_bounds(actor, min, max)
    }
    fn set_enemy(&mut self, actor: SavedActorId, enemy: Option<SavedActorId>) {
        self.host.set_enemy(actor, enemy)
    }
    fn set_activator(&mut self, actor: SavedActorId, activator: Option<SavedActorId>) {
        self.host.set_activator(actor, activator)
    }
    fn set_timestamp(&mut self, actor: SavedActorId, ts: f64) {
        self.host.set_timestamp(actor, ts)
    }
    fn set_wait(&mut self, actor: SavedActorId, wait: f64) {
        self.host.set_wait(actor, wait)
    }
    fn set_count(&mut self, actor: SavedActorId, count: i32) {
        self.host.set_count(actor, count as i64)
    }
    fn set_velocity(&mut self, actor: SavedActorId, velocity: [f64; 3]) {
        self.host.set_velocity(actor, velocity)
    }
    fn set_ground(&mut self, actor: SavedActorId, ground: Option<SavedActorId>) {
        self.host.set_ground(actor, ground)
    }
    fn set_motion(&mut self, actor: SavedActorId, kind: &str) {
        self.host.set_motion(actor, kind)
    }
    fn set_server_flags(&mut self, flags: i32) {
        self.host.set_server_flags(flags)
    }
    fn deal_damage(
        &mut self,
        target: SavedActorId,
        inflictor: SavedActorId,
        attacker: Option<SavedActorId>,
        amount: i32,
        _knockback: i32,
        _direction: [f64; 3],
        _point: [f64; 3],
        _normal: [f64; 3],
        means: i32,
        _flags: i32,
    ) {
        self.host.damage(
            target,
            inflictor,
            attacker.unwrap_or(inflictor),
            amount,
            means,
        )
    }
    fn emit_laser_beam(
        &mut self,
        _actor: SavedActorId,
        _start: [f64; 3],
        _end: [f64; 3],
        _width: i32,
        _color: i32,
        _visible: bool,
    ) {
        self.host.emit("beam")
    }
    fn emit_laser_sparks(
        &mut self,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _count: i32,
        _color: i32,
    ) {
        self.host.emit("q2:laser-sparks")
    }
    fn emit_visibility(&mut self, _actor: SavedActorId, _visible: bool) {
        self.host.emit("visibility")
    }
    fn emit_lightstyle(&mut self, _style: i32, _pattern: char) {
        self.host.emit("lightstyle")
    }
    fn emit_temp_effect(&mut self, effect: &str, _origin: [f64; 3]) {
        self.host.emit(effect)
    }
    fn schedule(&mut self, actor: SavedActorId, think: &str, delay: f64) {
        self.host.schedule(actor, think, delay)
    }
    fn cancel(&mut self, actor: SavedActorId) {
        self.host.cancel(actor)
    }
    fn remove(&mut self, actor: SavedActorId) {
        self.host.remove(actor)
    }
    fn sound(&mut self, actor: SavedActorId, path: &str) {
        self.host.sound(actor, path)
    }
    fn diagnostic(&mut self, msg: String) {
        self.host.diagnostic(msg)
    }
    fn use_targets(&mut self, actor: SavedActorId, activator: SavedActorId) {
        self.host.use_targets(actor, activator)
    }
    fn spawn_entity(
        &mut self,
        classname: &str,
        _origin: &str,
        _angles: &str,
    ) -> Option<SavedActorId> {
        self.host.spawn_entity(classname)
    }
    fn is_live(&self, actor: SavedActorId) -> bool {
        self.host.is_live(actor)
    }
    fn fire_blaster(
        &mut self,
        actor: SavedActorId,
        origin: [f64; 3],
        movedir: [f64; 3],
        damage: i32,
        speed: f64,
        effects: i32,
        hyper: bool,
        means: i32,
    ) {
        self.host
            .fire_blaster(actor, origin, movedir, damage, speed, effects, hyper, means)
    }
}

/// Minimal world seam for the base-entity live layer over a monster
/// host (`Q2GameServices` movement/scheduling/firing subset the
/// monster director's `Q2MonsterHost` cannot supply: linear
/// `move_to`, think `schedule`/`cancel`, presentation `emit`/`show`/
/// `set_visible`, entity writes such as `set_solid`/`set_motion`/
/// `set_use`/`set_touch`, damage/removal, target firing via
/// `use_targets`/`spawn_entity`/`fire_blaster`/`fire_rocket`).
///
/// This trait is the host-shaped remainder of `BaseEntityLiveHost`
/// after the `Q2MonsterHost`-supplied queries. Every method defaults
/// to the matching `BaseEntityLiveHost` documented default (zero /
/// empty / false / `None` / no-op) so a host that does not model a
/// capability degrades exactly as it would against a default
/// `BaseEntityLiveHost` — never to an invented truth value.
/// Implementations that want real base-entity spawn execution
/// override the writes they model (movement, scheduling, solid/
/// motion, use/touch bindings, damage, removal, spawn, firing).
/// Actors use the `SavedActorId` space shared with
/// `BaseEntityLiveHost`.
pub trait BaseEntityWorldSeam {
    // -- Queries (reads the monster host has no equivalent for) --
    fn can_take_damage(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn body_ground(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn targets(&self, _targetname: &str) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn damage_field(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn local_time(&self) -> (i32, i32, i32) {
        (12, 0, 0)
    }
    fn server_flags(&self) -> i32 {
        0
    }
    fn movedir_of(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn speed_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn timestamp_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn gravity_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn solid_is_none(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn flags_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn actor_server_flags(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn has_body(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn has_entity(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn motion_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn accel_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn decel_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn frame_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn render_flags_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn effects_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn enemy_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn activator_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn wait_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn count_of(&self, _actor: SavedActorId) -> i64 {
        0
    }
    /// Entity `count` write (`entity.count`: earthquake deadline and
    /// clock seed read through `count_of` above). Defaults to no-op
    /// so existing seams keep compiling; a stateful seam overrides
    /// it so `set_count`/`count_of` round-trip (the earthquake and
    /// clock spawns write the authored default here).
    fn set_count(&mut self, _actor: SavedActorId, _count: i64) {}
    fn think_active(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn has_combat(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn trace_box(&self, _actor: SavedActorId) -> q2_base_movers::MoverBoxTrace {
        q2_base_movers::MoverBoxTrace::default()
    }
    fn entities(&self) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn resolve_owned(&self, _player: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn get_train_direction(&self, _train: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn monster_context(&self, _actor: SavedActorId) -> Option<()> {
        None
    }
    // -- Writes (movement, scheduling, presentation, entity fields) --
    fn damage(
        &mut self,
        _t: SavedActorId,
        _i: SavedActorId,
        _a: SavedActorId,
        _amt: i32,
        _means: i32,
    ) {
    }
    fn radius_damage(
        &mut self,
        _o: [f64; 3],
        _i: SavedActorId,
        _amt: i32,
        _a: SavedActorId,
        _means: i32,
    ) {
    }
    fn damage_flagged(
        &mut self,
        t: SavedActorId,
        i: SavedActorId,
        a: SavedActorId,
        amt: i32,
        means: i32,
        _flags: i32,
    ) {
        self.damage(t, i, a, amt, means)
    }
    fn remove(&mut self, _actor: SavedActorId) {}
    fn emit(&mut self, _event: &str) {}
    fn schedule(&mut self, _actor: SavedActorId, _think: &str, _delay: f64) {}
    fn cancel(&mut self, _actor: SavedActorId) {}
    fn move_to(&mut self, _actor: SavedActorId, _dest: [f64; 3], _done: &str) {}
    fn set_solid(&mut self, _actor: SavedActorId, _solid: &str) {}
    fn set_motion(&mut self, _actor: SavedActorId, _kind: &str) {}
    fn set_visible(&mut self, _actor: SavedActorId, _visible: bool) {}
    fn show(&mut self, _actor: SavedActorId) {}
    fn set_origin(&mut self, _actor: SavedActorId, _origin: [f64; 3]) {}
    fn set_velocity(&mut self, _actor: SavedActorId, _velocity: [f64; 3]) {}
    fn set_angles(&mut self, _actor: SavedActorId, _angles: [f64; 3]) {}
    fn set_angular_velocity(&mut self, _actor: SavedActorId, _vel: [f64; 3]) {}
    fn set_frame(&mut self, _actor: SavedActorId, _frame: i32) {}
    fn set_can_take_damage(&mut self, _actor: SavedActorId, _can: bool) {}
    fn set_enemy(&mut self, _actor: SavedActorId, _enemy: Option<SavedActorId>) {}
    fn set_activator(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    fn set_owner(&mut self, _actor: SavedActorId, _owner: Option<SavedActorId>) {}
    fn set_targetname(&mut self, _actor: SavedActorId, _name: &str) {}
    fn set_message(&mut self, _actor: SavedActorId, _msg: String) {}
    fn set_movedir(&mut self, _actor: SavedActorId, _movedir: [f64; 3]) {}
    fn set_timestamp(&mut self, _actor: SavedActorId, _ts: f64) {}
    fn set_wait(&mut self, _actor: SavedActorId, _wait: f64) {}
    fn set_speed(&mut self, _actor: SavedActorId, _speed: f64) {}
    fn set_damage(&mut self, _actor: SavedActorId, _damage: i32) {}
    fn set_spawnflags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_gravity(&mut self, _actor: SavedActorId, _gravity: f64) {}
    fn set_effects(&mut self, _actor: SavedActorId, _effects: i32) {}
    fn set_use(&mut self, _actor: SavedActorId, _use: Option<&str>) {}
    fn set_touch(&mut self, _actor: SavedActorId, _touch: Option<&str>) {}
    fn set_blocked(&mut self, _actor: SavedActorId, _blocked: Option<&str>) {}
    fn set_think(&mut self, _actor: SavedActorId, _think: Option<&str>) {}
    fn set_die(&mut self, _actor: SavedActorId, _die: Option<&str>) {}
    fn set_area_portal(&mut self, _portal: i32, _open: bool) {}
    fn set_server_flags(&mut self, _flags: i32) {}
    fn set_actor_server_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_render_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_target(&mut self, _actor: SavedActorId, _target: &str) {}
    fn set_model(&mut self, _actor: SavedActorId, _path: &str) {}
    fn set_ground(&mut self, _actor: SavedActorId, _ground: Option<SavedActorId>) {}
    fn set_bounds(&mut self, _actor: SavedActorId, _min: [f64; 3], _max: [f64; 3]) {}
    fn teleport_player(&mut self, _player: SavedActorId, _origin: [f64; 3], _angles: [f64; 3]) {}
    fn player_push(&mut self, _player: SavedActorId, _velocity: [f64; 3]) {}
    fn set_actor_gravity(&mut self, _actor: SavedActorId, _gravity: f64) {}
    fn use_targets(&mut self, _actor: SavedActorId, _activator: SavedActorId) {}
    fn spawn_entity(&mut self, _classname: &str) -> Option<SavedActorId> {
        None
    }
    fn resume_train_at(&mut self, _train: SavedActorId, _corner: SavedActorId) -> bool {
        false
    }
    fn fire_blaster(
        &mut self,
        _actor: SavedActorId,
        _origin: [f64; 3],
        _movedir: [f64; 3],
        _damage: i32,
        _speed: f64,
        _effects: i32,
        _hyper: bool,
        _means: i32,
    ) {
    }
    fn fire_rocket(
        &mut self,
        _actor: SavedActorId,
        _origin: [f64; 3],
        _forward: [f64; 3],
        _damage: i32,
        _speed: f64,
        _radius: f64,
        _radius_damage: f64,
    ) {
    }
    fn resume_monster(&mut self, _actor: SavedActorId) {}
}

/// Adapter: (`Q2MonsterHost` + `BaseEntityWorldSeam`) ->
/// `BaseEntityLiveHost` (the mirror of `MoverHostAdapter`'s shape).
///
/// The monster director (`q2_monster_director`) speaks `u32` actor
/// ids with no generation; this adapter maps them onto the
/// `SavedActorId` space as `slot = actor as i32, generation = 0` and
/// back. Generation is therefore lost across the boundary —
/// documented here so a caller does not expect a saved-actor
/// round-trip through the director to preserve it.
///
/// Forwarding policy: every query the monster host can answer is
/// answered from it with real work (`now`, `is_player`, `health`,
/// `origin`/`bounds`/`velocity`, `spawnflags`, `classname`,
/// `targetname`/`target`/`message`, `owner`, `skin`, `players`,
/// `pick_combat_target` for `pick_target`, `skill`, `deathmatch`,
/// `edition_rerelease`, `spawn_field` for the `spawn_*` reads,
/// `set_health`/`set_skin`/`set_count`, sound via `emit_sound`,
/// `diagnostic`). Everything without a monster-side pair —
/// movement, scheduling, damage, removal, presentation, target
/// firing, spawns, `can_take_damage` (write/read ride the seam
/// together since the director has no read) — forwards to the world
/// seam, whose documented
/// defaults are the `BaseEntityLiveHost` defaults. No call answers
/// with an invented truth value: a seam that does not model a
/// capability degrades to the same zero/empty/false/`None` the
/// trait documents.
///
/// Lossy mappings (documented, following the sibling adapters):
/// `body_angles` reconstructs `[0, body_yaw, 0]` (the director has
/// no full angles); `classname` wraps the director's `String` in
/// `Some` (empty string means unclaimed); `spawn_value`
/// stringifies the numeric `spawn_field` (non-numeric authored
/// strings have no monster-side representation); `spawn_entity`
/// rides the world seam, never the director's `summon_monster`
/// (summoning a monster for scenery gibs or temp entities would be
/// wrong); `set_count` writes through both the director's setter
/// and the world seam while `count_of` reads through the world seam
/// (the director holds no count getter), so a stateful seam
/// round-trips the earthquake/clock default.
pub struct MonsterBaseHostAdapter<'a> {
    pub monster: &'a mut dyn crate::q2_monster_director::Q2MonsterHost,
    pub world: &'a mut dyn BaseEntityWorldSeam,
}

fn monster_slot(actor: SavedActorId) -> u32 {
    actor.slot as u32
}

fn monster_actor(actor: u32) -> SavedActorId {
    SavedActorId {
        slot: actor as i32,
        generation: 0,
    }
}

impl<'a> MonsterBaseHostAdapter<'a> {
    pub fn new(
        monster: &'a mut dyn crate::q2_monster_director::Q2MonsterHost,
        world: &'a mut dyn BaseEntityWorldSeam,
    ) -> Self {
        Self { monster, world }
    }
}

impl<'a> BaseEntityLiveHost for MonsterBaseHostAdapter<'a> {
    fn now(&self) -> f64 {
        self.monster.now()
    }
    fn frame_seconds(&self) -> f64 {
        self.monster.frame_seconds()
    }
    fn random(&mut self) -> f64 {
        self.monster.random()
    }
    fn is_player(&self, actor: SavedActorId) -> bool {
        self.monster.is_player(monster_slot(actor))
    }
    fn is_monster(&self, actor: SavedActorId) -> bool {
        self.monster.is_monster(monster_slot(actor))
    }
    fn is_live(&self, actor: SavedActorId) -> bool {
        self.monster.is_live(monster_slot(actor))
    }
    fn health(&self, actor: SavedActorId) -> f64 {
        self.monster.health(monster_slot(actor))
    }
    fn max_health(&self, actor: SavedActorId) -> f64 {
        self.monster.max_health_of(monster_slot(actor))
    }
    fn can_take_damage(&self, actor: SavedActorId) -> bool {
        self.world.can_take_damage(actor)
    }
    fn body_origin(&self, actor: SavedActorId) -> [f64; 3] {
        self.monster.origin(monster_slot(actor))
    }
    fn body_angles(&self, actor: SavedActorId) -> [f64; 3] {
        [0.0, self.monster.body_yaw(monster_slot(actor)), 0.0]
    }
    fn body_bounds(&self, actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        self.monster.bounds(monster_slot(actor))
    }
    fn body_velocity(&self, actor: SavedActorId) -> [f64; 3] {
        self.monster.velocity(monster_slot(actor))
    }
    fn body_ground(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.world.body_ground(actor)
    }
    fn view_height(&self, actor: SavedActorId) -> f64 {
        self.monster.view_height(monster_slot(actor))
    }
    fn damage(&mut self, t: SavedActorId, i: SavedActorId, a: SavedActorId, amt: i32, means: i32) {
        self.world.damage(t, i, a, amt, means)
    }
    fn radius_damage(
        &mut self,
        origin: [f64; 3],
        inflictor: SavedActorId,
        amount: i32,
        attacker: SavedActorId,
        means: i32,
    ) {
        self.world
            .radius_damage(origin, inflictor, amount, attacker, means)
    }
    fn damage_flagged(
        &mut self,
        target: SavedActorId,
        inflictor: SavedActorId,
        attacker: SavedActorId,
        amount: i32,
        means: i32,
        flags: i32,
    ) {
        self.world
            .damage_flagged(target, inflictor, attacker, amount, means, flags)
    }
    fn remove(&mut self, actor: SavedActorId) {
        self.world.remove(actor)
    }
    fn sound(&mut self, actor: SavedActorId, path: &str) {
        self.monster.emit_sound(monster_slot(actor), path)
    }
    fn emit(&mut self, event: &str) {
        self.world.emit(event)
    }
    fn schedule(&mut self, actor: SavedActorId, think: &str, delay: f64) {
        self.world.schedule(actor, think, delay)
    }
    fn cancel(&mut self, actor: SavedActorId) {
        self.world.cancel(actor)
    }
    fn move_to(&mut self, actor: SavedActorId, dest: [f64; 3], done: &str) {
        self.world.move_to(actor, dest, done)
    }
    fn set_solid(&mut self, actor: SavedActorId, solid: &str) {
        self.world.set_solid(actor, solid)
    }
    fn set_motion(&mut self, actor: SavedActorId, kind: &str) {
        self.world.set_motion(actor, kind)
    }
    fn set_visible(&mut self, actor: SavedActorId, visible: bool) {
        self.world.set_visible(actor, visible)
    }
    fn show(&mut self, actor: SavedActorId) {
        self.world.show(actor)
    }
    fn set_origin(&mut self, actor: SavedActorId, origin: [f64; 3]) {
        self.world.set_origin(actor, origin)
    }
    fn set_velocity(&mut self, actor: SavedActorId, velocity: [f64; 3]) {
        self.world.set_velocity(actor, velocity)
    }
    fn set_angles(&mut self, actor: SavedActorId, angles: [f64; 3]) {
        self.world.set_angles(actor, angles)
    }
    fn set_angular_velocity(&mut self, actor: SavedActorId, vel: [f64; 3]) {
        self.world.set_angular_velocity(actor, vel)
    }
    fn set_frame(&mut self, actor: SavedActorId, frame: i32) {
        self.world.set_frame(actor, frame)
    }
    fn set_health(&mut self, actor: SavedActorId, health: f64) {
        self.monster.set_health(monster_slot(actor), health)
    }
    fn set_can_take_damage(&mut self, actor: SavedActorId, can: bool) {
        self.world.set_can_take_damage(actor, can)
    }
    fn set_enemy(&mut self, actor: SavedActorId, enemy: Option<SavedActorId>) {
        self.world.set_enemy(actor, enemy)
    }
    fn set_activator(&mut self, actor: SavedActorId, activator: Option<SavedActorId>) {
        self.world.set_activator(actor, activator)
    }
    fn set_owner(&mut self, actor: SavedActorId, owner: Option<SavedActorId>) {
        self.world.set_owner(actor, owner)
    }
    fn set_targetname(&mut self, actor: SavedActorId, name: &str) {
        self.world.set_targetname(actor, name)
    }
    fn set_message(&mut self, actor: SavedActorId, msg: String) {
        self.world.set_message(actor, msg)
    }
    fn set_movedir(&mut self, actor: SavedActorId, movedir: [f64; 3]) {
        self.world.set_movedir(actor, movedir)
    }
    fn set_timestamp(&mut self, actor: SavedActorId, ts: f64) {
        self.world.set_timestamp(actor, ts)
    }
    fn set_wait(&mut self, actor: SavedActorId, wait: f64) {
        self.world.set_wait(actor, wait)
    }
    fn set_speed(&mut self, actor: SavedActorId, speed: f64) {
        self.world.set_speed(actor, speed)
    }
    fn set_damage(&mut self, actor: SavedActorId, damage: i32) {
        self.world.set_damage(actor, damage)
    }
    fn set_spawnflags(&mut self, actor: SavedActorId, flags: i32) {
        self.world.set_spawnflags(actor, flags)
    }
    fn set_gravity(&mut self, actor: SavedActorId, gravity: f64) {
        self.world.set_gravity(actor, gravity)
    }
    fn set_effects(&mut self, actor: SavedActorId, effects: i32) {
        self.world.set_effects(actor, effects)
    }
    fn set_skin(&mut self, actor: SavedActorId, skin: i32) {
        self.monster.set_skin(monster_slot(actor), skin)
    }
    fn set_use(&mut self, actor: SavedActorId, use_name: Option<&str>) {
        self.world.set_use(actor, use_name)
    }
    fn set_touch(&mut self, actor: SavedActorId, touch: Option<&str>) {
        self.world.set_touch(actor, touch)
    }
    fn set_blocked(&mut self, actor: SavedActorId, blocked: Option<&str>) {
        self.world.set_blocked(actor, blocked)
    }
    fn set_think(&mut self, actor: SavedActorId, think: Option<&str>) {
        self.world.set_think(actor, think)
    }
    fn diagnostic(&mut self, msg: String) {
        self.monster.diagnostic(&msg)
    }
    fn set_area_portal(&mut self, portal: i32, open: bool) {
        self.world.set_area_portal(portal, open)
    }
    fn targets(&self, targetname: &str) -> Vec<SavedActorId> {
        self.world.targets(targetname)
    }
    fn pick_target(&self, targetname: &str) -> Option<SavedActorId> {
        self.monster
            .pick_combat_target(targetname)
            .map(monster_actor)
    }
    fn classname(&self, actor: SavedActorId) -> Option<String> {
        let name = self.monster.classname(monster_slot(actor));
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }
    fn spawnflags(&self, actor: SavedActorId) -> i32 {
        self.monster.spawnflags(monster_slot(actor))
    }
    fn damage_field(&self, actor: SavedActorId) -> i32 {
        self.world.damage_field(actor)
    }
    fn targetname(&self, actor: SavedActorId) -> String {
        self.monster.targetname_of(monster_slot(actor))
    }
    fn local_time(&self) -> (i32, i32, i32) {
        self.world.local_time()
    }
    fn teleport_player(&mut self, player: SavedActorId, origin: [f64; 3], angles: [f64; 3]) {
        self.world.teleport_player(player, origin, angles)
    }
    fn player_push(&mut self, player: SavedActorId, velocity: [f64; 3]) {
        self.world.player_push(player, velocity)
    }
    fn set_actor_gravity(&mut self, actor: SavedActorId, gravity: f64) {
        self.world.set_actor_gravity(actor, gravity)
    }
    fn use_targets(&mut self, actor: SavedActorId, activator: SavedActorId) {
        self.world.use_targets(actor, activator)
    }
    fn spawn_entity(&mut self, classname: &str) -> Option<SavedActorId> {
        self.world.spawn_entity(classname)
    }
    fn edition_rerelease(&self) -> bool {
        self.monster.edition_rerelease()
    }
    fn deathmatch(&self) -> bool {
        self.monster.deathmatch()
    }
    fn skill(&self) -> i32 {
        self.monster.skill()
    }
    fn server_flags(&self) -> i32 {
        self.world.server_flags()
    }
    fn set_server_flags(&mut self, flags: i32) {
        self.world.set_server_flags(flags)
    }
    fn resume_train_at(&mut self, train: SavedActorId, corner: SavedActorId) -> bool {
        self.world.resume_train_at(train, corner)
    }
    fn get_train_direction(&self, train: SavedActorId) -> [f64; 3] {
        self.world.get_train_direction(train)
    }
    fn fire_blaster(
        &mut self,
        actor: SavedActorId,
        origin: [f64; 3],
        movedir: [f64; 3],
        damage: i32,
        speed: f64,
        effects: i32,
        hyper: bool,
        means: i32,
    ) {
        self.world
            .fire_blaster(actor, origin, movedir, damage, speed, effects, hyper, means)
    }
    fn fire_rocket(
        &mut self,
        actor: SavedActorId,
        origin: [f64; 3],
        forward: [f64; 3],
        damage: i32,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) {
        self.world
            .fire_rocket(actor, origin, forward, damage, speed, radius, radius_damage)
    }
    fn monster_context(&self, actor: SavedActorId) -> Option<()> {
        self.world.monster_context(actor)
    }
    fn resume_monster(&mut self, actor: SavedActorId) {
        self.world.resume_monster(actor)
    }
    fn movedir_of(&self, actor: SavedActorId) -> [f64; 3] {
        self.world.movedir_of(actor)
    }
    fn speed_of(&self, actor: SavedActorId) -> f64 {
        self.world.speed_of(actor)
    }
    fn timestamp_of(&self, actor: SavedActorId) -> f64 {
        self.world.timestamp_of(actor)
    }
    fn gravity_of(&self, actor: SavedActorId) -> f64 {
        self.world.gravity_of(actor)
    }
    fn solid_is_none(&self, actor: SavedActorId) -> bool {
        self.world.solid_is_none(actor)
    }
    fn flags_of(&self, actor: SavedActorId) -> i32 {
        self.world.flags_of(actor)
    }
    fn actor_server_flags(&self, actor: SavedActorId) -> i32 {
        self.world.actor_server_flags(actor)
    }
    fn has_body(&self, actor: SavedActorId) -> bool {
        self.world.has_body(actor)
    }
    fn has_entity(&self, actor: SavedActorId) -> bool {
        self.world.has_entity(actor)
    }
    fn motion_of(&self, actor: SavedActorId) -> String {
        self.world.motion_of(actor)
    }
    fn set_ground(&mut self, actor: SavedActorId, ground: Option<SavedActorId>) {
        self.world.set_ground(actor, ground)
    }
    fn spawn_has(&self, actor: SavedActorId, key: &str) -> bool {
        self.monster.spawn_field(monster_slot(actor), key).is_some()
    }
    fn spawn_int(&self, actor: SavedActorId, key: &str) -> i32 {
        self.monster
            .spawn_field(monster_slot(actor), key)
            .map(|v| v as i32)
            .unwrap_or(0)
    }
    fn spawn_float(&self, actor: SavedActorId, key: &str) -> f64 {
        self.monster
            .spawn_field(monster_slot(actor), key)
            .unwrap_or(0.0)
    }
    fn target_of(&self, actor: SavedActorId) -> String {
        self.monster.target_of(monster_slot(actor))
    }
    fn message_of(&self, actor: SavedActorId) -> String {
        self.monster.message_of(monster_slot(actor))
    }
    fn accel_of(&self, actor: SavedActorId) -> f64 {
        self.world.accel_of(actor)
    }
    fn decel_of(&self, actor: SavedActorId) -> f64 {
        self.world.decel_of(actor)
    }
    fn set_bounds(&mut self, actor: SavedActorId, min: [f64; 3], max: [f64; 3]) {
        self.world.set_bounds(actor, min, max)
    }
    fn frame_of(&self, actor: SavedActorId) -> i32 {
        self.world.frame_of(actor)
    }
    fn skin_of(&self, actor: SavedActorId) -> i32 {
        self.monster.skin_of(monster_slot(actor))
    }
    fn render_flags_of(&self, actor: SavedActorId) -> i32 {
        self.world.render_flags_of(actor)
    }
    fn set_render_flags(&mut self, actor: SavedActorId, flags: i32) {
        self.world.set_render_flags(actor, flags)
    }
    fn enemy_of(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.world.enemy_of(actor)
    }
    fn activator_of(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.world.activator_of(actor)
    }
    fn owner_of(&self, actor: SavedActorId) -> Option<SavedActorId> {
        self.monster
            .owner_of(monster_slot(actor))
            .map(monster_actor)
    }
    fn count_of(&self, actor: SavedActorId) -> i64 {
        self.world.count_of(actor)
    }
    fn set_count(&mut self, actor: SavedActorId, count: i64) {
        // `count_of` reads through the world seam, so the write rides
        // both owners: the director setter (back-compat for hosts
        // that track monster counts) and the seam (so a stateful
        // seam round-trips the earthquake/clock default).
        self.monster.set_count(monster_slot(actor), count as i32);
        self.world.set_count(actor, count);
    }
    fn wait_of(&self, actor: SavedActorId) -> f64 {
        self.world.wait_of(actor)
    }
    fn set_target(&mut self, actor: SavedActorId, target: &str) {
        self.world.set_target(actor, target)
    }
    fn spawn_value(&self, actor: SavedActorId, key: &str) -> Option<String> {
        self.monster
            .spawn_field(monster_slot(actor), key)
            .map(|v| v.to_string())
    }
    fn effects_of(&self, actor: SavedActorId) -> i32 {
        self.world.effects_of(actor)
    }
    fn set_flags(&mut self, actor: SavedActorId, flags: i32) {
        self.world.set_flags(actor, flags)
    }
    fn set_actor_server_flags(&mut self, actor: SavedActorId, flags: i32) {
        self.world.set_actor_server_flags(actor, flags)
    }
    fn set_die(&mut self, actor: SavedActorId, die: Option<&str>) {
        self.world.set_die(actor, die)
    }
    fn resolve_owned(&self, player: SavedActorId) -> Option<SavedActorId> {
        self.world.resolve_owned(player)
    }
    fn set_model(&mut self, actor: SavedActorId, path: &str) {
        self.world.set_model(actor, path)
    }
    fn entities(&self) -> Vec<SavedActorId> {
        self.world.entities()
    }
    fn players(&self) -> Vec<SavedActorId> {
        self.monster
            .players()
            .into_iter()
            .map(monster_actor)
            .collect()
    }
    fn think_active(&self, actor: SavedActorId) -> bool {
        self.world.think_active(actor)
    }
    fn has_combat(&self, actor: SavedActorId) -> bool {
        self.world.has_combat(actor)
    }
    fn trace_box(&self, actor: SavedActorId) -> q2_base_movers::MoverBoxTrace {
        self.world.trace_box(actor)
    }
}

/// Scenery live state — delegates to
/// `q2_base_scenery::BaseSceneryLive` (`Q2BaseScenery` live layer)
/// over `SceneryHostAdapter`. `inner.animations` / `inner.clocks`
/// are the TS `WeakMap`s, keyed by saved actor id.
#[derive(Clone, Debug, Default)]
pub struct SceneryLive {
    pub inner: q2_base_scenery::BaseSceneryLive,
}

impl SceneryLive {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert an animated scenery entity (`animate`).
    pub fn insert_animation(&mut self, actor: SavedActorId, first: i32, end: i32) {
        self.inner.insert_animation(actor, first, end);
    }

    /// Insert a clock (`clocks.set`).
    pub fn insert_clock(&mut self, actor: SavedActorId, value: i64) {
        self.inner.insert_clock(actor, value);
    }

    /// `q2_base_scenery_animate` (`animateStep`).
    pub fn animate_step(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .animate_step(actor, &mut SceneryHostAdapter { host });
    }

    /// `func_clock_think` (`clockTick`).
    pub fn clock_tick(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .clock_tick(actor, &mut SceneryHostAdapter { host });
    }

    /// `func_clock_use` (`clockUse`).
    pub fn clock_use(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        self.inner.clock_use(
            actor,
            other,
            Some(activator),
            &mut SceneryHostAdapter { host },
        );
    }

    /// `misc_viper_bomb_prethink` (`bombPrethink`).
    pub fn bomb_prethink(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .viper_bomb_prethink(actor, &mut SceneryHostAdapter { host });
    }

    /// `misc_viper_bomb_use` (`bombUse`).
    pub fn bomb_use(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        self.inner.viper_bomb_use(
            actor,
            other,
            Some(activator),
            &mut SceneryHostAdapter { host },
        );
    }

    /// `misc_viper_bomb_touch` (`bombTouch`).
    pub fn bomb_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        self.inner
            .viper_bomb_touch(actor, other, &mut SceneryHostAdapter { host });
    }

    /// `commander_body_think` (`commanderCollapse`).
    pub fn commander_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .commander_collapse(actor, &mut SceneryHostAdapter { host });
    }

    /// `commander_body_drop` (`commanderRelease`).
    pub fn commander_drop(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .commander_release(actor, &mut SceneryHostAdapter { host });
    }

    /// `commander_body_use` (`commanderUse`).
    pub fn commander_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .commander_use(actor, &mut SceneryHostAdapter { host });
    }

    /// `misc_blackhole_use` / `q2_base_scenery_remove` (`removeUse`/`removeThink`).
    pub fn remove_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner.remove(actor, &mut SceneryHostAdapter { host });
    }
    pub fn remove_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner.remove(actor, &mut SceneryHostAdapter { host });
    }

    /// `target_string_use` (`stringUse`).
    pub fn string_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        self.inner
            .string_use(actor, &mut SceneryHostAdapter { host });
    }

    /// `teleporter_touch` (`teleporterTouch`).
    pub fn teleporter_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        self.inner
            .teleporter_touch(actor, other, &mut SceneryHostAdapter { host });
    }

    /// Spawn dispatch (`Q2BaseScenery::spawn`); `false` = unserved.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn BaseEntityLiveHost,
    ) -> bool {
        self.inner
            .spawn(actor, classname, &mut SceneryHostAdapter { host })
    }
}

/// Targets live dispatch (stateless over `q2_targets_live` kernels).
/// The host entity table holds laser/ramp/quake fields; these methods are
/// the runnable bodies for every `BASE_ENTITY_*` target name.
#[derive(Clone, Debug, Default)]
pub struct TargetsLive;

impl TargetsLive {
    pub fn new() -> Self {
        Self
    }

    /// `target_laser_think` (`q2TargetLaserThink`).
    pub fn laser_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.laser_think(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_laser_start` (`laserStart`).
    pub fn laser_start(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.laser_start(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_laser_on` (`laserOn`).
    pub fn laser_on(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.laser_on(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_laser_off` (`laserOff`).
    pub fn laser_off(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.laser_off(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_laser_use` (`laserUse`).
    pub fn laser_use(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.laser_use(actor, other, activator, &mut TargetsHostAdapter { host });
    }

    /// `target_lightramp_think` (`rampThink`).
    pub fn ramp_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.ramp_think(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_lightramp_use` (`rampUse`).
    pub fn ramp_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.ramp_use(actor, &mut TargetsHostAdapter { host });
    }

    /// `Use_Target_Tent` (`tempUse`).
    pub fn temp_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.temp_use(actor, &mut TargetsHostAdapter { host });
    }

    /// `use_target_spawner` (`spawnerUse`).
    pub fn spawner_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.spawner_use(actor, &mut TargetsHostAdapter { host });
    }

    /// `use_target_blaster` (`blasterUse`).
    pub fn blaster_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.blaster_use(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_crosslevel_trigger_use` (`crosslevelUse`).
    pub fn crosslevel_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.crosslevel_use(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_crosslevel_target_think` (`crosslevelThink`).
    pub fn crosslevel_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.crosslevel_think(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_earthquake_think` (`quakeThink`).
    pub fn quake_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.quake_think(actor, &mut TargetsHostAdapter { host });
    }

    /// `target_earthquake_use` (`quakeUse`).
    pub fn quake_use(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        let mut inner = q2_targets_live::TargetsLive;
        inner.quake_use(actor, other, activator, &mut TargetsHostAdapter { host });
    }

    /// `target_character` / `target_string` spawn are host writes.
    pub fn character_spawn(actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        host.set_frame(actor, 12);
        host.set_motion(actor, "push");
        host.set_solid(actor, "brush");
        host.show(actor);
    }

    /// Spawn dispatch (`Q2BaseTargets::spawn`); `false` = unserved.
    /// `target_character` / `target_string` are scenery-owned in TS
    /// (`targets.spawn` returns `false` for them) and run through
    /// `character_spawn` / the string-use bind in the aggregator.
    /// Authored `count` (earthquake) rides the `count_of`/`set_count`
    /// host seam (`count ||= 5` via `quake_count_default`).
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn BaseEntityLiveHost,
    ) -> bool {
        match classname {
            "target_temp_entity" => {
                host.set_use(actor, Some("Use_Target_Tent"));
                true
            }
            "target_spawner" => {
                host.set_visible(actor, false);
                let speed = host.speed_of(actor);
                if speed != 0.0 {
                    let dir = q2_triggers::movedir(host.body_angles(actor));
                    host.set_movedir(actor, [dir[0] * speed, dir[1] * speed, dir[2] * speed]);
                    host.set_angles(actor, [0.0, 0.0, 0.0]);
                }
                host.set_use(actor, Some("use_target_spawner"));
                true
            }
            "target_blaster" => {
                host.set_visible(actor, false);
                let damage = host.damage_field(actor);
                host.set_damage(
                    actor,
                    if damage != 0 {
                        damage
                    } else {
                        q2_targets_live::BLASTER_DAMAGE
                    },
                );
                let speed = host.speed_of(actor);
                host.set_speed(
                    actor,
                    if speed != 0.0 {
                        speed
                    } else {
                        q2_targets_live::BLASTER_SPEED
                    },
                );
                host.set_movedir(actor, q2_triggers::movedir(host.body_angles(actor)));
                host.set_angles(actor, [0.0, 0.0, 0.0]);
                host.set_use(actor, Some("use_target_blaster"));
                true
            }
            "target_crosslevel_trigger" => {
                host.set_visible(actor, false);
                host.set_use(actor, Some("target_crosslevel_trigger_use"));
                true
            }
            "target_crosslevel_target" => {
                host.set_visible(actor, false);
                host.schedule(
                    actor,
                    "target_crosslevel_target_think",
                    q2_targets_live::crosslevel_delay(host.spawn_float(actor, "delay")),
                );
                true
            }
            "target_laser" => {
                host.schedule(actor, "target_laser_start", 1.0);
                true
            }
            "target_lightramp" => {
                let message = host.message_of(actor);
                let target = host.target_of(actor);
                let deathmatch = host.deathmatch();
                if !q2_targets_live::lightramp_valid(&message, &target, deathmatch) {
                    if !deathmatch {
                        host.diagnostic(format!("Invalid target_lightramp {}", message));
                    }
                    host.remove(actor);
                    return true;
                }
                let (from, to) = q2_targets_live::lightramp_endpoints(&message).unwrap_or((0, 0));
                host.set_movedir(actor, [from as f64, to as f64, 0.0]);
                host.set_timestamp(actor, 0.0);
                host.set_use(actor, Some("target_lightramp_use"));
                true
            }
            "target_earthquake" => {
                host.set_visible(actor, false);
                host.set_count(
                    actor,
                    q2_targets_live::quake_count_default(host.count_of(actor) as i32) as i64,
                );
                let speed = host.speed_of(actor);
                host.set_speed(
                    actor,
                    if speed != 0.0 {
                        speed
                    } else {
                        q2_targets_live::QUAKE_SPEED_DEFAULT
                    },
                );
                host.set_timestamp(actor, 0.0);
                host.set_wait(actor, 0.0);
                host.set_use(actor, Some("target_earthquake_use"));
                true
            }
            _ => false,
        }
    }
}

/// Reapply an actor's current motion kind (`game.motion(entity,
/// entity.motion)` after a body write in `triggers.ts`).
fn refresh_actor_motion(actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
    let motion = host.motion_of(actor);
    if !motion.is_empty() {
        host.set_motion(actor, &motion);
    }
}

/// `velocity` helper in `triggers.ts`: write the velocity (keeping
/// ground unless `clear_ground`), then reapply motion for entities.
/// A missing body drops the write, as in TS.
fn apply_trigger_velocity(
    other: SavedActorId,
    value: [f64; 3],
    clear_ground: bool,
    host: &mut dyn BaseEntityLiveHost,
) {
    if !host.has_body(other) {
        return;
    }
    host.set_velocity(other, value);
    if clear_ground {
        host.set_ground(other, None);
    }
    if host.has_entity(other) {
        refresh_actor_motion(other, host);
    }
}

/// `init` helper in `triggers.ts` (InitTrigger): hide, derive
/// movedir from the authored angles (zero stays zero), clear the
/// angles, solid trigger.
fn init_trigger(actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
    let angles = host.body_angles(actor);
    host.set_visible(actor, false);
    host.set_movedir(actor, q2_triggers::trigger_movedir(angles));
    host.set_angles(actor, [0.0, 0.0, 0.0]);
    host.set_solid(actor, "trigger");
}

/// Environmental triggers live (`Q2EnvironmentalTriggers`).
#[derive(Clone, Debug, Default)]
pub struct TriggersLive {
    /// `actor -> until` wind sounds.
    pub wind_times: HashMap<LiveActorKey, f64>,
    /// `connect` ran (TS registers the actor-release cleanup once;
    /// hosts call `release_actor` on release).
    pub connected: bool,
}

impl TriggersLive {
    pub fn new() -> Self {
        Self::default()
    }

    /// `connect` in `triggers.ts` (once-only release hookup).
    pub fn connect(&mut self) {
        self.connected = true;
    }

    /// Actor-release cleanup (`actors.onRelease` drops the wind entry).
    pub fn release_actor(&mut self, actor: SavedActorId) {
        self.wind_times.remove(&live_key(actor));
    }

    /// `Q2EnvironmentalTriggers::capture`: live actors only, sorted.
    pub fn capture_wind_times(
        &self,
        is_live: &impl Fn(SavedActorId) -> bool,
    ) -> Vec<SavedWindTime> {
        let mut wind: Vec<SavedWindTime> = self
            .wind_times
            .iter()
            .filter(|(key, _)| is_live(live_actor(**key)))
            .map(|(key, until)| SavedWindTime {
                actor: live_actor(*key),
                until: *until,
            })
            .collect();
        wind.sort_by_key(|w| (w.actor.slot, w.actor.generation));
        wind
    }

    /// `trigger_push_touch` (`pushTouch`): grenades or living
    /// combatants take `movedir * speed * 10`; players also go
    /// through `playerPush` and the 1.5s wind-sound throttle (the
    /// deadline rearms even without a body, only the sound is
    /// body-gated). Spawnflag 1 removes the trigger afterwards.
    pub fn push_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        use crate::q2_base_entity_hooks::{push_remove_self, push_touch_applies, WIND_FLY_SOUND};
        let classname = host.classname(other);
        if push_touch_applies(classname.as_deref(), Some(host.health(other))) {
            let push = q2_triggers::push_velocity(host.movedir_of(actor), host.speed_of(actor));
            apply_trigger_velocity(other, push, false, host);
            if host.is_player(other) {
                host.player_push(other, push);
                let now = host.now();
                let until = self
                    .wind_times
                    .get(&live_key(other))
                    .copied()
                    .unwrap_or(0.0);
                if until < now {
                    self.wind_times
                        .insert(live_key(other), q2_triggers::wind_cooldown(now));
                    if host.has_body(other) {
                        host.sound(other, WIND_FLY_SOUND);
                    }
                }
            }
        }
        if push_remove_self(host.spawnflags(actor)) {
            host.remove(actor);
        }
    }

    /// `hurt_touch` (`hurtTouch`): body + takedamage + rearm gates,
    /// electro sound every tenth frame unless flag 4, means 31 with
    /// the flag-8 world bit.
    pub fn hurt_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        if !host.has_body(other)
            || !host.can_take_damage(other)
            || host.timestamp_of(actor) > host.now()
        {
            return;
        }
        let flags = host.spawnflags(actor);
        let now = host.now();
        host.set_timestamp(
            actor,
            q2_triggers::hurt_rearm(flags, now, host.frame_seconds()),
        );
        if q2_triggers::hurt_electro_sound(flags, now, host.frame_seconds()) {
            host.sound(other, "world/electro.wav");
        }
        host.damage_flagged(
            other,
            actor,
            actor,
            host.damage_field(actor),
            q2_triggers::HURT_MEANS,
            q2_triggers::hurt_damage_flags(flags),
        );
    }

    /// `trigger_gravity_touch` (`gravityTouch`): mirror the gravity
    /// onto the touched entity (with a motion reapply), then hand it
    /// to the actor-gravity hook unconditionally.
    pub fn gravity_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        let gravity = host.gravity_of(actor);
        if host.has_entity(other) {
            host.set_gravity(other, gravity);
            refresh_actor_motion(other, host);
        }
        host.set_actor_gravity(other, gravity);
    }

    /// `trigger_monsterjump_touch` (`jumpTouch`): monsters only,
    /// flag/server-flag veto for entities, `movedir * speed` in x/y
    /// with z from the body while airborne, ground cleared.
    pub fn jump_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        if !host.has_body(other) || !host.is_monster(other) {
            return;
        }
        if host.has_entity(other)
            && !q2_triggers::jump_allowed(
                true,
                host.flags_of(other),
                host.actor_server_flags(other),
            )
        {
            return;
        }
        let velocity = q2_triggers::jump_velocity(
            host.movedir_of(actor),
            host.speed_of(actor),
            host.body_velocity(other)[2],
            host.body_ground(other).is_none(),
        );
        apply_trigger_velocity(other, velocity, true, host);
    }

    /// `hurt_use` (`hurtUse`): toggle solid none/trigger; one-shot
    /// unless spawnflag 2 keeps the use bound.
    pub fn hurt_use(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        host.set_solid(
            actor,
            if host.solid_is_none(actor) {
                "trigger"
            } else {
                "none"
            },
        );
        if host.spawnflags(actor) & 2 == 0 {
            host.set_use(actor, None);
        }
    }

    /// Spawn dispatch (`Q2EnvironmentalTriggers::spawn`): `connect`
    /// first, then per-classname `init` + defaults + touch/use binds.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn BaseEntityLiveHost,
    ) -> bool {
        self.connect();
        match classname {
            "trigger_push" => {
                init_trigger(actor, host);
                if host.speed_of(actor) == 0.0 {
                    host.set_speed(actor, q2_triggers::PUSH_DEFAULT_SPEED);
                }
                host.set_touch(actor, Some("trigger_push_touch"));
                true
            }
            "trigger_hurt" => {
                init_trigger(actor, host);
                if host.damage_field(actor) == 0 {
                    host.set_damage(actor, q2_triggers::HURT_DEFAULT_DAMAGE);
                }
                host.set_timestamp(actor, 0.0);
                let (starts_off, toggleable) = q2_triggers::hurt_defaults(host.spawnflags(actor));
                if starts_off {
                    host.set_solid(actor, "none");
                }
                if toggleable {
                    host.set_use(actor, Some("hurt_use"));
                }
                host.set_touch(actor, Some("hurt_touch"));
                true
            }
            "trigger_gravity" => {
                if !host.spawn_has(actor, "gravity") {
                    host.diagnostic("trigger_gravity without gravity set".to_string());
                    host.remove(actor);
                    return true;
                }
                init_trigger(actor, host);
                // Classic reads an integer field, rerelease a number.
                let gravity = if host.edition_rerelease() {
                    host.spawn_float(actor, "gravity")
                } else {
                    host.spawn_int(actor, "gravity") as f64
                };
                host.set_gravity(actor, gravity);
                host.set_touch(actor, Some("trigger_gravity_touch"));
                true
            }
            "trigger_monsterjump" => {
                if host.speed_of(actor) == 0.0 {
                    host.set_speed(actor, q2_triggers::JUMP_DEFAULT_SPEED);
                }
                let angles = host.body_angles(actor);
                let jump_angles = q2_triggers::jump_angles(angles);
                if angles[1] == 0.0 {
                    host.set_angles(actor, jump_angles);
                }
                init_trigger(actor, host);
                let movedir = q2_triggers::trigger_movedir(jump_angles);
                let height = host.spawn_float(actor, "height");
                host.set_movedir(
                    actor,
                    [
                        movedir[0],
                        movedir[1],
                        if height == 0.0 {
                            q2_triggers::JUMP_DEFAULT_HEIGHT
                        } else {
                            height
                        },
                    ],
                );
                host.set_touch(actor, Some("trigger_monsterjump_touch"));
                true
            }
            _ => false,
        }
    }
}

/// Turret breach live state (`Q2TurretEntities` `Breach`).
#[derive(Clone, Debug, PartialEq)]
pub struct TurretBreachState {
    pub goal: [f64; 3],
    pub muzzle: [f64; 3],
    pub pitch_max: f64,
    pub pitch_min: f64,
    pub yaw_min: f64,
    pub yaw_max: f64,
}

/// Turret driver live state (`Driver`).
#[derive(Clone, Debug, PartialEq)]
pub struct TurretDriverState {
    pub breach: Option<SavedActorId>,
    pub radius: f64,
    pub yaw_offset: f64,
    pub height: f64,
    pub monster_die: String,
}

/// Turret live tables.
#[derive(Clone, Debug, Default)]
pub struct TurretsLive {
    pub breaches: HashMap<LiveActorKey, TurretBreachState>,
    pub drivers: HashMap<LiveActorKey, TurretDriverState>,
}

impl TurretsLive {
    pub fn new() -> Self {
        Self::default()
    }

    /// `turret_base` blocked setup (`blocked`).
    pub fn base_spawn(actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        host.set_blocked(actor, Some("turret_blocked"));
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        host.show(actor);
    }

    /// `turret_breach` spawn (`speed ||= 50`, `damage ||= 10` via
    /// `breach_spawn_defaults`).
    pub fn breach_spawn(
        &mut self,
        actor: SavedActorId,
        minpitch: f64,
        maxpitch: f64,
        minyaw: f64,
        maxyaw: f64,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        let limits = q2_turrets::breach_limits(minpitch, maxpitch, minyaw, maxyaw);
        let angles = host.body_angles(actor);
        let (speed, damage) =
            q2_turrets::breach_spawn_defaults(host.speed_of(actor), host.damage_field(actor));
        host.set_speed(actor, speed);
        host.set_damage(actor, damage);
        self.breaches.insert(
            live_key(actor),
            TurretBreachState {
                goal: q2_turrets::breach_goal_init(angles[1]),
                muzzle: [0.0, 0.0, 0.0],
                pitch_max: limits.pitch_max,
                pitch_min: limits.pitch_min,
                yaw_min: limits.yaw_min,
                yaw_max: limits.yaw_max,
            },
        );
        host.set_blocked(actor, Some("turret_blocked"));
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        host.show(actor);
        host.schedule(actor, "turret_breach_finish_init", host.frame_seconds());
    }

    /// `turret_breach_finish_init` (`breachInit`).
    pub fn breach_init(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let Some(state) = self.breaches.get(&live_key(actor)).cloned() else {
            return;
        };
        let _ = state;
        self.breach_think(actor, host);
    }

    /// `turret_breach_think` (`breachThink`).
    pub fn breach_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let Some(mut state) = self.breaches.get(&live_key(actor)).cloned() else {
            return;
        };
        let mut pitch =
            q2_turrets::clamp_goal_pitch(state.goal[0], state.pitch_min, state.pitch_max);
        let yaw = q2_turrets::clamp_goal_yaw(state.goal[1], state.yaw_min, state.yaw_max);
        if pitch > 180.0 {
            pitch -= 360.0;
        }
        state.goal = [pitch, yaw, state.goal[2]];
        self.breaches.insert(live_key(actor), state);
        host.schedule(actor, "turret_breach_think", host.frame_seconds());
    }

    /// `turret_driver` spawn (requires monster admission via host).
    pub fn driver_spawn(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        if host.deathmatch() {
            host.remove(actor);
            return;
        }
        // `hooks.turretDriver` admits infantry state; host owns the context.
        self.drivers.insert(
            live_key(actor),
            TurretDriverState {
                breach: None,
                radius: 0.0,
                yaw_offset: 0.0,
                height: 0.0,
                monster_die: "infantry_die".to_string(),
            },
        );
        host.set_motion(actor, "push");
        host.set_solid(actor, "box");
        host.show(actor);
        host.schedule(actor, "turret_driver_link", host.frame_seconds());
    }

    /// `turret_driver_link` (`driverLink`).
    pub fn driver_link(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let target = host.targetname(actor);
        let Some(breach) = host.pick_target(&target) else {
            host.diagnostic(format!("turret_driver has invalid breach {}", target));
            return;
        };
        if !self.breaches.contains_key(&live_key(breach)) {
            host.diagnostic(format!("turret_driver has invalid breach {}", target));
            return;
        }
        let body_origin = host.body_origin(actor);
        let breach_origin = host.body_origin(breach);
        let delta = [
            body_origin[0] - breach_origin[0],
            body_origin[1] - breach_origin[1],
            body_origin[2] - breach_origin[2],
        ];
        let (radius, yaw_offset, height) = q2_turrets::link_geometry(delta);
        if let Some(driver) = self.drivers.get_mut(&live_key(actor)) {
            driver.breach = Some(breach);
            driver.radius = radius;
            driver.yaw_offset = yaw_offset;
            driver.height = height;
        }
        host.set_owner(breach, Some(actor));
        host.schedule(actor, "turret_driver_think", host.frame_seconds());
    }

    /// `turret_driver_think` (`driverThink`).
    pub fn driver_think(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let driver = self.drivers.get(&live_key(actor)).cloned();
        let Some(driver) = driver else { return };
        let Some(breach) = driver.breach else { return };
        host.schedule(actor, "turret_driver_think", host.frame_seconds());
        let _ = breach;
    }

    /// `turret_driver_die` (`driverDie`).
    pub fn driver_die(&mut self, actor: SavedActorId, host: &mut dyn BaseEntityLiveHost) {
        let driver = self.drivers.get(&live_key(actor)).cloned();
        let Some(driver) = driver else { return };
        if let Some(breach) = driver.breach {
            if let Some(bstate) = self.breaches.get_mut(&live_key(breach)) {
                bstate.goal[0] = 0.0;
            }
            host.set_owner(breach, None);
        }
        host.resume_monster(actor);
    }

    /// `turret_blocked` (`turretBlocked`).
    pub fn blocked(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        if !host.can_take_damage(other) {
            return;
        }
        host.damage(other, actor, actor, 10, 20);
    }
}

/// Composed base-entity live state (`Q2BaseEntityModule` live layer).
#[derive(Clone, Debug, Default)]
pub struct BaseEntitiesLive {
    pub movers: MoverLiveState,
    pub scenery: SceneryLive,
    pub targets: TargetsLive,
    pub triggers: TriggersLive,
    pub turrets: TurretsLive,
}

impl BaseEntitiesLive {
    pub fn new() -> Self {
        Self::default()
    }

    /// Unified spawn dispatch (`Q2BaseEntityModule::spawn` tries movers,
    /// triggers, targets, scenery, turrets in TS order). Movers,
    /// triggers, targets and turrets delegate to their per-entity live
    /// modules (`MoverLiveState::spawn`, `TriggersLive::spawn`,
    /// `TargetsLive::spawn`, `TurretsLive` spawn bodies); scenery
    /// classnames (including `target_character` / `target_string`,
    /// which `targets.spawn` returns `false` for in TS) run through
    /// `SceneryLive::spawn`, i.e. `q2_base_scenery::BaseSceneryLive`.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn BaseEntityLiveHost,
    ) -> bool {
        // Movers (delegate to `MoverLiveState::spawn`; the host supplies
        // authored field values, `MoverSpawnFields` is the seam).
        match classname {
            "func_plat" | "func_door_secret" | "trigger_elevator" | "func_conveyor"
            | "func_killbox" | "func_object" => {
                let fields = MoverSpawnFields {
                    spawnflags: host.spawnflags(actor),
                    target: host.target_of(actor),
                    targetname: host.targetname(actor),
                    message: host.message_of(actor),
                    lip: host.spawn_float(actor, "lip"),
                    height: host.spawn_float(actor, "height"),
                    speed: host.speed_of(actor),
                    accel: host.accel_of(actor),
                    decel: host.decel_of(actor),
                    damage: host.damage_field(actor),
                    wait: host.spawn_float(actor, "wait"),
                    max_health: host.max_health(actor),
                };
                self.movers
                    .spawn(actor, classname, &fields, &mut MoverHostAdapter { host })
            }
            "trigger_push" | "trigger_hurt" | "trigger_gravity" | "trigger_monsterjump" => {
                self.triggers.spawn(actor, classname, host)
            }
            "target_temp_entity"
            | "target_spawner"
            | "target_blaster"
            | "target_crosslevel_trigger"
            | "target_crosslevel_target"
            | "target_laser"
            | "target_lightramp"
            | "target_earthquake" => self.targets.spawn(actor, classname, host),
            "target_character"
            | "target_string"
            | "func_clock"
            | "viewthing"
            | "misc_blackhole"
            | "misc_eastertank"
            | "misc_easterchick"
            | "misc_easterchick2"
            | "misc_bigviper"
            | "misc_viper_bomb"
            | "light_mine1"
            | "light_mine2"
            | "misc_gib_arm"
            | "misc_gib_leg"
            | "misc_teleporter"
            | "misc_teleporter_dest"
            | "monster_commander_body" => self.scenery.spawn(actor, classname, host),
            "turret_base" => {
                TurretsLive::base_spawn(actor, host);
                true
            }
            "turret_breach" => {
                self.turrets.breach_spawn(
                    actor,
                    host.spawn_float(actor, "minpitch"),
                    host.spawn_float(actor, "maxpitch"),
                    host.spawn_float(actor, "minyaw"),
                    host.spawn_float(actor, "maxyaw"),
                    host,
                );
                true
            }
            "turret_driver" => {
                self.turrets.driver_spawn(actor, host);
                true
            }
            _ => false,
        }
    }

    /// Spawn execution from the monster director's id space
    /// (`Q2MonsterHost` `u32` actors). The director claims the
    /// classname via `spawn_base_entity_route` and executes it here
    /// through `MonsterBaseHostAdapter`: queries answer from the
    /// director, movement/scheduling/firing from the world seam
    /// (see `BaseEntityWorldSeam` for the defaulting contract).
    /// Actor mapping is `slot = actor as i32, generation = 0` (see
    /// `MonsterBaseHostAdapter`). Returns `false` for classnames
    /// the base module does not claim, exactly as `spawn` does.
    pub fn spawn_from_monster_host(
        &mut self,
        actor: u32,
        classname: &str,
        monster: &mut dyn crate::q2_monster_director::Q2MonsterHost,
        world: &mut dyn BaseEntityWorldSeam,
    ) -> bool {
        let saved = monster_actor(actor);
        let mut adapter = MonsterBaseHostAdapter { monster, world };
        self.spawn(saved, classname, &mut adapter)
    }

    /// `moverTraversal` (`index.ts`): forwards to the movers traversal
    /// query (`{ locked, destination } | null`). The host supplies the
    /// entity fields the query keys on (`has_destination` mirrors the
    /// linear destination, `think_active` the bound think).
    pub fn mover_traversal(
        &self,
        actor: SavedActorId,
        has_destination: bool,
        think_active: bool,
    ) -> Option<(bool, Option<[f64; 3]>)> {
        self.movers.traversal(actor, has_destination, think_active)
    }

    /// `platformState` (`index.ts`): forwards to the movers platform
    /// state lookup (`Q2PlatformState | null`).
    pub fn platform_state(&self, actor: SavedActorId) -> Option<&PlatState> {
        self.movers.platform_state(actor)
    }

    /// Dispatch a think callback (`BASE_ENTITY_THINK`).
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        match name {
            "plat_hit_bottom" => self
                .movers
                .plat_hit_bottom(actor, &mut MoverHostAdapter { host }),
            "plat_hit_top" => self
                .movers
                .plat_hit_top(actor, &mut MoverHostAdapter { host }),
            "plat_go_down" => self
                .movers
                .plat_go_down(actor, &mut MoverHostAdapter { host }),
            "plat_go_up" => self
                .movers
                .plat_go_up(actor, &mut MoverHostAdapter { host }),
            "door_secret_done" => self
                .movers
                .secret_done(actor, &mut MoverHostAdapter { host }),
            "door_secret_move6" => self
                .movers
                .secret_home(actor, &mut MoverHostAdapter { host }),
            "door_secret_move5" => self
                .movers
                .secret_return_pause(actor, &mut MoverHostAdapter { host }),
            "door_secret_move4" => self
                .movers
                .secret_return(actor, &mut MoverHostAdapter { host }),
            "door_secret_move3" => self
                .movers
                .secret_opened(actor, &mut MoverHostAdapter { host }),
            "door_secret_move2" => self
                .movers
                .secret_second(actor, &mut MoverHostAdapter { host }),
            "door_secret_move1" => self
                .movers
                .secret_pause(actor, &mut MoverHostAdapter { host }),
            "trigger_elevator_init" => self
                .movers
                .elevator_init(actor, &mut MoverHostAdapter { host }),
            "func_object_release" => self
                .movers
                .object_release(actor, &mut MoverHostAdapter { host }),
            "q2_base_scenery_animate" => self.scenery.animate_step(actor, host),
            "func_clock_think" => self.scenery.clock_tick(actor, host),
            "misc_viper_bomb_prethink" => self.scenery.bomb_prethink(actor, host),
            "commander_body_think" => self.scenery.commander_think(actor, host),
            "commander_body_drop" => self.scenery.commander_drop(actor, host),
            "q2_base_scenery_remove" => self.scenery.remove_think(actor, host),
            "target_laser_think" => self.targets.laser_think(actor, host),
            "target_laser_start" => self.targets.laser_start(actor, host),
            "target_laser_on" => self.targets.laser_on(actor, host),
            "target_laser_off" => self.targets.laser_off(actor, host),
            "target_lightramp_think" => self.targets.ramp_think(actor, host),
            "target_crosslevel_target_think" => self.targets.crosslevel_think(actor, host),
            "target_earthquake_think" => self.targets.quake_think(actor, host),
            "turret_breach_think" => self.turrets.breach_think(actor, host),
            "turret_breach_finish_init" => self.turrets.breach_init(actor, host),
            "turret_driver_think" => self.turrets.driver_think(actor, host),
            "turret_driver_link" => self.turrets.driver_link(actor, host),
            _ => {}
        }
    }

    /// Dispatch a use callback (`BASE_ENTITY_USE`).
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        let _ = other;
        match name {
            "plat_use" => self.movers.plat_use(actor, &mut MoverHostAdapter { host }),
            "door_secret_use" => self
                .movers
                .secret_use(actor, &mut MoverHostAdapter { host }),
            "trigger_elevator_use" => {
                self.movers
                    .elevator_use(actor, other, &mut MoverHostAdapter { host })
            }
            "func_conveyor_use" => self
                .movers
                .conveyor_use(actor, &mut MoverHostAdapter { host }),
            "func_killbox_use" => self
                .movers
                .killbox_use(actor, &mut MoverHostAdapter { host }),
            "func_object_use" => self
                .movers
                .object_use(actor, &mut MoverHostAdapter { host }),
            "func_clock_use" => self.scenery.clock_use(actor, other, activator, host),
            "misc_viper_bomb_use" => self.scenery.bomb_use(actor, other, activator, host),
            "commander_body_use" => self.scenery.commander_use(actor, host),
            "misc_blackhole_use" => self.scenery.remove_use(actor, host),
            "target_string_use" => self.scenery.string_use(actor, host),
            "target_laser_use" => self.targets.laser_use(actor, other, activator, host),
            "target_lightramp_use" => self.targets.ramp_use(actor, host),
            "Use_Target_Tent" => self.targets.temp_use(actor, host),
            "use_target_spawner" => self.targets.spawner_use(actor, host),
            "use_target_blaster" => self.targets.blaster_use(actor, host),
            "target_crosslevel_trigger_use" => self.targets.crosslevel_use(actor, host),
            "target_earthquake_use" => self.targets.quake_use(actor, other, activator, host),
            "hurt_use" => self.triggers.hurt_use(actor, host),
            _ => {}
        }
    }

    /// Dispatch a touch callback (`BASE_ENTITY_TOUCH`).
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        platform_actor: Option<SavedActorId>,
        normal_z: f64,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        match name {
            "Touch_Plat_Center" => {
                self.movers
                    .plat_touch(actor, other, platform_actor, &mut MoverHostAdapter { host })
            }
            "door_secret_touch" => {
                self.movers
                    .secret_touch(actor, other, &mut MoverHostAdapter { host })
            }
            "func_object_touch" => {
                self.movers
                    .object_touch(actor, other, normal_z, &mut MoverHostAdapter { host })
            }
            "teleporter_touch" => self.scenery.teleporter_touch(actor, other, host),
            "misc_viper_bomb_touch" => self.scenery.bomb_touch(actor, other, host),
            "trigger_push_touch" => self.triggers.push_touch(actor, other, host),
            "hurt_touch" => self.triggers.hurt_touch(actor, other, host),
            "trigger_gravity_touch" => self.triggers.gravity_touch(actor, other, host),
            "trigger_monsterjump_touch" => self.triggers.jump_touch(actor, other, host),
            _ => {}
        }
    }

    /// Dispatch a die callback (`BASE_ENTITY_DIE`).
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        match name {
            "door_secret_die" => self
                .movers
                .secret_die(actor, &mut MoverHostAdapter { host }),
            "q2_base_scenery_die" => self.scenery.remove_use(actor, host),
            "turret_driver_die" => self.turrets.driver_die(actor, host),
            _ => {}
        }
    }

    /// Dispatch a blocked callback (`BASE_ENTITY_BLOCKED`).
    pub fn dispatch_blocked(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseEntityLiveHost,
    ) {
        match name {
            "plat_blocked" => {
                self.movers
                    .plat_blocked(actor, other, &mut MoverHostAdapter { host })
            }
            "door_secret_blocked" => {
                self.movers
                    .secret_blocked(actor, other, &mut MoverHostAdapter { host })
            }
            "turret_blocked" => self.turrets.blocked(actor, other, host),
            _ => {}
        }
    }

    /// `Q2BaseEntityModule::capture` (real round-trip). Delegates to
    /// `capture_live` with an always-live predicate; live hosts that
    /// can tell dead actors apart call `capture_live` so scenery,
    /// turret and wind entries are liveness-filtered as in the TS
    /// live-entity walks.
    pub fn capture(&self, linear: Q2LinearMotionCheckpoint) -> Q2BaseEntitiesLiveCheckpoint {
        self.capture_live(linear, &|_| true)
    }

    /// `Q2BaseEntityModule::capture` with liveness filtering.
    /// `is_live` follows the `TriggersLive::capture_wind_times`
    /// shape (`game.host.actors.isLive` in TS): scenery, turret and
    /// wind entries are filtered to live actors (the TS walks of
    /// `game.entities.values()`), sorted by `(slot, generation)`.
    pub fn capture_live(
        &self,
        linear: Q2LinearMotionCheckpoint,
        is_live: &impl Fn(SavedActorId) -> bool,
    ) -> Q2BaseEntitiesLiveCheckpoint {
        // Scenery tables via `BaseSceneryLive::capture` over the sorted
        // actor set, so the checkpoint order stays (slot, generation).
        let mut actors: Vec<SavedActorId> = self
            .scenery
            .inner
            .animations
            .keys()
            .map(|key| live_actor(*key))
            .chain(self.scenery.inner.clocks.keys().map(|key| live_actor(*key)))
            .collect();
        actors.retain(|actor| is_live(*actor));
        actors.sort_by_key(|a| (a.slot, a.generation));
        actors.dedup();
        let scenery = self.scenery.inner.capture(&actors);
        let anims: Vec<SavedSceneryAnimation> = scenery
            .animations
            .iter()
            .map(|entry| SavedSceneryAnimation {
                actor: entry.actor,
                first: entry.first,
                end: entry.end,
            })
            .collect();
        let clocks: Vec<SavedSceneryClock> = scenery
            .clocks
            .iter()
            .map(|entry| SavedSceneryClock {
                actor: entry.actor,
                value: entry.value,
            })
            .collect();
        let mut breaches: Vec<SavedTurretBreach> = self
            .turrets
            .breaches
            .iter()
            .filter(|(key, _)| is_live(live_actor(**key)))
            .map(|(key, s)| SavedTurretBreach {
                actor: live_actor(*key),
                goal: s.goal,
                muzzle: s.muzzle,
                pitch_max: s.pitch_max,
                pitch_min: s.pitch_min,
                yaw_min: s.yaw_min,
                yaw_max: s.yaw_max,
            })
            .collect();
        breaches.sort_by_key(|b| (b.actor.slot, b.actor.generation));
        let mut drivers: Vec<SavedTurretDriver> = self
            .turrets
            .drivers
            .iter()
            .filter(|(key, _)| is_live(live_actor(**key)))
            .map(|(key, d)| SavedTurretDriver {
                actor: live_actor(*key),
                breach: d.breach,
                radius: d.radius,
                yaw_offset: d.yaw_offset,
                height: d.height,
                monster_die: d.monster_die.clone(),
            })
            .collect();
        drivers.sort_by_key(|d| (d.actor.slot, d.actor.generation));
        let wind = self.triggers.capture_wind_times(is_live);
        Q2BaseEntitiesLiveCheckpoint {
            version: Q2_BASE_ENTITIES_CHECKPOINT_VERSION,
            movers: self.movers.capture(linear),
            scenery_animations: anims,
            scenery_clocks: clocks,
            turret_breaches: breaches,
            turret_drivers: drivers,
            wind_times: wind,
        }
    }

    /// `Q2BaseEntityModule::restore` (real round-trip).
    /// `resolve_actor` must confirm every saved actor is still live
    /// (TS `restoreQ2Actor`); `resolve_callback` must confirm every linear
    /// `done` name resolves in `sourceCallbacks.think`.
    pub fn restore(
        &mut self,
        checkpoint: &Q2BaseEntitiesLiveCheckpoint,
        resolve_actor: &impl Fn(&SavedActorId) -> bool,
        resolve_callback: &impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        if !base_entities_version_valid(checkpoint.version) {
            return Err("Q2 base entities checkpoint version mismatch".to_string());
        }
        self.movers
            .restore(&checkpoint.movers, resolve_actor, resolve_callback)?;
        self.scenery.inner.restore(
            &q2_base_scenery::Q2BaseSceneryCheckpoint {
                animations: checkpoint
                    .scenery_animations
                    .iter()
                    .map(|entry| q2_base_scenery::BaseSceneryAnimationEntry {
                        actor: entry.actor,
                        first: entry.first,
                        end: entry.end,
                    })
                    .collect(),
                clocks: checkpoint
                    .scenery_clocks
                    .iter()
                    .map(|entry| q2_base_scenery::BaseSceneryClockEntry {
                        actor: entry.actor,
                        value: entry.value,
                    })
                    .collect(),
            },
            resolve_actor,
        )?;
        self.triggers.wind_times.clear();
        for entry in &checkpoint.wind_times {
            if !resolve_actor(&entry.actor) {
                return Err("Missing saved Q2 trigger".to_string());
            }
            self.triggers
                .wind_times
                .insert(live_key(entry.actor), entry.until);
        }
        self.turrets.breaches.clear();
        self.turrets.drivers.clear();
        for entry in &checkpoint.turret_breaches {
            if !resolve_actor(&entry.actor) {
                return Err("Missing saved Q2 turret entity".to_string());
            }
            self.turrets.breaches.insert(
                live_key(entry.actor),
                TurretBreachState {
                    goal: entry.goal,
                    muzzle: entry.muzzle,
                    pitch_max: entry.pitch_max,
                    pitch_min: entry.pitch_min,
                    yaw_min: entry.yaw_min,
                    yaw_max: entry.yaw_max,
                },
            );
        }
        for entry in &checkpoint.turret_drivers {
            if !resolve_actor(&entry.actor) {
                return Err("Missing saved Q2 turret entity".to_string());
            }
            if let Some(breach) = entry.breach {
                if !resolve_actor(&breach) {
                    return Err("Missing saved Q2 turret entity".to_string());
                }
            }
            self.turrets.drivers.insert(
                live_key(entry.actor),
                TurretDriverState {
                    breach: entry.breach,
                    radius: entry.radius,
                    yaw_offset: entry.yaw_offset,
                    height: entry.height,
                    monster_die: entry.monster_die.clone(),
                },
            );
        }
        Ok(())
    }
}
