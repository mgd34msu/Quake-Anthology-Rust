// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease weapon behavior live source.
//! Port of `src/app/bootstrap/simulation/rerelease-weapon-behavior.ts`
//! (`RereleaseWeaponActor`, `RereleaseWeaponBehaviorOptions`,
//! `RereleaseWeaponBehaviorSource`; `retireRereleaseWeaponActor` below).
//! The checkpoint row type and its reader already live in
//! [`crate::rerelease_weapon_checkpoint`]; this module reuses them.
//!
//! The guest CPU (source spawn, profile calls, client connection,
//! save capture) stays behind the [`RereleaseWeaponBehaviorHost`] seam:
//! the simulation owns [`crate::guest_worlds`] worlds, cvars and the
//! primary actor registry and drives them through that trait. No
//! native effect here is faked.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::Vec3;
use quake_contracts::native_weapon::NativeWeaponBehaviorDeclaration;
use quake_contracts::weapon_behaviors::{
    same_weapon_behavior, WeaponBehaviorDefinition, WeaponBehaviorLaunch,
};
use quake_contracts::world::BodyState;
use quake_persistence::native_weapon_declaration::same_native_weapon_declaration;
use quake_persistence::q2_rerelease_native_save::RereleaseSourceSave;
use quake_persistence::save_image::SavedActorId;

use crate::guest_worlds::{PreparedRereleaseGuest, RereleaseGuestServicesOptions};
use crate::rerelease_weapon_checkpoint::{
    ClassicGuestMap, RereleaseWeaponBehaviorCheckpoint, RetiredTrajectory, WeaponBehaviorBinding,
};

/// Weapon behavior binding kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RereleaseBindingKind {
    Client,
    Target,
    Projectile,
}

/// Weapon behavior binding state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RereleaseWeaponBinding {
    pub actor: OwnedActor,
    pub kind: RereleaseBindingKind,
    pub generation: i64,
}

/// Rerelease weapon behavior maps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseWeaponState {
    pub slots: HashMap<ActorId, i64>,
    pub bindings: HashMap<i64, RereleaseWeaponBinding>,
    pub retired: HashMap<ActorId, crate::rerelease_weapon_checkpoint::WeaponTrajectoryUpdate>,
}

/// `retireRereleaseWeaponActor`.
pub fn retire_rerelease_weapon_actor(
    actor: &ActorId,
    state: &mut RereleaseWeaponState,
    dispose: impl FnOnce(i64, &RereleaseWeaponBinding),
) {
    state.retired.remove(actor);
    let Some(slot) = state.slots.get(actor).copied() else {
        return;
    };
    let Some(binding) = state.bindings.get(&slot) else {
        return;
    };
    if *binding.actor.id() != *actor {
        return;
    }
    let binding = binding.clone();
    state.slots.remove(actor);
    state.bindings.remove(&slot);
    dispose(slot, &binding);
}

// ---------------------------------------------------------------------------
// RereleaseWeaponActor / RereleaseWeaponBehaviorOptions
// ---------------------------------------------------------------------------

/// `RereleaseWeaponActor` in TS: the shooter projection inputs
/// (`RereleaseWeaponShooter`: `body` / `viewAngles` / `viewHeight`)
/// plus the primary actor and its userinfo. `view_height` is `f64`
/// to match the TS `number`.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseWeaponActor {
    pub body: BodyState,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub actor: OwnedActor,
    pub userinfo: String,
}

/// Host clock triplet (`RereleaseGuestSourceOptions["clock"]` picks of
/// `WindowsCapabilities`): all three present, narrowed to values so the
/// options row stays cloneable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseWeaponClock {
    pub now_milliseconds: i64,
    pub performance_counter: i64,
    pub performance_frequency: i64,
}

impl RereleaseWeaponClock {
    /// Read the triplet from full host capabilities; a missing entry
    /// fails closed like `RereleaseGuestWorldOptions::validate`.
    pub fn from_capabilities(
        capabilities: &quake_guest::windows_contracts::WindowsCapabilities,
    ) -> Result<Self, String> {
        Ok(Self {
            now_milliseconds: capabilities.now_milliseconds.ok_or_else(|| {
                "Native rerelease game requires the host clock capabilities".to_string()
            })?,
            performance_counter: capabilities.performance_counter.ok_or_else(|| {
                "Native rerelease game requires the host clock capabilities".to_string()
            })?,
            performance_frequency: capabilities.performance_frequency.ok_or_else(|| {
                "Native rerelease game requires the host clock capabilities".to_string()
            })?,
        })
    }
}

/// Fixed ownership literals (`source inventory is private; primary
/// trigger, ammo, impact and presentation retain authority`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseWeaponOwnership {
    pub inventory: &'static str,
    pub presentation: &'static str,
}

impl RereleaseWeaponOwnership {
    pub const INVENTORY: &'static str = "source-private";
    pub const PRESENTATION: &'static str = "selected-weapon";

    pub fn fixed() -> Self {
        Self {
            inventory: Self::INVENTORY,
            presentation: Self::PRESENTATION,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.inventory != Self::INVENTORY || self.presentation != Self::PRESENTATION {
            return Err("Native weapon component ownership must keep source inventory private and selected-weapon presentation".to_string());
        }
        Ok(())
    }
}

impl Default for RereleaseWeaponOwnership {
    fn default() -> Self {
        Self::fixed()
    }
}

/// `RereleaseWeaponBehaviorOptions` in TS: the data fields only. The
/// `actor` / `nextFrame` callbacks and the guest services closures are
/// the host seam ([`RereleaseWeaponBehaviorHost`]), exactly like
/// `RereleaseGuestWorldOptions` keeps data and `ForeignMatchHost`
/// carries the closures.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseWeaponBehaviorOptions {
    pub prepared: PreparedRereleaseGuest,
    pub declaration: NativeWeaponBehaviorDeclaration,
    pub services: RereleaseGuestServicesOptions,
    pub clock: RereleaseWeaponClock,
    pub map: ClassicGuestMap,
    pub ownership: RereleaseWeaponOwnership,
}

impl RereleaseWeaponBehaviorOptions {
    /// Data gates for `RereleaseWeaponBehaviorSource::create`: the
    /// service gates (`RereleaseGuestServices` constructor), the
    /// prepared artifact gates and the fixed ownership literals. The
    /// guest spawn itself is driven through the host seam.
    pub fn validate(&self) -> Result<(), String> {
        self.ownership.validate()?;
        self.services.validate()?;
        self.prepared.validate()?;
        Ok(())
    }
}

/// `rerelease-weapon-behavior.ts` import classification (`intercept`):
/// the portable name gate. Memory effects of `linkentity`/`unlinkentity`
/// (absmin/absmax/linkcount) stay with the guest host; the source only
/// consumes this classification and records captures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RereleaseInterceptAction {
    /// `SetAreaPortalState`: must fail closed.
    PortalError,
    /// `SendToClipBoard`: no clipboard capability.
    ClipboardError,
    /// `linkentity` / `unlinkentity`: entity link surface.
    Link,
    /// Presentation imports swallowed as void.
    Void,
    /// Fall through to `RereleaseGuestServices.invoke`.
    Fallthrough,
}

/// Live host seam for the native weapon component (`RereleaseWeaponBehaviorSource`).
///
/// The TS source owns the guest (`RereleaseGuestSource`), the services
/// (`RereleaseGuestServices`) and the profile (`RereleaseWeaponProfile`)
/// and calls through to them inline. This Rust port has no guest CPU:
/// every guest leg below is host remainder driven through this trait
/// (production drives `guest_worlds` worlds over `GuestExecutionSeam`).
/// The portable state machine, validation and checkpoint rules in this
/// module stay exact; nothing here is faked.
pub trait RereleaseWeaponBehaviorHost {
    /// `options.actor(id)`: resolve a primary actor to its shooter
    /// projection inputs and userinfo.
    fn resolve_actor(&mut self, id: &ActorId) -> RereleaseWeaponActor;
    /// `options.nextFrame()`: pump one host frame (import interception
    /// and save/spawn legs pump through the host's own seam).
    fn next_frame(&mut self) -> Result<(), String>;
    /// `engine.actors.isLive(actor)`.
    fn is_actor_live(&self, actor: &ActorId) -> bool;
    /// `services.drainMessages()`: synchronous, runs after every
    /// operation and at the end of create/restore.
    fn drain_messages(&mut self);
    /// `create` guest spawn legs: `initLoading`, `spawnEntitiesLoading`
    /// (with the derived `initializationEntities`), `completeSpawn`,
    /// initial-cvar registration and the release subscription arm.
    fn initialize(
        &mut self,
        options: &RereleaseWeaponBehaviorOptions,
        definition: &WeaponBehaviorDefinition,
        initialization_entities: &str,
    ) -> Result<(), String>;
    /// `source.close()` + `releaseSubscription` teardown. Must tolerate
    /// a never-initialized guest (called from `create` cleanup when
    /// `initialize` fails).
    fn close_guest(&mut self);
    /// `profile.time(milliseconds)`.
    fn set_time_ms(&mut self, milliseconds: i64);
    /// `profile.allocate()`: the assigned slot.
    fn allocate_slot(&mut self) -> i64;
    /// `profile.generation(view)`.
    fn generation_of(&self, slot: i64) -> i64;
    /// Edict `inuse` byte (`live` gate).
    fn is_in_use(&self, slot: i64) -> bool;
    /// `profile.project(record, body)`.
    fn project_body(&mut self, slot: i64, body: &BodyState);
    /// `profile.projectShooter(record, shooter)`.
    fn project_shooter(&mut self, slot: i64, shooter: &RereleaseWeaponActor);
    /// `profile.equip(record)`: run the declared equip calls and verify
    /// the artifact-qualified weapon is equipped (fails closed when the
    /// source did not equip it).
    fn equip_shooter(&mut self, slot: i64) -> Result<(), String>;
    /// `profile.free(view)`.
    fn free_slot(&mut self, slot: i64);
    /// `reserveClient(slot)` reservation leg (also the restore rebind).
    fn reserve_client(&mut self, slot: i64);
    /// `clientConnect` + `clientBegin`: `false` when the source rejects
    /// the userinfo (the caller then frees the reservation).
    fn connect_client(&mut self, slot: i64, userinfo: &str) -> bool;
    /// `releaseClientReservation(slot)` for the rejected-connect cleanup.
    fn release_client_reservation(&mut self, slot: i64);
    /// `clientDisconnect(slot)` + reservation release (`releaseActor`).
    fn disconnect_client(&mut self, slot: i64);
    /// `ClientCommand` with provisioning (`profile.equipment` /
    /// `profile.ammunition` legs, including the cvar refresh pair).
    fn client_command(&mut self, slot: i64, arguments: &[String], tail: &str)
        -> Result<(), String>;
    /// `profile.launch(shooter)` plus the `linkentity` captures it
    /// emits; returns the captured projectile slots in order.
    fn launch_projectile(&mut self, shooter_slot: i64) -> Vec<i64>;
    /// `profile.nextThink(record)` in milliseconds.
    fn next_think_ms(&self, slot: i64) -> i64;
    /// `profile.think(record)`.
    fn think(&mut self, slot: i64);
    /// `profile.trajectory(view)`.
    fn trajectory_of(&self, slot: i64)
        -> quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate;
    /// `host.writeSaveLoading(which, false, nextFrame)`.
    fn write_save(&mut self, which: &str) -> Result<RereleaseSourceSave, String>;
    /// `host.readSaveLoading(which, save, nextFrame)`.
    fn read_save(&mut self, which: &str, save: &RereleaseSourceSave) -> Result<(), String>;
    /// `host.spawnEntitiesLoading(...)` (frame-pumping spawn).
    fn spawn_entities(
        &mut self,
        map: &ClassicGuestMap,
        initialization_entities: &str,
    ) -> Result<(), String>;
    /// `cvars.captureWorldTransferState` encoded (`encodeCheckpointValue`).
    fn capture_cvars(&self) -> Vec<u8>;
    /// `cvars.restoreSaveState` + `refreshCvars` (`restore` leg).
    fn restore_cvars(&mut self, bytes: &[u8]) -> Result<(), String>;
    /// `host.core.refreshCvars()`.
    fn refresh_cvars(&mut self);
    /// `services.configstrings()`.
    fn configstrings(&self) -> Vec<(i64, String)>;
    /// `services.restoreConfigstrings(...)`.
    fn restore_configstrings(&mut self, values: &[(i64, String)]);
}

/// Portable import classification, delegating to the kernel in
/// [`crate::sim_guest_services`].
pub fn rerelease_intercept_action(name: &str) -> RereleaseInterceptAction {
    match crate::sim_guest_services::RereleaseWeaponBehavior::intercept_action(name) {
        "portal-error" => RereleaseInterceptAction::PortalError,
        "clipboard-error" => RereleaseInterceptAction::ClipboardError,
        "link" => RereleaseInterceptAction::Link,
        "void" => RereleaseInterceptAction::Void,
        _ => RereleaseInterceptAction::Fallthrough,
    }
}

/// Narrow the intercept decision to the two must-fail-closed imports:
/// `None` when the call may proceed.
pub fn intercept_rejection(action: RereleaseInterceptAction) -> Option<&'static str> {
    match action {
        RereleaseInterceptAction::PortalError => {
            Some("Native trajectory component cannot mutate selected world portals")
        }
        RereleaseInterceptAction::ClipboardError => {
            Some("Native trajectory component has no clipboard capability")
        }
        _ => None,
    }
}

/// `addCommand` fail-closed message (`create` services wiring: the
/// native component cannot execute server commands).
pub const ADD_COMMAND_ERROR: &str = "Native weapon component cannot execute server commands";

/// `semanticBindings.bind` fail-closed message (`create` services
/// wiring: the native component cannot replace primary actor
/// authorities).
pub const BIND_ERROR: &str = "Native component cannot replace primary actor authorities";

/// `rereleaseWeaponInitializationEntities`: keep the map entities whose
/// classname is in `initialization_classes`, requiring exactly one
/// authored `worldspawn`, and quote them for spawn. Pure over the map
/// text (the declaration carries the classes).
pub fn rerelease_weapon_initialization_entities(
    entities: &str,
    initialization_classes: &[String],
) -> Result<String, String> {
    fn quote(value: &str) -> Result<String, String> {
        if value.contains('"') || value.contains('\0') {
            return Err("Native component entity field cannot be quoted".to_string());
        }
        Ok(format!("\"{value}\""))
    }
    let parsed = quake_formats::entities::parse_q1_entities(entities)?;
    let mut kept: Vec<&quake_formats::entities::Q1Entity> = Vec::new();
    for entity in &parsed {
        let classname = quake_formats::entities::q1_entity_value(entity, "classname").unwrap_or("");
        if initialization_classes
            .iter()
            .any(|name| name.as_str() == classname)
        {
            kept.push(entity);
        }
    }
    if kept
        .iter()
        .filter(|entity| {
            quake_formats::entities::q1_entity_value(entity, "classname") == Some("worldspawn")
        })
        .count()
        != 1
    {
        return Err("Native component initialization requires one authored worldspawn".to_string());
    }
    let mut out = String::new();
    for entity in kept {
        out.push_str("{\n");
        for property in &entity.properties {
            out.push_str(&quote(&property.key)?);
            out.push(' ');
            out.push_str(&quote(&property.value)?);
            out.push('\n');
        }
        out.push_str("}\n");
    }
    Ok(out)
}

/// One attached trajectory (`instance(slot)` / `retiredInstance` in TS).
/// The session owns it and drives `step` / `close` through the source so
/// the source state stays authoritative.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseWeaponInstance {
    pub actor: ActorId,
    /// Projectile slot; `None` for a retired resume.
    pub slot: Option<i64>,
    /// Binding generation captured at attach/resume.
    pub generation: i64,
    pub definition: WeaponBehaviorDefinition,
    pub initial: quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate,
    /// Retired resume (steps to `None` until closed).
    pub retired: bool,
    pub closed: bool,
}

/// `RereleaseWeaponBehaviorSource` in TS. Holds the imported options,
/// the live declaration/definition, the `ActorId`-keyed binding state
/// (backed by [`RereleaseWeaponState`] + [`retire_rerelease_weapon_actor`])
/// and the busy/closed/time gates. Guest effects go through the host
/// seam; the portable transitions below match TS exactly.
pub struct RereleaseWeaponBehaviorSource {
    declaration: NativeWeaponBehaviorDeclaration,
    definition: WeaponBehaviorDefinition,
    map: ClassicGuestMap,
    max_clients: i64,
    initialization_entities: String,
    state: RereleaseWeaponState,
    instances: HashSet<ActorId>,
    /// Retired trajectory payloads (live-typed; the checkpoint reader
    /// type stays in [`crate::rerelease_weapon_checkpoint`]).
    retired: HashMap<ActorId, quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate>,
    pending_releases: HashSet<ActorId>,
    busy: bool,
    closed: bool,
    time: f64,
}

impl RereleaseWeaponBehaviorSource {
    /// `create`: validate the options, derive the initialization
    /// entities, run the guest spawn legs through the host (including
    /// subscription wiring and initial-cvar registration), and confirm
    /// the guest came up in this source's own address space.
    pub fn create(
        host: &mut dyn RereleaseWeaponBehaviorHost,
        options: RereleaseWeaponBehaviorOptions,
        definition: WeaponBehaviorDefinition,
    ) -> Result<Self, String> {
        options.validate()?;
        let initialization_entities = rerelease_weapon_initialization_entities(
            &options.map.entities,
            &options.declaration.initialization_classes,
        )?;
        let source = Self {
            declaration: options.declaration.clone(),
            definition,
            map: options.map.clone(),
            max_clients: i64::from(options.services.max_clients),
            initialization_entities: initialization_entities.clone(),
            state: RereleaseWeaponState::default(),
            instances: HashSet::new(),
            retired: HashMap::new(),
            pending_releases: HashSet::new(),
            busy: false,
            closed: false,
            time: 0.0,
        };
        if let Err(error) = host.initialize(&options, &source.definition, &initialization_entities)
        {
            host.close_guest();
            return Err(error);
        }
        host.drain_messages();
        Ok(source)
    }

    /// `declaration` getter.
    pub fn declaration(&self) -> &NativeWeaponBehaviorDeclaration {
        &self.declaration
    }

    /// `definition` getter (`profile.definition`).
    pub fn definition(&self) -> &WeaponBehaviorDefinition {
        &self.definition
    }

    /// `retained` gate: the source must be open and initialized.
    fn check_open(&self) -> Result<(), String> {
        if self.closed {
            return Err("Native weapon component is not initialized".to_string());
        }
        Ok(())
    }

    /// `operation` entry: reject reentry.
    fn begin_operation(&mut self) -> Result<(), String> {
        if self.busy {
            return Err("Native weapon component operation is already active".to_string());
        }
        self.busy = true;
        Ok(())
    }

    /// `operation` exit: clear busy, flush pending releases, drain.
    /// Flush errors surface after the drain (TS `finally` order).
    fn end_operation(&mut self, host: &mut dyn RereleaseWeaponBehaviorHost) -> Result<(), String> {
        self.busy = false;
        let flushed = self.flush_releases(host);
        host.drain_messages();
        flushed
    }

    /// `flushReleases`: drain the pending set, aggregating errors.
    fn flush_releases(&mut self, host: &mut dyn RereleaseWeaponBehaviorHost) -> Result<(), String> {
        let pending: Vec<ActorId> = self.pending_releases.iter().cloned().collect();
        let mut errors: Vec<String> = Vec::new();
        for actor in pending {
            self.pending_releases.remove(&actor);
            if let Err(error) = self.release_actor(host, &actor) {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Native component actor retirement failed: {}",
                errors.join("; ")
            ))
        }
    }

    /// `releaseActor`: drop the instance and retire the slot binding;
    /// client bindings disconnect, live others free.
    fn release_actor(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        actor: &ActorId,
    ) -> Result<(), String> {
        self.instances.remove(actor);
        self.retired.remove(actor);
        let closed = self.closed;
        retire_rerelease_weapon_actor(actor, &mut self.state, |slot, binding| {
            if closed {
                return;
            }
            if binding.kind == RereleaseBindingKind::Client {
                host.disconnect_client(slot);
            } else if binding_live(host, slot, binding) {
                host.free_slot(slot);
            }
        });
        Ok(())
    }

    /// Release subscription arm (`engine.actors.onRelease`): queue
    /// while an operation is active, else release immediately.
    pub fn request_release(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        actor: &ActorId,
    ) -> Result<(), String> {
        if self.busy {
            self.pending_releases.insert(actor.clone());
            Ok(())
        } else {
            self.release_actor(host, actor)
        }
    }

    /// `setTime`: finite non-negative invocation time, mirrored to the
    /// profile in milliseconds.
    fn set_time(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        seconds: f64,
    ) -> Result<(), String> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err("Native weapon invocation time must be finite and nonnegative".to_string());
        }
        self.time = seconds;
        host.set_time_ms((seconds * 1000.0).round() as i64);
        Ok(())
    }

    /// `live(slot, binding)`: edict in use and the generation matches.
    fn live_binding(
        &self,
        host: &dyn RereleaseWeaponBehaviorHost,
        slot: i64,
        binding: &RereleaseWeaponBinding,
    ) -> bool {
        binding_live(host, slot, binding)
    }

    /// `remember(record, actor, kind)`.
    fn remember(
        &mut self,
        host: &dyn RereleaseWeaponBehaviorHost,
        slot: i64,
        actor: OwnedActor,
        kind: RereleaseBindingKind,
    ) {
        let generation = host.generation_of(slot);
        self.state.bindings.insert(
            slot,
            RereleaseWeaponBinding {
                actor: actor.clone(),
                kind,
                generation,
            },
        );
        self.state.slots.insert(actor.id().clone(), slot);
    }

    /// `mirror(actor)`: the target binding (reused when present, else
    /// allocated + projected). Also the `foreignAddress` semantic leg.
    pub fn mirror(&mut self, host: &mut dyn RereleaseWeaponBehaviorHost, actor: &ActorId) -> i64 {
        if let Some(slot) = self.state.slots.get(actor).copied() {
            return slot;
        }
        let target = host.resolve_actor(actor);
        let slot = host.allocate_slot();
        host.project_body(slot, &target.body);
        self.remember(host, slot, target.actor, RereleaseBindingKind::Target);
        slot
    }

    /// `semanticBindings.project` leg: the primary actor bound to
    /// `slot`, if any (`bindings.get(view.slot)?.actor ?? null`).
    pub fn actor_for_slot(&self, slot: i64) -> Option<OwnedActor> {
        self.state
            .bindings
            .get(&slot)
            .map(|binding| binding.actor.clone())
    }

    /// Lowest unbound client slot (`client` capacity scan).
    fn free_client_slot(&self) -> Result<i64, String> {
        let mut slot = 1;
        while slot <= self.max_clients && self.state.bindings.contains_key(&slot) {
            slot += 1;
        }
        if slot > self.max_clients {
            return Err(
                "Native weapon component exhausted its real source client capacity".to_string(),
            );
        }
        Ok(slot)
    }

    /// `client(actor)`: reuse/reset the shooter client binding, or
    /// reserve + connect + begin a fresh one, then project the shooter
    /// and run the declared equipment commands + equip.
    fn client(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        actor: &ActorId,
    ) -> Result<i64, String> {
        let target = host.resolve_actor(actor);
        client_for(self, host, &target)
    }
}

/// `live(slot, binding)`: edict in use and the generation matches.
/// Free function so `releaseActor` can call it from the dispose
/// closure without borrowing the source.
fn binding_live(
    host: &dyn RereleaseWeaponBehaviorHost,
    slot: i64,
    binding: &RereleaseWeaponBinding,
) -> bool {
    host.is_in_use(slot) && host.generation_of(slot) == binding.generation
}

fn client_for(
    source: &mut RereleaseWeaponBehaviorSource,
    host: &mut dyn RereleaseWeaponBehaviorHost,
    target: &RereleaseWeaponActor,
) -> Result<i64, String> {
    let actor_id = target.actor.id().clone();
    if let Some(previous) = source.state.slots.get(&actor_id).copied() {
        let kind = source
            .state
            .bindings
            .get(&previous)
            .map(|binding| binding.kind.clone());
        match kind {
            Some(RereleaseBindingKind::Client) => {
                host.project_shooter(previous, target);
                return Ok(previous);
            }
            Some(_) => {
                host.free_slot(previous);
                source.state.bindings.remove(&previous);
                source.state.slots.remove(&actor_id);
            }
            None => {
                source.state.slots.remove(&actor_id);
            }
        }
    }
    let slot = source.free_client_slot()?;
    host.reserve_client(slot);
    if !host.connect_client(slot, &target.userinfo) {
        source.state.bindings.remove(&slot);
        source.state.slots.remove(&actor_id);
        host.release_client_reservation(slot);
        return Err("Native weapon source rejected the shooter userinfo".to_string());
    }
    source.remember(
        host,
        slot,
        target.actor.clone(),
        RereleaseBindingKind::Client,
    );
    host.project_shooter(slot, target);
    let equipment = source.declaration.equipment.clone();
    for command in &equipment {
        host.client_command(slot, &command.arguments, &command.tail)?;
    }
    host.equip_shooter(slot)?;
    Ok(slot)
}

// ---------------------------------------------------------------------------
// Attach / resume / step / close
// ---------------------------------------------------------------------------

impl RereleaseWeaponBehaviorSource {
    /// `attach(launch)`: role + duplicate gates, time/client/ammo legs,
    /// launch-capture validation, and the single-projectile instance.
    /// `None` when the launch emits no projectile.
    pub fn attach(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        launch: WeaponBehaviorLaunch,
    ) -> Result<Option<RereleaseWeaponInstance>, String> {
        self.begin_operation()?;
        let attached = self.attach_inner(host, launch);
        let done: Result<Option<RereleaseWeaponInstance>, String> = attached;
        let flushed = self.end_operation(host);
        match (done, flushed) {
            (Ok(result), Ok(())) => Ok(result),
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(extra)) => Err(format!("{error}; {extra}")),
            (Ok(_), Err(extra)) => Err(extra),
        }
    }

    fn attach_inner(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        launch: WeaponBehaviorLaunch,
    ) -> Result<Option<RereleaseWeaponInstance>, String> {
        self.check_open()?;
        if launch.role.name() != self.definition.role
            || self.state.slots.contains_key(launch.projectile.id())
        {
            return Err("Incompatible or duplicate native projectile attachment".to_string());
        }
        self.set_time(host, launch.time_seconds)?;
        let shooter_slot = self.client(host, &launch.shooter)?;
        // Ammo leg (`clientCommand` with `profile.ammunition`).
        let ammo = self.declaration.ammunition.clone();
        host.client_command(shooter_slot, &ammo.arguments, &ammo.tail)?;
        host.refresh_cvars();
        let captured = host.launch_projectile(shooter_slot);
        if captured.is_empty() {
            return Ok(None);
        }
        if captured.len() != 1 {
            for slot in &captured {
                host.free_slot(*slot);
            }
            self.state.slots.remove(launch.projectile.id());
            for slot in &captured {
                self.state.bindings.remove(slot);
            }
            return Err("Native launch emitted multiple projectiles; one-to-many trajectory composition is required".to_string());
        }
        let slot = captured[0];
        self.instance_for(host, launch.projectile, slot)
    }

    /// `instance(slot)`: register the projectile binding and initial
    /// trajectory. Fails closed on a missing binding or a second owner.
    fn instance_for(
        &mut self,
        host: &dyn RereleaseWeaponBehaviorHost,
        projectile: OwnedActor,
        slot: i64,
    ) -> Result<Option<RereleaseWeaponInstance>, String> {
        // Bind the captured slot to the projectile actor.
        let binding = RereleaseWeaponBinding {
            actor: projectile.clone(),
            kind: RereleaseBindingKind::Projectile,
            generation: host.generation_of(slot),
        };
        self.state.bindings.insert(slot, binding.clone());
        self.state.slots.insert(projectile.id().clone(), slot);
        self.instance_from(host, slot)
    }

    fn instance_from(
        &mut self,
        host: &dyn RereleaseWeaponBehaviorHost,
        slot: i64,
    ) -> Result<Option<RereleaseWeaponInstance>, String> {
        let binding = self
            .state
            .bindings
            .get(&slot)
            .cloned()
            .ok_or_else(|| "Native projectile binding is missing".to_string())?;
        let actor = binding.actor.id().clone();
        if self.instances.contains(&actor) {
            return Err("Native projectile already has a trajectory owner".to_string());
        }
        self.instances.insert(actor.clone());
        let initial = host.trajectory_of(slot);
        Ok(Some(RereleaseWeaponInstance {
            actor: actor.clone(),
            slot: Some(slot),
            generation: binding.generation,
            definition: self.definition.clone(),
            initial,
            retired: false,
            closed: false,
        }))
    }

    /// `resume(projectile)`: retired payloads resume as retired
    /// instances, otherwise the retained projectile slot resumes live.
    pub fn resume(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        projectile: &ActorId,
    ) -> Result<RereleaseWeaponInstance, String> {
        if let Some(retired) = self.retired.get(projectile).cloned() {
            return self.retired_instance(projectile, retired);
        }
        self.check_open()?;
        if let Some(slot) = self.state.slots.get(projectile).copied() {
            let is_projectile = self
                .state
                .bindings
                .get(&slot)
                .map(|binding| binding.kind == RereleaseBindingKind::Projectile)
                .unwrap_or(false);
            if is_projectile {
                if let Some(instance) = self.instance_from(host, slot)? {
                    return Ok(instance);
                }
            }
        }
        Err("Saved native trajectory has no retained source projectile".to_string())
    }

    fn retired_instance(
        &mut self,
        actor: &ActorId,
        initial: quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate,
    ) -> Result<RereleaseWeaponInstance, String> {
        if self.instances.contains(actor) {
            return Err("Native projectile already has a trajectory owner".to_string());
        }
        self.instances.insert(actor.clone());
        Ok(RereleaseWeaponInstance {
            actor: actor.clone(),
            slot: None,
            generation: 0,
            definition: self.definition.clone(),
            initial,
            retired: true,
            closed: false,
        })
    }

    /// `instance.step(body, time)`: project, run think when due, and
    /// report the next trajectory (or retire into the payload map).
    pub fn step_instance(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        instance: &mut RereleaseWeaponInstance,
        body: &BodyState,
        time_seconds: f64,
    ) -> Result<Option<quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate>, String> {
        self.begin_operation()?;
        let stepped = self.step_inner(host, instance, body, time_seconds);
        let flushed = self.end_operation(host);
        match (stepped, flushed) {
            (Ok(result), Ok(())) => Ok(result),
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(extra)) => Err(format!("{error}; {extra}")),
            (Ok(_), Err(extra)) => Err(extra),
        }
    }

    fn step_inner(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        instance: &mut RereleaseWeaponInstance,
        body: &BodyState,
        time_seconds: f64,
    ) -> Result<Option<quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate>, String> {
        if instance.closed {
            return Err("Native trajectory instance is closed".to_string());
        }
        if instance.retired {
            return Ok(None);
        }
        if !host.is_actor_live(&instance.actor) {
            return Err("Native trajectory instance is closed".to_string());
        }
        self.set_time(host, time_seconds)?;
        if self.retired.contains_key(&instance.actor) {
            return Ok(None);
        }
        let slot = instance
            .slot
            .ok_or_else(|| "Native projectile binding is missing".to_string())?;
        let binding = self
            .state
            .bindings
            .get(&slot)
            .cloned()
            .ok_or_else(|| "Native projectile binding is missing".to_string())?;
        if !self.live_binding(host, slot, &binding) {
            return Ok(self.retire_instance_body(slot, instance.actor.clone(), body));
        }
        host.project_body(slot, body);
        let next = host.next_think_ms(slot);
        if next <= 0 || next > (time_seconds * 1000.0).round() as i64 {
            return Ok(None);
        }
        host.think(slot);
        if !self.live_binding(host, slot, &binding) {
            return Ok(self.retire_instance_body(slot, instance.actor.clone(), body));
        }
        Ok(Some(host.trajectory_of(slot)))
    }

    /// Retire with the current body payload (TS `retire(...)`): record
    /// the payload, drop the binding, step `None`.
    fn retire_instance_body(
        &mut self,
        slot: i64,
        actor: ActorId,
        body: &BodyState,
    ) -> Option<quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate> {
        self.retired.insert(
            actor.clone(),
            quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate {
                origin: body.origin,
                velocity: body.velocity,
                angles: body.angles,
            },
        );
        self.state.bindings.remove(&slot);
        self.state.slots.remove(&actor);
        None
    }

    /// `instance.close()`: release the actor and mark closed.
    pub fn close_instance(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        instance: &mut RereleaseWeaponInstance,
    ) -> Result<(), String> {
        if instance.closed {
            return Ok(());
        }
        instance.closed = true;
        self.instances.remove(&instance.actor);
        self.release_actor(host, &instance.actor)?;
        Ok(())
    }
}

impl RereleaseWeaponBehaviorSource {
    fn trajectory_to_checkpoint(
        live: &quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate,
    ) -> crate::rerelease_weapon_checkpoint::WeaponTrajectoryUpdate {
        crate::rerelease_weapon_checkpoint::WeaponTrajectoryUpdate {
            origin: (
                f64::from(live.origin.x),
                f64::from(live.origin.y),
                f64::from(live.origin.z),
            ),
            angles: (
                f64::from(live.angles.x),
                f64::from(live.angles.y),
                f64::from(live.angles.z),
            ),
            velocity: (
                f64::from(live.velocity.x),
                f64::from(live.velocity.y),
                f64::from(live.velocity.z),
            ),
        }
    }

    fn trajectory_from_checkpoint(
        saved: &crate::rerelease_weapon_checkpoint::WeaponTrajectoryUpdate,
    ) -> quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate {
        quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate {
            origin: quake_contracts::math::vec3(
                saved.origin.0 as f32,
                saved.origin.1 as f32,
                saved.origin.2 as f32,
            ),
            angles: quake_contracts::math::vec3(
                saved.angles.0 as f32,
                saved.angles.1 as f32,
                saved.angles.2 as f32,
            ),
            velocity: quake_contracts::math::vec3(
                saved.velocity.0 as f32,
                saved.velocity.1 as f32,
                saved.velocity.2 as f32,
            ),
        }
    }

    fn binding_kind_name(kind: &RereleaseBindingKind) -> &'static str {
        match kind {
            RereleaseBindingKind::Client => "client",
            RereleaseBindingKind::Target => "target",
            RereleaseBindingKind::Projectile => "projectile",
        }
    }

    fn parse_binding_kind(kind: &str) -> Result<RereleaseBindingKind, String> {
        match kind {
            "client" => Ok(RereleaseBindingKind::Client),
            "target" => Ok(RereleaseBindingKind::Target),
            "projectile" => Ok(RereleaseBindingKind::Projectile),
            _ => Err("Invalid native component saved binding kind".to_string()),
        }
    }

    pub fn saved_actor_id(actor: &ActorId) -> SavedActorId {
        SavedActorId {
            slot: i64::from(actor.slot()),
            generation: i64::from(actor.generation()),
        }
    }

    /// `checkpoint`: capture the native saves and the portable rows.
    /// Reuses [`RereleaseWeaponBehaviorCheckpoint`] from
    /// [`crate::rerelease_weapon_checkpoint`] (no duplicate type).
    pub fn checkpoint(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
    ) -> Result<RereleaseWeaponBehaviorCheckpoint, String> {
        if self.busy {
            return Err("Cannot save an active native weapon call".to_string());
        }
        self.busy = true;
        let captured = self.checkpoint_inner(host);
        self.busy = false;
        let flushed = self.flush_releases(host);
        match (captured, flushed) {
            (Ok(saved), Ok(())) => Ok(saved),
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(extra)) => Err(format!("{error}; {extra}")),
            (Ok(_), Err(extra)) => Err(extra),
        }
    }

    fn checkpoint_inner(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
    ) -> Result<RereleaseWeaponBehaviorCheckpoint, String> {
        self.check_open()?;
        let game = host.write_save("game")?;
        let level = host.write_save("level")?;
        if !self.pending_releases.is_empty() {
            return Err("Primary actors changed during native component capture".to_string());
        }
        let mut retired: Vec<RetiredTrajectory> = Vec::new();
        for (actor, trajectory) in &self.retired {
            retired.push(RetiredTrajectory {
                actor: Self::saved_actor_id(actor),
                trajectory: Self::trajectory_to_checkpoint(trajectory),
            });
        }
        let mut bindings: Vec<WeaponBehaviorBinding> = Vec::new();
        for (slot, binding) in &self.state.bindings {
            bindings.push(WeaponBehaviorBinding {
                slot: *slot,
                actor: Self::saved_actor_id(binding.actor.id()),
                kind: Self::binding_kind_name(&binding.kind).to_string(),
                generation: host.generation_of(*slot),
            });
        }
        Ok(RereleaseWeaponBehaviorCheckpoint {
            version: 1,
            declaration: self.declaration.clone(),
            definition: self.definition.clone(),
            map: self.map.clone(),
            time: self.time,
            cvars: host.capture_cvars(),
            game,
            level,
            configstrings: host.configstrings(),
            retired,
            bindings,
        })
    }

    /// `restore`: validate the checkpoint identity, reload the native
    /// saves, rebind slots and re-seat client reservations. The
    /// `SavedActorId` -> `OwnedActor` mapping is the session's identity
    /// registry, supplied as a registered named callback.
    pub fn restore(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        saved: &RereleaseWeaponBehaviorCheckpoint,
        resolve: &mut dyn FnMut(SavedActorId) -> OwnedActor,
    ) -> Result<(), String> {
        if self.busy
            || !self.state.bindings.is_empty()
            || saved.version != 1
            || !same_weapon_behavior(&saved.definition, &self.definition)
            || !same_native_weapon_declaration(&saved.declaration, &self.declaration)
            || saved.map.map != self.map.map
            || saved.map.entities != self.map.entities
            || saved.map.spawn_point != self.map.spawn_point
            || !saved.time.is_finite()
            || saved.time < 0.0
        {
            return Err("Incompatible native trajectory checkpoint".to_string());
        }
        self.busy = true;
        let restored = self.restore_inner(host, saved, resolve);
        self.busy = false;
        let flushed = self.flush_releases(host);
        match (restored, flushed) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(extra)) => Err(format!("{error}; {extra}")),
            (Ok(()), Err(extra)) => Err(extra),
        }
    }

    fn restore_inner(
        &mut self,
        host: &mut dyn RereleaseWeaponBehaviorHost,
        saved: &RereleaseWeaponBehaviorCheckpoint,
        resolve: &mut dyn FnMut(SavedActorId) -> OwnedActor,
    ) -> Result<(), String> {
        self.check_open()?;
        host.restore_cvars(&saved.cvars)?;
        host.refresh_cvars();
        host.read_save("game", &saved.game)?;
        host.spawn_entities(&saved.map, &self.initialization_entities)?;
        host.restore_configstrings(&saved.configstrings);
        for binding in &saved.bindings {
            if binding.slot < 1 || self.state.bindings.contains_key(&binding.slot) {
                return Err("Invalid native component saved slot".to_string());
            }
            let owner = resolve(binding.actor.clone());
            if self.state.slots.contains_key(owner.id()) {
                return Err("Duplicate native component saved actor".to_string());
            }
            let kind = Self::parse_binding_kind(&binding.kind)?;
            self.state.bindings.insert(
                binding.slot,
                RereleaseWeaponBinding {
                    actor: owner.clone(),
                    kind,
                    generation: binding.generation,
                },
            );
            self.state.slots.insert(owner.id().clone(), binding.slot);
        }
        for entry in &saved.retired {
            let owner = resolve(entry.actor.clone());
            if self.state.slots.contains_key(owner.id()) || self.retired.contains_key(owner.id()) {
                return Err("Invalid retired native trajectory actor".to_string());
            }
            self.retired.insert(
                owner.id().clone(),
                Self::trajectory_from_checkpoint(&entry.trajectory),
            );
        }
        host.read_save("level", &saved.level)?;
        for (slot, binding) in &self.state.bindings {
            if host.generation_of(*slot) != binding.generation {
                return Err("Native source save changed projectile generation".to_string());
            }
            if binding.kind == RereleaseBindingKind::Client {
                host.reserve_client(*slot);
            }
        }
        self.time = saved.time;
        host.set_time_ms((saved.time * 1000.0).round() as i64);
        host.drain_messages();
        Ok(())
    }

    /// `close`: guard against active operations, tear down the guest
    /// and clear all durable state.
    pub fn close(&mut self, host: &mut dyn RereleaseWeaponBehaviorHost) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        if self.busy {
            return Err("Cannot close an active native weapon component".to_string());
        }
        self.closed = true;
        host.close_guest();
        self.state.bindings.clear();
        self.state.slots.clear();
        self.state.retired.clear();
        self.instances.clear();
        self.retired.clear();
        self.pending_releases.clear();
        Ok(())
    }
}
