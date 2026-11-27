// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC weapon behavior checkpoints.
//! Port of `readQuakeCWeaponBehaviorCheckpoint` from
//! `src/app/bootstrap/simulation/quakec-weapon-behavior.ts`, plus the
//! `QcWeaponBehaviorTarget` / `QcWeaponBehaviorOptions` data shapes and
//! the pure `QuakeCWeaponBehaviorSource` host kernels (slot bookkeeping,
//! launch spawn gates, instance binding, binding kind, think gate,
//! restore validation, builtin error kernels, traceline globals /
//! pass actor and findradius rules) from the same file.
//! The live QuakeC host itself (`QcMachine` / `QcEntityMemory` execution,
//! entity field projection, the scene/random/aim/model/print callbacks)
//! stays host-bound with `quake-guest`, which this crate does not
//! depend on.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::ActorId;
use quake_contracts::numeric::RandomState;
use quake_contracts::weapon_behaviors::{
    same_weapon_behavior, WeaponBehaviorDefinition, WeaponBehaviorLaunch,
};
use quake_contracts::world::BodyState;

use crate::save_image::SavedActorId;
use crate::save_value::{SaveFormatError, SaveReader};
use crate::weapon_behavior_definition::read_weapon_behavior_definition;

/// QuakeC machine snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCMachineSnapshot {
    pub globals: Vec<u8>,
    pub entities: Vec<u8>,
    pub strings: Vec<u8>,
    pub entity_count: i64,
    pub statement: i64,
    pub function_index: i64,
    pub argument_count: i64,
    pub profiling: Vec<i64>,
    pub trace_enabled: bool,
}

/// QuakeC weapon behavior binding.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCWeaponBinding {
    pub slot: i64,
    pub actor: SavedActorId,
    pub kind: String,
}

/// QuakeC weapon behavior checkpoint.
#[derive(Clone, Debug)]
pub struct QuakeCWeaponBehaviorCheckpoint {
    pub version: i64,
    pub definition: WeaponBehaviorDefinition,
    pub mode: String,
    pub source_time: f64,
    pub random: RandomState,
    pub machine: QuakeCMachineSnapshot,
    pub free: Vec<i64>,
    pub retired: Vec<i64>,
    pub bindings: Vec<QuakeCWeaponBinding>,
}

/// `QcWeaponBehaviorTarget` in
/// `src/app/bootstrap/simulation/quakec-weapon-behavior.ts`: one
/// session actor mirrored into the behavior entity table.
#[derive(Clone, Debug, PartialEq)]
pub struct QcWeaponBehaviorTarget {
    pub actor: ActorId,
    pub body: BodyState,
    pub health: f64,
    pub classname: String,
    pub name: String,
    pub solid: bool,
}

/// `QcWeaponBehaviorOptions` in
/// `src/app/bootstrap/simulation/quakec-weapon-behavior.ts`. The
/// remaining `QcWeaponBehaviorOptions` fields (`program`, `random`,
/// `scene`) and the `targets` / `aim` / `model` / `print` callbacks
/// are live host objects that only exist with the QuakeC runtime and
/// world scene; they stay host-bound with `quake-guest`.
#[derive(Clone, Debug, PartialEq)]
pub struct QcWeaponBehaviorOptions {
    pub definition: WeaponBehaviorDefinition,
    pub mode: String,
}

/// One resolved `QuakeCWeaponBehaviorSource.restore` binding: the
/// saved slot mapped to its live actor.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedQuakeCWeaponBinding {
    pub slot: i64,
    pub actor: ActorId,
    pub kind: String,
}

/// `QuakeCWeaponBehaviorSource.checkpoint` binding kind: a slot
/// bound to a live projectile is `"projectile"`, every other slot is
/// a `"target"`.
pub fn quake_c_weapon_binding_kind(is_projectile: bool) -> &'static str {
    if is_projectile {
        "projectile"
    } else {
        "target"
    }
}

/// `QuakeCWeaponBehaviorSource` instance `step` think gate: the
/// trajectory callback runs once `nextthink` lands in `(0, time]` and
/// a `think` function is installed; otherwise the step stands still.
pub fn quake_c_weapon_think_due(nextthink: f64, time: f64, think: i64) -> bool {
    nextthink > 0.0 && nextthink <= time && think != 0
}

/// `QuakeCWeaponBehaviorSource.restore` validation kernel: the
/// checkpoint version, definition identity, mode, source time and
/// random-state rules plus the saved free/binding/retired slot
/// ownership rules. `resolve` maps a saved actor to its live
/// identity.
pub fn validate_quake_c_weapon_behavior_restore(
    checkpoint: &QuakeCWeaponBehaviorCheckpoint,
    expected: &WeaponBehaviorDefinition,
    mode: &str,
    live_random: &RandomState,
    resolve: &dyn Fn(&SavedActorId) -> ActorId,
) -> Result<Vec<ResolvedQuakeCWeaponBinding>, String> {
    if checkpoint.version != 1
        || !same_weapon_behavior(&checkpoint.definition, expected)
        || checkpoint.mode != mode
        || !checkpoint.source_time.is_finite()
    {
        return Err("Incompatible QuakeC weapon behavior checkpoint".to_string());
    }
    if live_random != &checkpoint.random {
        return Err("Weapon behavior random source was not restored".to_string());
    }
    let count = checkpoint.machine.entity_count;
    let valid_slot = |slot: i64| slot > 0 && slot < count;
    let mut free: Vec<i64> = Vec::new();
    for slot in &checkpoint.free {
        if !valid_slot(*slot) || free.contains(slot) {
            return Err("Invalid saved behavior free slot".to_string());
        }
        free.push(*slot);
    }
    let mut resolved: Vec<ResolvedQuakeCWeaponBinding> = Vec::new();
    for binding in &checkpoint.bindings {
        if !valid_slot(binding.slot)
            || resolved.iter().any(|entry| entry.slot == binding.slot)
            || free.contains(&binding.slot)
        {
            return Err("Invalid saved behavior entity slot".to_string());
        }
        let actor = resolve(&binding.actor);
        if resolved.iter().any(|entry| entry.actor == actor) {
            return Err("Duplicate saved behavior actor reference".to_string());
        }
        resolved.push(ResolvedQuakeCWeaponBinding {
            slot: binding.slot,
            actor,
            kind: binding.kind.clone(),
        });
    }
    if (resolved.len() + free.len()) as i64 != count - 1 {
        return Err("Saved behavior entity ownership is incomplete".to_string());
    }
    let mut retired: Vec<i64> = Vec::new();
    for slot in &checkpoint.retired {
        if retired.contains(slot)
            || !resolved
                .iter()
                .any(|entry| entry.slot == *slot && entry.kind == "projectile")
        {
            return Err("Invalid retired behavior slot".to_string());
        }
        retired.push(*slot);
    }
    Ok(resolved)
}

/// Entity table capacity from
/// `new QcEntityMemory(classicQcEntityLayout(program), 8192)`.
pub const QUAKE_C_WEAPON_BEHAVIOR_ENTITY_CAPACITY: i64 = 8192;

/// `QuakeCWeaponBehaviorSource` slot bookkeeping (guest-free half):
/// the actor/slot maps and the free/projectile/retired/bound sets.
/// Entity field writes and machine execution stay host-bound; the
/// host clears a reused slot's bytes and grows the entity table up
/// to [`QUAKE_C_WEAPON_BEHAVIOR_ENTITY_CAPACITY`].
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCWeaponBehaviorSlots {
    pub slots: HashMap<ActorId, i64>,
    pub actors: HashMap<i64, ActorId>,
    pub free: HashSet<i64>,
    pub projectiles: HashSet<i64>,
    pub retired: HashSet<i64>,
    pub bound: HashSet<i64>,
    pub source_time: f64,
    entity_count: i64,
}

impl Default for QuakeCWeaponBehaviorSlots {
    fn default() -> Self {
        Self::new()
    }
}

impl QuakeCWeaponBehaviorSlots {
    pub fn new() -> Self {
        Self {
            slots: HashMap::new(),
            actors: HashMap::new(),
            free: HashSet::new(),
            projectiles: HashSet::new(),
            retired: HashSet::new(),
            bound: HashSet::new(),
            source_time: 0.0,
            entity_count: 1,
        }
    }

    pub fn entity_count(&self) -> i64 {
        self.entity_count
    }

    /// `allocate`: reuse a free slot, else grow the entity table.
    pub fn allocate(&mut self) -> i64 {
        if let Some(slot) = self.free.iter().min().copied() {
            self.free.remove(&slot);
            return slot;
        }
        let slot = self.entity_count;
        self.entity_count += 1;
        slot
    }

    /// `reference`: the slot for a live actor, allocating on first
    /// sight. Projectiles already have their actor mapping.
    pub fn reference(&mut self, actor: &ActorId) -> i64 {
        for slot in &self.projectiles {
            if self.actors.get(slot) == Some(actor) {
                return *slot;
            }
        }
        if let Some(slot) = self.slots.get(actor) {
            return *slot;
        }
        let slot = self.allocate();
        self.slots.insert(actor.clone(), slot);
        self.actors.insert(slot, actor.clone());
        slot
    }

    pub fn actor_at(&self, slot: i64) -> Option<&ActorId> {
        self.actors.get(&slot)
    }

    /// `refreshTargets` eviction half: live target slots stay, the
    /// excluded actor's slot stays, and projectile/bound slots stay;
    /// every other stale slot returns to `free`. Returns the evicted
    /// slots, sorted. Field zeroing of stale rows stays host-bound.
    pub fn evict_stale_targets(
        &mut self,
        live: &[ActorId],
        excluded: Option<&ActorId>,
    ) -> Vec<i64> {
        let live_set: HashSet<&ActorId> = live.iter().collect();
        let stale: Vec<(ActorId, i64)> = self
            .slots
            .iter()
            .filter(|(actor, _)| !live_set.contains(actor))
            .map(|(actor, slot)| (actor.clone(), *slot))
            .collect();
        let mut evicted = Vec::new();
        for (actor, slot) in stale {
            if excluded == Some(&actor)
                || self.projectiles.contains(&slot)
                || self.bound.contains(&slot)
            {
                continue;
            }
            self.slots.remove(&actor);
            self.actors.remove(&slot);
            self.free.insert(slot);
            evicted.push(slot);
        }
        evicted.sort_unstable();
        evicted
    }

    /// `attach` entry gates plus the `sourceTime` assignment.
    pub fn begin_launch(
        &mut self,
        launch: &WeaponBehaviorLaunch,
        definition: &WeaponBehaviorDefinition,
        launching: bool,
    ) -> Result<(), String> {
        if launch.role.name() != definition.role {
            return Err("Source behavior projectile role differs".to_string());
        }
        if launching {
            return Err("Weapon behavior launch is already active".to_string());
        }
        self.source_time = launch.time_seconds;
        Ok(())
    }

    /// `attach` spawn-capture gate: no spawns declines the shot, one
    /// spawn binds the projectile, more frees every spawned slot and
    /// fails. Returns the projectile slot.
    pub fn finish_launch(
        &mut self,
        spawned: &[i64],
        projectile: &ActorId,
    ) -> Result<Option<i64>, String> {
        match spawned.len() {
            0 => Ok(None),
            1 => {
                let slot = spawned[0];
                self.actors.insert(slot, projectile.clone());
                self.projectiles.insert(slot);
                Ok(Some(slot))
            }
            _ => {
                for slot in spawned {
                    self.retired.remove(slot);
                    self.free.insert(*slot);
                }
                Err(
                    "Behavior source produced multiple actors; a declared multi-projectile composition is required"
                        .to_string(),
                )
            }
        }
    }

    /// `attach` error-path cleanup: free the spawned slots.
    pub fn abort_launch(&mut self, spawned: &[i64]) {
        for slot in spawned {
            self.retired.remove(slot);
            self.free.insert(*slot);
        }
    }

    /// `instance`: bind the slot; a slot binds only once.
    pub fn bind_instance(&mut self, slot: i64) -> Result<(), String> {
        if !self.bound.insert(slot) {
            return Err("QuakeC projectile behavior already has an attachment".to_string());
        }
        Ok(())
    }

    /// `instance.close`: release the slot. The host instance guards
    /// re-entry with its own `closed` flag.
    pub fn close_instance(&mut self, slot: i64) {
        self.bound.remove(&slot);
        self.retired.remove(&slot);
        self.free.insert(slot);
        self.actors.remove(&slot);
        self.projectiles.remove(&slot);
    }

    /// `instance.step` pre-check: stands still when closed, retired,
    /// or not yet due.
    pub fn is_step_due(
        &self,
        slot: i64,
        closed: bool,
        nextthink: f64,
        time: f64,
        think: i64,
    ) -> bool {
        !closed && !self.retired.contains(&slot) && quake_c_weapon_think_due(nextthink, time, think)
    }

    /// `resume`: the live slot for a restored projectile.
    pub fn resume(&self, projectile: &ActorId) -> Result<i64, String> {
        for slot in &self.projectiles {
            if self.actors.get(slot) == Some(projectile) {
                return Ok(*slot);
            }
        }
        Err("Saved projectile has no restored QuakeC behavior".to_string())
    }

    /// `checkpoint` guard: saving during a launch fails.
    pub fn check_checkpoint_preconditions(&self, launching: bool) -> Result<(), String> {
        if launching {
            return Err("Cannot save during a weapon behavior launch".to_string());
        }
        Ok(())
    }

    /// `restore` state preconditions: the source must be idle and
    /// unbound.
    pub fn check_restore_preconditions(&self, launching: bool) -> Result<(), String> {
        if !self.actors.is_empty() || launching {
            return Err("Incompatible QuakeC weapon behavior checkpoint".to_string());
        }
        Ok(())
    }

    pub fn checkpoint_free(&self) -> Vec<i64> {
        let mut free: Vec<i64> = self.free.iter().copied().collect();
        free.sort_unstable();
        free
    }

    pub fn checkpoint_retired(&self) -> Vec<i64> {
        let mut retired: Vec<i64> = self.retired.iter().copied().collect();
        retired.sort_unstable();
        retired
    }

    pub fn checkpoint_bindings(
        &self,
        encode: &dyn Fn(&ActorId) -> SavedActorId,
    ) -> Vec<QuakeCWeaponBinding> {
        let mut rows: Vec<QuakeCWeaponBinding> = self
            .actors
            .iter()
            .map(|(slot, actor)| QuakeCWeaponBinding {
                slot: *slot,
                actor: encode(actor),
                kind: quake_c_weapon_binding_kind(self.projectiles.contains(slot)).to_string(),
            })
            .collect();
        rows.sort_by_key(|row| row.slot);
        rows
    }

    /// `restore` state application after
    /// [`validate_quake_c_weapon_behavior_restore`]: adopts the saved
    /// source time and ownership sets and rebuilds the actor maps.
    pub fn apply_restore(
        &mut self,
        source_time: f64,
        entity_count: i64,
        free: &[i64],
        retired: &[i64],
        resolved: &[ResolvedQuakeCWeaponBinding],
    ) {
        self.source_time = source_time;
        self.entity_count = entity_count;
        self.free = free.iter().copied().collect();
        self.retired = retired.iter().copied().collect();
        self.slots.clear();
        self.actors.clear();
        self.projectiles.clear();
        for binding in resolved {
            self.actors.insert(binding.slot, binding.actor.clone());
            if binding.kind == "projectile" {
                self.projectiles.insert(binding.slot);
            } else {
                self.slots.insert(binding.actor.clone(), binding.slot);
            }
        }
    }
}

/// `refreshTargets` solid word: solid targets are `2`, others `0`.
pub fn quake_c_weapon_target_solid(solid: bool) -> f64 {
    if solid {
        2.0
    } else {
        0.0
    }
}

/// Constructor mode globals: `deathmatch` / `coop` set to `1` when
/// the mode matches, else `0`; unknown globals are not written.
pub fn quake_c_weapon_mode_global(mode: &str, global: &str) -> Option<f64> {
    match global {
        "deathmatch" => Some(if mode == "deathmatch" { 1.0 } else { 0.0 }),
        "coop" => Some(if mode == "coop" { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// `traceline` move selector for `Math.trunc(mode)`.
pub fn quake_c_weapon_traceline_move(mode: f64) -> &'static str {
    match mode.trunc() as i64 {
        1 => "no-monsters",
        2 => "missile",
        _ => "normal",
    }
}

/// Trace boolean globals as floats.
pub fn quake_c_weapon_trace_flag(value: bool) -> f64 {
    if value {
        1.0
    } else {
        0.0
    }
}

/// `findradius` inclusion: the distance from the center to the
/// bounds center is within the radius.
pub fn quake_c_weapon_in_find_radius(
    center: (f64, f64, f64),
    origin: (f64, f64, f64),
    mins: (f64, f64, f64),
    maxs: (f64, f64, f64),
    radius: f64,
) -> bool {
    let axis = |c: f64, o: f64, lo: f64, hi: f64| c - (o + (lo + hi) * 0.5);
    let x = axis(center.0, origin.0, mins.0, maxs.0);
    let y = axis(center.1, origin.1, mins.1, maxs.1);
    let z = axis(center.2, origin.2, mins.2, maxs.2);
    (x * x + y * y + z * z).sqrt().partial_cmp(&radius) != Some(std::cmp::Ordering::Greater)
}

/// `spawn` builtin error: no launch is capturing spawns.
pub fn quake_c_weapon_spawn_error(spawn_active: bool) -> Option<&'static str> {
    if spawn_active {
        None
    } else {
        Some("Trajectory callback spawned an undeclared additional actor")
    }
}

/// `remove` builtin error: only own projectiles or launches' spawns
/// may retire.
pub fn quake_c_weapon_remove_error(is_projectile: bool, is_spawned: bool) -> Option<&'static str> {
    if is_projectile || is_spawned {
        None
    } else {
        Some("Trajectory behavior cannot remove another owner’s actor")
    }
}

/// `setmodel` builtin error: the model lookup must resolve.
pub fn quake_c_weapon_model_error(found: bool, path: &str) -> Option<String> {
    if found {
        None
    } else {
        Some(format!("No source model: {path}"))
    }
}

/// `aim` builtin error: the shooter slot must map to a shared actor.
pub fn quake_c_weapon_aim_error(has_shooter: bool) -> Option<&'static str> {
    if has_shooter {
        None
    } else {
        Some("Behavior aim has no shared shooter")
    }
}

/// `pointcontents` builtin error: the scene sample must stay in the
/// Q1 dialect.
pub fn quake_c_weapon_contents_error(is_q1: bool) -> Option<&'static str> {
    if is_q1 {
        None
    } else {
        Some("Behavior contents lost source dialect")
    }
}

/// `traceline` builtin error: the scene trace must stay in the Q1
/// dialect.
pub fn quake_c_weapon_trace_error(is_q1: bool) -> Option<&'static str> {
    if is_q1 {
        None
    } else {
        Some("Behavior trace lost source dialect")
    }
}

/// `traceline` builtin: the six float globals published from a trace,
/// in source order.
pub fn quake_c_weapon_trace_globals(
    fraction: f64,
    all_solid: bool,
    start_solid: bool,
    in_water: bool,
    in_open: bool,
    plane_dist: f64,
) -> Vec<(&'static str, f64)> {
    vec![
        ("trace_fraction", fraction),
        ("trace_allsolid", quake_c_weapon_trace_flag(all_solid)),
        ("trace_startsolid", quake_c_weapon_trace_flag(start_solid)),
        ("trace_inwater", quake_c_weapon_trace_flag(in_water)),
        ("trace_inopen", quake_c_weapon_trace_flag(in_open)),
        ("trace_plane_dist", plane_dist),
    ]
}

/// `traceline` builtin pass actor: the shooter slot's actor, falling
/// back to the launching projectile.
pub fn quake_c_weapon_trace_pass_actor(
    slot_actor: Option<&ActorId>,
    launching_projectile: Option<&ActorId>,
) -> Option<ActorId> {
    slot_actor
        .cloned()
        .or_else(|| launching_projectile.cloned())
}

/// `sprint` builtin recipient: the message targets the slot's actor,
/// or no recipient when the slot is unbound.
pub fn quake_c_weapon_sprint_recipient(slot_actor: Option<&ActorId>) -> Option<ActorId> {
    slot_actor.cloned()
}

/// `readQuakeCWeaponBehaviorCheckpoint`.
pub fn read_quake_c_weapon_behavior_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<QuakeCWeaponBehaviorCheckpoint, SaveFormatError> {
    let machine = reader.field("machine")?;
    Ok(QuakeCWeaponBehaviorCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        definition: read_weapon_behavior_definition(&reader.field("definition")?, expected)?,
        mode: reader
            .field("mode")?
            .choice(&["singleplayer", "coop", "deathmatch"])?,
        source_time: reader.field("sourceTime")?.finite()?,
        random: crate::save_profiles::read_random(&reader.field("random")?)?,
        machine: QuakeCMachineSnapshot {
            globals: machine.field("globals")?.bytes()?,
            entities: machine.field("entities")?.bytes()?,
            strings: machine.field("strings")?.bytes()?,
            entity_count: machine.field("entityCount")?.integer(1)?,
            statement: machine.field("statement")?.integer(i64::MIN)?,
            function_index: machine.field("functionIndex")?.literal_i64(0)?,
            argument_count: machine.field("argumentCount")?.integer(0)?,
            profiling: machine.field("profiling")?.list(|value| value.integer(0))?,
            trace_enabled: machine.field("traceEnabled")?.boolean()?,
        },
        free: reader.field("free")?.list(|value| value.integer(1))?,
        retired: reader.field("retired")?.list(|value| value.integer(1))?,
        bindings: reader.field("bindings")?.list(|entry| {
            Ok(QuakeCWeaponBinding {
                slot: entry.field("slot")?.integer(1)?,
                actor: crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
                kind: entry.field("kind")?.choice(&["target", "projectile"])?,
            })
        })?,
    })
}
