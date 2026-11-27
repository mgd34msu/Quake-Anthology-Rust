// SPDX-License-Identifier: GPL-2.0-or-later
//! QC body binding (`createQcBodyBinding`). Port of
//! `src/compat/qc/actor-state.ts` (`createQcBodyBinding`).
//!
//! Projects one QC entity row as a [`BodyStateBinding`]: origin, angles,
//! velocity, mins/maxs vectors plus the flags/groundentity pair. The
//! airborne rule clears `FL_ONGROUND` without erasing the previous
//! ground word.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{bounds as mk_bounds, vec3};
use quake_world::body::{BodyState, BodyStateBinding, LinkedBody};

use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::QcMachine;

type Result<T> = std::result::Result<T, String>;

/// Actor <-> entity reference mapping (`references` in TS).
pub struct QcBodyReferences {
    pub reference: Box<dyn Fn(&ActorId) -> usize>,
    pub actor: Box<dyn Fn(usize) -> Option<ActorId>>,
}

/// One entity row projected as a [`BodyStateBinding`].
pub struct QcBodyBinding {
    entities: Rc<RefCell<QcEntityMemory>>,
    slot: usize,
    origin: usize,
    angles: usize,
    velocity: usize,
    mins: usize,
    maxs: usize,
    flags: usize,
    ground_entity: usize,
    absmin: Option<usize>,
    absmax: Option<usize>,
    references: Rc<QcBodyReferences>,
}

impl QcBodyBinding {
    /// `createQcBodyBinding`: resolves fields at construction; absmin/
    /// absmax resolve lazily on `linked` (TS behavior).
    pub fn new(machine: &QcMachine, slot: usize, references: QcBodyReferences) -> Result<Self> {
        fn field(machine: &QcMachine, name: &str) -> Result<usize> {
            machine
                .field_offset(name)
                .map_err(|_fault| format!("Missing QC body field {name}"))
        }
        let entities = machine
            .entities_handle()
            .ok_or_else(|| "missing entity store".to_string())?;
        Ok(Self {
            entities,
            slot,
            origin: field(machine, "origin")?,
            angles: field(machine, "angles")?,
            velocity: field(machine, "velocity")?,
            mins: field(machine, "mins")?,
            maxs: field(machine, "maxs")?,
            flags: field(machine, "flags")?,
            ground_entity: field(machine, "groundentity")?,
            absmin: machine.field_offset("absmin").ok(),
            absmax: machine.field_offset("absmax").ok(),
            references: Rc::new(references),
        })
    }
}

impl BodyStateBinding for QcBodyBinding {
    fn read(&self) -> BodyState {
        let (flags, ground_word, origin, angles, velocity, min, max) = {
            let mut store = self.entities.borrow_mut();
            let fields = store
                .at(self.slot)
                .expect("body slot is below the high-water mark");
            (
                fields.float(self.flags).expect("flags word"),
                fields.int(self.ground_entity).expect("ground word"),
                fields.vector(self.origin).expect("origin word"),
                fields.vector(self.angles).expect("angles word"),
                fields.vector(self.velocity).expect("velocity word"),
                fields.vector(self.mins).expect("mins word"),
                fields.vector(self.maxs).expect("maxs word"),
            )
        };
        BodyState {
            origin: vec3(origin[0], origin[1], origin[2]),
            angles: vec3(angles[0], angles[1], angles[2]),
            velocity: vec3(velocity[0], velocity[1], velocity[2]),
            bounds: mk_bounds(vec3(min[0], min[1], min[2]), vec3(max[0], max[1], max[2])),
            ground: if (flags.trunc() as i64 & 512) == 0 {
                None
            } else {
                (self.references.actor)(ground_word as usize)
            },
        }
    }

    fn write(&mut self, state: BodyState) -> Result<()> {
        let mut store = self.entities.borrow_mut();
        let mut fields = store
            .at(self.slot)
            .expect("body slot is below the high-water mark");
        fields.set_vector(
            self.origin,
            [state.origin.x, state.origin.y, state.origin.z],
        )?;
        fields.set_vector(
            self.angles,
            [state.angles.x, state.angles.y, state.angles.z],
        )?;
        fields.set_vector(
            self.velocity,
            [state.velocity.x, state.velocity.y, state.velocity.z],
        )?;
        fields.set_vector(
            self.mins,
            [state.bounds.min.x, state.bounds.min.y, state.bounds.min.z],
        )?;
        fields.set_vector(
            self.maxs,
            [state.bounds.max.x, state.bounds.max.y, state.bounds.max.z],
        )?;
        let trunc = fields.float(self.flags).expect("flags word").trunc() as i64;
        fields.set_float(
            self.flags,
            match state.ground {
                None => (trunc & !512) as f32,
                Some(_) => (trunc | 512) as f32,
            },
        )?;
        if let Some(ground) = state.ground {
            let reference = (self.references.reference)(&ground);
            fields.set_int(self.ground_entity, reference as i32)?;
        }
        Ok(())
    }

    fn linked(&mut self, body: &LinkedBody) -> Result<()> {
        let absmin = self
            .absmin
            .ok_or_else(|| "Missing QC body field absmin".to_string())?;
        let absmax = self
            .absmax
            .ok_or_else(|| "Missing QC body field absmax".to_string())?;
        let mut store = self.entities.borrow_mut();
        let mut fields = store
            .at(self.slot)
            .expect("body slot is below the high-water mark");
        fields.set_vector(
            absmin,
            [
                body.absolute_bounds.min.x,
                body.absolute_bounds.min.y,
                body.absolute_bounds.min.z,
            ],
        )?;
        fields.set_vector(
            absmax,
            [
                body.absolute_bounds.max.x,
                body.absolute_bounds.max.y,
                body.absolute_bounds.max.z,
            ],
        )?;
        Ok(())
    }
}
