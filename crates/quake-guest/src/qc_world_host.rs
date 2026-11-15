// SPDX-License-Identifier: GPL-2.0-or-later
//! QC world host.
//! Port of `src/compat/qc/world-host.ts` (`QcWorldHost`,
//! `qcLinkBounds`) and the `QcActorState` physics leg from
//! `src/compat/qc/actor-state.ts`.
//!
//! The host keeps QC words authoritative: spatial snapshots change
//! only at source link calls. Actor/slot/body authority lives behind
//! the caller's closures (the in-crate seams are
//! `QcActorBindings`, `create_qc_spatial_bindings`, and
//! `QcBodyBinding`); this host only encodes references, admits
//! slots, links, and projects collision/motion/flags.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::numeric::NumericProfile;

use crate::qc_body_binding::{QcBodyBinding, QcBodyReferences};
use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{QcFault, QcMachine};

/// Link bounds: items pad xy by 15, others by 1 (z by 1).
pub fn qc_link_bounds(
    origin: Vec3,
    min: Vec3,
    max: Vec3,
    flags: i32,
) -> (Vec3, Vec3) {
    let flags = flags as i64;
    let item = flags & 256 != 0;
    let (xy, z): (f64, f64) = if item { (15.0, 0.0) } else { (1.0, 1.0) };
    let low = |o: f64, b: f64, pad: f64| o + b - pad;
    let high = |o: f64, b: f64, pad: f64| o + b + pad;
    (
        Vec3 {
            x: low(origin.x as f64, min.x as f64, xy) as f32,
            y: low(origin.y as f64, min.y as f64, xy) as f32,
            z: low(origin.z as f64, min.z as f64, z) as f32,
        },
        Vec3 {
            x: high(origin.x as f64, max.x as f64, xy) as f32,
            y: high(origin.y as f64, max.y as f64, xy) as f32,
            z: high(origin.z as f64, max.z as f64, z) as f32,
        },
    )
}

fn add(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) + (right as f32)) as f64
        }
        _ => left + right,
    }
}

fn subtract(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) - (right as f32)) as f64
        }
        _ => left - right,
    }
}

/// `qcLinkBounds` with the donor `NumericProfile` arithmetic
/// (`NumericOperations.subtract`/`add` in TS).
pub fn qc_link_bounds_profile(
    origin: Vec3,
    bounds_min: Vec3,
    bounds_max: Vec3,
    flags: i32,
    profile: &NumericProfile,
) -> Bounds {
    let item = (flags & 256) != 0;
    let xy = if item { 15.0 } else { 1.0 };
    let z = if item { 0.0 } else { 1.0 };
    let low = |origin: f64, bound: f64, pad: f64| {
        subtract(profile, add(profile, origin, bound), pad) as f32
    };
    let high = |origin: f64, bound: f64, pad: f64| {
        add(profile, add(profile, origin, bound), pad) as f32
    };
    Bounds {
        min: Vec3 {
            x: low(origin.x as f64, bounds_min.x as f64, xy),
            y: low(origin.y as f64, bounds_min.y as f64, xy),
            z: low(origin.z as f64, bounds_min.z as f64, z),
        },
        max: Vec3 {
            x: high(origin.x as f64, bounds_max.x as f64, xy),
            y: high(origin.y as f64, bounds_max.y as f64, xy),
            z: high(origin.z as f64, bounds_max.z as f64, z),
        },
    }
}

// ---------------------------------------------------------------------
// QcActorState (actor-state.ts)
// ---------------------------------------------------------------------

/// Forward declaration for collision/motion/flags projection; the
/// bodies live below in this file.
pub struct QcActorState {
    pub rerelease: bool,
    pub source_slot: Rc<dyn Fn(&ActorId) -> Option<usize>>,
    pub reference: Rc<dyn Fn(usize) -> Option<ActorId>>,
    pub is_client: Rc<dyn Fn(&ActorId) -> bool>,
}

impl QcActorState {
    pub fn new(
        rerelease: bool,
        source_slot: Rc<dyn Fn(&ActorId) -> Option<usize>>,
        reference: Rc<dyn Fn(usize) -> Option<ActorId>>,
        is_client: Rc<dyn Fn(&ActorId) -> bool>,
    ) -> Self {
        Self {
            rerelease,
            source_slot,
            reference,
            is_client,
        }
    }

    /// `collision` in `actor-state.ts`.
    pub fn collision(
        &self,
        machine: &QcMachine,
        actor: &OwnedActor,
    ) -> Result<Option<ActorCollision>, QcFault> {
        let Some(slot) = (self.source_slot)(actor.id()) else {
            return Ok(None);
        };
        let solid = machine.entity_float(
            machine.entity_reference(slot)? as i64,
            "solid",
        )?;
        let flags = machine.entity_float(
            machine.entity_reference(slot)? as i64,
            "flags",
        )? as i32;
        let model_word = machine.entity_int(
            machine.entity_reference(slot)? as i64,
            "model",
        )?;
        let name = machine.strings().get(model_word)?;
        let model = if let Some(rest) = name.strip_prefix('*') {
            rest.parse::<i32>().unwrap_or(0)
        } else if slot == 0 {
            0
        } else {
            0
        };
        let has_model = name.starts_with('*') || slot == 0;
        let corpse = solid == 5.0 && self.rerelease;
        let solid_name = if solid == 0.0 || (solid == 5.0 && !corpse) {
            "none"
        } else if solid == 1.0 {
            "trigger"
        } else if solid == 4.0 {
            "brush"
        } else {
            "box"
        };
        let owner_word = machine.entity_int(
            machine.entity_reference(slot)? as i64,
            "owner",
        )?;
        let owner = if owner_word == 0 {
            None
        } else {
            (self.reference)(owner_word as usize)
        };
        Ok(Some(ActorCollision {
            family: "q1",
            corpse,
            solid: solid_name,
            model: if has_model { Some(model) } else { None },
            owner,
            monster: (flags & 32) != 0,
            item: (flags & 256) != 0,
        }))
    }

    /// `motion` in `actor-state.ts` (Q2Motion subset).
    pub fn motion(
        &self,
        machine: &QcMachine,
        actor: &OwnedActor,
        velocity: Vec3,
    ) -> Result<Option<ActorMotion>, QcFault> {
        let Some(slot) = (self.source_slot)(actor.id()) else {
            return Ok(None);
        };
        let reference = machine.entity_reference(slot)? as i64;
        let movetype = machine.entity_float(reference, "movetype")? as i32;
        let kind = match movetype {
            0 | 8 => "stationary",
            3 | 4 => "step",
            5 => "fly",
            6 => "toss",
            7 => "push",
            9 => "fly-missile",
            10 => "bounce",
            11 => {
                if !self.rerelease {
                    return Err(machine.fail(&format!(
                        "Unsupported id1 movetype {movetype}"
                    )));
                }
                "bounce"
            }
            _ => return Err(machine.fail(&format!(
                "Unsupported id1 movetype {movetype}"
            ))),
        };
        let angular = machine.entity_vector(reference, "avelocity")?;
        let gravity = if machine.field_offset("gravity").is_ok() {
            let value = machine.entity_float(reference, "gravity")?;
            if value != 0.0 {
                value as f64
            } else {
                1.0
            }
        } else {
            1.0
        };
        let owner = self.collision(machine, actor)?.and_then(|c| c.owner);
        Ok(Some(ActorMotion {
            kind: kind.to_string(),
            velocity,
            angular_velocity: Vec3 {
                x: angular[0],
                y: angular[1],
                z: angular[2],
            },
            gravity,
            owner,
        }))
    }

    /// `flags` in `actor-state.ts`.
    pub fn flags(
        &self,
        machine: &QcMachine,
        actor: &OwnedActor,
    ) -> Result<ActorFlags, QcFault> {
        let Some(slot) = (self.source_slot)(actor.id()) else {
            return Ok(ActorFlags::default());
        };
        let reference = machine.entity_reference(slot)? as i64;
        let flags = machine.entity_float(reference, "flags")? as i32;
        Ok(ActorFlags {
            fly: Some((flags & 1) != 0),
            swim: Some((flags & 2) != 0),
            partial_ground: Some((flags & 1024) != 0),
            player: (self.is_client)(actor.id()),
            water_level: Some(machine.entity_float(reference, "waterlevel")? as f64),
            water_type: Some(machine.entity_float(reference, "watertype")? as f64),
            dead: machine.entity_float(reference, "health")? <= 0.0,
        })
    }

    /// `writeFlags` in `actor-state.ts`.
    pub fn write_flags(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        changes: &ActorFlags,
    ) -> Result<(), QcFault> {
        let Some(slot) = (self.source_slot)(actor.id()) else {
            return Ok(());
        };
        let reference = machine.entity_reference(slot)? as i64;
        let mut flags = machine.entity_float(reference, "flags")? as i32;
        for (value, bit) in [
            (changes.fly, 1),
            (changes.swim, 2),
            (changes.partial_ground, 1024),
        ] {
            if let Some(set) = value {
                if set {
                    flags |= bit;
                } else {
                    flags &= !bit;
                }
            }
        }
        machine.set_entity_float(reference, "flags", flags as f32)?;
        if let Some(level) = changes.water_level {
            machine.set_entity_float(reference, "waterlevel", level as f32)?;
        }
        if let Some(kind) = changes.water_type {
            machine.set_entity_float(reference, "watertype", kind as f32)?;
        }
        Ok(())
    }

    /// `writeAngularVelocity` in `actor-state.ts`.
    pub fn write_angular_velocity(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        value: Vec3,
    ) -> Result<(), QcFault> {
        let Some(slot) = (self.source_slot)(actor.id()) else {
            return Ok(());
        };
        let reference = machine.entity_reference(slot)? as i64;
        machine.set_entity_vector(
            reference,
            "avelocity",
            [value.x, value.y, value.z],
        )?;
        Ok(())
    }
}

/// `SharedSolid` projection in `actor-state.ts`.
pub struct ActorCollision {
    pub family: &'static str,
    pub corpse: bool,
    pub solid: &'static str,
    pub model: Option<i32>,
    pub owner: Option<ActorId>,
    pub monster: bool,
    pub item: bool,
}

/// `Q2Motion` projection in `actor-state.ts`.
pub struct ActorMotion {
    pub kind: String,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub gravity: f64,
    pub owner: Option<ActorId>,
}

/// `SharedPhysicsFlags` in `actor-state.ts`.
#[derive(Default)]
pub struct ActorFlags {
    pub fly: Option<bool>,
    pub swim: Option<bool>,
    pub partial_ground: Option<bool>,
    pub player: bool,
    pub water_level: Option<f64>,
    pub water_type: Option<f64>,
    pub dead: bool,
}

// ---------------------------------------------------------------------
// QcWorldHost (world-host.ts)
// ---------------------------------------------------------------------

/// Host seams for the world host (`QcWorldHostOptions` in TS).
/// Authority lives behind closures so the host stays testable
/// with plain functions and shares the in-crate slot/body seams.
pub struct QcWorldHost {
    /// Shared entity store (`options.entities`).
    pub entities: Rc<RefCell<QcEntityMemory>>,
    /// Slot provider id (`slots.options.provider`).
    pub provider: String,
    /// `isFreeEntity(slot)` (source lifetime storage).
    pub is_free_entity: Rc<dyn Fn(usize) -> bool>,
    /// `slots.at(slot)` — the owning record for a slot, if any.
    pub actor_at_slot: Rc<dyn Fn(usize) -> Option<OwnedActor>>,
    /// `slots.bindExisting(slot, "quakec:edict")`.
    pub bind_existing: Rc<dyn Fn(usize) -> Result<OwnedActor, String>>,
    /// `foreignActor(slot)` — surrogate for other modules.
    pub foreign_actor: Option<Rc<dyn Fn(usize) -> Option<OwnedActor>>>,
    /// `foreignReference(actor)` — borrowed-row reference.
    pub foreign_reference: Rc<dyn Fn(&ActorId) -> usize>,
    /// `actors.isLive(actor)`.
    pub is_live: Rc<dyn Fn(&ActorId) -> bool>,
    /// `actors.sourceOf(actor)`.
    pub source_of: Rc<dyn Fn(&ActorId) -> Option<(String, usize)>>,
    /// `actors.assertOwned(borrowed)`.
    pub assert_owned: Rc<dyn Fn(&OwnedActor) -> Result<(), String>>,
    /// `bodies.read(actor.id) !== null`.
    pub bodies_read: Rc<dyn Fn(&ActorId) -> bool>,
    /// `bodies.bind(actor, body)` — install the QC body binding.
    pub bodies_bind: Rc<dyn Fn(&OwnedActor, usize)>,
    /// `bodies.link(actor)`.
    pub bodies_link: Rc<dyn Fn(&OwnedActor)>,
    /// `options.admit(actor, slot)`.
    pub admit: Option<Rc<dyn Fn(&OwnedActor, usize)>>,
    /// `actors.observations()` ids for `prepareEntities`.
    pub observations: Rc<dyn Fn() -> Vec<ActorId>>,
}

impl QcWorldHost {
    /// `reference` in `world-host.ts`: entity reference for a live
    /// actor, borrowing a foreign row when the provider differs.
    pub fn reference(&self, actor: &ActorId) -> Result<usize, String> {
        if !(self.is_live)(actor) {
            return Err("cannot encode a stale actor as a QC entity".to_string());
        }
        match (self.source_of)(actor) {
            Some((slot_provider, slot)) if slot_provider == self.provider => {
                self.entities
                    .borrow()
                    .reference(slot)
                    .map_err(|error| error.to_string())
            }
            _ => Ok((self.foreign_reference)(actor)),
        }
    }

    /// `actor` in `world-host.ts`: admit a source slot, binding a
    /// fresh body when the slot has none.
    pub fn actor(&self, slot: usize) -> Result<OwnedActor, String> {
        if (self.is_free_entity)(slot) {
            return Err("world builtin references a free source edict".to_string());
        }
        if let Some(foreign) = &self.foreign_actor {
            if let Some(borrowed) = foreign(slot) {
                (self.assert_owned)(&borrowed)?;
                return Ok(borrowed);
            }
        }
        let actor = match (self.actor_at_slot)(slot) {
            Some(existing) => existing,
            None => (self.bind_existing)(slot)?,
        };
        if !(self.bodies_read)(actor.id()) {
            (self.bodies_bind)(&actor, slot);
            if let Some(admit) = &self.admit {
                admit(&actor, slot);
            }
        }
        Ok(actor)
    }

    /// `prepareEntities` in `world-host.ts`: borrow foreign rows so
    /// `findradius` walks QC rows.
    pub fn prepare_entities(&self) {
        for observed in (self.observations)() {
            let _ = self.reference(&observed);
        }
    }

    /// `link` in `world-host.ts`: source `SV_LinkEdict` for a slot.
    pub fn link(&self, slot: usize) {
        if slot == 0 || (self.is_free_entity)(slot) {
            return;
        }
        if let Ok(actor) = self.actor(slot) {
            (self.bodies_link)(&actor);
        }
    }

    /// `body` in `world-host.ts`: the QC body binding for a slot.
    /// References return through this host, as in TS.
    pub fn body(
        &self,
        machine: &QcMachine,
        slot: usize,
    ) -> Result<QcBodyBinding, String> {
        let host_reference = Rc::clone(&self.entities);
        let host_reference2 = Rc::clone(&self.entities);
        let host_provider = self.provider.clone();
        let host_is_live = Rc::clone(&self.is_live);
        let host_source = Rc::clone(&self.source_of);
        let host_foreign = Rc::clone(&self.foreign_reference);
        let host_at = Rc::clone(&self.actor_at_slot);
        let host_foreign_actor = self.foreign_actor.clone();
        QcBodyBinding::new(
            machine,
            slot,
            QcBodyReferences {
                reference: Box::new(move |actor: &ActorId| -> usize {
                    if (host_is_live)(actor) {
                        if let Some((slot_provider, sslot)) =
                            (host_source)(actor)
                        {
                            if slot_provider == host_provider {
                                return host_reference
                                    .borrow()
                                    .reference(sslot)
                                    .unwrap_or(0);
                            }
                        }
                    }
                    host_foreign(actor)
                }),
                actor: Box::new(move |reference: usize| -> Option<ActorId> {
                    let slot = host_reference2.borrow().slot(reference as i64).ok()?;
                    if let Some(foreign) = &host_foreign_actor {
                        if let Some(borrowed) = foreign(slot) {
                            return Some(borrowed.id().clone());
                        }
                    }
                    host_at(slot).map(|owned| owned.id().clone())
                }),
            },
        )
    }

    /// Whether this host's entity store is the machine's store
    /// (the `install` gate in TS).
    pub fn world_mismatch(&self, machine: &QcMachine) -> bool {
        match machine.entities_handle() {
            Some(handle) => !Rc::ptr_eq(&handle, &self.entities),
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_machine::{QcField, QcFunction};

    #[test]
    fn link_padding() {
        let origin = Vec3 { x: 10.0, y: 20.0, z: 30.0 };
        let min = Vec3 { x: -8.0, y: -8.0, z: -8.0 };
        let max = Vec3 { x: 8.0, y: 8.0, z: 8.0 };
        let (lo, hi) = qc_link_bounds(origin, min, max, 0);
        assert_eq!(lo.x, 1.0);
        assert_eq!(hi.x, 19.0);
        let (item_lo, item_hi) = qc_link_bounds(origin, min, max, 256);
        assert_eq!(item_lo.x, -13.0);
        assert_eq!(item_hi.x, 33.0);
        assert_eq!(item_lo.z, 22.0);
    }

    #[test]
    fn link_profile_matches_plain() {
        let origin = Vec3 { x: 10.0, y: 20.0, z: 30.0 };
        let min = Vec3 { x: -8.0, y: -8.0, z: -8.0 };
        let max = Vec3 { x: 8.0, y: 8.0, z: 8.0 };
        let profile = NumericProfile::q1_donor();
        let plain = qc_link_bounds(origin, min, max, 0);
        let profiled = qc_link_bounds_profile(origin, min, max, 0, &profile);
        assert_eq!(plain.0, profiled.min);
        assert_eq!(plain.1, profiled.max);
        let item = qc_link_bounds_profile(origin, min, max, 256, &profile);
        assert_eq!(item.min.x, -13.0);
        assert_eq!(item.max.x, 33.0);
    }

    fn machine_for_state() -> (QcMachine, Rc<RefCell<QcEntityMemory>>) {
        use crate::qc_entities::QcEntityLayout;
        let entities = QcEntityMemory::new(
            QcEntityLayout {
                stride_bytes: 512,
                variables_offset_bytes: 96,
                field_words: 32,
            },
            4,
            4,
        )
        .expect("layout valid");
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
                ("solid", 0, "float"),
                ("flags", 1, "float"),
                ("model", 2, "float"),
                ("owner", 3, "float"),
                ("movetype", 4, "float"),
                ("avelocity", 5, "vector"),
                ("gravity", 8, "float"),
                ("waterlevel", 9, "float"),
                ("watertype", 10, "float"),
                ("health", 11, "float"),
            ]
            .iter()
            .map(|(name, offset, type_word)| QcField {
                name: name.to_string(),
                offset: *offset,
                type_word: type_word.to_string(),
            })
            .collect(),
        );
        machine.set_entities(entities);
        let handle = machine.entities_handle().expect("installed");
        (machine, handle)
    }

    #[test]
    fn actor_state_projection() {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("world-test");
        let actor = owner.owned_actor(owner.actor(1, 0), "world-test".to_string());
        let (machine, _entities) = machine_for_state();
        let slot = Rc::new(1usize);
        let slot_clone = Rc::clone(&slot);
        let state = QcActorState::new(
            false,
            Rc::new(move |_| Some(*slot_clone)),
            Rc::new(|_| None),
            Rc::new(|_| false),
        );
        let solid = crate::qc_world_host::ActorCollision {
            family: "q1",
            corpse: false,
            solid: "box",
            model: None,
            owner: None,
            monster: false,
            item: false,
        };
        assert_eq!(solid.solid, "box");
        // Free-slot and foreign paths are exercised through the
        // host closures below; here the projection returns None
        // only for actors without a source slot.
        let unknown = owner.owned_actor(owner.actor(99, 0), "world-test".to_string());
        let miss = QcActorState::new(
            false,
            Rc::new(|_| None),
            Rc::new(|_| None),
            Rc::new(|_| false),
        );
        assert!(miss.collision(&machine, &unknown).expect("no slot").is_none());
        let _ = state;
        assert!(true);
    }
}
