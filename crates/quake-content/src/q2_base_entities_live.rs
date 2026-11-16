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

use crate::q2_base_entity_hooks::{
    base_entity_claims, base_entity_group, BaseEntityGroup,
};
use crate::q2_base_movers;
use crate::q2_checkpoint::SavedActor;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_monster_checkpoint::SavedActorId;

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
