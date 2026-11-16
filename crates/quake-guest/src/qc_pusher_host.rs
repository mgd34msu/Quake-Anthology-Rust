// SPDX-License-Identifier: GPL-2.0-or-later
//! QC pusher host.
//! Port of `createQcPusherServices` from
//! `src/compat/qc/pusher-host.ts`.
//!
//! The QC side owns raw projection and dispatch: `read`/`write`
//! move entity words, `invoke` dispatches `think`/`blocked`
//! through the machine steps, and `collisionEnabled` flips the
//! `solid` word. Physical sweeping stays with the caller's
//! physical services; foreign actors delegate to the caller's
//! foreign read/write.

use std::rc::Rc;

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::TraceHit;

use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{QcFault, QcMachine};

/// Solidity from QC float value.
pub fn solidity_name(value: f32) -> &'static str {
    match value as i32 {
        0 => "not",
        1 => "trigger",
        3 => "slidebox",
        4 => "bsp",
        _ => "box",
    }
}

/// Pusher unit mismatch gate.
pub fn machine_valid(same: bool) -> Result<(), String> {
    if same {
        Ok(())
    } else {
        Err("pusher belongs to another QC machine".to_string())
    }
}

/// Missing field error.
pub fn field_valid(defined: bool, name: &str) -> Result<(), String> {
    if defined {
        Ok(())
    } else {
        Err(format!("missing entity field {name}"))
    }
}

/// `SV_Physics_Pusher` solid kinds (`pusher-host.ts` read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PusherSolid {
    Not,
    Trigger,
    Bsp,
    Slidebox,
    Box,
}

/// `solid` word mapping.
pub fn pusher_solid(word: f32) -> PusherSolid {
    match word.trunc() as i32 {
        0 => PusherSolid::Not,
        1 => PusherSolid::Trigger,
        4 => PusherSolid::Bsp,
        3 => PusherSolid::Slidebox,
        _ => PusherSolid::Box,
    }
}

/// `solid` word → name (`pusher-host.ts`).
pub fn pusher_solid_name(word: f32) -> &'static str {
    match pusher_solid(word) {
        PusherSolid::Not => "not",
        PusherSolid::Trigger => "trigger",
        PusherSolid::Bsp => "bsp",
        PusherSolid::Slidebox => "slidebox",
        PusherSolid::Box => "box",
    }
}

/// Ground projection for the pusher state.
pub fn pusher_ground(
    flags: i32,
    ground_word: i32,
    ground_actor: Option<&ActorId>,
) -> TraceHit {
    if (flags & 512) == 0 {
        return TraceHit::None;
    }
    if ground_word == 0 {
        return TraceHit::World { model: 0 };
    }
    match ground_actor {
        Some(actor) => TraceHit::Actor {
            actor: actor.clone(),
        },
        None => TraceHit::None,
    }
}

/// Pusher physics entity (`Q1PhysicsEntity` in TS).
pub struct QcPusherEntity {
    pub actor: OwnedActor,
    pub bounds: Bounds,
    pub absolute_bounds: Bounds,
    pub solid: PusherSolid,
    pub local_time: f32,
    pub next_think: f32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub angular_velocity: Vec3,
    pub view_angles: Vec3,
    pub punch_angles: Vec3,
    pub movetype: f32,
    pub flags: i32,
    pub ground: TraceHit,
    pub water_level: f32,
    pub water_type: f32,
    pub teleport_time: f32,
    pub water_jump: Vec3,
    pub ideal_pitch: f32,
    pub fix_angle: bool,
    pub health: f32,
}

/// World seam for the pusher projection
/// (`Pick<QcWorldHost, "options" | "reference" | "link">` in TS).
pub struct QcPusherWorld {
    /// Shared entity store (the machine gate).
    pub entities: Rc<std::cell::RefCell<QcEntityMemory>>,
    /// Slot provider id (`slots.options.provider`).
    pub provider: String,
    /// `actors.isLive(actor)`.
    pub is_live: Rc<dyn Fn(&ActorId) -> bool>,
    /// `actors.sourceOf(actor)`.
    pub source_of: Rc<dyn Fn(&ActorId) -> Option<(String, usize)>>,
    /// `actors.resolveOwned(actor)`.
    pub resolve_owned: Rc<dyn Fn(&ActorId) -> Option<OwnedActor>>,
    /// `bodies.read(actor)` origin/angles/velocity/bounds/ground.
    pub bodies_read: Rc<dyn Fn(&ActorId) -> Option<PusherBody>>,
    /// `world.reference(actor)`.
    pub reference: Rc<dyn Fn(&ActorId) -> Result<usize, String>>,
    /// `world.link(slot)`.
    pub link: Rc<dyn Fn(usize)>,
    /// `bodies.link(actor)` for foreign slots.
    pub bodies_link: Rc<dyn Fn(&OwnedActor)>,
    /// QuakeWorld punch/ideal-pitch suppression.
    pub is_quakeworld: bool,
}

/// Body projection for the pusher read.
pub struct PusherBody {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: Bounds,
    pub ground: Option<ActorId>,
}

/// Foreign delegation (`options.foreign` in TS).
pub struct QcPusherForeign {
    pub read: Rc<dyn Fn(&ActorId) -> Option<QcPusherEntity>>,
    pub write: Rc<dyn Fn(&QcPusherEntity)>,
}

/// Touch trigger (`options.touchTriggers` in TS).
pub type QcPusherTouch = Rc<dyn Fn(&OwnedActor)>;

/// Server time (`options.serverTime` in TS, seconds).
pub type QcPusherTime = Rc<dyn Fn() -> f32>;

/// Optional invoke override
/// (`options.invoke` in TS).
pub type QcPusherInvoke = Rc<
    dyn Fn(&OwnedActor, PusherCallback, Option<&ActorId>) -> Result<(), QcFault>,
>;

/// Pusher callback kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PusherCallback {
    Think,
    Blocked,
}

/// Pusher projection host (`createQcPusherServices` in TS).
pub struct QcPusherHost {
    /// World seam.
    pub world: Rc<QcPusherWorld>,
    /// Foreign delegation.
    pub foreign: QcPusherForeign,
    /// Touch triggers.
    pub touch_triggers: QcPusherTouch,
    /// Server clock (seconds).
    pub server_time: QcPusherTime,
    /// Invoke override; `None` dispatches through the machine.
    pub invoke_override: Option<QcPusherInvoke>,
    /// Physical services builder
    /// (`options.physical` in TS): borrows the projection and
    /// returns the physical push/test/candidates implementation.
    pub physical: Option<Rc<dyn Fn(QcPusherProjection) -> QcPhysicalServices>>,
}

impl QcPusherHost {
    pub fn new(
        world: QcPusherWorld,
        foreign: QcPusherForeign,
        touch_triggers: QcPusherTouch,
        server_time: QcPusherTime,
    ) -> Self {
        Self {
            world: Rc::new(world),
            foreign,
            touch_triggers,
            server_time,
            invoke_override: None,
            physical: None,
        }
    }

    /// The `install` gate: same entity store as the world.
    pub fn world_mismatch(&self, machine: &QcMachine) -> bool {
        match machine.entities_handle() {
            Some(handle) => !Rc::ptr_eq(&handle, &self.world.entities),
            None => true,
        }
    }

    fn slot_of(&self, actor: &ActorId) -> Option<usize> {
        if !(self.world.is_live)(actor) {
            return None;
        }
        let (slot_provider, slot) = (self.world.source_of)(actor)?;
        if slot_provider == self.world.provider {
            Some(slot)
        } else {
            None
        }
    }

    fn slot_of_owned(&self, actor: &OwnedActor) -> Option<usize> {
        self.slot_of(actor.id())
    }
}

/// Physical pusher services (the `physical(...)` result in TS,
/// `Omit<Q1PusherServices, "think">`): the world-host sweep legs
/// the pusher transaction drives (`candidates` in shared-registry
/// order, `testPosition` as a `TraceHit` where `None` blocks,
/// `push` returning the moved entity or `None` when the actor was
/// removed mid-push).
pub struct QcPhysicalServices {
    pub collision_enabled: Rc<dyn Fn(&OwnedActor, bool)>,
    pub think_physical: Rc<dyn Fn(&OwnedActor)>,
    /// `candidates()` in `movement/q1/types.ts`.
    pub candidates: Rc<dyn Fn() -> Vec<ActorId>>,
    /// `testPosition(entity)`.
    pub test_position: Rc<dyn Fn(&QcPusherEntity) -> TraceHit>,
    /// `push(entity, displacement)` (`SV_PushEntity`).
    pub push: Rc<dyn Fn(&QcPusherEntity, Vec3) -> Option<QcPusherEntity>>,
}

/// Transaction status (`Q1PusherResult` in `movement/q1/types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PusherStatus {
    Moved,
    Blocked,
    ActorRemoved,
}

/// Transaction outcome (`Q1PusherResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PusherResult {
    pub actor: ActorId,
    pub status: PusherStatus,
    pub moved: Vec<ActorId>,
}

/// Transaction input (`Q1PushInput` in `movement/q1/pusher.ts`).
#[derive(Clone, Debug)]
pub struct PushInput {
    pub actor: ActorId,
    pub displacement: Vec3,
    pub angular_displacement: Vec3,
    pub elapsed_seconds: f32,
}

/// Velocity-driven input (`Q1PusherInput` in `movement/q1/pusher.ts`).
#[derive(Clone, Debug)]
pub struct MoveInput {
    pub actor: ActorId,
    pub elapsed_seconds: f32,
    pub movement: PusherMoveKind,
}

/// Pusher movement kind (`translate` vs the `rotate` extension).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PusherMoveKind {
    Translate,
    Rotate,
}

/// Non-pusher service legs for `executeQuakeCPhysics`
/// (`actor-execution.ts`): the `QuakeCSource` think/water legs,
/// the shared physics step, and the noclip motion. The caller
/// binds these to the movement host (`run_think`,
/// `check_water_transition`, `move_q1_noclip`) and the shared
/// physics step; `None` from `motion_angular` means no body or
/// no motion (the TS `body === null` / `motion === null` gate).
pub struct QuakeCPhysicsLegs<'a> {
    /// `source.runThink(actor, frame)`.
    pub run_think: &'a dyn Fn(&OwnedActor) -> Result<(), QcFault>,
    /// `source.checkWaterTransition(actor)`.
    pub check_water: &'a dyn Fn(&OwnedActor) -> Result<(), QcFault>,
    /// `context.physics.step(actor, elapsed)`.
    pub physics_step: &'a dyn Fn(&OwnedActor, f32) -> Result<(), QcFault>,
    /// `source.motion(actor, body)` angular velocity.
    pub motion_angular: &'a dyn Fn(&OwnedActor) -> Option<Vec3>,
    /// `moveQ1Noclip(actor, angularVelocity, elapsed)`.
    pub noclip: &'a dyn Fn(&OwnedActor, Vec3, f32) -> Result<(), QcFault>,
}

/// Outcome of `executeQuakeCPhysics` (`actor-execution.ts`).
/// `None` covers both the foreign-actor gate and the
/// `executeQuakeCActor` skips (reserved client, think gate).
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeCPhysicsOutcome {
    None,
    Pusher(PusherResult),
    /// Movetype 4 or 5/6/9/10 post-think physics step ran.
    Step,
    /// Movetype 0, or the actor died inside think.
    ThinkOnly,
    /// Movetype 8 noclip integration ran.
    NoClip,
    /// Movetype 8 with no body / no motion.
    NoClipIdle,
}

/// `Q1_MOVE_*` ids in `movement/q1/types.ts`: NONE 0, WALK 3,
/// PUSH 7, NOCLIP 8, `FL_ONGROUND` 512.
const Q1_MOVE_NONE: f32 = 0.0;
const Q1_MOVE_WALK: f32 = 3.0;
const Q1_MOVE_PUSH: f32 = 7.0;
const Q1_MOVE_NOCLIP: f32 = 8.0;
const Q1_FLAG_ONGROUND: i32 = 512;

/// `overlap` in `movement/q1/pusher.ts`.
fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x < b.max.x
        && a.min.y < b.max.y
        && a.min.z < b.max.z
        && a.max.x > b.min.x
        && a.max.y > b.min.y
        && a.max.z > b.min.z
}

/// `rider` in `movement/q1/pusher.ts`.
fn is_rider(entity: &QcPusherEntity, pusher: &ActorId) -> bool {
    entity.flags & Q1_FLAG_ONGROUND != 0
        && matches!(&entity.ground, TraceHit::Actor { actor } if actor == pusher)
}

fn vec_add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

fn vec_sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

fn vec_scale(v: Vec3, s: f32) -> Vec3 {
    Vec3 {
        x: v.x * s,
        y: v.y * s,
        z: v.z * s,
    }
}

fn vec_dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Collapsed bounds (`pushQ1Pusher` not/trigger/corpse leg):
/// `min = max = (0, 0, bounds.min.z)`.
fn collapse_bounds(bounds: &Bounds) -> Bounds {
    let minimum = Vec3 {
        x: 0.0,
        y: 0.0,
        z: bounds.min.z,
    };
    Bounds {
        min: minimum,
        max: minimum,
    }
}

/// Donor angle axes (`donor_angle_vectors` in `core/math.ts`,
/// selected by the donor-binary64 numeric profile).
fn pusher_axes(neg_angular: Vec3) -> (Vec3, Vec3, Vec3) {
    let mut forward = quake_contracts::math::MutableVec3::default();
    let mut right = quake_contracts::math::MutableVec3::default();
    let mut up = quake_contracts::math::MutableVec3::default();
    quake_core::math::donor_angle_vectors(
        neg_angular,
        Some(&mut forward),
        Some(&mut right),
        Some(&mut up),
    );
    (Vec3::from(forward), Vec3::from(right), Vec3::from(up))
}

/// Rotating-pusher displacement: delta plus the rotated offset
/// difference (`pushQ1Pusher` rotating arm).
fn rotating_displacement(
    entity_origin: Vec3,
    delta: Vec3,
    pusher_origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
) -> Vec3 {
    let offset = vec_sub(vec_add(entity_origin, delta), pusher_origin);
    let rotated = Vec3 {
        x: vec_dot(offset, forward),
        y: -vec_dot(offset, right),
        z: vec_dot(offset, up),
    };
    vec_add(delta, vec_sub(rotated, offset))
}

fn removed_result(actor: &ActorId, moved: Vec<ActorId>) -> PusherResult {
    PusherResult {
        actor: actor.clone(),
        status: PusherStatus::ActorRemoved,
        moved,
    }
}

/// Projection read/write/invoke/link/blocked over QC words
/// (the `Projection` in `pusher-host.ts`). The host owns the
/// world seam; the projection borrows it through `Rc`.
#[derive(Clone)]
pub struct QcPusherProjection {
    host: Rc<QcPusherHost>,
}

impl QcPusherProjection {
    /// `read` in `pusher-host.ts`.
    pub fn read(
        &self,
        machine: &QcMachine,
        actor: &ActorId,
    ) -> Result<Option<QcPusherEntity>, QcFault> {
        self.host.read_entity(machine, actor)
    }

    /// `write` in `pusher-host.ts`.
    pub fn write(
        &self,
        machine: &mut QcMachine,
        entity: &QcPusherEntity,
    ) -> Result<(), QcFault> {
        self.host.write_entity(machine, entity)
    }

    /// `link` in `pusher-host.ts`.
    pub fn link(&self, actor: &OwnedActor, touch: bool) {
        self.host.link_entity(actor, touch);
    }

    /// `blocked` in `pusher-host.ts`.
    pub fn blocked(
        &self,
        machine: &mut QcMachine,
        pusher: &OwnedActor,
        obstacle: &ActorId,
    ) -> Result<(), QcFault> {
        self.host.invoke(machine, pusher.id(), PusherCallback::Blocked, Some(obstacle))
    }
}

impl QcPusherHost {
    /// `read` in `pusher-host.ts`: QC-word projection of a pusher.
    pub fn read_entity(
        &self,
        machine: &QcMachine,
        actor: &ActorId,
    ) -> Result<Option<QcPusherEntity>, QcFault> {
        let Some(slot) = self.slot_of(actor) else {
            return Ok((self.foreign.read)(actor));
        };
        let Some(body) = (self.world.bodies_read)(actor) else {
            return Ok(None);
        };
        let Some(owned) = (self.world.resolve_owned)(actor) else {
            return Ok(None);
        };
        let reference = machine.entity_reference(slot)? as i64;
        let flags = machine.entity_float(reference, "flags")? as i32;
        let ground_word = machine.entity_int(reference, "groundentity")?;
        let ground_actor = if ground_word == 0 {
            None
        } else {
            body.ground.as_ref()
        };
        let solid_word = machine.entity_float(reference, "solid")?;
        let old = machine.entity_vector(reference, "oldorigin")?;
        let angular = machine.entity_vector(reference, "avelocity")?;
        let view = machine.entity_vector(reference, "v_angle")?;
        let punch = if self.world.is_quakeworld {
            [0.0, 0.0, 0.0]
        } else {
            machine.entity_vector(reference, "punchangle")?
        };
        let movedir = machine.entity_vector(reference, "movedir")?;
        let absmin = machine.entity_vector(reference, "absmin")?;
        let absmax = machine.entity_vector(reference, "absmax")?;
        let ideal_pitch = if self.world.is_quakeworld {
            0.0
        } else {
            machine.entity_float(reference, "idealpitch")?
        };
        Ok(Some(QcPusherEntity {
            actor: owned,
            bounds: body.bounds,
            absolute_bounds: Bounds {
                min: Vec3 {
                    x: absmin[0],
                    y: absmin[1],
                    z: absmin[2],
                },
                max: Vec3 {
                    x: absmax[0],
                    y: absmax[1],
                    z: absmax[2],
                },
            },
            solid: pusher_solid(solid_word),
            local_time: machine.entity_float(reference, "ltime")?,
            next_think: machine.entity_float(reference, "nextthink")?,
            origin: body.origin,
            velocity: body.velocity,
            angles: body.angles,
            old_origin: Vec3 {
                x: old[0],
                y: old[1],
                z: old[2],
            },
            angular_velocity: Vec3 {
                x: angular[0],
                y: angular[1],
                z: angular[2],
            },
            view_angles: Vec3 {
                x: view[0],
                y: view[1],
                z: view[2],
            },
            punch_angles: Vec3 {
                x: punch[0],
                y: punch[1],
                z: punch[2],
            },
            movetype: machine.entity_float(reference, "movetype")?,
            flags,
            ground: pusher_ground(flags, ground_word, ground_actor),
            water_level: machine.entity_float(reference, "waterlevel")?,
            water_type: machine.entity_float(reference, "watertype")?,
            teleport_time: machine.entity_float(reference, "teleport_time")?,
            water_jump: Vec3 {
                x: movedir[0],
                y: movedir[1],
                z: movedir[2],
            },
            ideal_pitch,
            fix_angle: machine.entity_float(reference, "fixangle")? != 0.0,
            health: machine.entity_float(reference, "health")?,
        }))
    }

    /// `write` in `pusher-host.ts`.
    pub fn write_entity(
        &self,
        machine: &mut QcMachine,
        entity: &QcPusherEntity,
    ) -> Result<(), QcFault> {
        let Some(slot) = self.slot_of_owned(&entity.actor) else {
            (self.foreign.write)(entity);
            return Ok(());
        };
        let reference = machine.entity_reference(slot)? as i64;
        machine.set_entity_vector(
            reference,
            "origin",
            [entity.origin.x, entity.origin.y, entity.origin.z],
        )?;
        machine.set_entity_vector(
            reference,
            "angles",
            [entity.angles.x, entity.angles.y, entity.angles.z],
        )?;
        machine.set_entity_float(reference, "flags", entity.flags as f32)?;
        machine.set_entity_vector(
            reference,
            "mins",
            [entity.bounds.min.x, entity.bounds.min.y, entity.bounds.min.z],
        )?;
        machine.set_entity_vector(
            reference,
            "maxs",
            [entity.bounds.max.x, entity.bounds.max.y, entity.bounds.max.z],
        )?;
        machine.set_entity_float(reference, "ltime", entity.local_time)?;
        machine.set_entity_float(reference, "nextthink", entity.next_think)?;
        // SV_PushMove clears onground but does not rewrite the raw
        // groundentity word.
        Ok(())
    }

    /// `invoke` in `pusher-host.ts`: `think`/`blocked` dispatch
    /// through the machine steps.
    pub fn invoke(
        &self,
        machine: &mut QcMachine,
        actor: &ActorId,
        callback: PusherCallback,
        other: Option<&ActorId>,
    ) -> Result<(), QcFault> {
        let Some(slot) = self.slot_of(actor) else {
            return Err(machine.fail("pusher callback requires a live QC actor"));
        };
        let reference = machine.entity_reference(slot)? as i64;
        let field = match callback {
            PusherCallback::Think => "think",
            PusherCallback::Blocked => "blocked",
        };
        let callback_index = machine.entity_int(reference, field)?;
        if callback_index == 0 && callback == PusherCallback::Blocked {
            return Ok(());
        }
        if let Some(overridden) = &self.invoke_override {
            let owned = (self.world.resolve_owned)(actor)
                .ok_or_else(|| machine.fail("pusher callback lost its source owner"))?;
            return overridden(&owned, callback, other);
        }
        let self_word = machine.global_offset("self")?;
        let other_word = machine.global_offset("other")?;
        let time_word = machine.global_offset("time")?;
        let saved_self = machine.get_int(self_word);
        let saved_other = machine.get_int(other_word);
        let saved_time = machine.get_float(time_word);
        machine.set_int(self_word, reference as i32);
        let other_ref = match other {
            None => 0,
            Some(id) => (self.world.reference)(id)
                .map_err(|error| machine.fail(&error))? as i32,
        };
        machine.set_int(other_word, other_ref);
        machine.set_float(time_word, (self.server_time)());
        let result = machine.execute(callback_index as usize, 0);
        machine.set_int(self_word, saved_self);
        machine.set_int(other_word, saved_other);
        machine.set_float(time_word, saved_time);
        result
    }

    /// `link` in `pusher-host.ts`.
    pub fn link_entity(&self, actor: &OwnedActor, touch: bool) {
        if let Some(slot) = self.slot_of_owned(actor) {
            (self.world.link)(slot);
        } else {
            (self.world.bodies_link)(actor);
        }
        if touch {
            (self.touch_triggers)(actor);
        }
    }

    /// `collisionEnabled` in `pusher-host.ts` (QC word leg).
    pub fn collision_enabled_word(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        enabled: bool,
    ) -> Result<(), QcFault> {
        if let Some(slot) = self.slot_of_owned(actor) {
            let reference = machine.entity_reference(slot)? as i64;
            machine.set_entity_float(
                reference,
                "solid",
                if enabled { 4.0 } else { 0.0 },
            )?;
        }
        Ok(())
    }

    /// `think` in `pusher-host.ts`.
    pub fn think(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
    ) -> Result<(), QcFault> {
        self.invoke(machine, actor.id(), PusherCallback::Think, None)
    }

    /// `collisionEnabled` in `createQcPusherServices` (merged
    /// leg): QC `solid` word write, then the physical toggle.
    pub fn collision_enabled(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        enabled: bool,
    ) -> Result<(), QcFault> {
        self.collision_enabled_word(machine, actor, enabled)?;
        (physical.collision_enabled)(actor, enabled);
        Ok(())
    }

    /// `moveQ1Pusher` (`movement/q1/pusher.ts`): velocity-driven
    /// entry; displacement callers share the transaction.
    pub fn move_q1_pusher(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        input: &MoveInput,
    ) -> Result<PusherResult, QcFault> {
        let Some(pusher) = self.read_entity(machine, &input.actor)? else {
            return Ok(removed_result(&input.actor, Vec::new()));
        };
        let motion = match input.movement {
            PusherMoveKind::Rotate => pusher.angular_velocity,
            PusherMoveKind::Translate => pusher.velocity,
        };
        let delta = vec_scale(motion, input.elapsed_seconds);
        let zero = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        self.push_q1_pusher(
            machine,
            physical,
            &PushInput {
                actor: input.actor.clone(),
                elapsed_seconds: input.elapsed_seconds,
                displacement: if input.movement == PusherMoveKind::Translate {
                    delta
                } else {
                    zero
                },
                angular_displacement: if input.movement == PusherMoveKind::Rotate {
                    delta
                } else {
                    zero
                },
            },
        )
    }

    /// `pushQ1Pusher` (`movement/q1/pusher.ts`): one source pusher
    /// transaction with full blocked-rollback semantics.
    pub fn push_q1_pusher(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        input: &PushInput,
    ) -> Result<PusherResult, QcFault> {
        let Some(mut pusher) = self.read_entity(machine, &input.actor)? else {
            return Ok(removed_result(&input.actor, Vec::new()));
        };
        if !input.elapsed_seconds.is_finite() || input.elapsed_seconds < 0.0 {
            return Err(machine.fail("Invalid pusher interval"));
        }
        let original_origin = pusher.origin;
        let original_angles = pusher.angles;
        let original_bounds = pusher.absolute_bounds;
        let delta = input.displacement;
        let angular = input.angular_displacement;
        let rotating = angular.x != 0.0 || angular.y != 0.0 || angular.z != 0.0;
        if delta.x == 0.0 && delta.y == 0.0 && delta.z == 0.0 && !rotating {
            pusher.local_time += input.elapsed_seconds;
            self.write_entity(machine, &pusher)?;
            return Ok(PusherResult {
                actor: input.actor.clone(),
                status: PusherStatus::Moved,
                moved: Vec::new(),
            });
        }
        pusher.origin = vec_add(pusher.origin, delta);
        pusher.angles = vec_add(pusher.angles, angular);
        pusher.local_time += input.elapsed_seconds;
        self.write_entity(machine, &pusher)?;
        self.link_entity(&pusher.actor, false);
        let Some(linked) = self.read_entity(machine, &input.actor)? else {
            return Ok(removed_result(&input.actor, Vec::new()));
        };
        let pusher_bounds = if !rotating {
            Bounds {
                min: vec_add(original_bounds.min, delta),
                max: vec_add(original_bounds.max, delta),
            }
        } else {
            linked.absolute_bounds
        };
        let axes = pusher_axes(vec_scale(angular, -1.0));
        let mut pushed: Vec<(ActorId, Vec3)> = Vec::new();
        for candidate in (physical.candidates)() {
            let Some(mut entity) = self.read_entity(machine, &candidate)? else {
                continue;
            };
            if entity.actor.id() == &input.actor {
                continue;
            }
            let move_type = entity.movetype;
            if move_type == Q1_MOVE_PUSH
                || move_type == Q1_MOVE_NONE
                || move_type == Q1_MOVE_NOCLIP
            {
                continue;
            }
            if !is_rider(&entity, &input.actor) {
                if !bounds_overlap(&entity.absolute_bounds, &pusher_bounds) {
                    continue;
                }
                if matches!((physical.test_position)(&entity), TraceHit::None) {
                    continue;
                }
            }
            if move_type != Q1_MOVE_WALK {
                entity.flags &= !Q1_FLAG_ONGROUND;
            }
            let original = entity.origin;
            pushed.push((candidate.clone(), original));
            let mut displacement = delta;
            if rotating {
                displacement = rotating_displacement(
                    entity.origin, delta, pusher.origin, axes.0, axes.1, axes.2,
                );
            }
            self.collision_enabled(machine, physical, &pusher.actor, false)?;
            let pushed_entity = (physical.push)(&entity, displacement);
            if self.read_entity(machine, &input.actor)?.is_some() {
                self.collision_enabled(machine, physical, &pusher.actor, true)?;
            }
            let Some(live_pusher) = self.read_entity(machine, &input.actor)? else {
                return Ok(removed_result(
                    &input.actor,
                    pushed.iter().map(|(actor, _)| actor.clone()).collect(),
                ));
            };
            pusher = live_pusher;
            let Some(mut entity) = pushed_entity else {
                continue;
            };
            if matches!((physical.test_position)(&entity), TraceHit::None) {
                if rotating {
                    entity.angles = vec_add(entity.angles, angular);
                    self.write_entity(machine, &entity)?;
                }
                continue;
            }
            if entity.bounds.min.x == entity.bounds.max.x {
                continue;
            }
            if matches!(entity.solid, PusherSolid::Not | PusherSolid::Trigger) {
                entity.bounds = collapse_bounds(&entity.bounds);
                self.write_entity(machine, &entity)?;
                continue;
            }
            entity.origin = original;
            self.write_entity(machine, &entity)?;
            self.link_entity(&entity.actor, true);
            let Some(current_pusher) = self.read_entity(machine, &input.actor)? else {
                return Ok(removed_result(
                    &input.actor,
                    pushed.iter().map(|(actor, _)| actor.clone()).collect(),
                ));
            };
            let mut rolled = current_pusher;
            rolled.origin = original_origin;
            rolled.angles = original_angles;
            rolled.local_time -= input.elapsed_seconds;
            self.write_entity(machine, &rolled)?;
            self.link_entity(&rolled.actor, false);
            self.invoke(
                machine,
                &rolled.actor.id(),
                PusherCallback::Blocked,
                Some(&candidate),
            )?;
            for (actor_id, origin) in &pushed {
                let Some(mut current_entity) = self.read_entity(machine, actor_id)? else {
                    continue;
                };
                current_entity.origin = *origin;
                if rotating {
                    current_entity.angles = vec_sub(current_entity.angles, angular);
                }
                self.write_entity(machine, &current_entity)?;
                self.link_entity(&current_entity.actor, false);
            }
            let status = if self.read_entity(machine, &input.actor)?.is_none() {
                PusherStatus::ActorRemoved
            } else {
                PusherStatus::Blocked
            };
            return Ok(PusherResult {
                actor: input.actor.clone(),
                status,
                moved: pushed.iter().map(|(actor, _)| actor.clone()).collect(),
            });
        }
        Ok(PusherResult {
            actor: input.actor.clone(),
            status: PusherStatus::Moved,
            moved: pushed.iter().map(|(actor, _)| actor.clone()).collect(),
        })
    }

    /// `stepQ1Pusher` (`movement/q1/pusher.ts`): think-timed step
    /// over the shared transaction.
    pub fn step_q1_pusher(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        input: &MoveInput,
    ) -> Result<PusherResult, QcFault> {
        let Some(pusher) = self.read_entity(machine, &input.actor)? else {
            return Ok(removed_result(&input.actor, Vec::new()));
        };
        let old_time = pusher.local_time;
        let think_time = pusher.next_think;
        let move_time = if think_time < old_time + input.elapsed_seconds {
            (think_time - old_time).max(0.0)
        } else {
            input.elapsed_seconds
        };
        let result = if move_time == 0.0 {
            PusherResult {
                actor: input.actor.clone(),
                status: PusherStatus::Moved,
                moved: Vec::new(),
            }
        } else {
            let mut step_input = input.clone();
            step_input.elapsed_seconds = move_time;
            self.move_q1_pusher(machine, physical, &step_input)?
        };
        let Some(mut current) = self.read_entity(machine, &input.actor)? else {
            return Ok(removed_result(&input.actor, result.moved));
        };
        if think_time > old_time && think_time <= current.local_time {
            current.next_think = 0.0;
            self.write_entity(machine, &current)?;
            self.think(machine, &current.actor)?;
        }
        if self.read_entity(machine, &input.actor)?.is_none() {
            return Ok(removed_result(&input.actor, result.moved));
        }
        Ok(result)
    }

    /// Full `executeQuakeCPhysics` movetype dispatch
    /// (`actor-execution.ts`, non-pusher legs included): pusher
    /// (7) steps through this host's `step_q1_pusher`; the other
    /// movetypes dispatch through `legs` with the exact TS
    /// ordering:
    /// - 4 (`STEP`): physics step, then think when live, then
    ///   water transition when live;
    /// - 0/5/6/8/9/10: think first, early return when dead or
    ///   movetype 0, then noclip (8, via `motion_angular`) or
    ///   the physics step;
    /// - anything else fails with the TS source message.
    /// `Ok(QuakeCPhysicsOutcome::None)` means the actor is
    /// foreign (no source slot, `readMoveType` null).
    pub fn execute_quake_c_physics(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
        legs: &QuakeCPhysicsLegs,
    ) -> Result<QuakeCPhysicsOutcome, QcFault> {
        let Some(slot) = self.slot_of(actor.id()) else {
            return Ok(QuakeCPhysicsOutcome::None);
        };
        let reference = machine.entity_reference(slot)? as i64;
        let move_type = machine.entity_float(reference, "movetype")?;
        if move_type == Q1_MOVE_PUSH {
            let result = self.step_q1_pusher(
                machine,
                physical,
                &MoveInput {
                    actor: actor.id().clone(),
                    elapsed_seconds,
                    movement: PusherMoveKind::Translate,
                },
            )?;
            return Ok(QuakeCPhysicsOutcome::Pusher(result));
        }
        if move_type == 4.0 {
            (legs.physics_step)(actor, elapsed_seconds)?;
            if (self.world.is_live)(actor.id()) {
                (legs.run_think)(actor)?;
            }
            if (self.world.is_live)(actor.id()) {
                (legs.check_water)(actor)?;
            }
            return Ok(QuakeCPhysicsOutcome::Step);
        }
        if [Q1_MOVE_NONE, 5.0, 6.0, Q1_MOVE_NOCLIP, 9.0, 10.0].contains(&move_type) {
            (legs.run_think)(actor)?;
            if !(self.world.is_live)(actor.id()) || move_type == Q1_MOVE_NONE {
                return Ok(QuakeCPhysicsOutcome::ThinkOnly);
            }
            if move_type == Q1_MOVE_NOCLIP {
                return Ok(match (legs.motion_angular)(actor) {
                    Some(angular) => {
                        (legs.noclip)(actor, angular, elapsed_seconds)?;
                        QuakeCPhysicsOutcome::NoClip
                    }
                    None => QuakeCPhysicsOutcome::NoClipIdle,
                });
            }
            (legs.physics_step)(actor, elapsed_seconds)?;
            return Ok(QuakeCPhysicsOutcome::Step);
        }
        Err(machine.fail(&format!(
            "Unsupported nonclient QuakeC movetype {move_type}"
        )))
    }

    /// `executeQuakeCActor` (`actor-execution.ts`): reserved
    /// clients skip, the actor think gate (`run_actor_once`)
    /// runs, then movetype dispatch.
    pub fn execute_quake_c_actor(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
        reserved_client: &dyn Fn(&OwnedActor) -> bool,
        run_actor_once: &dyn Fn(&OwnedActor) -> bool,
        legs: &QuakeCPhysicsLegs,
    ) -> Result<QuakeCPhysicsOutcome, QcFault> {
        if reserved_client(actor) || !run_actor_once(actor) {
            return Ok(QuakeCPhysicsOutcome::None);
        }
        self.execute_quake_c_physics(machine, physical, actor, elapsed_seconds, legs)
    }

    /// `executeQuakeCPhysics` pusher path
    /// (`actor-execution.ts`): `readMoveType` through the
    /// projection's slot gate; movetype 7 steps the pusher in
    /// `translate` mode. `Ok(None)` means the actor is foreign
    /// (no source slot) or steps another leg; invalid movetypes
    /// fail with the TS source message.
    pub fn execute_quakec_physics_pusher(
        &self,
        machine: &mut QcMachine,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
    ) -> Result<Option<PusherResult>, QcFault> {
        let Some(slot) = self.slot_of(actor.id()) else {
            return Ok(None);
        };
        let reference = machine.entity_reference(slot)? as i64;
        let move_type = machine.entity_float(reference, "movetype")?;
        if move_type == Q1_MOVE_PUSH {
            let result = self.step_q1_pusher(
                machine,
                physical,
                &MoveInput {
                    actor: actor.id().clone(),
                    elapsed_seconds,
                    movement: PusherMoveKind::Translate,
                },
            )?;
            Ok(Some(result))
        } else if [
            Q1_MOVE_NONE,
            4.0,
            5.0,
            6.0,
            Q1_MOVE_NOCLIP,
            9.0,
            10.0,
        ]
        .contains(&move_type)
        {
            Ok(None)
        } else {
            Err(machine.fail(&format!(
                "Unsupported nonclient QuakeC movetype {move_type}"
            )))
        }
    }
}

/// `createQcPusherServices` in `pusher-host.ts`: validates the
/// machine belongs to the world and both `think`/`blocked`
/// fields exist, then returns the projection host. The physical
/// services (`options.physical`) are borrowed through the
/// host's `physical` builder when present.
pub fn create_qc_pusher_services(
    host: Rc<QcPusherHost>,
    machine: &QcMachine,
) -> Result<QcPusherProjection, String> {
    if host.world_mismatch(machine) {
        return Err("pusher belongs to another QC machine".to_string());
    }
    machine
        .field_offset("think")
        .map_err(|fault| fault.message)?;
    machine
        .field_offset("blocked")
        .map_err(|fault| fault.message)?;
    Ok(QcPusherProjection { host })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_entities::QcEntityLayout;
    use crate::qc_machine::{QcField, QcFunction};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;

    #[test]
    fn solidity_and_machines() {
        assert_eq!(solidity_name(0.0), "not");
        assert_eq!(solidity_name(1.0), "trigger");
        assert_eq!(solidity_name(4.0), "bsp");
        assert_eq!(solidity_name(3.0), "slidebox");
        assert_eq!(solidity_name(99.0), "box");
        assert!(machine_valid(false).is_err());
        assert!(machine_valid(true).is_ok());
        assert!(field_valid(false, "flags").is_err());
        assert_eq!(pusher_solid(0.0), PusherSolid::Not);
        assert_eq!(pusher_solid(4.0), PusherSolid::Bsp);
        assert_eq!(pusher_solid_name(1.0), "trigger");
        assert_eq!(
            pusher_ground(512, 0, None),
            TraceHit::World { model: 0 }
        );
    }

    fn machine_for_pusher() -> (QcMachine, Rc<std::cell::RefCell<QcEntityMemory>>) {
        let mut machine = QcMachine::new(
            vec![0u32; 128],
            vec![QcFunction {
                index: 0,
                name: "m".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 0,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![],
        );
        machine.set_fields(
            [
                ("flags", 0, "float"),
                ("groundentity", 1, "float"),
                ("solid", 2, "float"),
                ("ltime", 3, "float"),
                ("nextthink", 4, "float"),
                ("oldorigin", 5, "vector"),
                ("avelocity", 8, "vector"),
                ("v_angle", 11, "vector"),
                ("punchangle", 14, "vector"),
                ("movetype", 17, "float"),
                ("waterlevel", 18, "float"),
                ("watertype", 19, "float"),
                ("teleport_time", 20, "float"),
                ("movedir", 21, "vector"),
                ("idealpitch", 24, "float"),
                ("fixangle", 25, "float"),
                ("health", 26, "float"),
                ("absmin", 27, "vector"),
                ("absmax", 30, "vector"),
                ("origin", 33, "vector"),
                ("angles", 36, "vector"),
                ("mins", 39, "vector"),
                ("maxs", 42, "vector"),
                ("think", 45, "float"),
                ("blocked", 46, "float"),
            ]
            .iter()
            .map(|(name, offset, type_word)| QcField {
                name: name.to_string(),
                offset: *offset,
                type_word: type_word.to_string(),
            })
            .collect(),
        );
        machine.set_global_offset("self", 64);
        machine.set_global_offset("other", 65);
        machine.set_global_offset("time", 66);
        machine.set_entities(
            QcEntityMemory::new(
                QcEntityLayout {
                    stride_bytes: 1024,
                    variables_offset_bytes: 96,
                    field_words: 48,
                },
                4,
                4,
            )
            .expect("layout valid"),
        );
        let handle = machine.entities_handle().expect("installed");
        (machine, handle)
    }

    #[test]
    fn pusher_read_write_round_trips() {
        let owner = create_identity_owner("pusher-test");
        let actor = owner.owned_actor(owner.actor(1, 0), "pusher-test".to_string());
        let other = owner.actor(2, 0);
        let (machine, entities) = machine_for_pusher();
        let provider = "pusher-test".to_string();
        let world = QcPusherWorld {
            entities: Rc::clone(&entities),
            provider: provider.clone(),
            is_live: Rc::new(|_| true),
            source_of: Rc::new({
                let provider = provider.clone();
                move |_| Some((provider.clone(), 1))
            }),
            resolve_owned: Rc::new({
                let owned = actor.clone();
                move |_| Some(owned.clone())
            }),
            bodies_read: Rc::new(|_| {
                Some(PusherBody {
                    origin: vec3(1.0, 2.0, 3.0),
                    angles: vec3(0.0, 90.0, 0.0),
                    velocity: vec3(4.0, 5.0, 6.0),
                    bounds: quake_contracts::math::bounds(
                        vec3(-8.0, -8.0, -8.0),
                        vec3(8.0, 8.0, 8.0),
                    ),
                    ground: None,
                })
            }),
            reference: Rc::new(|_| Ok(1024)),
            link: Rc::new(|_| {}),
            bodies_link: Rc::new(|_| {}),
            is_quakeworld: false,
        };
        let foreign = QcPusherForeign {
            read: Rc::new(|_| None),
            write: Rc::new(|_| {}),
        };
        let host = Rc::new(QcPusherHost::new(
            world,
            foreign,
            Rc::new(|_| {}),
            Rc::new(|| 12.5),
        ));
        let projection = create_qc_pusher_services(Rc::clone(&host), &machine)
            .expect("pusher services");
        let entity = projection
            .read(&machine, actor.id())
            .expect("read")
            .expect("entity present");
        assert_eq!(entity.origin, vec3(1.0, 2.0, 3.0));
        assert_eq!(entity.solid, PusherSolid::Not);
        // Write moves the origin through the machine step.
        let mut machine = machine;
        let mut moved = QcPusherEntity {
            actor: actor.clone(),
            bounds: entity.bounds,
            absolute_bounds: entity.absolute_bounds,
            solid: entity.solid,
            local_time: entity.local_time,
            next_think: entity.next_think,
            origin: vec3(10.0, 20.0, 30.0),
            velocity: entity.velocity,
            angles: entity.angles,
            old_origin: entity.old_origin,
            angular_velocity: entity.angular_velocity,
            view_angles: entity.view_angles,
            punch_angles: entity.punch_angles,
            movetype: entity.movetype,
            flags: entity.flags,
            ground: entity.ground,
            water_level: entity.water_level,
            water_type: entity.water_type,
            teleport_time: entity.teleport_time,
            water_jump: entity.water_jump,
            ideal_pitch: entity.ideal_pitch,
            fix_angle: entity.fix_angle,
            health: entity.health,
        };
        moved.origin = vec3(10.0, 20.0, 30.0);
        projection
            .write(&mut machine, &moved)
            .expect("write");
        let reference = machine.entity_reference(1).expect("reference");
        assert_eq!(
            machine.entity_vector(reference as i64, "origin").expect("origin"),
            [10.0, 20.0, 30.0]
        );
        // Blocked with a zero callback is a no-op (TS fast path).
        let blocked = projection.blocked(&mut machine, &actor, &other);
        assert!(blocked.is_ok(), "zero blocked must not fault");
        // Collision word flips through the machine step.
        host.collision_enabled_word(&mut machine, &actor, true)
            .expect("collision");
        assert_eq!(
            machine.entity_float(reference as i64, "solid").expect("solid"),
            4.0
        );
        assert_eq!(host.slot_of(actor.id()), Some(1));
    }
}
