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

#[cfg(test)]
#[path = "qc_body_binding_goldens.rs"]
mod qc_body_binding_goldens;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_body_binding::qc_body_binding_goldens::{BodyCase, BODY_CASES};
    use crate::qc_machine::{QcField, QcFunction};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;
    use quake_world::body::{BodyState, BodyStateBinding, LinkedBody};
    use std::collections::HashSet;

    const STRIDE: u64 = 1024;
    const FIELDWORDS: u64 = 40;

    #[derive(Clone, Debug)]
    struct RowSpec {
        origin: [f32; 3],
        angles: [f32; 3],
        velocity: [f32; 3],
        mins: [f32; 3],
        maxs: [f32; 3],
        flags: f32,
        groundentity: u32,
    }

    fn fields(missing: Option<&str>) -> Vec<QcField> {
        let names = [
            ("origin", 0),
            ("angles", 3),
            ("velocity", 6),
            ("mins", 9),
            ("maxs", 12),
            ("flags", 15),
            ("groundentity", 16),
            ("absmin", 17),
            ("absmax", 20),
        ];
        names
            .iter()
            .filter(|(name, _)| Some(*name) != missing)
            .map(|(name, offset)| {
                let type_word = if [
                    "origin", "angles", "velocity", "mins", "maxs", "absmin", "absmax",
                ]
                .contains(name)
                {
                    "vector"
                } else {
                    "float"
                };
                QcField {
                    name: name.to_string(),
                    offset: *offset,
                    type_word: type_word.to_string(),
                }
            })
            .collect()
    }

    struct Setup {
        machine: QcMachine,
        entities: Rc<RefCell<QcEntityMemory>>,
        actors: Vec<ActorId>,
    }

    fn setup(missing: Option<&str>) -> Setup {
        let entities_value = QcEntityMemory::new(
            crate::qc_entities::QcEntityLayout {
                stride_bytes: STRIDE,
                variables_offset_bytes: 96,
                field_words: FIELDWORDS,
            },
            8,
            4,
        )
        .expect("layout valid");
        let mut machine = QcMachine::new(vec![0u32; 128], vec![dummy()], vec![]);
        machine.set_fields(fields(missing));
        machine.set_entities(entities_value);
        let entities = machine.entities_handle().expect("installed");
        let owner = create_identity_owner("qcbody-test");
        let actors: Vec<ActorId> = (0..4).map(|index| owner.actor(index, 0)).collect();
        Setup {
            machine,
            entities,
            actors,
        }
    }

    fn dummy() -> QcFunction {
        QcFunction {
            index: 0,
            name: "builtins0".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: None,
        }
    }

    fn references(setup: &Setup) -> QcBodyReferences {
        let entities = Rc::clone(&setup.entities);
        let actors = setup.actors.clone();
        let reference_actors = actors.clone();
        QcBodyReferences {
            reference: Box::new(move |actor| {
                reference_actors
                    .iter()
                    .position(|id| id == actor)
                    .expect("actor known") as usize
                    * STRIDE as usize
            }),
            actor: Box::new(move |reference| {
                let slot = entities
                    .borrow()
                    .slot(reference as i64)
                    .expect("slot valid");
                actors.get(slot).cloned()
            }),
        }
    }

    fn fill_row(setup: &Setup, row: &RowSpec) {
        let mut store = setup.entities.borrow_mut();
        let mut words = store.at(2).expect("slot valid");
        words.set_vector(0, row.origin).expect("origin");
        words.set_vector(3, row.angles).expect("angles");
        words.set_vector(6, row.velocity).expect("velocity");
        words.set_vector(9, row.mins).expect("mins");
        words.set_vector(12, row.maxs).expect("maxs");
        words.set_float(15, row.flags).expect("flags");
        words
            .set_int(16, row.groundentity as i32)
            .expect("groundentity");
    }

    fn vec_bits(vector: [f32; 3]) -> String {
        format!(
            "{{\"x\":{:#010x}, \"y\":{:#010x}, \"z\":{:#010x}}}",
            vector[0].to_bits(),
            vector[1].to_bits(),
            vector[2].to_bits()
        )
    }

    fn row_bits(setup: &Setup) -> Vec<(String, String)> {
        let mut obs = Vec::new();
        let mut store = setup.entities.borrow_mut();
        let words = store.at(2).expect("slot valid");
        for (name, offset) in [
            ("origin", 0),
            ("angles", 3),
            ("velocity", 6),
            ("mins", 9),
            ("maxs", 12),
            ("absmin", 17),
            ("absmax", 20),
        ] {
            let value = words.vector(offset).expect("row word");
            obs.push((format!("row.{name}"), vec_bits(value)));
        }
        obs.push((
            "row.flags".to_string(),
            format!("{:#010x}", words.float(15).expect("flags").to_bits()),
        ));
        obs.push((
            "row.groundentity".to_string(),
            format!("{:#010x}", (words.int(16).expect("ground") as u32)),
        ));
        obs
    }

    fn state_bits(state: &BodyState) -> Vec<(String, String)> {
        let mut obs = Vec::new();
        obs.push((
            "state.origin".to_string(),
            vec_bits([state.origin.x, state.origin.y, state.origin.z]),
        ));
        obs.push((
            "state.angles".to_string(),
            vec_bits([state.angles.x, state.angles.y, state.angles.z]),
        ));
        obs.push((
            "state.velocity".to_string(),
            vec_bits([state.velocity.x, state.velocity.y, state.velocity.z]),
        ));
        obs.push((
            "state.min".to_string(),
            vec_bits([state.bounds.min.x, state.bounds.min.y, state.bounds.min.z]),
        ));
        obs.push((
            "state.max".to_string(),
            vec_bits([state.bounds.max.x, state.bounds.max.y, state.bounds.max.z]),
        ));
        obs.push((
            "state.ground".to_string(),
            match &state.ground {
                None => "null".to_string(),
                Some(actor) => format!(
                    "{{\"slot\":{}, \"generation\":{}}}",
                    actor.slot(),
                    actor.generation()
                ),
            },
        ));
        obs
    }

    fn state_of(state: BodyState) -> Vec<(String, String)> {
        state_bits(&state)
    }

    fn run_case(case: &BodyCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "read-airborne" => {
                let setup = setup(None);
                fill_row(
                    &setup,
                    &RowSpec {
                        origin: [12.5, -1.5, 44.0],
                        angles: [90.0, 180.0, 270.0],
                        velocity: [100.0, 200.0, 300.0],
                        mins: [-16.0, -16.0, -16.0],
                        maxs: [16.0, 16.0, 16.0],
                        flags: 123.5,
                        groundentity: 0x4500_0000,
                    },
                );
                let binding =
                    QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                obs.extend(state_bits(&binding.read()));
                obs.extend(row_bits(&setup));
            }
            "read-grounded" => {
                let setup = setup(None);
                fill_row(
                    &setup,
                    &RowSpec {
                        origin: [7.0, 8.0, 9.0],
                        angles: [0.0, 0.0, 0.0],
                        velocity: [0.0, 0.0, 0.0],
                        mins: [0.0, 0.0, 0.0],
                        maxs: [0.0, 0.0, 0.0],
                        flags: 579.9,
                        groundentity: 1024,
                    },
                );
                let binding =
                    QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                obs.extend(state_bits(&binding.read()));
                obs.extend(row_bits(&setup));
            }
            "write-airborne" => {
                let setup = setup(None);
                fill_row(
                    &setup,
                    &RowSpec {
                        origin: [0.0, 0.0, 0.0],
                        angles: [0.0, 0.0, 0.0],
                        velocity: [0.0, 0.0, 0.0],
                        mins: [0.0, 0.0, 0.0],
                        maxs: [0.0, 0.0, 0.0],
                        flags: 779.0,
                        groundentity: 3072.0f32.to_bits(),
                    },
                );
                let mut binding =
                    QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                binding
                    .write(BodyState {
                        origin: vec3(1.0, 2.0, 3.0),
                        angles: vec3(4.0, 5.0, 6.0),
                        velocity: vec3(7.0, 8.0, 9.0),
                        bounds: quake_contracts::math::bounds(
                            vec3(-1.0, -2.0, -3.0),
                            vec3(1.0, 2.0, 3.0),
                        ),
                        ground: None,
                    })
                    .expect("write");
                obs.extend(state_bits(&binding.read()));
                obs.extend(row_bits(&setup));
            }
            "write-grounded" => {
                let setup = setup(None);
                fill_row(
                    &setup,
                    &RowSpec {
                        origin: [0.0, 0.0, 0.0],
                        angles: [0.0, 0.0, 0.0],
                        velocity: [0.0, 0.0, 0.0],
                        mins: [0.0, 0.0, 0.0],
                        maxs: [0.0, 0.0, 0.0],
                        flags: 123.0,
                        groundentity: 0,
                    },
                );
                let mut binding =
                    QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                let ground = setup.actors[1].clone();
                binding
                    .write(BodyState {
                        origin: vec3(10.0, 20.0, 30.0),
                        angles: vec3(0.0, 0.0, 0.0),
                        velocity: vec3(-5.0, 0.0, 5.0),
                        bounds: quake_contracts::math::bounds(
                            vec3(-16.0, -16.0, -16.0),
                            vec3(16.0, 16.0, 16.0),
                        ),
                        ground: Some(ground),
                    })
                    .expect("write");
                obs.extend(state_bits(&binding.read()));
                obs.extend(row_bits(&setup));
            }
            "linked" => {
                let setup = setup(None);
                let mut binding =
                    QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                let state = binding.read();
                binding
                    .linked(&LinkedBody {
                        actor: setup.actors[2].clone(),
                        state,
                        absolute_bounds: quake_contracts::math::bounds(
                            vec3(-1.0, -2.0, -3.0),
                            vec3(1.0, 2.0, 3.0),
                        ),
                        link_count: 1,
                    })
                    .expect("linked");
                obs.extend(row_bits(&setup));
            }
            "round-trip" => {
                let setup = setup(None);
                let mut binding =
                    QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                let mut state = binding.read();
                state.velocity = vec3(9.0, 9.0, 9.0);
                binding.write(state).expect("write");
                obs.extend(state_bits(&binding.read()));
                obs.extend(row_bits(&setup));
            }
            name if name.starts_with("missing-") => {
                let missing = name.strip_prefix("missing-").expect("prefix");
                if missing == "absmin" || missing == "absmax" {
                    let setup = setup(Some(missing));
                    let mut binding =
                        QcBodyBinding::new(&setup.machine, 2, references(&setup)).expect("binding");
                    let state = binding.read();
                    let error = binding
                        .linked(&LinkedBody {
                            actor: setup.actors[2].clone(),
                            state,
                            absolute_bounds: quake_contracts::math::bounds(
                                vec3(0.0, 0.0, 0.0),
                                vec3(0.0, 0.0, 0.0),
                            ),
                            link_count: 1,
                        })
                        .err()
                        .expect("expect error");
                    obs.push(("error".to_string(), error));
                } else {
                    let setup = setup(Some(missing));
                    let error = QcBodyBinding::new(&setup.machine, 2, references(&setup))
                        .err()
                        .expect("expect error");
                    obs.push(("error".to_string(), error));
                }
            }
            other => panic!("unknown body case {other}"),
        }
        obs.sort();
        obs
    }

    #[test]
    fn body_binding_matches_oracle() {
        for case in BODY_CASES {
            let actual = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(actual, expected, "body case {}", case.name);
        }
    }
}
