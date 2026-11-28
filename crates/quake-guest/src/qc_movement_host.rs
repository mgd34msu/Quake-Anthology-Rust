// SPDX-License-Identifier: GPL-2.0-or-later
//! QC movement host.
//! Port of `createQcMovementBindings` and
//! `createQcTouchCallback` from
//! `src/compat/qc/movement-host.ts` (`Q1MonsterMovement` in
//! `src/movement/q1/monsters.ts`).
//!
//! The four movement builtins (`walkmove`, `movetogoal`,
//! `changeyaw`, `checkbottom`) drive the monster kernels through
//! the machine steps: state reads project QC words through the
//! world seam, traces go through the scene host, and writes flow
//! back to entity words before the source link.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::numeric::NumericProfile;
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, Q1MoveKind, QueryTarget, SceneQueries, TraceHit,
    TracePolicy, TraceQuery, TraceShape,
};
use quake_contracts::time::{FrameContext, FramePhase, SourceTime};
use quake_contracts::world::TouchContact;

use crate::qc_builtins::QcHostHandler;
use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{QcFault, QcMachine};
use crate::qc_pusher_host::{
    QcPhysicalServices, QcPusherHost, QuakeCPhysicsLegs, QuakeCPhysicsOutcome,
};
use crate::qc_world_host::{qc_link_bounds_profile, QcWorldHost};

/// Ground classification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ground {
    None,
    World,
    Actor,
}

/// Classify ground from flags and reference.
pub fn classify_ground(flags: i32, ground_reference: i32) -> Ground {
    if flags & 512 == 0 {
        Ground::None
    } else if ground_reference == 0 {
        Ground::World
    } else {
        Ground::Actor
    }
}

/// Source slot for a live actor (provider-matched).
pub fn source_slot(is_live: bool, slot: Option<u32>, provider_matches: bool) -> Option<u32> {
    if is_live && provider_matches {
        slot
    } else {
        None
    }
}

/// Movement field presence gate.
pub fn field_valid(defined: bool, name: &str) -> Result<(), String> {
    if defined {
        Ok(())
    } else {
        Err(format!("missing entity field {name}"))
    }
}

/// Movement builtin names installed by
/// `create_qc_movement_bindings`.
pub const MOVEMENT_BUILTINS: &[&str] = &["walkmove", "movetogoal", "changeyaw", "checkbottom"];

const Q1_FLAG_FLY: i32 = 1;
const Q1_FLAG_SWIM: i32 = 2;
const Q1_FLAG_ONGROUND: i32 = 512;
const Q1_FLAG_PARTIALGROUND: i32 = 1024;
const Q1_CONTENTS_EMPTY: i32 = -1;
const Q1_CONTENTS_SOLID: i32 = -2;
const Q1_STEP_HEIGHT: f64 = 18.0;

fn n_add(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) + (right as f32)) as f64
        }
        _ => left + right,
    }
}

fn n_subtract(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) - (right as f32)) as f64
        }
        _ => left - right,
    }
}

fn n_multiply(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) * (right as f32)) as f64
        }
        _ => left * right,
    }
}

fn n_divide(profile: &NumericProfile, left: f64, right: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            ((left as f32) / (right as f32)) as f64
        }
        _ => left / right,
    }
}

fn n_store(profile: &NumericProfile, value: f64) -> f64 {
    match &profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => (value as f32) as f64,
        _ => value,
    }
}

fn n_to_int32(profile: &NumericProfile, value: f64) -> i32 {
    match &profile.float_to_int {
        quake_contracts::numeric::FloatToIntProfile::CheckedCTruncation => value.trunc() as i32,
        _ => value as i32,
    }
}

fn vec_add(profile: &NumericProfile, a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: n_add(profile, a.x as f64, b.x as f64) as f32,
        y: n_add(profile, a.y as f64, b.y as f64) as f32,
        z: n_add(profile, a.z as f64, b.z as f64) as f32,
    }
}

/// Monster move state (`Q1MonsterMoveState` in `monsters.ts`).
pub struct MovementState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub bounds: Bounds,
    pub absolute_bounds: Bounds,
    pub flags: i32,
    pub ground: TraceHit,
    pub ideal_yaw: f32,
    pub yaw_speed: f32,
    pub enemy: Option<ActorId>,
}

/// Chase target (`readTarget` in `movement-host.ts`).
pub struct MovementTarget {
    pub origin: Vec3,
    pub absolute_bounds: Bounds,
}

/// World seam for movement (`QcMovementWorld` in TS).
pub struct QcMovementWorld {
    /// Shared entity store (the machine gate).
    pub entities: Rc<RefCell<QcEntityMemory>>,
    /// `world.actor(slot)` — admit a source slot.
    pub actor: Rc<dyn Fn(usize) -> Result<OwnedActor, String>>,
    /// `world.reference(actor)` — entity reference.
    pub reference: Rc<dyn Fn(&ActorId) -> Result<usize, String>>,
    /// `world.link(slot)`.
    pub link: Rc<dyn Fn(usize)>,
    /// `isFreeEntity(slot)` (optional in TS).
    pub is_free_entity: Rc<dyn Fn(usize) -> bool>,
    /// `bodies.read(actor)` body origin/bounds projection.
    pub bodies_read: Rc<dyn Fn(&ActorId) -> Option<(Vec3, Bounds)>>,
    /// `bodies.linked(actor)` absolute bounds, if linked.
    pub linked_bounds: Rc<dyn Fn(&ActorId) -> Option<Bounds>>,
    /// Source slot for a live actor (`sourceSlot` in TS).
    pub source_slot: Rc<dyn Fn(&ActorId) -> Option<usize>>,
    /// Donor numeric profile.
    pub numeric: NumericProfile,
}

/// Service seam for movement (`services` in `createQcMovementBindings`).
pub struct QcMovementServices {
    /// Scene host (`trace`/`pointContents`).
    pub scene: Rc<dyn SceneQueries>,
    /// `random.nextInteger` — interior-mutable draw.
    pub random: Rc<RefCell<Box<dyn FnMut() -> i32>>>,
    /// `touchTriggers(actor)`.
    pub touch_triggers: Rc<dyn Fn(&OwnedActor)>,
    /// Entity-reference → actor (`actorReference` in TS); when
    /// absent the host falls back to `world.actor(slot)`.
    pub actor_reference: Option<Rc<dyn Fn(usize) -> Option<ActorId>>>,
}

/// Movement host: owns the world/services seam and drives the
/// monster kernels through the machine steps.
pub struct QcMovementHost {
    /// World seam (entities + actor/reference/link).
    pub world: Rc<QcMovementWorld>,
    /// Service seam (scene/random/triggers).
    pub services: Rc<QcMovementServices>,
}

impl QcMovementHost {
    pub fn new(world: QcMovementWorld, services: QcMovementServices) -> Self {
        Self {
            world: Rc::new(world),
            services: Rc::new(services),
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
        (self.world.source_slot)(actor)
    }

    fn referenced(&self, machine: &QcMachine, reference: usize) -> Option<ActorId> {
        if reference == 0 {
            return None;
        }
        if let Some(lookup) = &self.services.actor_reference {
            return lookup(reference);
        }
        let slot = machine.entity_slot(reference as i64).ok()?;
        (self.world.actor)(slot)
            .ok()
            .map(|owned| owned.id().clone())
    }

    /// `read` in `movement-host.ts`.
    pub fn read_state(
        &self,
        machine: &QcMachine,
        actor: &ActorId,
    ) -> Result<Option<MovementState>, QcFault> {
        let Some(slot) = self.slot_of(actor) else {
            return Ok(None);
        };
        let Some((origin, bounds)) = (self.world.bodies_read)(actor) else {
            return Ok(None);
        };
        let reference = machine.entity_reference(slot)? as i64;
        let flags = machine.entity_float(reference, "flags")? as i32;
        let ground_word = machine.entity_int(reference, "groundentity")?;
        let ground_actor = if ground_word == 0 {
            None
        } else {
            self.referenced(machine, ground_word as usize)
        };
        let ground = if (flags & Q1_FLAG_ONGROUND) == 0 {
            TraceHit::None
        } else if ground_word == 0 {
            TraceHit::World { model: 0 }
        } else {
            match ground_actor {
                Some(id) => TraceHit::Actor { actor: id },
                None => TraceHit::None,
            }
        };
        let enemy_word = machine.entity_int(reference, "enemy")?;
        let enemy = if enemy_word == 0 {
            None
        } else {
            self.referenced(machine, enemy_word as usize)
        };
        let angles = machine.entity_vector(reference, "angles")?;
        let absolute_bounds = (self.world.linked_bounds)(actor).unwrap_or_else(|| {
            qc_link_bounds_profile(origin, bounds.min, bounds.max, flags, &self.world.numeric)
        });
        Ok(Some(MovementState {
            origin,
            angles: Vec3 {
                x: angles[0],
                y: angles[1],
                z: angles[2],
            },
            bounds,
            absolute_bounds,
            flags,
            ground,
            ideal_yaw: machine.entity_float(reference, "ideal_yaw")?,
            yaw_speed: machine.entity_float(reference, "yaw_speed")?,
            enemy,
        }))
    }

    /// `readTarget` in `movement-host.ts`.
    pub fn read_target(
        &self,
        machine: &QcMachine,
        actor: &ActorId,
    ) -> Result<Option<MovementTarget>, QcFault> {
        let Some((origin, _bounds)) = (self.world.bodies_read)(actor) else {
            return Ok(None);
        };
        if let Some(slot) = self.slot_of(actor) {
            let reference = machine.entity_reference(slot)? as i64;
            let min = machine.entity_vector(reference, "absmin")?;
            let max = machine.entity_vector(reference, "absmax")?;
            return Ok(Some(MovementTarget {
                origin,
                absolute_bounds: Bounds {
                    min: Vec3 {
                        x: min[0],
                        y: min[1],
                        z: min[2],
                    },
                    max: Vec3 {
                        x: max[0],
                        y: max[1],
                        z: max[2],
                    },
                },
            }));
        }
        let Some(linked) = (self.world.linked_bounds)(actor) else {
            return Ok(None);
        };
        Ok(Some(MovementTarget {
            origin,
            absolute_bounds: linked,
        }))
    }

    /// `write` in `movement-host.ts`.
    pub fn write_state(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        state: &MovementState,
        flags_override: Option<i32>,
    ) -> Result<(), QcFault> {
        let Some(slot) = self.slot_of(actor.id()) else {
            return Ok(());
        };
        if (self.world.bodies_read)(actor.id()).is_none() {
            return Ok(());
        }
        let reference = machine.entity_reference(slot)? as i64;
        machine.set_entity_vector(
            reference,
            "origin",
            [state.origin.x, state.origin.y, state.origin.z],
        )?;
        machine.set_entity_vector(
            reference,
            "angles",
            [state.angles.x, state.angles.y, state.angles.z],
        )?;
        match &state.ground {
            TraceHit::Actor { actor: ground } => {
                let encoded =
                    (self.world.reference)(ground).map_err(|error| machine.fail(&error))?;
                machine.set_entity_int(reference, "groundentity", encoded as i32)?;
            }
            TraceHit::World { .. } => {
                machine.set_entity_int(reference, "groundentity", 0)?;
            }
            TraceHit::None => {}
        }
        machine.set_entity_float(
            reference,
            "flags",
            flags_override.unwrap_or(state.flags) as f32,
        )?;
        machine.set_entity_float(reference, "ideal_yaw", state.ideal_yaw)?;
        machine.set_entity_float(reference, "yaw_speed", state.yaw_speed)?;
        Ok(())
    }

    /// `link` in `movement-host.ts`.
    pub fn link_state(&self, actor: &OwnedActor, touch: bool) {
        let Some(slot) = self.slot_of(actor.id()) else {
            return;
        };
        (self.world.link)(slot);
        if touch {
            (self.services.touch_triggers)(actor);
        }
    }

    fn trace(
        &self,
        actor: &ActorId,
        start: Vec3,
        end: Vec3,
        bounds: Option<Bounds>,
    ) -> quake_contracts::scene_trace::TraceResult {
        self.services.scene.trace(&TraceQuery {
            start,
            end,
            shape: match bounds {
                None => TraceShape::Point,
                Some(box_bounds) => TraceShape::Box { bounds: box_bounds },
            },
            target: QueryTarget::World,
            policy: TracePolicy::Q1 {
                movement: if bounds.is_none() {
                    Q1MoveKind::NoMonsters
                } else {
                    Q1MoveKind::Normal
                },
                hull: None,
                derived: false,
            },
            pass_actor: Some(actor.clone()),
        })
    }

    fn contents(&self, actor: &ActorId, point: Vec3) -> i32 {
        match self.services.scene.point_contents(&PointContentsQuery {
            point,
            target: QueryTarget::World,
            policy: TracePolicy::Q1 {
                movement: Q1MoveKind::Normal,
                hull: None,
                derived: false,
            },
            pass_actor: Some(actor.clone()),
        }) {
            PointContentsResult::Q1 { contents } => contents,
            _ => Q1_CONTENTS_SOLID,
        }
    }

    fn angle_mod(&self, angle: f64) -> f64 {
        let profile = &self.world.numeric;
        n_multiply(
            profile,
            360.0 / 65536.0,
            (n_to_int32(profile, n_multiply(profile, angle, 65536.0 / 360.0)) & 65535) as f64,
        )
    }

    fn next_integer(&self) -> i32 {
        (self.services.random.borrow_mut())()
    }

    /// `changeYaw` in `monsters.ts`.
    pub fn change_yaw(&self, machine: &mut QcMachine, actor: &OwnedActor) -> Result<(), QcFault> {
        let Some(mut state) = self.read_state(machine, actor.id())? else {
            return Ok(());
        };
        let profile = self.world.numeric.clone();
        let current = self.angle_mod(state.angles.y as f64);
        let ideal = state.ideal_yaw as f64;
        if current == ideal {
            return Ok(());
        }
        let mut delta = n_subtract(&profile, ideal, current);
        if ideal > current {
            if delta >= 180.0 {
                delta = n_subtract(&profile, delta, 360.0);
            }
        } else if delta <= -180.0 {
            delta = n_add(&profile, delta, 360.0);
        }
        let yaw_speed = state.yaw_speed as f64;
        let step = if delta > 0.0 {
            delta.min(yaw_speed)
        } else {
            delta.max(-yaw_speed)
        };
        state.angles.y = self.angle_mod(n_add(&profile, current, step)) as f32;
        self.write_state(machine, actor, &state, None)
    }

    /// `checkBottom` in `monsters.ts`.
    pub fn check_bottom(&self, machine: &QcMachine, actor: &ActorId) -> Result<bool, QcFault> {
        let Some(state) = self.read_state(machine, actor)? else {
            return Ok(false);
        };
        let profile = self.world.numeric.clone();
        let minimum = vec_add(&profile, state.origin, state.bounds.min);
        let maximum = vec_add(&profile, state.origin, state.bounds.max);
        let mut easy = true;
        'corners: for x in [minimum.x, maximum.x] {
            for y in [minimum.y, maximum.y] {
                let point = Vec3 {
                    x,
                    y,
                    z: n_subtract(&profile, minimum.z as f64, 1.0) as f32,
                };
                if self.contents(actor, point) != Q1_CONTENTS_SOLID {
                    easy = false;
                    break 'corners;
                }
            }
        }
        if easy {
            return Ok(true);
        }
        let middle = Vec3 {
            x: (n_multiply(
                &profile,
                n_add(&profile, minimum.x as f64, maximum.x as f64),
                0.5,
            )) as f32,
            y: (n_multiply(
                &profile,
                n_add(&profile, minimum.y as f64, maximum.y as f64),
                0.5,
            )) as f32,
            z: minimum.z,
        };
        let end_z = n_subtract(&profile, minimum.z as f64, 2.0 * Q1_STEP_HEIGHT) as f32;
        let middle_trace = self.trace(
            actor,
            middle,
            Vec3 {
                x: middle.x,
                y: middle.y,
                z: end_z,
            },
            None,
        );
        let middle_fields = middle_trace.fields();
        if middle_fields.fraction == 1.0 {
            return Ok(false);
        }
        let middle_height = middle_fields.end.z;
        for x in [minimum.x, maximum.x] {
            for y in [minimum.y, maximum.y] {
                let corner = self.trace(
                    actor,
                    Vec3 { x, y, z: minimum.z },
                    Vec3 { x, y, z: end_z },
                    None,
                );
                let fields = corner.fields();
                if fields.fraction == 1.0
                    || n_subtract(&profile, middle_height as f64, fields.end.z as f64)
                        > Q1_STEP_HEIGHT
                {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// `moveStep` in `monsters.ts`.
    pub fn move_step(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        step: Vec3,
        relink: bool,
    ) -> Result<bool, QcFault> {
        let Some(mut state) = self.read_state(machine, actor.id())? else {
            return Ok(false);
        };
        let profile = self.world.numeric.clone();
        let original = state.origin;
        if (state.flags & (Q1_FLAG_SWIM | Q1_FLAG_FLY)) != 0 {
            for attempt in 0..2 {
                let mut destination = vec_add(&profile, state.origin, step);
                let enemy = match state.enemy.clone() {
                    Some(enemy) => self.read_target(machine, &enemy)?,
                    None => None,
                };
                if attempt == 0 {
                    if let Some(target) = &enemy {
                        let dz =
                            n_subtract(&profile, state.origin.z as f64, target.origin.z as f64);
                        if dz > 40.0 {
                            destination.z = n_subtract(&profile, destination.z as f64, 8.0) as f32;
                        }
                        if dz < 30.0 {
                            destination.z = n_add(&profile, destination.z as f64, 8.0) as f32;
                        }
                    }
                }
                let trace = self.trace(actor.id(), state.origin, destination, Some(state.bounds));
                let fields = trace.fields();
                if fields.fraction == 1.0 {
                    if (state.flags & Q1_FLAG_SWIM) != 0
                        && self.contents(actor.id(), fields.end) == Q1_CONTENTS_EMPTY
                    {
                        return Ok(false);
                    }
                    state.origin = fields.end;
                    self.write_state(machine, actor, &state, None)?;
                    if relink {
                        self.link_state(actor, true);
                    }
                    return Ok(true);
                }
                if enemy.is_none() {
                    break;
                }
            }
            return Ok(false);
        }
        let mut destination = vec_add(&profile, state.origin, step);
        destination.z = n_add(&profile, destination.z as f64, Q1_STEP_HEIGHT) as f32;
        let end = Vec3 {
            x: destination.x,
            y: destination.y,
            z: n_subtract(&profile, destination.z as f64, Q1_STEP_HEIGHT * 2.0) as f32,
        };
        let mut trace = self.trace(actor.id(), destination, end, Some(state.bounds));
        {
            let fields = trace.fields();
            if fields.all_solid {
                return Ok(false);
            }
            if fields.start_solid {
                destination.z = n_subtract(&profile, destination.z as f64, Q1_STEP_HEIGHT) as f32;
                trace = self.trace(actor.id(), destination, end, Some(state.bounds));
                let fields = trace.fields();
                if fields.all_solid || fields.start_solid {
                    return Ok(false);
                }
            }
        }
        {
            let fields = trace.fields().clone();
            if fields.fraction == 1.0 {
                if (state.flags & Q1_FLAG_PARTIALGROUND) == 0 {
                    return Ok(false);
                }
                let mut moved = state;
                moved.origin = vec_add(&profile, original, step);
                self.write_state(machine, actor, &moved, None)?;
                if relink {
                    self.link_state(actor, true);
                }
                if let Some(fresh) = self.read_state(machine, actor.id())? {
                    let cleared = fresh.flags & !Q1_FLAG_ONGROUND;
                    self.write_state(machine, actor, &fresh, Some(cleared))?;
                }
                return Ok(true);
            }
            state.origin = fields.end;
            let hit = fields.hit.clone();
            self.write_state(machine, actor, &state, None)?;
            if !self.check_bottom(machine, actor.id())? {
                if (state.flags & Q1_FLAG_PARTIALGROUND) != 0 {
                    if relink {
                        self.link_state(actor, true);
                    }
                    return Ok(true);
                }
                let mut reverted = state;
                reverted.origin = original;
                self.write_state(machine, actor, &reverted, None)?;
                return Ok(false);
            }
            if matches!(hit, TraceHit::None) {
                return Err(machine.fail("Quake monster step landed without a ground hit"));
            }
            let mut landed = state;
            landed.flags &= !Q1_FLAG_PARTIALGROUND;
            landed.ground = hit;
            self.write_state(machine, actor, &landed, None)?;
            if relink {
                self.link_state(actor, true);
            }
            Ok(true)
        }
    }

    /// `stepDirection` in `monsters.ts`.
    pub fn step_direction(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        yaw: f32,
        distance: f32,
    ) -> Result<bool, QcFault> {
        let profile = self.world.numeric.clone();
        let Some(mut state) = self.read_state(machine, actor.id())? else {
            return Ok(false);
        };
        state.ideal_yaw = n_store(&profile, yaw as f64) as f32;
        self.write_state(machine, actor, &state, None)?;
        self.change_yaw(machine, actor)?;
        let Some(state) = self.read_state(machine, actor.id())? else {
            return Ok(false);
        };
        let yaw_f64 = yaw as f64;
        let radians = n_divide(
            &profile,
            n_multiply(
                &profile,
                n_multiply(&profile, yaw_f64, std::f64::consts::PI),
                2.0,
            ),
            360.0,
        );
        let step = Vec3 {
            x: (n_multiply(&profile, radians.cos(), distance as f64)) as f32,
            y: (n_multiply(&profile, radians.sin(), distance as f64)) as f32,
            z: 0.0,
        };
        let original = state.origin;
        let moved = self.move_step(machine, actor, step, false)?;
        let Some(fresh) = self.read_state(machine, actor.id())? else {
            return Ok(moved);
        };
        if moved {
            let delta = n_subtract(&profile, fresh.angles.y as f64, fresh.ideal_yaw as f64);
            if delta > 45.0 && delta < 315.0 {
                let mut revert = fresh;
                revert.origin = original;
                self.write_state(machine, actor, &revert, None)?;
            }
        }
        self.link_state(actor, true);
        Ok(moved)
    }

    /// `walkMove` in `monsters.ts`.
    pub fn walk_move(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        yaw: f32,
        distance: f32,
    ) -> Result<bool, QcFault> {
        let Some(state) = self.read_state(machine, actor.id())? else {
            return Ok(false);
        };
        if (state.flags & (Q1_FLAG_ONGROUND | Q1_FLAG_FLY | Q1_FLAG_SWIM)) == 0 {
            return Ok(false);
        }
        let profile = self.world.numeric.clone();
        let yaw_f64 = yaw as f64;
        let radians = n_divide(
            &profile,
            n_multiply(
                &profile,
                n_multiply(&profile, yaw_f64, std::f64::consts::PI),
                2.0,
            ),
            360.0,
        );
        let step = Vec3 {
            x: (n_multiply(&profile, radians.cos(), distance as f64)) as f32,
            y: (n_multiply(&profile, radians.sin(), distance as f64)) as f32,
            z: 0.0,
        };
        self.move_step(machine, actor, step, true)
    }

    /// `closeEnough` in `monsters.ts`.
    pub fn close_enough(
        &self,
        machine: &QcMachine,
        actor: &ActorId,
        goal: &ActorId,
        distance: f32,
    ) -> Result<bool, QcFault> {
        let Some(self_state) = self.read_state(machine, actor)? else {
            return Ok(false);
        };
        let Some(target) = self.read_target(machine, goal)? else {
            return Ok(false);
        };
        let profile = self.world.numeric.clone();
        let a = self_state.absolute_bounds;
        let b = target.absolute_bounds;
        let d = distance as f64;
        Ok(b.min.x as f64 <= n_add(&profile, a.max.x as f64, d)
            && b.max.x as f64 >= n_subtract(&profile, a.min.x as f64, d)
            && b.min.y as f64 <= n_add(&profile, a.max.y as f64, d)
            && b.max.y as f64 >= n_subtract(&profile, a.min.y as f64, d)
            && b.min.z as f64 <= n_add(&profile, a.max.z as f64, d)
            && b.max.z as f64 >= n_subtract(&profile, a.min.z as f64, d))
    }

    /// `newChaseDirection` in `monsters.ts`.
    pub fn new_chase_direction(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        goal: &ActorId,
        distance: f32,
    ) -> Result<(), QcFault> {
        let profile = self.world.numeric.clone();
        let Some(state) = self.read_state(machine, actor.id())? else {
            return Ok(());
        };
        let Some(enemy) = self.read_target(machine, goal)? else {
            return Ok(());
        };
        let old_direction = self.angle_mod(n_multiply(
            &profile,
            n_to_int32(&profile, n_divide(&profile, state.ideal_yaw as f64, 45.0)) as f64,
            45.0,
        )) as f32;
        let turnaround = self.angle_mod(n_subtract(&profile, old_direction as f64, 180.0)) as f32;
        let dx = n_subtract(&profile, enemy.origin.x as f64, state.origin.x as f64);
        let dy = n_subtract(&profile, enemy.origin.y as f64, state.origin.y as f64);
        let mut first = if dx > 10.0 {
            0.0
        } else if dx < -10.0 {
            180.0
        } else {
            -1.0
        };
        let mut second = if dy < -10.0 {
            270.0
        } else if dy > 10.0 {
            90.0
        } else {
            -1.0
        };
        if first != -1.0 && second != -1.0 {
            let diagonal = if first == 0.0 {
                if second == 90.0 {
                    45.0
                } else {
                    315.0
                }
            } else if second == 90.0 {
                135.0
            } else {
                215.0
            };
            if diagonal != turnaround && self.step_direction(machine, actor, diagonal, distance)? {
                return Ok(());
            }
        }
        if (self.next_integer() & 3 & 1) != 0 || dy.abs() > dx.abs() {
            std::mem::swap(&mut first, &mut second);
        }
        if first != -1.0
            && first != turnaround
            && self.step_direction(machine, actor, first, distance)?
        {
            return Ok(());
        }
        if second != -1.0
            && second != turnaround
            && self.step_direction(machine, actor, second, distance)?
        {
            return Ok(());
        }
        if self.step_direction(machine, actor, old_direction, distance)? {
            return Ok(());
        }
        if (self.next_integer() & 1) != 0 {
            let mut direction = 0.0;
            while direction <= 315.0 {
                if direction != turnaround
                    && self.step_direction(machine, actor, direction, distance)?
                {
                    return Ok(());
                }
                direction += 45.0;
            }
        } else {
            let mut direction = 315.0;
            loop {
                if direction != turnaround
                    && self.step_direction(machine, actor, direction, distance)?
                {
                    return Ok(());
                }
                if direction == 0.0 {
                    break;
                }
                direction -= 45.0;
            }
        }
        if self.step_direction(machine, actor, turnaround, distance)? {
            return Ok(());
        }
        if let Some(current) = self.read_state(machine, actor.id())? {
            let mut restored = current;
            restored.ideal_yaw = old_direction;
            self.write_state(machine, actor, &restored, None)?;
            if !self.check_bottom(machine, actor.id())? {
                if let Some(after) = self.read_state(machine, actor.id())? {
                    let flagged = after.flags | Q1_FLAG_PARTIALGROUND;
                    self.write_state(machine, actor, &after, Some(flagged))?;
                }
            }
        }
        Ok(())
    }

    /// `moveToGoal` in `monsters.ts` (`range` mode).
    pub fn move_to_goal(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        goal: &ActorId,
        distance: f32,
    ) -> Result<(), QcFault> {
        let Some(state) = self.read_state(machine, actor.id())? else {
            return Ok(());
        };
        if (state.flags & (Q1_FLAG_ONGROUND | Q1_FLAG_FLY | Q1_FLAG_SWIM)) == 0 {
            return Ok(());
        }
        if state.enemy.is_some() && self.close_enough(machine, actor.id(), goal, distance)? {
            return Ok(());
        }
        if ((self.next_integer() & 3) == 1
            || !self.step_direction(machine, actor, state.ideal_yaw, distance)?)
            && self.read_state(machine, actor.id())?.is_some()
        {
            self.new_chase_direction(machine, actor, goal, distance)?;
        }
        Ok(())
    }

    /// `runThink` in `quakec-source.ts` (q1-netquake clock): due-gated
    /// think invoke; `Ok(true)` means the think fired. The due gate
    /// is `thinkCallbackTime` for `q1-netquake`: `due <= time +
    /// elapsed` with callback time `max(due, time)`; due `<= 0` never
    /// fires. The invoke saves `self`/`other` and restores them
    /// after, with `other = 0` and `time` set to the callback time
    /// (QuakeCSource `invoke` leaves `time` at the callback time).
    pub fn run_think(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        frame_time: f32,
        frame_elapsed: f32,
    ) -> Result<bool, QcFault> {
        let Some(slot) = self.slot_of(actor.id()) else {
            return Ok(false);
        };
        let reference = machine.entity_reference(slot)? as i64;
        let due = machine.entity_float(reference, "nextthink")?;
        if due <= 0.0 || due > frame_time + frame_elapsed {
            return Ok(false);
        }
        let callback_time = due.max(frame_time);
        machine.set_entity_float(reference, "nextthink", 0.0)?;
        let callback = machine.entity_int(reference, "think")?;
        let self_word = machine.global_offset("self")?;
        let other_word = machine.global_offset("other")?;
        let time_word = machine.global_offset("time")?;
        let saved_self = machine.get_int(self_word);
        let saved_other = machine.get_int(other_word);
        machine.set_int(self_word, reference as i32);
        machine.set_int(other_word, 0);
        machine.set_float(time_word, callback_time);
        let result = machine.execute(callback as usize, 0);
        machine.set_int(self_word, saved_self);
        machine.set_int(other_word, saved_other);
        result?;
        Ok(true)
    }

    /// `checkWaterTransition` in `quakec-source.ts`:
    /// `q1WaterTransition` (`movement/q1/water-transition.ts`) over
    /// the origin contents, writing `watertype`/`waterlevel`. `splash`
    /// runs when the `misc/h2ohit1.wav` event fires (the caller
    /// passes the precache-checked sound leg; TS prints when the
    /// sound is not precached).
    pub fn check_water_transition(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        splash: &dyn Fn(&ActorId),
    ) -> Result<(), QcFault> {
        let Some(slot) = self.slot_of(actor.id()) else {
            return Ok(());
        };
        let reference = machine.entity_reference(slot)? as i64;
        let origin = machine.entity_vector(reference, "origin")?;
        let contents = self.contents(
            actor.id(),
            Vec3 {
                x: origin[0],
                y: origin[1],
                z: origin[2],
            },
        );
        let previous = machine.entity_float(reference, "watertype")?;
        let (water_type, water_level, is_splash) = if previous == 0.0 {
            (contents, 1.0f32, false)
        } else if contents <= -3 {
            (contents, 1.0, previous == -1.0)
        } else {
            (-1, contents as f32, previous != -1.0)
        };
        if is_splash {
            splash(actor.id());
        }
        machine.set_entity_float(reference, "watertype", water_type as f32)?;
        machine.set_entity_float(reference, "waterlevel", water_level)?;
        Ok(())
    }

    /// `moveQ1Noclip` in `actor-execution.ts`: origin/angles
    /// integrate velocity/angular velocity over the elapsed time
    /// through the entity words, then relink the slot.
    pub fn move_q1_noclip(
        &self,
        machine: &mut QcMachine,
        actor: &OwnedActor,
        angular: Vec3,
        elapsed_seconds: f32,
    ) -> Result<(), QcFault> {
        let Some(slot) = self.slot_of(actor.id()) else {
            return Ok(());
        };
        let Some((origin, _bounds)) = (self.world.bodies_read)(actor.id()) else {
            return Ok(());
        };
        let reference = machine.entity_reference(slot)? as i64;
        let velocity = machine.entity_vector(reference, "velocity")?;
        let angles = machine.entity_vector(reference, "angles")?;
        machine.set_entity_vector(
            reference,
            "origin",
            [
                origin.x + velocity[0] * elapsed_seconds,
                origin.y + velocity[1] * elapsed_seconds,
                origin.z + velocity[2] * elapsed_seconds,
            ],
        )?;
        machine.set_entity_vector(
            reference,
            "angles",
            [
                angles[0] + angular.x * elapsed_seconds,
                angles[1] + angular.y * elapsed_seconds,
                angles[2] + angular.z * elapsed_seconds,
            ],
        )?;
        (self.world.link)(slot);
        Ok(())
    }
}

/// Production binding of [`QuakeCPhysicsLegs`] to the movement host
/// (`executeQuakeCPhysics` caller wiring in `actor-execution.ts`).
///
/// The binding owns the five legs as boxed closures over the movement
/// host and the shared machine cell, so
/// [`QcPusherHost::execute_quake_c_physics`] is callable end-to-end
/// in-crate: `execute_physics` builds the legs and dispatches through
/// the pusher host.
///
/// - `run_think` → [`QcMovementHost::run_think`] with the bound frame
///   clock (`frame_time` / `frame_elapsed`),
/// - `check_water` → [`QcMovementHost::check_water_transition`] with
///   the bound splash sink,
/// - `physics_step` → the caller-supplied shared-step closure
///   (`context.physics.step(actor, elapsed)`) captured at construction,
/// - `motion_angular` → the caller-supplied `source.motion(actor, body)`
///   angular-velocity leg (or a default that reads `avelocity`),
/// - `noclip` → [`QcMovementHost::move_q1_noclip`].
pub struct QcPhysicsBinding {
    host: Rc<QcMovementHost>,
    machine: Rc<RefCell<QcMachine>>,
    run_think: Box<dyn Fn(&OwnedActor) -> Result<(), QcFault>>,
    check_water: Box<dyn Fn(&OwnedActor) -> Result<(), QcFault>>,
    physics_step: Box<dyn Fn(&OwnedActor, f32) -> Result<(), QcFault>>,
    motion_angular: Box<dyn Fn(&OwnedActor) -> Option<Vec3>>,
    noclip: Box<dyn Fn(&OwnedActor, Vec3, f32) -> Result<(), QcFault>>,
}

impl QcPhysicsBinding {
    /// Build the production binding over `host` and the shared `machine`.
    /// `frame_time` / `frame_elapsed` drive the think gate (`runThink`).
    /// `physics_step` is the shared `context.physics.step`; `motion`
    /// is `source.motion`; `splash` is the water-splash sound sink
    /// (`checkWaterTransition` when the `h2ohit1.wav` event fires).
    pub fn new(
        host: Rc<QcMovementHost>,
        machine: Rc<RefCell<QcMachine>>,
        frame_time: f32,
        frame_elapsed: f32,
        physics_step: Rc<dyn Fn(&OwnedActor, f32) -> Result<(), QcFault>>,
        motion_angular: Rc<dyn Fn(&OwnedActor) -> Option<Vec3>>,
        splash: Rc<dyn Fn(&ActorId)>,
    ) -> Self {
        let host_run = Rc::clone(&host);
        let machine_run = Rc::clone(&machine);
        let run_think = Box::new(move |actor: &OwnedActor| -> Result<(), QcFault> {
            let mut machine = machine_run.borrow_mut();
            host_run.run_think(&mut machine, actor, frame_time, frame_elapsed)?;
            Ok(())
        });
        let host_water = Rc::clone(&host);
        let machine_water = Rc::clone(&machine);
        let splash_water = Rc::clone(&splash);
        let check_water = Box::new(move |actor: &OwnedActor| -> Result<(), QcFault> {
            let mut machine = machine_water.borrow_mut();
            host_water.check_water_transition(&mut machine, actor, &*splash_water)?;
            Ok(())
        });
        let host_noclip = Rc::clone(&host);
        let machine_noclip = Rc::clone(&machine);
        let noclip = Box::new(
            move |actor: &OwnedActor, angular: Vec3, elapsed: f32| -> Result<(), QcFault> {
                let mut machine = machine_noclip.borrow_mut();
                host_noclip.move_q1_noclip(&mut machine, actor, angular, elapsed)?;
                Ok(())
            },
        );
        let physics_step_box = Box::new(
            move |actor: &OwnedActor, elapsed: f32| -> Result<(), QcFault> {
                physics_step(actor, elapsed)
            },
        );
        let motion_box =
            Box::new(move |actor: &OwnedActor| -> Option<Vec3> { motion_angular(actor) });
        Self {
            host,
            machine,
            run_think,
            check_water,
            physics_step: physics_step_box,
            motion_angular: motion_box,
            noclip,
        }
    }

    /// Build the binding with a default `avelocity` motion leg:
    /// reads the entity `avelocity` word as the angular velocity
    /// (`source.motion` fallback when the caller has no motion service).
    /// Returns `None` when the actor has no source slot or no body.
    pub fn with_default_motion(
        host: Rc<QcMovementHost>,
        machine: Rc<RefCell<QcMachine>>,
        frame_time: f32,
        frame_elapsed: f32,
        physics_step: Rc<dyn Fn(&OwnedActor, f32) -> Result<(), QcFault>>,
        splash: Rc<dyn Fn(&ActorId)>,
    ) -> Self {
        let host_motion = Rc::clone(&host);
        let machine_motion = Rc::clone(&machine);
        let motion_angular: Rc<dyn Fn(&OwnedActor) -> Option<Vec3>> =
            Rc::new(move |actor: &OwnedActor| -> Option<Vec3> {
                let machine = machine_motion.borrow();
                let slot = host_motion.slot_of(actor.id())?;
                let reference = machine.entity_reference(slot).ok()? as i64;
                let velocity = machine.entity_vector(reference, "avelocity").ok()?;
                Some(Vec3 {
                    x: velocity[0],
                    y: velocity[1],
                    z: velocity[2],
                })
            });
        Self::new(
            host,
            machine,
            frame_time,
            frame_elapsed,
            physics_step,
            motion_angular,
            splash,
        )
    }

    /// Borrow the legs for [`QcPusherHost::execute_quake_c_physics`].
    pub fn legs(&self) -> QuakeCPhysicsLegs<'_> {
        QuakeCPhysicsLegs {
            run_think: &*self.run_think,
            check_water: &*self.check_water,
            physics_step: &*self.physics_step,
            motion_angular: &*self.motion_angular,
            noclip: &*self.noclip,
        }
    }

    /// Full `executeQuakeCPhysics` dispatch through the pusher host
    /// with the bound legs (think/step/noclip wiring end-to-end).
    pub fn execute_physics(
        &self,
        pusher: &Rc<QcPusherHost>,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
    ) -> Result<QuakeCPhysicsOutcome, QcFault> {
        let legs = self.legs();
        let mut machine = self.machine.borrow_mut();
        pusher.execute_quake_c_physics(&mut machine, physical, actor, elapsed_seconds, &legs)
    }

    /// `executeQuakeCActor` dispatch (reserved-client + think gate,
    /// then movetype dispatch) with the bound legs.
    pub fn execute_actor(
        &self,
        pusher: &Rc<QcPusherHost>,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
        reserved_client: &dyn Fn(&OwnedActor) -> bool,
        run_actor_once: &dyn Fn(&OwnedActor) -> bool,
    ) -> Result<QuakeCPhysicsOutcome, QcFault> {
        let legs = self.legs();
        let mut machine = self.machine.borrow_mut();
        pusher.execute_quake_c_actor(
            &mut machine,
            physical,
            actor,
            elapsed_seconds,
            reserved_client,
            run_actor_once,
            &legs,
        )
    }

    /// The movement host this binding drives.
    pub fn host(&self) -> &Rc<QcMovementHost> {
        &self.host
    }

    /// The shared machine cell this binding drives.
    pub fn machine(&self) -> &Rc<RefCell<QcMachine>> {
        &self.machine
    }
}

/// `createQcMovementBindings` in `movement-host.ts`:
/// the `walkmove`/`movetogoal`/`changeyaw`/`checkbottom` host
/// map. Each handler is gated to this machine's entity store,
/// saves/restores `self` where TS does, and drives the host
/// kernels through the machine steps.
pub fn create_qc_movement_bindings(host: Rc<QcMovementHost>) -> HashMap<String, QcHostHandler> {
    let walkmove: QcHostHandler = {
        let host = Rc::clone(&host);
        Rc::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            if host.world_mismatch(machine) {
                return Err(machine.fail("movement builtin belongs to another QC machine"));
            }
            let self_word = machine.global_offset("self")?;
            let saved = machine.get_int(self_word);
            let result = (|| -> Result<f32, QcFault> {
                let slot = machine.entity_slot(saved as i64)?;
                let actor = (host.world.actor)(slot).map_err(|error| machine.fail(&error))?;
                let yaw = machine.arg_float(0)?;
                let distance = machine.arg_float(1)?;
                Ok(if host.walk_move(machine, &actor, yaw, distance)? {
                    1.0
                } else {
                    0.0
                })
            })();
            machine.set_int(self_word, saved);
            match result {
                Ok(value) => {
                    machine.return_float(value);
                    Ok(())
                }
                Err(fault) => Err(fault),
            }
        })
    };
    let movetogoal: QcHostHandler = {
        let host = Rc::clone(&host);
        Rc::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            if host.world_mismatch(machine) {
                return Err(machine.fail("movement builtin belongs to another QC machine"));
            }
            let self_ref = machine.get_int(machine.global_offset("self")?);
            let slot = machine.entity_slot(self_ref as i64)?;
            let reference = machine.entity_reference(slot)? as i64;
            let flags = machine.entity_float(reference, "flags")? as i32;
            if (flags & (Q1_FLAG_ONGROUND | Q1_FLAG_FLY | Q1_FLAG_SWIM)) == 0 {
                machine.return_float(0.0);
                return Ok(());
            }
            let actor = (host.world.actor)(slot).map_err(|error| machine.fail(&error))?;
            let goal_word = machine.entity_int(reference, "goalentity")?;
            let goal_slot = machine.entity_slot(goal_word as i64).unwrap_or(0);
            let goal_slot = if (host.world.is_free_entity)(goal_slot) {
                0
            } else {
                goal_slot
            };
            let goal = (host.world.actor)(goal_slot).map_err(|error| machine.fail(&error))?;
            host.move_to_goal(machine, &actor, goal.id(), machine.arg_float(0)?)?;
            Ok(())
        })
    };
    let changeyaw: QcHostHandler = {
        let host = Rc::clone(&host);
        Rc::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            if host.world_mismatch(machine) {
                return Err(machine.fail("movement builtin belongs to another QC machine"));
            }
            let self_ref = machine.get_int(machine.global_offset("self")?);
            let slot = machine.entity_slot(self_ref as i64)?;
            let actor = (host.world.actor)(slot).map_err(|error| machine.fail(&error))?;
            host.change_yaw(machine, &actor)?;
            Ok(())
        })
    };
    let checkbottom: QcHostHandler = {
        let host = Rc::clone(&host);
        Rc::new(move |machine: &mut QcMachine| -> Result<(), QcFault> {
            if host.world_mismatch(machine) {
                return Err(machine.fail("movement builtin belongs to another QC machine"));
            }
            let target_ref = machine.arg_int(0)?;
            let slot = machine.entity_slot(target_ref as i64)?;
            let actor = (host.world.actor)(slot).map_err(|error| machine.fail(&error))?;
            let bottom = host.check_bottom(machine, actor.id())?;
            machine.return_float(if bottom { 1.0 } else { 0.0 });
            Ok(())
        })
    };
    HashMap::from([
        ("walkmove".to_string(), walkmove),
        ("movetogoal".to_string(), movetogoal),
        ("changeyaw".to_string(), changeyaw),
        ("checkbottom".to_string(), checkbottom),
    ])
}

/// `createQcTouchCallback` in `movement-host.ts`: resolve
/// mutable source touch words at dispatch, including newly
/// spawned edicts.
pub struct QcTouchCallback {
    /// World seam (lifetime/source/reference/encoding).
    pub world: Rc<QcWorldHost>,
}

impl QcTouchCallback {
    /// Dispatch a touch contact (`contact => { ... }` in TS).
    /// `server_time` is `serverTime()` in seconds.
    pub fn dispatch(
        &self,
        machine: &mut QcMachine,
        contact: &TouchContact,
        server_time: f32,
    ) -> Result<(), QcFault> {
        if self.world.world_mismatch(machine) {
            return Err(machine.fail("touch callback belongs to another QC machine"));
        }
        if !(self.world.is_live)(contact.self_actor.id()) || !(self.world.is_live)(&contact.other) {
            return Ok(());
        }
        let Some((slot_provider, slot)) = (self.world.source_of)(contact.self_actor.id()) else {
            return Ok(());
        };
        if slot_provider != self.world.provider {
            return Ok(());
        }
        let reference = machine.entity_reference(slot)? as i64;
        let solid = machine.entity_float(reference, "solid")?;
        let callback = machine.entity_int(reference, "touch")?;
        if solid != 1.0 || callback == 0 {
            return Ok(());
        }
        let self_word = machine.global_offset("self")?;
        let other_word = machine.global_offset("other")?;
        let time_word = machine.global_offset("time")?;
        let saved_self = machine.get_int(self_word);
        let saved_other = machine.get_int(other_word);
        let saved_time = machine.get_float(time_word);
        let self_ref = self
            .world
            .reference(contact.self_actor.id())
            .map_err(|error| machine.fail(&error))? as i32;
        let other_ref = self
            .world
            .reference(&contact.other)
            .map_err(|error| machine.fail(&error))? as i32;
        machine.set_int(self_word, self_ref);
        machine.set_int(other_word, other_ref);
        machine.set_float(time_word, server_time);
        let result = machine.execute(callback as usize, 0);
        machine.set_int(self_word, saved_self);
        machine.set_int(other_word, saved_other);
        machine.set_float(time_word, saved_time);
        result
    }
}

/// `createQcTouchCallback` factory: validates the machine
/// belongs to the world and both `solid`/`touch` fields exist.
pub fn create_qc_touch_callback(
    world: Rc<QcWorldHost>,
    machine: &QcMachine,
) -> Result<QcTouchCallback, String> {
    if world.world_mismatch(machine) {
        return Err("touch callback belongs to another QC machine".to_string());
    }
    machine
        .field_offset("solid")
        .map_err(|fault| fault.message)?;
    machine
        .field_offset("touch")
        .map_err(|fault| fault.message)?;
    Ok(QcTouchCallback { world })
}

// ---------------------------------------------------------------------
// Actor execution (`app/bootstrap/simulation/actor-execution.ts`)
// ---------------------------------------------------------------------
//
// The QuakeC legs (`execute_actor`/`execute_quake_c_physics`, the
// `motion`/`collision`/`flags`/`writeFlags` source legs and the
// movetype-8 `moveQ1Noclip`) are already wired through
// [`QcPusherHost::execute_quake_c_actor`] and [`QcPhysicsBinding`]
// above, with the pure solid/model/flag kernels in
// `qc_actor_collision` and the `ActorMotion`/`ActorCollision`/
// `ActorFlags` source projections in `qc_world_host`. This section
// adds the remaining `actor-execution.ts` surface: the Q1/Q2/Q3
// motion/collision/flags kernels, the `ActorExecution` entry set
// and per-frame host state, and the Q1/Q2 stepped dispatchers whose
// think/physics ordering follows the TS exactly. Entity services,
// the scheduler and the shared physics stay behind the frame legs,
// matching the closure-seam shape of the host above.

/// `Q2Motion.clipMask` for Q3 actors.
pub const Q3_CLIP_MASK: u32 = 0x6000001;
/// `Q2Motion.clipMask` for Q1 actors.
pub const Q1_CLIP_MASK: u32 = 0x6000003;

/// Q1 `FL_FLY` / `FL_SWIM` / `FL_ITEM` / `FL_ONGROUND` /
/// `FL_PARTIALGROUND` bits.
pub const Q1_EXEC_FLY: i32 = 1;
pub const Q1_EXEC_SWIM: i32 = 2;
pub const Q1_EXEC_ITEM: i32 = 256;
pub const Q1_EXEC_ON_GROUND: i32 = 512;
pub const Q1_EXEC_PARTIAL_GROUND: i32 = 1024;
/// Q2 `FL_TEAMSLAVE` / `FL_ALWAYS_TOUCH` flag bits and the
/// `FL_DEADMONSTER` / `FL_MONSTER` server-flag bits.
pub const Q2_EXEC_TEAM_SLAVE: i32 = 1024;
pub const Q2_EXEC_ALWAYS_TOUCH: i32 = 0x10000000;
pub const Q2_EXEC_DEAD_MONSTER: i32 = 2;
pub const Q2_EXEC_MONSTER: i32 = 4;

/// `down` gravity vector in `actor-execution.ts`.
pub const DOWN_VECTOR: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: -1.0,
};

/// `seconds(time)` in `actor-execution.ts`.
pub fn source_seconds(time: &SourceTime) -> f64 {
    time.to_seconds()
}

/// `model(path)` in `actor-execution.ts`: a `*<n>` brush model
/// parses to its index, anything else carries no model.
pub fn parse_model_index(path: &str) -> Option<i32> {
    if let Some(digits) = path.strip_prefix('*') {
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(value) = digits.parse::<i32>() {
                return Some(value);
            }
        }
    }
    None
}

/// `Q2Motion` projection for one actor body step.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorExecutionMotion {
    pub actor: ActorId,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub kind: String,
    pub gravity: f64,
    pub gravity_vector: Vec3,
    pub clip_mask: u32,
    pub owner: Option<ActorId>,
}

/// `SharedSolid` projection for one actor.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorExecutionCollision {
    pub family: &'static str,
    pub solid: String,
    pub model: Option<i32>,
    pub owner: Option<ActorId>,
    pub monster: bool,
    pub dead_monster: bool,
    pub item: bool,
    pub q1_corpse: bool,
}

/// `SharedPhysicsFlags`: an absent (`None`) field is the TS
/// `undefined` and is left untouched by `write_actor_flags`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActorExecutionFlags {
    pub always_touch: Option<bool>,
    pub fly: Option<bool>,
    pub swim: Option<bool>,
    pub partial_ground: Option<bool>,
    pub dead: Option<bool>,
    pub player: Option<bool>,
    pub water_level: Option<i32>,
    pub water_type: Option<i32>,
    pub enemy: Option<Option<ActorId>>,
    pub delta_yaw: Option<f64>,
    pub team_slave: Option<bool>,
}

/// Live Q1 entity fields read by the motion/collision/flags kernels
/// and the Q1 dispatcher (`Q1Actor` in TS).
pub struct Q1EntityData {
    pub actor: OwnedActor,
    pub angular_velocity: Vec3,
    /// `push` / `step` / `noclip` / `toss` / `bounce` / `fly` /
    /// `flymissile` / `none` / `gib` ...
    pub movement: String,
    /// `entity.number("gravity")`; `0` reads as `1` (`|| 1` in TS).
    pub gravity: f32,
    pub solid: String,
    pub model: String,
    pub original_model: String,
    pub owner: Option<ActorId>,
    pub monster: bool,
    /// `entity.monster?.enemy` (`null` when there is no monster or
    /// no enemy); read by `q1_actor_flags`.
    pub enemy: Option<ActorId>,
    pub movement_flags: i32,
    pub water_level: i32,
    pub water_type: i32,
    /// `entity.move !== null`.
    pub has_move: bool,
    /// `physicsEdition ?? edition === "rerelease"` in TS.
    pub rerelease: bool,
}

/// Live Q2 monster fields (`readMonster` in TS).
pub struct Q2MonsterState {
    pub locomotion: String,
    pub dead: bool,
    pub water_level: i32,
    pub water_type: i32,
}

/// Live Q2 entity fields (TS `Q2Entity`).
pub struct Q2EntityData {
    pub actor: OwnedActor,
    pub angular_velocity: Vec3,
    pub motion: String,
    pub gravity: f64,
    pub gravity_vector: Vec3,
    pub clip_mask: u32,
    pub owner: Option<ActorId>,
    pub solid: String,
    pub model: String,
    pub server_flags: i32,
    pub flags: i32,
    pub team_chain: Option<OwnedActor>,
    pub monster: Rc<RefCell<Option<Q2MonsterState>>>,
}

/// `ActorExecution` in `actor-execution.ts`. The QuakeC variant
/// carries the `QuakeCSource` legs as closures (production wiring
/// binds them to `qc_world_host`); the Q3/Q3-source variants are
/// stepped directly by their owner after construction.
pub enum ActorExecution {
    QuakeC {
        actor: OwnedActor,
        motion: Rc<dyn Fn(Vec3) -> Option<ActorExecutionMotion>>,
        collision: Rc<dyn Fn() -> Option<ActorExecutionCollision>>,
        flags: Rc<dyn Fn() -> ActorExecutionFlags>,
        write_flags: Rc<dyn Fn(&ActorExecutionFlags)>,
    },
    Q1 {
        entity: Rc<RefCell<Q1EntityData>>,
    },
    Q2 {
        entity: Rc<RefCell<Q2EntityData>>,
    },
    Q3 {
        actor: OwnedActor,
        owner: ActorId,
        step: Rc<dyn Fn(f64, f64)>,
    },
    Q3Source {
        actor: OwnedActor,
        motion: Rc<dyn Fn(Vec3) -> ActorExecutionMotion>,
        collision: Rc<dyn Fn() -> ActorExecutionCollision>,
        step: Rc<dyn Fn(f64, f64)>,
    },
}

/// Q1 movement-kind mapping for `actor_motion`: `gib` requires the
/// rerelease engine behavior; `flymissile` maps to `fly-missile`;
/// `none`/`noclip` map to `stationary`; other kinds pass through.
pub fn q1_motion_kind(movement: &str, rerelease: bool) -> Result<String, String> {
    match movement {
        "gib" => {
            if !rerelease {
                return Err("Q1 gib movement requires rerelease engine behavior".to_string());
            }
            Ok("bounce".to_string())
        }
        "flymissile" => Ok("fly-missile".to_string()),
        "none" | "noclip" => Ok("stationary".to_string()),
        other => Ok(other.to_string()),
    }
}

/// Q1 solid mapping for `actor_collision`: `corpse` collapses to a
/// `box` with the `q1Corpse` flag under rerelease and to `none`
/// otherwise; `bsp` maps to `brush`; every other Q1 solid (`bbox`,
/// `slidebox`, or anything unexpected) maps to `box`, as in the TS
/// ternary; `none` and `trigger` pass through.
pub fn q1_solid_kind(solid: &str, rerelease: bool) -> (String, bool) {
    match solid {
        "corpse" => {
            if rerelease {
                ("box".to_string(), true)
            } else {
                ("none".to_string(), false)
            }
        }
        "none" => ("none".to_string(), false),
        "trigger" => ("trigger".to_string(), false),
        "bsp" => ("brush".to_string(), false),
        _ => ("box".to_string(), false),
    }
}

/// `actorMotion` for a Q2 entity (velocity rides with the body).
pub fn q2_actor_motion(entity: &Q2EntityData, velocity: Vec3) -> ActorExecutionMotion {
    ActorExecutionMotion {
        actor: entity.actor.id().clone(),
        velocity,
        angular_velocity: entity.angular_velocity,
        kind: entity.motion.clone(),
        gravity: entity.gravity,
        gravity_vector: entity.gravity_vector,
        clip_mask: entity.clip_mask,
        owner: entity.owner.clone(),
    }
}

/// `actorMotion` for a Q1 entity: unit gravity, downward vector,
/// Q1 clip mask. Errors when `gib` runs without rerelease.
pub fn q1_actor_motion(
    entity: &Q1EntityData,
    velocity: Vec3,
) -> Result<ActorExecutionMotion, String> {
    Ok(ActorExecutionMotion {
        actor: entity.actor.id().clone(),
        velocity,
        angular_velocity: entity.angular_velocity,
        kind: q1_motion_kind(&entity.movement, entity.rerelease)?,
        // TS `entity.number("gravity") || 1`: zero and `NaN` both
        // read as `1`.
        gravity: if entity.gravity == 0.0 || entity.gravity.is_nan() {
            1.0
        } else {
            entity.gravity as f64
        },
        gravity_vector: DOWN_VECTOR,
        clip_mask: Q1_CLIP_MASK,
        owner: entity.owner.clone(),
    })
}

/// `actorMotion` for a Q3 actor: stationary, no angular velocity.
pub fn q3_actor_motion(actor: &ActorId, velocity: Vec3, owner: &ActorId) -> ActorExecutionMotion {
    ActorExecutionMotion {
        actor: actor.clone(),
        velocity,
        angular_velocity: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        kind: "stationary".to_string(),
        gravity: 1.0,
        gravity_vector: DOWN_VECTOR,
        clip_mask: Q3_CLIP_MASK,
        owner: Some(owner.clone()),
    }
}

/// `actorCollision` for a Q1 entity.
pub fn q1_actor_collision(entity: &Q1EntityData) -> ActorExecutionCollision {
    let (solid, q1_corpse) = q1_solid_kind(&entity.solid, entity.rerelease);
    let model_path = if entity.model.is_empty() {
        &entity.original_model
    } else {
        &entity.model
    };
    ActorExecutionCollision {
        family: "q1",
        solid,
        model: parse_model_index(model_path),
        owner: entity.owner.clone(),
        monster: entity.monster,
        dead_monster: false,
        item: (entity.movement_flags & Q1_EXEC_ITEM) != 0,
        q1_corpse,
    }
}

/// `actorCollision` for a Q2 entity.
pub fn q2_actor_collision(entity: &Q2EntityData) -> ActorExecutionCollision {
    ActorExecutionCollision {
        family: "q2",
        solid: entity.solid.clone(),
        model: parse_model_index(&entity.model),
        owner: entity.owner.clone(),
        monster: (entity.server_flags & Q2_EXEC_MONSTER) != 0,
        dead_monster: (entity.server_flags & Q2_EXEC_DEAD_MONSTER) != 0,
        item: false,
        q1_corpse: false,
    }
}

/// `actorCollision` for a Q3 actor.
pub fn q3_actor_collision(owner: &ActorId) -> ActorExecutionCollision {
    ActorExecutionCollision {
        family: "q3",
        solid: "none".to_string(),
        model: None,
        owner: Some(owner.clone()),
        monster: false,
        dead_monster: false,
        item: false,
        q1_corpse: false,
    }
}

/// `actorFlags` for a Q1 entity. `enemy` is
/// `entity.monster?.enemy ?? null`: the monster's enemy when there
/// is a monster, and `null` otherwise.
pub fn q1_actor_flags(entity: &Q1EntityData) -> ActorExecutionFlags {
    ActorExecutionFlags {
        fly: Some((entity.movement_flags & Q1_EXEC_FLY) != 0),
        swim: Some((entity.movement_flags & Q1_EXEC_SWIM) != 0),
        partial_ground: Some((entity.movement_flags & Q1_EXEC_PARTIAL_GROUND) != 0),
        water_level: Some(entity.water_level),
        water_type: Some(entity.water_type),
        enemy: Some(if entity.monster {
            entity.enemy.clone()
        } else {
            None
        }),
        ..Default::default()
    }
}

/// `actorFlags` for a Q2 entity.
pub fn q2_actor_flags(entity: &Q2EntityData) -> ActorExecutionFlags {
    let mut flags = ActorExecutionFlags {
        team_slave: Some((entity.flags & Q2_EXEC_TEAM_SLAVE) != 0),
        always_touch: Some((entity.flags & Q2_EXEC_ALWAYS_TOUCH) != 0),
        ..Default::default()
    };
    if let Some(monster) = entity.monster.borrow().as_ref() {
        flags.fly = Some(monster.locomotion == "fly");
        flags.swim = Some(monster.locomotion == "swim");
        flags.dead = Some(monster.dead);
        flags.water_level = Some(monster.water_level);
        flags.water_type = Some(monster.water_type);
    }
    flags
}

/// `writeActorFlags` for a Q1 entity: the level applies when
/// present, the type only for valid contents (`0` or `-1..=-6`);
/// invalid types are skipped silently, as TS skips.
pub fn write_q1_actor_flags(entity: &mut Q1EntityData, changes: &ActorExecutionFlags) {
    if let Some(level) = changes.water_level {
        entity.water_level = level;
    }
    if let Some(water_type) = changes.water_type {
        if water_type == 0 || (-6..=-1).contains(&water_type) {
            entity.water_type = water_type;
        }
    }
}

/// `writeActorFlags` for a Q2 monster: levels `0..=3` only, type
/// always applies (filtered silently as in TS).
pub fn write_q2_monster_flags(monster: &mut Q2MonsterState, changes: &ActorExecutionFlags) {
    if let Some(level) = changes.water_level {
        if (0..=3).contains(&level) {
            monster.water_level = level;
        }
    }
    if let Some(water_type) = changes.water_type {
        monster.water_type = water_type;
    }
}

/// `actorMotion` in `actor-execution.ts`.
pub fn actor_motion(
    entry: &ActorExecution,
    velocity: Vec3,
) -> Result<ActorExecutionMotion, String> {
    match entry {
        ActorExecution::QuakeC { motion, .. } => {
            motion(velocity).ok_or_else(|| "Missing live QC motion".to_string())
        }
        ActorExecution::Q3Source { motion, .. } => Ok(motion(velocity)),
        ActorExecution::Q3 { actor, owner, .. } => Ok(q3_actor_motion(actor.id(), velocity, owner)),
        ActorExecution::Q2 { entity } => Ok(q2_actor_motion(&entity.borrow(), velocity)),
        ActorExecution::Q1 { entity } => q1_actor_motion(&entity.borrow(), velocity),
    }
}

/// `actorCollision` in `actor-execution.ts`.
pub fn actor_collision(entry: &ActorExecution) -> Result<ActorExecutionCollision, String> {
    match entry {
        ActorExecution::QuakeC { collision, .. } => {
            collision().ok_or_else(|| "Missing live QC collision".to_string())
        }
        ActorExecution::Q3Source { collision, .. } => Ok(collision()),
        ActorExecution::Q3 { owner, .. } => Ok(q3_actor_collision(owner)),
        ActorExecution::Q2 { entity } => Ok(q2_actor_collision(&entity.borrow())),
        ActorExecution::Q1 { entity } => Ok(q1_actor_collision(&entity.borrow())),
    }
}

/// `actorFlags` in `actor-execution.ts`.
pub fn actor_flags(entry: &ActorExecution) -> ActorExecutionFlags {
    match entry {
        ActorExecution::QuakeC { flags, .. } => flags(),
        ActorExecution::Q3 { .. } | ActorExecution::Q3Source { .. } => {
            ActorExecutionFlags::default()
        }
        ActorExecution::Q1 { entity } => q1_actor_flags(&entity.borrow()),
        ActorExecution::Q2 { entity } => q2_actor_flags(&entity.borrow()),
    }
}

/// `writeActorFlags` in `actor-execution.ts`.
pub fn write_actor_flags(entry: &ActorExecution, changes: &ActorExecutionFlags) {
    match entry {
        ActorExecution::QuakeC { write_flags, .. } => write_flags(changes),
        ActorExecution::Q3 { .. } | ActorExecution::Q3Source { .. } => {}
        ActorExecution::Q1 { entity } => write_q1_actor_flags(&mut entity.borrow_mut(), changes),
        ActorExecution::Q2 { entity } => {
            let entity = entity.borrow();
            if let Some(monster) = entity.monster.borrow_mut().as_mut() {
                write_q2_monster_flags(monster, changes);
            };
        }
    }
}

/// One stepped body sample (`SharedBodyTable` read in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorExecutionBody {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    /// `ground != null`.
    pub grounded: bool,
}

/// Q2 entity snapshot for the follower walk (`services.entity`).
#[derive(Clone)]
pub struct Q2EntitySnapshot {
    pub actor: OwnedActor,
    pub team_chain: Option<OwnedActor>,
}

/// `ActorExecutionFrame` host state (`actor-execution.ts`): the
/// registry/bodies/physics/scheduler legs plus the frame clock and
/// the visited set. The QuakeC leg (`quakec_step`) is bound to
/// [`QcPhysicsBinding::execute_actor`] at the call site so the
/// movetype dispatch stays sourced in `qc_pusher_host`.
pub struct ActorExecutionFrame {
    pub frame: FrameContext,
    pub time_seconds: f64,
    pub elapsed: f64,
    pub visited: Rc<RefCell<HashSet<ActorId>>>,
    /// `actors.isLive(actor)`.
    pub is_live: Rc<dyn Fn(&ActorId) -> bool>,
    /// `bodies.read(actor)`.
    pub bodies_read: Rc<dyn Fn(&ActorId) -> Option<ActorExecutionBody>>,
    /// `bodies.write(actor, body)`.
    pub bodies_write: Rc<dyn Fn(&OwnedActor, ActorExecutionBody)>,
    /// `bodies.link(actor)`.
    pub bodies_link: Rc<dyn Fn(&OwnedActor)>,
    /// `context.physics.step(actor, elapsed)`; `Ok(moved)` is the TS
    /// `"moved"` result the Q2 `new-toss` branch keys on.
    pub physics_step: Rc<dyn Fn(&OwnedActor, f32) -> Result<bool, QcFault>>,
    /// `context.physics.pushTeam(team, elapsed)`; `Ok(Some(blocked))`
    /// is the blocking member.
    pub physics_push_team: Rc<dyn Fn(&[OwnedActor], f32) -> Result<Option<OwnedActor>, QcFault>>,
    /// `scheduler.run(actor, frame, "during-physics")`; the frame
    /// passed here is the `entity-think`-phase copy the Q1/Q2
    /// dispatchers derive from `frame.frame`, as in TS.
    pub scheduler_run: Rc<dyn Fn(&ActorId, &FrameContext)>,
    /// `scheduler.pending(actor)`: `(is_seconds, due value)`.
    pub scheduler_pending: Rc<dyn Fn(&ActorId) -> Option<(bool, f64)>>,
    /// `scheduler.schedule(actor, ...)` with the delayed due value.
    pub scheduler_schedule: Rc<dyn Fn(&OwnedActor, bool, f64)>,
    /// Entity `nextThink` write for the delayed member.
    pub next_think: Rc<dyn Fn(&OwnedActor, f64)>,
    /// QuakeC leg: `executeQuakeCActor` over the bound legs.
    pub quakec_step: Rc<dyn Fn(&OwnedActor) -> Result<(), QcFault>>,
    /// Q1 `entity.movementFlags` read/write legs.
    pub q1_read_movement_flags: Rc<dyn Fn(&OwnedActor) -> i32>,
    pub q1_write_movement_flags: Rc<dyn Fn(&OwnedActor, i32)>,
    /// Q1 `services.applyProjectileBehavior(actor, timeSeconds)`.
    pub q1_apply_projectile: Rc<dyn Fn(&OwnedActor, f64)>,
    /// Q1 `services.physicsEntity(actor, timeSeconds, elapsed)`.
    pub q1_physics_entity: Rc<dyn Fn(&OwnedActor, f64, f32)>,
    /// Q1 `services.checkWaterTransition(entity)`.
    pub q1_check_water: Rc<dyn Fn(&OwnedActor)>,
    /// Q2 `services.runActor(actor.id, ...)` context switch.
    pub q2_run_actor: Rc<dyn Fn(&ActorId, &dyn Fn() -> Result<(), QcFault>) -> Result<(), QcFault>>,
    /// Q2 `services.prePhysics(actor)`.
    pub q2_pre_physics: Rc<dyn Fn(&OwnedActor)>,
    /// Q2 `services.pushTeam(actor)`.
    pub q2_push_team: Rc<dyn Fn(&OwnedActor) -> Vec<OwnedActor>>,
    /// Q2 `services.entity(member)` lookup for chains.
    pub q2_entity: Rc<dyn Fn(&ActorId) -> Option<Q2EntitySnapshot>>,
    /// Q2 `services.applyProjectileBehavior(actor, timeSeconds)`.
    pub q2_apply_projectile: Rc<dyn Fn(&OwnedActor, f64)>,
    /// Q2 `services.postPhysics(actor)`.
    pub q2_post_physics: Rc<dyn Fn(&OwnedActor)>,
}

/// `moveQ1Noclip` in `actor-execution.ts` over the frame bodies:
/// integrate origin/angles over the elapsed time, then relink.
/// The multiply-add runs in `f64` with a single rounding, as in
/// the TS `add` (`fround(a + b * elapsed)` evaluated in `f64`
/// and rounded once to `f32`).
pub fn q1_noclip_bodies(actor: &OwnedActor, angular: Vec3, frame: &ActorExecutionFrame) {
    let Some(body) = (frame.bodies_read)(actor.id()) else {
        return;
    };
    let origin = Vec3 {
        x: (body.origin.x as f64 + body.velocity.x as f64 * frame.elapsed) as f32,
        y: (body.origin.y as f64 + body.velocity.y as f64 * frame.elapsed) as f32,
        z: (body.origin.z as f64 + body.velocity.z as f64 * frame.elapsed) as f32,
    };
    let angles = Vec3 {
        x: (body.angles.x as f64 + angular.x as f64 * frame.elapsed) as f32,
        y: (body.angles.y as f64 + angular.y as f64 * frame.elapsed) as f32,
        z: (body.angles.z as f64 + angular.z as f64 * frame.elapsed) as f32,
    };
    (frame.bodies_write)(
        actor,
        ActorExecutionBody {
            origin,
            angles,
            velocity: body.velocity,
            grounded: body.grounded,
        },
    );
    (frame.bodies_link)(actor);
}

/// `executeQ1Actor` in `actor-execution.ts`. The `entity-think`
/// frame the TS derives (`{...context.frame, phase: "entity-think"}`
/// for `scheduler.run`) is built here and passed to every
/// `scheduler.run` leg.
pub fn execute_q1_actor(entity: &Q1EntityData, frame: &ActorExecutionFrame) -> Result<(), QcFault> {
    let actor = &entity.actor;
    let think_frame = FrameContext {
        phase: FramePhase::EntityThink,
        ..frame.frame.clone()
    };
    let pusher = entity.movement == "push";
    let step = entity.movement == "step";
    if !pusher && !step {
        (frame.scheduler_run)(actor.id(), &think_frame);
    }
    if (frame.is_live)(actor.id()) {
        if entity.movement == "noclip" {
            q1_noclip_bodies(actor, entity.angular_velocity, frame);
        } else if step {
            (frame.physics_step)(actor, frame.elapsed as f32)?;
            let flags = (frame.q1_read_movement_flags)(actor);
            let grounded = (frame.bodies_read)(actor.id())
                .map(|body| body.grounded)
                .unwrap_or(false);
            (frame.q1_write_movement_flags)(
                actor,
                (flags & !Q1_EXEC_ON_GROUND) | if grounded { Q1_EXEC_ON_GROUND } else { 0 },
            );
        } else if !entity.has_move
            && ["toss", "bounce", "fly", "flymissile"].contains(&entity.movement.as_str())
        {
            (frame.q1_apply_projectile)(actor, frame.time_seconds);
            (frame.physics_step)(actor, frame.elapsed as f32)?;
        } else {
            (frame.q1_physics_entity)(actor, frame.time_seconds, frame.elapsed as f32);
        }
    }
    if step && (frame.is_live)(actor.id()) {
        (frame.scheduler_run)(actor.id(), &think_frame);
    }
    if step && (frame.is_live)(actor.id()) {
        (frame.q1_check_water)(actor);
    }
    Ok(())
}

/// `executeQ2Actor` in `actor-execution.ts`. The `entity-think`
/// frame the TS derives for `scheduler.run` is built here and
/// passed to every `scheduler.run` leg.
pub fn execute_q2_actor(entity: &Q2EntityData, frame: &ActorExecutionFrame) -> Result<(), QcFault> {
    let actor = &entity.actor;
    let think_frame = FrameContext {
        phase: FramePhase::EntityThink,
        ..frame.frame.clone()
    };
    (frame.q2_run_actor)(actor.id(), &|| -> Result<(), QcFault> {
        (frame.q2_pre_physics)(actor);
        if !(frame.is_live)(actor.id()) {
            return Ok(());
        }
        if entity.motion == "push" || entity.motion == "stop" {
            let team = (frame.q2_push_team)(actor);
            match team.first() {
                Some(master) if master.id() != actor.id() => return Ok(()),
                _ => {}
            }
            for member in &team {
                frame.visited.borrow_mut().insert(member.id().clone());
            }
            let blocked = (frame.physics_push_team)(&team, frame.elapsed as f32)?;
            if let Some(_blocked) = blocked {
                for member in &team {
                    // TS: `pending !== null && actors.isLive(member.id)`.
                    let pending = if (frame.is_live)(member.id()) {
                        (frame.scheduler_pending)(member.id())
                    } else {
                        None
                    };
                    if let Some((is_seconds, due_value)) = pending {
                        let delayed = if is_seconds {
                            due_value + frame.elapsed
                        } else {
                            due_value + frame.elapsed * 1000.0
                        };
                        (frame.scheduler_schedule)(member, is_seconds, delayed);
                        if (frame.q2_entity)(member.id()).is_some() {
                            let due = if is_seconds {
                                SourceTime::Seconds(delayed)
                            } else {
                                SourceTime::Milliseconds(delayed)
                            };
                            (frame.next_think)(member, source_seconds(&due));
                        }
                    }
                }
            } else {
                for member in &team {
                    if (frame.is_live)(member.id()) {
                        (frame.scheduler_run)(member.id(), &think_frame);
                    }
                }
            }
            for member in &team {
                if (frame.is_live)(member.id()) {
                    (frame.q2_post_physics)(member);
                }
            }
            return Ok(());
        }
        let after = entity.motion == "step";
        if !after {
            (frame.scheduler_run)(actor.id(), &think_frame);
        }
        if (frame.is_live)(actor.id()) {
            (frame.q2_apply_projectile)(actor, frame.time_seconds);
        }
        let moved = if (frame.is_live)(actor.id()) {
            (frame.physics_step)(actor, frame.elapsed as f32)?
        } else {
            false
        };
        if (frame.is_live)(actor.id())
            && ((entity.motion == "new-toss" && moved)
                || ["toss", "bounce", "fly", "fly-missile", "wall-bounce"]
                    .contains(&entity.motion.as_str()))
        {
            let body = (frame.bodies_read)(actor.id());
            let mut next = entity.team_chain.clone();
            while let Some(origin) = body.as_ref().map(|current| current.origin) {
                let Some(next_actor) = next else {
                    break;
                };
                let Some(follower) = (frame.q2_entity)(next_actor.id()) else {
                    break;
                };
                if let Some(current) = (frame.bodies_read)(follower.actor.id()) {
                    (frame.bodies_write)(&follower.actor, ActorExecutionBody { origin, ..current });
                    (frame.bodies_link)(&follower.actor);
                }
                next = follower.team_chain;
            }
        }
        if after && (frame.is_live)(actor.id()) {
            (frame.scheduler_run)(actor.id(), &think_frame);
        }
        if (frame.is_live)(actor.id()) {
            (frame.q2_post_physics)(actor);
        }
        Ok(())
    })
}

/// `executeActor` in `actor-execution.ts`: the Q3/Q3-source variants
/// are stepped directly by their owner and never reach this
/// dispatcher (the TS signature excludes them), so they are no-ops
/// here.
pub fn execute_actor(entry: &ActorExecution, frame: &ActorExecutionFrame) -> Result<(), QcFault> {
    match entry {
        ActorExecution::QuakeC { actor, .. } => (frame.quakec_step)(actor),
        ActorExecution::Q1 { entity } => execute_q1_actor(&entity.borrow(), frame),
        ActorExecution::Q2 { entity } => execute_q2_actor(&entity.borrow(), frame),
        ActorExecution::Q3 { .. } | ActorExecution::Q3Source { .. } => Ok(()),
    }
}
