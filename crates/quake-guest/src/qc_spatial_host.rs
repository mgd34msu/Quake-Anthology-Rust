// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC spatial host.
//! Port of `src/compat/qc/spatial-host.ts`
//! (`createQcSpatialBindings`, `QcSpatialWorld`): the WinQuake
//! `pr_cmds.c` spatial builtins — `setorigin`, `setsize`, `setmodel`,
//! `pointcontents`, `traceline`, `findradius`, `droptofloor`. Identical
//! source builtins address either owned edicts or projected shared
//! actors through the world seam; the scene/model/actor host is the
//! caller, as in TS.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::numeric::NumericProfile;
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, Q1MoveKind, QueryTarget, SceneQueries, TracePolicy,
    TraceQuery, TraceResult, TraceShape,
};

use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{QcFault, QcMachine};
use crate::qc_program::QcProgram;

/// Spatial builtin names installed by `create_qc_spatial_bindings`.
pub const SPATIAL_BUILTINS: &[&str] = &[
    "setorigin",
    "setsize",
    "setmodel",
    "pointcontents",
    "traceline",
    "findradius",
    "droptofloor",
];

/// A precached model (`options.model` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct QcModelInfo {
    pub index: f32,
    pub bounds: Bounds,
}

/// The host world one QC machine belongs to (`QcSpatialWorld` in TS).
/// The scene/model/actor/engine host is the adapter's, as in TS.
pub struct QcSpatialWorld<'a> {
    pub program: &'a QcProgram,
    pub entities: Rc<RefCell<QcEntityMemory>>,
    pub scene: &'a dyn SceneQueries,
    pub numeric: NumericProfile,
    pub model: &'a dyn Fn(&str) -> Option<QcModelInfo>,
    /// Owned actor for an edict slot.
    pub actor: &'a dyn Fn(usize) -> Option<ActorId>,
    /// Source-slot reference for a projected actor, 0 for the world.
    pub reference: &'a dyn Fn(&ActorId) -> Option<usize>,
    pub is_free_entity: &'a dyn Fn(usize) -> bool,
    pub prepare_entities: Option<&'a dyn Fn()>,
    /// `SV_LinkEdict` for the edict at a slot.
    pub link: &'a dyn Fn(usize),
}

impl<'a> QcSpatialWorld<'a> {
    /// The `install` gate in `spatial-host.ts`: this machine must own
    /// the same entity store and program as the world.
    pub fn world_mismatch(&self, machine: &QcMachine) -> bool {
        match machine.entities_handle() {
            Some(handle) => !Rc::ptr_eq(&handle, &self.entities),
            None => true,
        }
    }
}

/// One installed spatial builtin handler.
pub type QcSpatialHandler<'a> = Box<dyn Fn(&mut QcMachine) -> Result<(), QcFault> + 'a>;

fn gate<'a>(
    name: &'static str,
    world: &QcSpatialWorld<'a>,
    builtin: QcSpatialHandler<'a>,
) -> (String, QcSpatialHandler<'a>) {
    let mismatch = {
        let entities = Rc::clone(&world.entities);
        move |machine: &QcMachine| match machine.entities_handle() {
            Some(handle) => !Rc::ptr_eq(&handle, &entities),
            None => true,
        }
    };
    (
        name.to_string(),
        Box::new(move |machine: &mut QcMachine| {
            if mismatch(machine) {
                return Err(machine.fail("world builtin belongs to another QC machine"));
            }
            builtin(machine)
        }),
    )
}

/// `createQcSpatialBindings` in `spatial-host.ts`: the seven spatial
/// builtins, each gated to this machine's world.
pub fn create_qc_spatial_bindings<'a>(
    world: &QcSpatialWorld<'a>,
) -> Vec<(String, QcSpatialHandler<'a>)> {
    let program_kind = world.program.api.kind;
    let numeric = world.numeric.clone();
    let scene = world.scene;
    let model = world.model;
    let actor = world.actor;
    let reference = world.reference;
    let is_free_entity = world.is_free_entity;
    let prepare_entities = world.prepare_entities;
    let link = world.link;

    let mut bindings: Vec<(String, QcSpatialHandler<'_>)> = Vec::new();

    bindings.push(gate(
        "setorigin",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            let slot = machine.entity_slot(machine.arg_int(0)? as i64)?;
            machine.set_entity_vector(
                machine.arg_int(0)? as i64,
                "origin",
                machine.arg_vector(1)?,
            )?;
            link(slot);
            Ok(())
        }),
    ));

    let size_numeric = numeric.clone();
    bindings.push(gate(
        "setsize",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            let slot = machine.entity_slot(machine.arg_int(0)? as i64)?;
            let min = machine.arg_vector(1)?;
            let max = machine.arg_vector(2)?;
            set_size(
                machine,
                slot,
                Bounds {
                    min: to_vec(min),
                    max: to_vec(max),
                },
                &size_numeric,
            )?;
            Ok(())
        }),
    ));

    let model_numeric = numeric.clone();
    bindings.push(gate(
        "setmodel",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            let name = machine.arg_string(1)?;
            let Some(model) = model(&name) else {
                return Err(machine.fail(&format!("no precache: {name}")));
            };
            let slot = machine.entity_slot(machine.arg_int(0)? as i64)?;
            machine.set_entity_int(machine.arg_int(0)? as i64, "model", machine.arg_int(1)?)?;
            machine.set_entity_float(machine.arg_int(0)? as i64, "modelindex", model.index)?;
            // QuakeWorld sizes only inline models; any other model leaves
            // the box to a later setsize.
            if program_kind != "q1-quakeworld" || name.starts_with('*') {
                set_size(machine, slot, model.bounds, &model_numeric)?;
            }
            Ok(())
        }),
    ));

    bindings.push(gate(
        "pointcontents",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            let result = scene.point_contents(&PointContentsQuery {
                point: to_vec(machine.arg_vector(0)?),
                target: QueryTarget::World,
                policy: TracePolicy::Q1 {
                    movement: Q1MoveKind::Normal,
                    hull: None,
                    derived: false,
                },
                pass_actor: None,
            });
            let PointContentsResult::Q1 { contents } = result else {
                return Err(machine.fail("QC pointcontents requires Q1 source contents"));
            };
            machine.return_float(contents as f32);
            Ok(())
        }),
    ));

    bindings.push(gate(
        "traceline",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            let mode = machine.arg_float(2)?.trunc() as i32;
            let pass = machine.arg_int(3)?;
            let pass_actor = if pass == 0 {
                None
            } else {
                actor(machine.entity_slot(pass as i64)?)
            };
            let trace = scene.trace(&TraceQuery {
                start: to_vec(machine.arg_vector(0)?),
                end: to_vec(machine.arg_vector(1)?),
                shape: TraceShape::Point,
                target: QueryTarget::World,
                policy: TracePolicy::Q1 {
                    movement: match mode {
                        1 => Q1MoveKind::NoMonsters,
                        2 => Q1MoveKind::Missile,
                        _ => Q1MoveKind::Normal,
                    },
                    hull: None,
                    derived: false,
                },
                pass_actor,
            });
            write_trace(machine, &trace, reference)
        }),
    ));

    let find_numeric = numeric.clone();
    bindings.push(gate(
        "findradius",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            if let Some(prepare) = prepare_entities {
                prepare();
            }
            let center = machine.arg_vector(0)?;
            let radius = machine.arg_float(1)?;
            let count = machine.entity_count();
            let mut chain = 0i32;
            for slot in 1..count {
                if is_free_entity(slot) {
                    continue;
                }
                let reference = machine.entity_reference(slot)? as i64;
                if machine.entity_float(reference, "solid")? == 0.0 {
                    continue;
                }
                let origin = machine.entity_vector(reference, "origin")?;
                let min = machine.entity_vector(reference, "mins")?;
                let max = machine.entity_vector(reference, "maxs")?;
                let distance = |center: f32, origin: f32, min: f32, max: f32| {
                    subtract(
                        &find_numeric,
                        center as f64,
                        add(
                            &find_numeric,
                            origin as f64,
                            multiply(
                                &find_numeric,
                                add(&find_numeric, min as f64, max as f64),
                                0.5,
                            ),
                        ),
                    )
                };
                let x = distance(center[0], origin[0], min[0], max[0]);
                let y = distance(center[1], origin[1], min[1], max[1]);
                let z = distance(center[2], origin[2], min[2], max[2]);
                if square_root(
                    &find_numeric,
                    add(
                        &find_numeric,
                        add(
                            &find_numeric,
                            multiply(&find_numeric, x, x),
                            multiply(&find_numeric, y, y),
                        ),
                        multiply(&find_numeric, z, z),
                    ),
                ) > radius as f64
                {
                    continue;
                }
                machine.set_entity_int(reference, "chain", chain)?;
                chain = reference as i32;
            }
            machine.return_int(chain);
            Ok(())
        }),
    ));

    let drop_numeric = numeric.clone();
    bindings.push(gate(
        "droptofloor",
        world,
        Box::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            let self_reference = machine.self_reference()?;
            let slot = machine.entity_slot(self_reference)?;
            let origin = machine.entity_vector(self_reference, "origin")?;
            let trace = scene.trace(&TraceQuery {
                start: to_vec(origin),
                end: Vec3 {
                    x: to_vec(origin).x,
                    y: to_vec(origin).y,
                    z: subtract(&drop_numeric, origin[2] as f64, 256.0) as f32,
                },
                shape: TraceShape::Box {
                    bounds: Bounds {
                        min: to_vec(machine.entity_vector(self_reference, "mins")?),
                        max: to_vec(machine.entity_vector(self_reference, "maxs")?),
                    },
                },
                target: QueryTarget::World,
                policy: TracePolicy::Q1 {
                    movement: Q1MoveKind::Normal,
                    hull: None,
                    derived: false,
                },
                pass_actor: actor(slot),
            });
            let fields = trace.fields();
            if fields.fraction == 1.0 || fields.all_solid {
                machine.return_float(0.0);
                return Ok(());
            }
            machine.set_entity_vector(self_reference, "origin", to_array(fields.end))?;
            link(slot);
            let flags = machine.entity_float(self_reference, "flags")?.trunc() as i32;
            machine.set_entity_float(self_reference, "flags", (flags | 512) as f32)?;
            machine.set_entity_int(
                self_reference,
                "groundentity",
                trace_hit_reference(fields, reference),
            )?;
            machine.return_float(1.0);
            Ok(())
        }),
    ));

    bindings
}

fn to_vec(vector: [f32; 3]) -> Vec3 {
    Vec3 {
        x: vector[0],
        y: vector[1],
        z: vector[2],
    }
}

fn to_array(vector: Vec3) -> [f32; 3] {
    [vector.x, vector.y, vector.z]
}

fn trace_hit_reference(
    fields: &quake_contracts::scene_trace::TraceFields,
    reference: &dyn Fn(&ActorId) -> Option<usize>,
) -> i32 {
    match &fields.hit {
        quake_contracts::scene_trace::TraceHit::Actor { actor } => {
            reference(actor).unwrap_or(0) as i32
        }
        _ => 0,
    }
}

/// `setSize` in `spatial-host.ts`.
pub fn set_size(
    machine: &mut QcMachine,
    slot: usize,
    bounds: Bounds,
    numeric: &NumericProfile,
) -> Result<(), QcFault> {
    // The rerelease engine accepts unordered bounds here, and retail
    // data (mg3) relies on it.
    let reference = machine.entity_reference(slot)? as i64;
    machine.set_entity_vector(reference, "mins", to_array(bounds.min))?;
    machine.set_entity_vector(reference, "maxs", to_array(bounds.max))?;
    machine.set_entity_vector(
        reference,
        "size",
        [
            subtract(numeric, bounds.max.x as f64, bounds.min.x as f64) as f32,
            subtract(numeric, bounds.max.y as f64, bounds.min.y as f64) as f32,
            subtract(numeric, bounds.max.z as f64, bounds.min.z as f64) as f32,
        ],
    )?;
    Ok(())
}

/// `writeTrace` in `spatial-host.ts`.
pub fn write_trace(
    machine: &mut QcMachine,
    trace: &TraceResult,
    reference: &dyn Fn(&ActorId) -> Option<usize>,
) -> Result<(), QcFault> {
    let TraceResult::Q1 {
        fields,
        in_open,
        in_water,
        source_plane,
        ..
    } = trace
    else {
        return Err(machine.fail("QC traceline requires Q1 source trace fields"));
    };
    let scalar = |machine: &mut QcMachine, name: &str, value: f32| -> Result<(), QcFault> {
        machine.set_float(machine.global_offset(name)?, value);
        Ok(())
    };
    scalar(
        machine,
        "trace_allsolid",
        if fields.all_solid { 1.0 } else { 0.0 },
    )?;
    scalar(
        machine,
        "trace_startsolid",
        if fields.start_solid { 1.0 } else { 0.0 },
    )?;
    scalar(machine, "trace_fraction", fields.fraction)?;
    scalar(machine, "trace_inwater", if *in_water { 1.0 } else { 0.0 })?;
    scalar(machine, "trace_inopen", if *in_open { 1.0 } else { 0.0 })?;
    scalar(machine, "trace_plane_dist", source_plane.distance)?;
    let endpos = machine.global_offset("trace_endpos")?;
    machine.set_float(endpos, fields.end.x);
    machine.set_float(endpos + 1, fields.end.y);
    machine.set_float(endpos + 2, fields.end.z);
    let normal = machine.global_offset("trace_plane_normal")?;
    machine.set_float(normal, source_plane.normal.x);
    machine.set_float(normal + 1, source_plane.normal.y);
    machine.set_float(normal + 2, source_plane.normal.z);
    machine.set_int(
        machine.global_offset("trace_ent")?,
        trace_hit_reference(fields, reference),
    );
    Ok(())
}

// ---------------------------------------------------------------------
// Numeric profile arithmetic (`NumericProfile` in `contracts/numeric.ts`).
// ---------------------------------------------------------------------

/// `multiply` of the TS profile: donor binary64 keeps f64 precision.
pub fn multiply(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) * (right as f32)) as f64
        }
        _ => left * right,
    }
}

/// `add` of the TS profile.
pub fn add(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) + (right as f32)) as f64
        }
        _ => left + right,
    }
}

/// `subtract` of the TS profile.
pub fn subtract(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) - (right as f32)) as f64
        }
        _ => left - right,
    }
}

/// `squareRoot` of the TS profile.
pub fn square_root(profile: &NumericProfile, value: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => (value as f32).sqrt() as f64,
        _ => value.sqrt(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_set_covers_spatial_source() {
        assert_eq!(SPATIAL_BUILTINS.len(), 7);
        assert!(SPATIAL_BUILTINS.contains(&"traceline"));
        assert!(SPATIAL_BUILTINS.contains(&"droptofloor"));
        assert!(SPATIAL_BUILTINS.contains(&"findradius"));
    }

    #[test]
    fn donor_numeric_arithmetic() {
        let profile = NumericProfile::q1_donor();
        assert_eq!(add(&profile, 1.5, 2.25), 3.75);
        assert_eq!(subtract(&profile, 5.0, 3.0), 2.0);
        assert_eq!(multiply(&profile, 3.0, 0.5), 1.5);
        assert_eq!(square_root(&profile, 25.0), 5.0);
    }

    #[test]
    fn binary32_numeric_rounds() {
        let profile = NumericProfile::q3_binary32();
        assert_eq!(
            multiply(&profile, 1.0 / 3.0, 1.0 / 3.0),
            ((1.0f32 / 3.0) * (1.0f32 / 3.0)) as f64
        );
    }
}
