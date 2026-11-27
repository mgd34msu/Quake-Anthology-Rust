// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 new toss physics.
//! Port of `stepQ2NewToss` from
//! `src/app/bootstrap/simulation/new-toss.ts` (original Rogue
//! `SV_Physics_NewToss` and rerelease `g_rogue_phys.cpp`).

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::numeric::NumericOperations;
use quake_contracts::scene_trace::{TraceContact, TraceResult};
use quake_world::body::BodyState;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Motion {
    pub gravity: f64,
    pub gravity_vector: Vec3,
    pub angular_velocity: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2MotionEdition {
    Classic,
    Rerelease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2NewTossResult {
    Moved,
    Stopped,
    TeamSlave,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2NewTossWater {
    pub water_level: f32,
    pub water_type: i32,
}

pub trait Q2NewTossHost {
    fn body(&self, actor: &ActorId) -> Option<BodyState>;

    fn write_body(&mut self, actor: &OwnedActor, body: BodyState);

    fn is_live(&self, actor: &ActorId) -> bool;

    fn edition(&self) -> Q2MotionEdition;

    fn world_gravity(&self) -> f64;

    fn max_velocity(&self) -> f64;

    fn stop_speed(&self) -> f64;

    fn team_slave(&self) -> bool;

    fn water(&self) -> Q2NewTossWater;

    fn trace(&mut self, start: Vec3, end: Vec3, bounds: Bounds) -> TraceResult;

    fn hit_actor(&self, trace: &TraceResult) -> Option<ActorId>;

    fn fly_move(&mut self, elapsed: f64);

    fn write_angular_velocity(&mut self, velocity: Vec3);

    fn touch_triggers(&mut self);

    fn link_body(&mut self, _actor: &OwnedActor) {}

    fn point_contents(&mut self, origin: Vec3) -> i32;

    fn write_water(&mut self, water_level: f32, water_type: i32);

    fn water_sound(&mut self, origin: Vec3);
}

fn store<N: NumericOperations>(numeric: &N, value: f64) -> f32 {
    numeric.store(value) as f32
}

fn vector<N: NumericOperations>(numeric: &N, x: f64, y: f64, z: f64) -> Vec3 {
    vec3(store(numeric, x), store(numeric, y), store(numeric, z))
}

fn scale<N: NumericOperations>(numeric: &N, value: Vec3, amount: f64) -> Vec3 {
    vector(
        numeric,
        numeric.multiply(value.x as f64, amount),
        numeric.multiply(value.y as f64, amount),
        numeric.multiply(value.z as f64, amount),
    )
}

fn add<N: NumericOperations>(numeric: &N, left: Vec3, right: Vec3) -> Vec3 {
    vector(
        numeric,
        numeric.add(left.x as f64, right.x as f64),
        numeric.add(left.y as f64, right.y as f64),
        numeric.add(left.z as f64, right.z as f64),
    )
}

fn length<N: NumericOperations>(numeric: &N, value: Vec3) -> f64 {
    numeric.store(numeric.square_root(numeric.add(
        numeric.add(
            numeric.multiply(value.x as f64, value.x as f64),
            numeric.multiply(value.y as f64, value.y as f64),
        ),
        numeric.multiply(value.z as f64, value.z as f64),
    )))
}

fn moving(value: Vec3) -> bool {
    value.x != 0.0 || value.y != 0.0 || value.z != 0.0
}

fn trace_normal(trace: &TraceResult) -> Vec3 {
    if let TraceContact::Plane { plane } = &trace.fields().contact {
        return plane.normal;
    }
    match trace {
        TraceResult::Q1 { source_plane, .. } => source_plane.normal,
        TraceResult::Q2 { source_plane, .. } | TraceResult::Q3 { source_plane, .. } => {
            source_plane.plane.normal
        }
    }
}

/// `stepQ2NewToss`: source thinking precedes this call. The caller
/// moves team followers only after a `Moved` result.
#[allow(clippy::too_many_arguments)]
pub fn step_q2_new_toss<N, H>(
    actor: &OwnedActor,
    elapsed: f64,
    motion: Q2Motion,
    numeric: &N,
    host: &mut H,
) -> Q2NewTossResult
where
    N: NumericOperations,
    H: Q2NewTossHost,
{
    let actor_id = actor.id().clone();
    let Some(mut body) = host.body(&actor_id) else {
        return Q2NewTossResult::Removed;
    };
    if host.team_slave() {
        return Q2NewTossResult::TeamSlave;
    }

    let trace_end = vector(
        numeric,
        body.origin.x as f64,
        body.origin.y as f64,
        numeric.subtract(body.origin.z as f64, 0.25),
    );
    let trace = host.trace(body.origin, trace_end, body.bounds);
    let ground = if body
        .ground
        .as_ref()
        .is_some_and(|ground| host.is_live(ground))
    {
        host.hit_actor(&trace)
    } else {
        None
    };
    body.ground = ground.clone();
    host.write_body(actor, body.clone());

    let normal = trace_normal(&trace);
    if ground.is_some() && normal.z == 1.0 && !moving(body.velocity) {
        return Q2NewTossResult::Stopped;
    }

    let old_origin = body.origin;
    let mut velocity = body.velocity;
    if host.edition() == Q2MotionEdition::Rerelease {
        let speed = length(numeric, velocity);
        if speed > host.max_velocity() {
            velocity = scale(
                numeric,
                vector(
                    numeric,
                    numeric.divide(velocity.x as f64, speed),
                    numeric.divide(velocity.y as f64, speed),
                    numeric.divide(velocity.z as f64, speed),
                ),
                host.max_velocity(),
            );
        }
    } else {
        let clamp = |value: f32| {
            if value as f64 > host.max_velocity() {
                let value = host.max_velocity();
                value as f32
            } else if (value as f64) < -host.max_velocity() {
                let value = -host.max_velocity();
                value as f32
            } else {
                value
            }
        };
        velocity = vec3(clamp(velocity.x), clamp(velocity.y), clamp(velocity.z));
    }

    let gravity = numeric.multiply(
        numeric.multiply(motion.gravity, host.world_gravity()),
        elapsed,
    );
    velocity = if host.edition() == Q2MotionEdition::Rerelease || motion.gravity_vector.z > 0.0 {
        add(
            numeric,
            velocity,
            scale(numeric, motion.gravity_vector, gravity),
        )
    } else {
        vector(
            numeric,
            velocity.x as f64,
            velocity.y as f64,
            numeric.subtract(velocity.z as f64, gravity),
        )
    };
    host.write_body(
        actor,
        BodyState {
            velocity,
            ..body.clone()
        },
    );

    if moving(motion.angular_velocity) {
        let angles = add(
            numeric,
            body.angles,
            scale(numeric, motion.angular_velocity, elapsed),
        );
        let adjustment =
            numeric.store(numeric.multiply(numeric.multiply(elapsed, host.stop_speed()), 6.0));
        let friction = |value: f32| {
            if value > 0.0 {
                (numeric.store(numeric.subtract(value as f64, adjustment))).max(0.0)
            } else {
                (numeric.store(numeric.add(value as f64, adjustment))).min(0.0)
            }
        };
        host.write_body(
            actor,
            BodyState {
                velocity,
                angles,
                ..body.clone()
            },
        );
        host.write_angular_velocity(vector(
            numeric,
            friction(motion.angular_velocity.x),
            friction(motion.angular_velocity.y),
            friction(motion.angular_velocity.z),
        ));
    }

    let speed = length(numeric, velocity);
    let water_level = host.water().water_level as f64;
    let loss = if water_level != 0.0 {
        numeric.multiply(6.0, water_level)
    } else if ground.is_none() {
        6.0
    } else {
        36.0
    };
    let new_speed = numeric.store(numeric.divide(
        (numeric.store(numeric.subtract(speed, loss))).max(0.0),
        speed,
    ));
    let Some(mut read) = host.body(&actor_id) else {
        return Q2NewTossResult::Removed;
    };
    read.velocity = scale(numeric, velocity, new_speed);
    host.write_body(actor, read);

    host.fly_move(elapsed);
    if !host.is_live(&actor_id) {
        return Q2NewTossResult::Removed;
    }
    host.link_body(actor);
    host.touch_triggers();

    let Some(read) = host.body(&actor_id) else {
        return Q2NewTossResult::Removed;
    };
    let was_in_water = host.water().water_type & 56 != 0;
    let water_type = host.point_contents(read.origin);
    let in_water = water_type & 56 != 0;
    host.write_water(if in_water { 1.0 } else { 0.0 }, water_type);
    if was_in_water != in_water {
        let sound_origin = if in_water { old_origin } else { read.origin };
        host.water_sound(sound_origin);
    }
    host.write_body(actor, read);

    if host.is_live(&actor_id) {
        Q2NewTossResult::Moved
    } else {
        Q2NewTossResult::Removed
    }
}
