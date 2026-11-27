// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior and guest source hosts.
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_weapon_behavior; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the guest
//! weapon sources that had no Rust counterpart under
//! `src/app/bootstrap/simulation/`:
//! - `quakec-weapon-behavior.ts` (`QuakeCWeaponBehaviorSource`)
//! - `qvm-weapon-behavior.ts` (`QvmWeaponBehaviorSource`)
//! - `qvm-grapple-source.ts` (`QvmGrappleSource`)
//! - `q3/native-guest-source.ts` (`Q3NativeGuestSource`)
//!
//! The guest execution engines (`QcMachine`, `QvmGame`,
//! `GuestCallRunner`) stay behind the host remainder: this module
//! owns the definition identity gates, source-kind dispatch,
//! checkpoint binding (whose readers `quake-persistence`
//! already owns), QVM target shaping, and Q3 native admission —
//! `SimulationRuntime` adopts them through the seam traits.

use std::collections::HashSet;

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::mods::ModuleIdentity;
use quake_contracts::numeric::RandomState;
use quake_contracts::weapon_behaviors::{
    same_weapon_behavior, WeaponBehaviorCallback, WeaponBehaviorDefinition, WeaponBehaviorLaunch,
    WeaponTrajectoryUpdate,
};
use quake_contracts::world::BodyState;
use quake_guest::q3_native_profile::{prepare_q3_native_valid, q3_native_profile, Q3NativeProfile};
use quake_guest::qc_weapon_behavior_profile::{
    qc_weapon_behavior_capability_error, QcProgramTypes,
};
use quake_persistence::quakec_weapon_behavior_checkpoint::{
    quake_c_weapon_mode_global, quake_c_weapon_think_due, validate_quake_c_weapon_behavior_restore,
};
pub use quake_persistence::quakec_weapon_behavior_checkpoint::{
    QcWeaponBehaviorTarget, QuakeCMachineSnapshot, QuakeCWeaponBehaviorCheckpoint,
    QuakeCWeaponBehaviorSlots,
};
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{SaveFormatError, SaveReader};

// ---------------------------------------------------------------------------
// quakec-weapon-behavior.ts + qvm-weapon-behavior.ts
// ---------------------------------------------------------------------------

/// Source kind driving the weapon behavior (`definition.fire`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponBehaviorSourceKind {
    QuakeC,
    Qvm,
}

/// Select the source kind from the definition fire callback.
/// `NativeArtifact` definitions are guest-native launches, not
/// behavior sources: the TS sources cover QuakeC and QVM only.
pub fn weapon_behavior_source_kind(
    definition: &WeaponBehaviorDefinition,
) -> Result<WeaponBehaviorSourceKind, String> {
    match &definition.fire {
        WeaponBehaviorCallback::Quakec { .. } => Ok(WeaponBehaviorSourceKind::QuakeC),
        WeaponBehaviorCallback::Qvm { .. } => Ok(WeaponBehaviorSourceKind::Qvm),
        WeaponBehaviorCallback::NativeArtifact { .. } => Err(
            "NativeArtifact behavior is a guest host remainder, not a QuakeC/QVM source"
                .to_string(),
        ),
    }
}

/// QuakeC program stub for the definition gates
/// (`QcProgram` subset): artifact digest plus per-function first
/// statements and parameter sizes.
#[derive(Clone, Debug, PartialEq)]
pub struct QcFunctionIndex {
    pub first_statement: Option<i64>,
    pub parameter_sizes: Vec<usize>,
}

/// QuakeC function table for a program artifact digest.
#[derive(Clone, Debug, PartialEq)]
pub struct QcProgramIndex {
    pub digest: String,
    pub functions: Vec<QcFunctionIndex>,
}

fn same_module_identity(left: &ModuleIdentity, right: &ModuleIdentity) -> bool {
    left.id == right.id
        && left.digest == right.digest
        && left.revision == right.revision
        && left.artifact_path == right.artifact_path
}

fn check_callback_identity(
    callback: &WeaponBehaviorCallback,
    expected: &ModuleIdentity,
    kind: &str,
) -> Result<i64, String> {
    match callback {
        WeaponBehaviorCallback::Quakec {
            module,
            function_index,
        } => {
            if kind != "quakec" {
                return Err("Behavior callback is not QuakeC".to_string());
            }
            if !same_module_identity(module, expected) {
                return Err("Behavior callback identity differs from its source module".to_string());
            }
            Ok(*function_index)
        }
        _ => Err("Behavior callback is not QuakeC".to_string()),
    }
}

/// QuakeC definition identity gates from the
/// `QuakeCWeaponBehaviorSource` constructor: the declared module
/// digest must match the program, the fire (and optional activate)
/// callbacks must be QuakeC callbacks for that exact module, and
/// each function index must name a zero-parameter function with a
/// first statement.
pub fn validate_quake_c_definition(
    definition: &WeaponBehaviorDefinition,
    program: &QcProgramIndex,
) -> Result<(), String> {
    if definition.module.digest != program.digest {
        return Err("Weapon behavior requires its exact declared QuakeC artifact".to_string());
    }
    if !matches!(definition.fire, WeaponBehaviorCallback::Quakec { .. }) {
        return Err("Behavior callback is not QuakeC".to_string());
    }
    if let Some(activate) = &definition.activate {
        check_callback_identity(activate, &definition.module, "quakec")?;
    }
    for callback in [Some(&definition.fire), definition.activate.as_ref()] {
        let Some(callback) = callback else {
            continue;
        };
        let index = check_callback_identity(callback, &definition.module, "quakec")?;
        if index <= 0 {
            return Err("Behavior callback identity differs from its source module".to_string());
        }
        let Some(function) = program.functions.get(index as usize) else {
            return Err("Behavior callback identity differs from its source module".to_string());
        };
        match function.first_statement {
            Some(first) if first >= 0 => {}
            _ => {
                return Err("Behavior callback identity differs from its source module".to_string())
            }
        }
        if !function.parameter_sizes.is_empty() {
            return Err("Behavior callback identity differs from its source module".to_string());
        }
    }
    Ok(())
}

/// `readQuakeCWeaponBehaviorCheckpoint` binding plus the
/// definition-equality verification the TS source performs on
/// restore. Fails closed when the checkpoint's definition differs
/// from the expected live definition.
pub fn bind_quake_c_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<
    quake_persistence::quakec_weapon_behavior_checkpoint::QuakeCWeaponBehaviorCheckpoint,
    SaveFormatError,
> {
    let checkpoint = quake_persistence::quakec_weapon_behavior_checkpoint::read_quake_c_weapon_behavior_checkpoint(
        reader, expected,
    )?;
    if !same_weapon_behavior(&checkpoint.definition, expected) {
        return Err(SaveFormatError {
            path: "weapon-behavior".to_string(),
            message: "QuakeC weapon checkpoint definition differs from the live definition"
                .to_string(),
        });
    }
    Ok(checkpoint)
}

// ---------------------------------------------------------------------------
// quakec-weapon-behavior.ts: `QuakeCWeaponBehaviorSource`
// ---------------------------------------------------------------------------

/// Game mode for the QuakeC weapon behavior source
/// (`QcWeaponBehaviorOptions["mode"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcWeaponBehaviorMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

impl QcWeaponBehaviorMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            QcWeaponBehaviorMode::Singleplayer => "singleplayer",
            QcWeaponBehaviorMode::Coop => "coop",
            QcWeaponBehaviorMode::Deathmatch => "deathmatch",
        }
    }
}

/// Parse a checkpoint/option mode spelling; anything else fails closed.
pub fn parse_qc_weapon_behavior_mode(raw: &str) -> Result<QcWeaponBehaviorMode, String> {
    match raw {
        "singleplayer" => Ok(QcWeaponBehaviorMode::Singleplayer),
        "coop" => Ok(QcWeaponBehaviorMode::Coop),
        "deathmatch" => Ok(QcWeaponBehaviorMode::Deathmatch),
        _ => Err(format!("unknown QuakeC weapon behavior mode {raw}")),
    }
}

/// `qcWeaponBehaviorCapabilityError` gate from the
/// `QuakeCWeaponBehaviorSource` constructor: the program must declare
/// every required entity field/global with its expected QC value
/// type. The definition identity gates stay in
/// [`validate_quake_c_definition`].
pub fn validate_quake_c_capability(program: &QcProgramTypes) -> Result<(), String> {
    match qc_weapon_behavior_capability_error(program) {
        None => Ok(()),
        Some(error) => Err(error),
    }
}

/// `saved_actor_id` encoding for [`QuakeCWeaponBehaviorSource::checkpoint`]
/// bindings (slot + generation, resolved by the session registry on
/// restore like the rerelease source).
pub fn saved_actor_id(actor: &ActorId) -> SavedActorId {
    SavedActorId {
        slot: i64::from(actor.slot()),
        generation: i64::from(actor.generation()),
    }
}

fn quake_c_callback_function_index(callback: &WeaponBehaviorCallback) -> Result<i64, String> {
    match callback {
        WeaponBehaviorCallback::Quakec { function_index, .. } => Ok(*function_index),
        _ => Err("Behavior callback is not QuakeC".to_string()),
    }
}

/// One attached QuakeC trajectory (`instance(slot)` in TS). The session
/// owns it and drives [`QuakeCWeaponBehaviorSource::step_instance`] /
/// [`QuakeCWeaponBehaviorSource::close_instance`] so the source state
/// stays authoritative (the `closed` guard is per-instance, like TS).
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCWeaponBehaviorInstance {
    pub definition: WeaponBehaviorDefinition,
    pub slot: i64,
    pub initial: WeaponTrajectoryUpdate,
    pub closed: bool,
}

/// Live host seam for the QuakeC weapon behavior source
/// (`QuakeCWeaponBehaviorSource`).
///
/// The TS source owns the guest (`QcMachine` + `QcEntityMemory`), the
/// program globals (`self`/`other`/`time`/mode/trace globals) and the
/// `RandomSource` / scene / aim / model / print callbacks, and calls
/// through to them inline. This Rust port has no QcMachine in this
/// module: every guest leg below is host remainder driven through this
/// trait (production pumps a [`quake_guest::qc_program::QcProgram`]
/// machine with `Q1_DONOR_PROFILE`). The portable state machine,
/// validation and checkpoint rules in this module stay exact; nothing
/// here is faked. Slot bookkeeping (`allocate`/`reference`/evict,
/// launch gates, binding, restore validation) lives in
/// [`QuakeCWeaponBehaviorSlots`] + [`validate_quake_c_weapon_behavior_restore`]
/// in `quake-persistence`; this trait only covers entity-field IO,
/// machine execution and the world callbacks.
///
/// The `invoke` legs run the donor callbacks (`activate`, `fire`, then
/// per-instance `think`) with `self` set to the invocation slot's
/// reference, `other` cleared and the `time` global set to the launch /
/// step time, restoring the prior `self`/`other` even on fault. While
/// an `invoke` runs, the guest builtins behave exactly as in TS:
///
/// - `spawn` (launch invocations only): allocate via the borrowed
///   slots, zero the reused slot's bytes (fresh slots are already
///   zero-initialized), push the slot to the spawn capture and return
///   its reference; with no spawn capture (step `think`) fail with
///   `Trajectory callback spawned an undeclared additional actor`
///   (`quake_c_weapon_spawn_error`). The host bounds growth to
///   `QUAKE_C_WEAPON_BEHAVIOR_ENTITY_CAPACITY` (8192).
/// - `remove`: retire the slot only when it is a projectile or a
///   captured spawn; otherwise fail with `Trajectory behavior cannot
///   remove another owner's actor` (`quake_c_weapon_remove_error`).
/// - `setorigin` / `setsize`: write `origin` / `mins` / `maxs` fields.
/// - `setmodel`: resolve via the model callback; no model fails with
///   `No source model: {path}`; write `model`/`modelindex` and the
///   model bounds.
/// - `sound`: no-op (the selected launcher owns presentation).
/// - `sprint` / `bprint` / `dprint`: via the print callback; `sprint`
///   targets the slot's actor (or `null`).
/// - `aim`: via the aim callback; a slot with no shared shooter fails
///   with `Behavior aim has no shared shooter`.
/// - `pointcontents` / `traceline`: via the scene queries; a dialect
///   change fails with `Behavior contents/trace lost source dialect`.
///   `traceline` picks the move via `quake_c_weapon_traceline_move`
///   over `trunc(mode)`, publishes the trace flags via
///   `quake_c_weapon_trace_flag`, writes `trace_endpos` /
///   `trace_plane_normal` / `trace_ent`, and falls back to the
///   launching projectile (or `null`) when the shooter slot has no
///   actor.
/// - `findradius`: walk slots `1..entity_count`, skipping free /
///   retired / non-solid rows, include iff
///   `quake_c_weapon_in_find_radius`, link via `chain`, and return the
///   head reference.
pub trait QuakeCWeaponBehaviorHost {
    /// `this.global(name, value)`: write a float global when the
    /// program defines it, else ignore (constructor mode globals,
    /// `time`, trace globals).
    fn write_global(&mut self, name: &str, value: f64);
    /// `options.targets()`: the live session actors to mirror.
    fn targets(&mut self) -> Vec<QcWeaponBehaviorTarget>;
    /// `allocate` zero-fill: clear a reused slot's entity bytes.
    fn clear_slot(&mut self, slot: i64);
    /// `refreshTargets` projection + `projectBody` for a live target:
    /// `origin`/`velocity`/`angles`/`mins`/`maxs` from the body,
    /// `health`, `solid` (`2`/`0`), interned `classname`/`netname`.
    fn project_target(&mut self, slot: i64, target: &QcWeaponBehaviorTarget) -> Result<(), String>;
    /// `refreshTargets` stale row: zero `health` / `solid`.
    fn zero_stale_target(&mut self, slot: i64) -> Result<(), String>;
    /// `attach`: copy `angles` into `v_angle` on the shooter slot.
    fn copy_angles_to_view(&mut self, slot: i64) -> Result<(), String>;
    /// `instance.step` `projectBody`: `origin`/`velocity`/`angles`/
    /// `mins`/`maxs` from the live body.
    fn project_body(&mut self, slot: i64, body: &BodyState) -> Result<(), String>;
    /// `instance.step`: the `nextthink` float.
    fn read_nextthink(&mut self, slot: i64) -> Result<f64, String>;
    /// `instance.step`: the `think` function index (`0` stands still).
    fn read_think(&mut self, slot: i64) -> Result<i64, String>;
    /// `instance.step`: clear `nextthink` before invoking `think`.
    fn clear_nextthink(&mut self, slot: i64) -> Result<(), String>;
    /// `instance` `initial` / `step` result: the
    /// `origin`/`velocity`/`angles` trajectory.
    fn trajectory_of(&mut self, slot: i64) -> Result<WeaponTrajectoryUpdate, String>;
    /// `invoke(functionIndex, slot, time)`: one guest callback run.
    /// `launching_projectile` is the `this.launching` traceline
    /// fallback (`Some` during `attach`, `None` during `step`).
    /// `spawn_capture` is the `this.spawned` capture (`Some` during
    /// `attach`, `None` during `step` so `spawn` fails closed).
    fn invoke(
        &mut self,
        function_index: i64,
        slot: i64,
        time: f64,
        launching_projectile: Option<&ActorId>,
        slots: &mut QuakeCWeaponBehaviorSlots,
        spawn_capture: Option<&mut Vec<i64>>,
    ) -> Result<(), String>;
    /// `checkpoint` / `restore`: the idle-boundary machine snapshot.
    /// `usize`/`u32` guest words map to the persistence `i64` image.
    fn machine_snapshot(&self) -> Result<QuakeCMachineSnapshot, String>;
    /// `restore`: install a validated machine snapshot + entity bytes.
    fn restore_machine(&mut self, snapshot: &QuakeCMachineSnapshot) -> Result<(), String>;
    /// `checkpoint` / `restore`: the `RandomSource` checkpoint state;
    /// restore compares it against the saved state.
    fn random_checkpoint(&self) -> RandomState;
}

/// `QuakeCWeaponBehaviorSource` in TS. Holds the live definition and
/// mode, the guest-free slot bookkeeping
/// ([`QuakeCWeaponBehaviorSlots`]) and the launch-capture gate
/// (`launching` / `launching_projectile` / `spawned`). Entity-field IO
/// and machine execution go through [`QuakeCWeaponBehaviorHost`]; the
/// portable transitions below match TS exactly.
pub struct QuakeCWeaponBehaviorSource {
    definition: WeaponBehaviorDefinition,
    mode: QcWeaponBehaviorMode,
    slots: QuakeCWeaponBehaviorSlots,
    launching: bool,
    launching_projectile: Option<ActorId>,
    spawned: Vec<i64>,
}

impl QuakeCWeaponBehaviorSource {
    /// `constructor`: capability + definition identity gates, fresh
    /// slot table, and the `deathmatch` / `coop` mode globals.
    pub fn create(
        host: &mut dyn QuakeCWeaponBehaviorHost,
        definition: WeaponBehaviorDefinition,
        program: &QcProgramIndex,
        program_types: &QcProgramTypes,
        mode: QcWeaponBehaviorMode,
    ) -> Result<Self, String> {
        validate_quake_c_capability(program_types)?;
        validate_quake_c_definition(&definition, program)?;
        let source = Self {
            definition: definition.clone(),
            mode,
            slots: QuakeCWeaponBehaviorSlots::new(),
            launching: false,
            launching_projectile: None,
            spawned: Vec::new(),
        };
        for name in ["deathmatch", "coop"] {
            if let Some(value) = quake_c_weapon_mode_global(mode.as_str(), name) {
                host.write_global(name, value);
            }
        }
        // Return value guard: `source` is exercised; silence dead-var.
        let _ = &source.definition;
        Ok(source)
    }

    /// `definition` getter.
    pub fn definition(&self) -> &WeaponBehaviorDefinition {
        &self.definition
    }

    /// `options.mode` getter.
    pub fn mode(&self) -> QcWeaponBehaviorMode {
        self.mode
    }

    /// `sourceTime` getter.
    pub fn source_time(&self) -> f64 {
        self.slots.source_time
    }

    /// `reference(actor)` with the `allocate` zero-fill leg: a slot
    /// reused from `free` is cleared before first use (fresh growth
    /// slots are already zero-initialized). Already-mapped slots are
    /// never in `free`, so they are not cleared.
    fn resolve_slot(&mut self, host: &mut dyn QuakeCWeaponBehaviorHost, actor: &ActorId) -> i64 {
        let free_before: HashSet<i64> = self.slots.free.clone();
        let slot = self.slots.reference(actor);
        if free_before.contains(&slot) {
            host.clear_slot(slot);
        }
        slot
    }

    /// `refreshTargets(excluded)`: mirror live targets, zero stale
    /// rows, and evict departed targets (kept stale rows stay zeroed,
    /// exactly like TS).
    fn refresh_targets(
        &mut self,
        host: &mut dyn QuakeCWeaponBehaviorHost,
        excluded: Option<&ActorId>,
    ) -> Result<(), String> {
        let targets = host.targets();
        let mut live: HashSet<ActorId> = HashSet::new();
        for target in &targets {
            if Some(&target.actor) == excluded {
                continue;
            }
            live.insert(target.actor.clone());
            let slot = self.resolve_slot(host, &target.actor);
            if self.slots.projectiles.contains(&slot) {
                continue;
            }
            host.project_target(slot, target)?;
        }
        let stale: Vec<i64> = self
            .slots
            .slots
            .iter()
            .filter(|(actor, _)| !live.contains(actor))
            .map(|(_, slot)| *slot)
            .collect();
        for slot in &stale {
            host.zero_stale_target(*slot)?;
        }
        let live_list: Vec<ActorId> = live.into_iter().collect();
        self.slots.evict_stale_targets(&live_list, excluded);
        Ok(())
    }

    /// `instance(slot)`: bind the slot and capture the initial
    /// trajectory. The trajectory is read before binding so a host
    /// fault cannot leak the `bound` marker (the success path is
    /// identical to TS).
    fn make_instance(
        &mut self,
        host: &mut dyn QuakeCWeaponBehaviorHost,
        slot: i64,
    ) -> Result<QuakeCWeaponBehaviorInstance, String> {
        let initial = host.trajectory_of(slot)?;
        self.slots.bind_instance(slot)?;
        Ok(QuakeCWeaponBehaviorInstance {
            definition: self.definition.clone(),
            slot,
            initial,
            closed: false,
        })
    }

    /// `attach(launch)`: role + launch gates, target refresh, the
    /// `v_angle` copy, `activate`/`fire` invocations with spawn
    /// capture, and the single-projectile instance. `None` when the
    /// callbacks decline the shot.
    pub fn attach(
        &mut self,
        host: &mut dyn QuakeCWeaponBehaviorHost,
        launch: WeaponBehaviorLaunch,
    ) -> Result<Option<QuakeCWeaponBehaviorInstance>, String> {
        self.slots
            .begin_launch(&launch, &self.definition, self.launching)?;
        let projectile_id = launch.projectile.id().clone();
        self.refresh_targets(host, Some(&projectile_id))?;
        let shooter = self.resolve_slot(host, &launch.shooter);
        host.copy_angles_to_view(shooter)?;
        let fire = quake_c_callback_function_index(&self.definition.fire)?;
        let activate = self
            .definition
            .activate
            .as_ref()
            .map(quake_c_callback_function_index)
            .transpose()?;
        self.launching = true;
        self.launching_projectile = Some(projectile_id.clone());
        self.spawned = Vec::new();
        let mut invoke_error: Option<String> = None;
        if let Some(index) = activate {
            if let Err(error) = host.invoke(
                index,
                shooter,
                launch.time_seconds,
                Some(&projectile_id),
                &mut self.slots,
                Some(&mut self.spawned),
            ) {
                invoke_error = Some(error);
            }
        }
        if invoke_error.is_none() {
            if let Err(error) = host.invoke(
                fire,
                shooter,
                launch.time_seconds,
                Some(&projectile_id),
                &mut self.slots,
                Some(&mut self.spawned),
            ) {
                invoke_error = Some(error);
            }
        }
        self.launching = false;
        self.launching_projectile = None;
        let spawned = std::mem::take(&mut self.spawned);
        if let Some(error) = invoke_error {
            self.slots.abort_launch(&spawned);
            return Err(error);
        }
        match self.slots.finish_launch(&spawned, &projectile_id)? {
            None => Ok(None),
            Some(slot) => {
                let instance = self.make_instance(host, slot)?;
                Ok(Some(instance))
            }
        }
    }

    /// `resume(projectile)`: the live slot for a restored projectile.
    pub fn resume(
        &mut self,
        host: &mut dyn QuakeCWeaponBehaviorHost,
        projectile: &ActorId,
    ) -> Result<QuakeCWeaponBehaviorInstance, String> {
        let slot = self.slots.resume(projectile)?;
        self.make_instance(host, slot)
    }

    /// `instance.step(body, time)`: refresh, project, and run `think`
    /// once `nextthink` lands in `(0, time]`; otherwise stand still.
    pub fn step_instance(
        &mut self,
        host: &mut dyn QuakeCWeaponBehaviorHost,
        instance: &mut QuakeCWeaponBehaviorInstance,
        body: &BodyState,
        time_seconds: f64,
    ) -> Result<Option<WeaponTrajectoryUpdate>, String> {
        if instance.closed || self.slots.retired.contains(&instance.slot) {
            return Ok(None);
        }
        self.slots.source_time = time_seconds;
        self.refresh_targets(host, None)?;
        host.project_body(instance.slot, body)?;
        let nextthink = host.read_nextthink(instance.slot)?;
        let think = host.read_think(instance.slot)?;
        if !quake_c_weapon_think_due(nextthink, time_seconds, think) {
            return Ok(None);
        }
        host.clear_nextthink(instance.slot)?;
        host.invoke(
            think,
            instance.slot,
            time_seconds,
            None,
            &mut self.slots,
            None,
        )?;
        if self.slots.retired.contains(&instance.slot) {
            return Ok(None);
        }
        Ok(Some(host.trajectory_of(instance.slot)?))
    }

    /// `instance.close()`: release the slot (pure bookkeeping, there
    /// is no host leg in TS).
    pub fn close_instance(&mut self, instance: &mut QuakeCWeaponBehaviorInstance) {
        if instance.closed {
            return;
        }
        instance.closed = true;
        self.slots.close_instance(instance.slot);
    }

    /// `checkpoint()`: guard against saving mid-launch, then capture
    /// the machine image, random state and ownership rows from the
    /// persistence checkpoint shape.
    pub fn checkpoint(
        &mut self,
        host: &dyn QuakeCWeaponBehaviorHost,
    ) -> Result<QuakeCWeaponBehaviorCheckpoint, String> {
        self.slots.check_checkpoint_preconditions(self.launching)?;
        Ok(QuakeCWeaponBehaviorCheckpoint {
            version: 1,
            definition: self.definition.clone(),
            mode: self.mode.as_str().to_string(),
            source_time: self.slots.source_time,
            random: host.random_checkpoint(),
            machine: host.machine_snapshot()?,
            free: self.slots.checkpoint_free(),
            retired: self.slots.checkpoint_retired(),
            bindings: self
                .slots
                .checkpoint_bindings(&|actor| saved_actor_id(actor)),
        })
    }

    /// `restore(checkpoint, actorReference)`: validate the version /
    /// definition / mode / source-time / random / slot ownership
    /// rules, install the machine image, and rebuild the actor maps.
    /// The random state is host-owned (validated, not adopted).
    pub fn restore(
        &mut self,
        host: &mut dyn QuakeCWeaponBehaviorHost,
        checkpoint: &QuakeCWeaponBehaviorCheckpoint,
        resolve: &dyn Fn(&SavedActorId) -> ActorId,
    ) -> Result<(), String> {
        self.slots.check_restore_preconditions(self.launching)?;
        let live_random: RandomState = host.random_checkpoint();
        let resolved = validate_quake_c_weapon_behavior_restore(
            checkpoint,
            &self.definition,
            self.mode.as_str(),
            &live_random,
            resolve,
        )?;
        host.restore_machine(&checkpoint.machine)?;
        self.slots.apply_restore(
            checkpoint.source_time,
            checkpoint.machine.entity_count,
            &checkpoint.free,
            &checkpoint.retired,
            &resolved,
        );
        Ok(())
    }
}

/// `readQvmWeaponBehaviorCheckpoint` binding plus definition
/// verification (QVM twin of [`bind_quake_c_checkpoint`]).
pub fn bind_qvm_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<
    quake_persistence::qvm_weapon_behavior_checkpoint::QvmWeaponBehaviorCheckpoint,
    SaveFormatError,
> {
    let checkpoint =
        quake_persistence::qvm_weapon_behavior_checkpoint::read_qvm_weapon_behavior_checkpoint(
            reader, expected,
        )?;
    if !same_weapon_behavior(&checkpoint.definition, expected) {
        return Err(SaveFormatError {
            path: "weapon-behavior".to_string(),
            message: "QVM weapon checkpoint definition differs from the live definition"
                .to_string(),
        });
    }
    Ok(checkpoint)
}

/// QVM profile admission from the `QvmWeaponBehaviorSource`
/// constructor: the profile definition must be the QVM twin of
/// the selected definition. Profile/artifact validation itself
/// lives in `quake-guest` (`validate_qvm_weapon_profile`).
pub fn validate_qvm_definition(
    definition: &WeaponBehaviorDefinition,
    profile_definition: &WeaponBehaviorDefinition,
) -> Result<(), String> {
    if !matches!(definition.fire, WeaponBehaviorCallback::Qvm { .. }) {
        return Err("QVM weapon behavior requires a QVM fire callback".to_string());
    }
    if !same_weapon_behavior(definition, profile_definition) {
        return Err(
            "QVM weapon profile definition differs from the selected definition".to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// qvm-grapple-source.ts: target shaping
// ---------------------------------------------------------------------------

/// QVM grapple target team (`QvmGrappleTarget` player team).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleTargetTeam {
    Free,
    Red,
    Blue,
    Spectator,
}

/// Parse the player team field; anything else fails closed.
pub fn parse_grapple_target_team(raw: &str) -> Result<GrappleTargetTeam, String> {
    match raw {
        "free" => Ok(GrappleTargetTeam::Free),
        "red" => Ok(GrappleTargetTeam::Red),
        "blue" => Ok(GrappleTargetTeam::Blue),
        "spectator" => Ok(GrappleTargetTeam::Spectator),
        _ => Err(format!("unknown grapple target team {raw}")),
    }
}

/// QVM grapple binding target shape
/// (`QvmGrappleTarget` host half): actor targets carry the mover
/// flag, player targets carry userinfo/team/view height.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleTargetHead {
    pub actor: ActorId,
    pub origin: Vec3,
    pub health: f64,
    pub is_player: bool,
    pub mover: Option<bool>,
    pub userinfo: Option<String>,
    pub team: Option<GrappleTargetTeam>,
    pub view_height: Option<f64>,
}

/// Validate the target field combination the TS union enforces.
pub fn validate_qvm_grapple_target(target: &QvmGrappleTargetHead) -> Result<(), String> {
    if target.is_player {
        let Some(userinfo) = &target.userinfo else {
            return Err("QVM grapple player target requires userinfo".to_string());
        };
        if userinfo.is_empty() {
            return Err("QVM grapple player target requires userinfo".to_string());
        }
        if target.team.is_none() {
            return Err("QVM grapple player target requires a team".to_string());
        }
        if target.view_height.is_none() {
            return Err("QVM grapple player target requires a view height".to_string());
        }
    } else {
        if target.mover.is_none() {
            return Err("QVM grapple actor target requires a mover flag".to_string());
        }
        if target.userinfo.is_some() || target.team.is_some() || target.view_height.is_some() {
            return Err("QVM grapple actor target must not carry player fields".to_string());
        }
    }
    if !target.health.is_finite() {
        return Err("QVM grapple target health must be finite".to_string());
    }
    Ok(())
}

/// `readQvmGrappleSourceCheckpoint` binding: delegates to the
/// persistence reader (version-1 literal, binding and tether
/// tables) so the app host routes the restore.
pub fn bind_qvm_grapple_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::grapple_checkpoint::QvmGrappleSourceCheckpoint, SaveFormatError> {
    quake_persistence::grapple_checkpoint::read_qvm_grapple_source_checkpoint(reader)
}

// ---------------------------------------------------------------------------
// q3/native-guest-source.ts: native admission
// ---------------------------------------------------------------------------

/// Q3 native image profile re-export for the app host registry.
pub use quake_guest::q3_native_profile::Q3NativeProfile as Q3NativeGuestProfile;

/// `q3NativeProfile` registration: Windows PE → `q3-pe`; ELF with
/// a defined `vmMain` → `q3-elf`; other ELF → `quake-live-elf`.
/// Anything else fails closed.
pub fn q3_native_profile_host(bytes: &[u8]) -> Result<Q3NativeProfile, String> {
    q3_native_profile(bytes)
}

/// Native execution descriptor for `prepareQ3Native` admission.
/// The TS `ResolvedExecutionModule` admits only a native
/// `server-game` artifact for the `q3-qagame` API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3NativeExecution {
    pub role: String,
    pub api_kind: String,
    pub execution_profile: String,
    pub api_version: i64,
}

/// `prepareQ3Native` admission gates: role/api-shape checks plus
/// the image/profile binding (`prepare_q3_native_valid`).
pub fn validate_q3_native_preparation(
    execution: &Q3NativeExecution,
    profile: Q3NativeProfile,
) -> Result<(), String> {
    if execution.role != "server-game" || execution.api_kind != "q3-qagame" {
        return Err(
            "Native Q3 guest preparation requires a q3-qagame server-game artifact".to_string(),
        );
    }
    prepare_q3_native_valid(profile, &execution.execution_profile, execution.api_version)
}

/// Seam over the live native guest execution
/// (`Q3NativeGuestSource`). `SimulationRuntime` adopts this for
/// the real guest process; the QVM/native syscall pumping
/// remainder is documented here, not faked.
pub trait Q3NativeGuestHost {
    /// Host one native server-game frame for `profile`.
    fn native_frame_host(&mut self, profile: Q3NativeProfile) -> Result<(), String>;
}

// ---------------------------------------------------------------------------
// createQvmWeaponBehavior / createNativeWeaponBehavior (runtime.ts)
// ---------------------------------------------------------------------------

/// Host cvars the QVM weapon source always registers (qvm-weapon-behavior.ts
/// constructor): six entries before the artifact profile validates.
pub fn qvm_weapon_host_cvars(team_mode: bool) -> Vec<(&'static str, &'static str)> {
    vec![
        ("g_log", ""),
        ("cm_noCurves", "0"),
        ("cm_playerCurveClip", "1"),
        ("bot_enable", "0"),
        ("sv_maxclients", "64"),
        ("dedicated", "1"),
        ("g_gametype", if team_mode { "3" } else { "0" }),
    ]
}

/// Host cvars the native weapon source always registers (rerelease-weapon-
/// behavior.ts via runtime.ts): capacity, skill, deathmatch/coop and gravity.
pub fn native_weapon_cvars_for(
    max_clients: i64,
    skill: i64,
    mode: &str,
    gravity: i64,
) -> Vec<(String, String)> {
    vec![
        ("maxclients".to_string(), max_clients.to_string()),
        ("skill".to_string(), skill.to_string()),
        (
            "deathmatch".to_string(),
            if mode == "deathmatch" {
                "1".to_string()
            } else {
                "0".to_string()
            },
        ),
        (
            "coop".to_string(),
            if mode == "coop" {
                "1".to_string()
            } else {
                "0".to_string()
            },
        ),
        ("sv_gravity".to_string(), gravity.to_string()),
    ]
}

/// QVM weapon target team (`QvmWeaponTarget` player team).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmWeaponTeam {
    Free,
    Red,
    Blue,
    Spectator,
}

impl QvmWeaponTeam {
    pub fn as_str(&self) -> &'static str {
        match self {
            QvmWeaponTeam::Free => "free",
            QvmWeaponTeam::Red => "red",
            QvmWeaponTeam::Blue => "blue",
            QvmWeaponTeam::Spectator => "spectator",
        }
    }
}

/// `createQvmWeaponBehavior` team resolution (runtime.ts `targets()`):
/// spectator wins when the userinfo says so, else `free` without a team
/// game, else red/blue from `combat.team`. Anything else fails closed.
pub fn qvm_weapon_team_for(
    spectator: bool,
    combat_team: Option<&str>,
    team_mode: bool,
) -> Result<QvmWeaponTeam, String> {
    if spectator {
        return Ok(QvmWeaponTeam::Spectator);
    }
    if !team_mode {
        return Ok(QvmWeaponTeam::Free);
    }
    match combat_team {
        Some(team) if team == "red" || team == "team:red" => Ok(QvmWeaponTeam::Red),
        Some(team) if team == "blue" || team == "team:blue" => Ok(QvmWeaponTeam::Blue),
        _ => Err(format!(
            "QVM weapon component cannot represent source team {}",
            combat_team.unwrap_or("unassigned")
        )),
    }
}

/// Spectator flag from the Q2 userinfo (`q2Userinfo(userinfo)` read of
/// `spectator` / `team`): `spectator == 1` or `team == spectator|s`.
pub fn qvm_weapon_is_spectator(spectator_field: Option<&str>, team_field: Option<&str>) -> bool {
    spectator_field == Some("1") || matches!(team_field, Some("spectator") | Some("s"))
}

/// QVM weapon target kind (`QvmWeaponTarget` discriminated union).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmWeaponTargetKind {
    Actor,
    Player,
}

/// QVM weapon target head (`QvmWeaponTarget` host half).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponTargetHead {
    pub actor: ActorId,
    pub health: f64,
    pub kind: QvmWeaponTargetKind,
    pub userinfo: Option<String>,
    pub team: Option<QvmWeaponTeam>,
}

/// Validate the target field combination the TS union enforces.
pub fn validate_qvm_weapon_target(target: &QvmWeaponTargetHead) -> Result<(), String> {
    match target.kind {
        QvmWeaponTargetKind::Player => {
            let Some(userinfo) = &target.userinfo else {
                return Err("QVM weapon player target requires userinfo".to_string());
            };
            if userinfo.is_empty() {
                return Err("QVM weapon player target requires userinfo".to_string());
            }
            if target.team.is_none() {
                return Err("QVM weapon player target requires a team".to_string());
            }
        }
        QvmWeaponTargetKind::Actor => {
            if target.userinfo.is_some() || target.team.is_some() {
                return Err("QVM weapon actor target must not carry player fields".to_string());
            }
        }
    }
    if !target.health.is_finite() {
        return Err("QVM weapon target health must be finite".to_string());
    }
    Ok(())
}

/// `createQvmWeaponBehavior` host options (runtime.ts): the calendar
/// services (`weaponBehaviorRealTime`) are required before a QVM trajectory
/// source can be constructed. `team_mode` is `teamGame()`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponBehaviorHostOptions {
    pub seed: i64,
    pub mode: String,
    pub team_mode: bool,
    pub max_clients: i64,
    pub host_cvars: Vec<(String, String)>,
}

/// `createQvmWeaponBehavior` option builder (runtime.ts): validates the
/// QVM fire identity and the calendar requirement, then seeds the six
/// host cvars plus the team game type.
pub fn create_qvm_weapon_behavior_options(
    definition: &WeaponBehaviorDefinition,
    profile_definition: &WeaponBehaviorDefinition,
    real_time_present: bool,
    seed: i64,
    mode: &str,
    team_mode: bool,
) -> Result<QvmWeaponBehaviorHostOptions, String> {
    if !real_time_present {
        return Err("QVM weapon components require host calendar services".to_string());
    }
    validate_qvm_definition(definition, profile_definition)?;
    let max_clients = 64;
    let host_cvars: Vec<(String, String)> = qvm_weapon_host_cvars(team_mode)
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    Ok(QvmWeaponBehaviorHostOptions {
        seed,
        mode: mode.to_string(),
        team_mode,
        max_clients,
        host_cvars,
    })
}

/// `createNativeWeaponBehavior` host options (runtime.ts): the host clock
/// (`weaponBehaviorClock`) is required before a native trajectory source
/// can be constructed. Ownership stays `source-private` / `selected-weapon`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponBehaviorHostOptions {
    pub max_clients: i64,
    pub skill: i64,
    pub mode: String,
    pub gravity: i64,
    pub frame_milliseconds: i64,
    pub host_cvars: Vec<(String, String)>,
}

/// `createNativeWeaponBehavior` option builder (runtime.ts): validates the
/// clock, then seeds the five host cvars. `mode` is `deathmatch`/`coop`/
/// `singleplayer`.
/// `createQvmWeaponBehavior` (runtime.ts): the exact snake-case entry point.
/// Validates the QVM fire identity and the calendar requirement, then
/// seeds the six host cvars plus the team game type.
pub fn create_qvm_weapon_behavior(
    definition: &WeaponBehaviorDefinition,
    profile_definition: &WeaponBehaviorDefinition,
    real_time_present: bool,
    seed: i64,
    mode: &str,
    team_mode: bool,
) -> Result<QvmWeaponBehaviorHostOptions, String> {
    create_qvm_weapon_behavior_options(
        definition,
        profile_definition,
        real_time_present,
        seed,
        mode,
        team_mode,
    )
}

/// `createNativeWeaponBehavior` (runtime.ts): the exact snake-case entry
/// point. Validates the clock, then seeds the five host cvars.
pub fn create_native_weapon_behavior(
    clock_present: bool,
    max_clients: i64,
    skill: i64,
    mode: &str,
    gravity: i64,
) -> Result<NativeWeaponBehaviorHostOptions, String> {
    create_native_weapon_behavior_options(clock_present, max_clients, skill, mode, gravity)
}

pub fn create_native_weapon_behavior_options(
    clock_present: bool,
    max_clients: i64,
    skill: i64,
    mode: &str,
    gravity: i64,
) -> Result<NativeWeaponBehaviorHostOptions, String> {
    if !clock_present {
        return Err("Native weapon components require host clock capabilities".to_string());
    }
    let host_cvars = native_weapon_cvars_for(max_clients, skill, mode, gravity);
    Ok(NativeWeaponBehaviorHostOptions {
        max_clients,
        skill,
        mode: mode.to_string(),
        gravity,
        frame_milliseconds: 25,
        host_cvars,
    })
}

/// `createNativeWeaponBehavior` runtime gate (runtime.ts): native weapon
/// callbacks must use their component's source scheduler; the host
/// `schedule` always throws. Returns the factory error string.
pub fn native_weapon_schedule_error() -> &'static str {
    "Native weapon callbacks must use their component's source scheduler"
}

/// `createNativeWeaponBehavior` mutation gate (runtime.ts): the component
/// cannot mutate primary world ownership (`admit`/`collision`/etc.).
pub fn native_weapon_mutation_error() -> &'static str {
    "Native weapon component cannot mutate primary world ownership"
}
