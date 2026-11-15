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
    let ground = if body.ground.as_ref().is_some_and(|ground| host.is_live(ground)) {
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
    host.write_body(actor, BodyState { velocity, ..body.clone() });

    if moving(motion.angular_velocity) {
        let angles = add(
            numeric,
            body.angles,
            scale(numeric, motion.angular_velocity, elapsed),
        );
        let adjustment = numeric.store(numeric.multiply(
            numeric.multiply(elapsed, host.stop_speed()),
            6.0,
        ));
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
            friction(motion.angular_velocity.x) as f64,
            friction(motion.angular_velocity.y) as f64,
            friction(motion.angular_velocity.z) as f64,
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Plane;
    use quake_contracts::numeric::Binary64Numeric;
    use quake_contracts::scene::BspPlane;
    use quake_contracts::scene_trace::{TraceFields, TraceHit};
    use std::collections::{HashMap, HashSet};

    struct TestHost {
        bodies: HashMap<ActorId, BodyState>,
        live: HashSet<ActorId>,
        ground_actor: Option<ActorId>,
        edition: Q2MotionEdition,
        water: Q2NewTossWater,
        contents: i32,
        fly_moves: Vec<f64>,
        angular: Vec<Vec3>,
        written_water: Vec<(f32, i32)>,
        sounds: Vec<Vec3>,
        linked: Vec<ActorId>,
        triggers: usize,
    }

    impl Q2NewTossHost for TestHost {
        fn body(&self, actor: &ActorId) -> Option<BodyState> {
            self.bodies.get(actor).cloned()
        }

        fn write_body(&mut self, actor: &OwnedActor, body: BodyState) {
            self.bodies.insert(actor.id().clone(), body);
        }

        fn is_live(&self, actor: &ActorId) -> bool {
            self.live.contains(actor)
        }

        fn edition(&self) -> Q2MotionEdition {
            self.edition
        }

        fn world_gravity(&self) -> f64 {
            800.0
        }

        fn max_velocity(&self) -> f64 {
            5.0
        }

        fn stop_speed(&self) -> f64 {
            1.0
        }

        fn team_slave(&self) -> bool {
            false
        }

        fn water(&self) -> Q2NewTossWater {
            self.water
        }

        fn trace(&mut self, _start: Vec3, end: Vec3, _bounds: Bounds) -> TraceResult {
            TraceResult::Q2 {
                fields: TraceFields {
                    fraction: 1.0,
                    end,
                    start_solid: false,
                    all_solid: false,
                    contact: TraceContact::Plane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 0.0,
                        },
                    },
                    hit: match &self.ground_actor {
                        Some(actor) => TraceHit::Actor {
                            actor: actor.clone(),
                        },
                        None => TraceHit::None,
                    },
                },
                contents: 0,
                surface: None,
                source_plane: BspPlane {
                    plane: Plane {
                        normal: vec3(0.0, 0.0, 1.0),
                        distance: 0.0,
                    },
                    plane_type: 0,
                    signbits: 0,
                },
                secondary: None,
            }
        }

        fn hit_actor(&self, trace: &TraceResult) -> Option<ActorId> {
            match trace.fields().hit.clone() {
                TraceHit::Actor { actor } => Some(actor),
                _ => None,
            }
        }

        fn fly_move(&mut self, elapsed: f64) {
            self.fly_moves.push(elapsed);
        }

        fn write_angular_velocity(&mut self, velocity: Vec3) {
            self.angular.push(velocity);
        }

        fn touch_triggers(&mut self) {
            self.triggers += 1;
        }

        fn link_body(&mut self, actor: &OwnedActor) {
            self.linked.push(actor.id().clone());
        }

        fn point_contents(&mut self, _origin: Vec3) -> i32 {
            self.contents
        }

        fn write_water(&mut self, water_level: f32, water_type: i32) {
            self.written_water.push((water_level, water_type));
            self.water.water_level = water_level;
            self.water.water_type = water_type;
        }

        fn water_sound(&mut self, origin: Vec3) {
            self.sounds.push(origin);
        }
    }

    fn motion() -> Q2Motion {
        Q2Motion {
            gravity: 1.0,
            gravity_vector: vec3(0.0, 0.0, -1.0),
            angular_velocity: vec3(0.0, 0.0, 0.0),
        }
    }

    fn body(velocity: Vec3, ground: Option<ActorId>) -> BodyState {
        BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            velocity,
            bounds: Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            },
            ground,
        }
    }

    #[test]
    fn stopped_on_ground() {
        let owner = create_identity_owner("new-toss-stop");
        let actor = owner.owned_actor(owner.actor(1, 1), "q2".to_string());
        let ground_actor = owner.actor(2, 1);
        let mut bodies = HashMap::new();
        bodies.insert(actor.id().clone(), body(vec3(0.0, 0.0, 0.0), Some(ground_actor.clone())));
        let mut live = HashSet::new();
        live.insert(actor.id().clone());
        live.insert(ground_actor.clone());
        let mut host = TestHost {
            bodies,
            live,
            ground_actor: Some(ground_actor),
            edition: Q2MotionEdition::Classic,
            water: Q2NewTossWater {
                water_level: 0.0,
                water_type: 0,
            },
            contents: 0,
            fly_moves: Vec::new(),
            angular: Vec::new(),
            written_water: Vec::new(),
            sounds: Vec::new(),
            linked: Vec::new(),
            triggers: 0,
        };
        let result = step_q2_new_toss(&actor, 0.1, motion(), &Binary64Numeric, &mut host);
        assert_eq!(result, Q2NewTossResult::Stopped);
        assert!(host.fly_moves.is_empty());
    }

    #[test]
    fn moving_body_flies_and_links() {
        let owner = create_identity_owner("new-toss-move");
        let actor = owner.owned_actor(owner.actor(1, 1), "q2".to_string());
        let mut bodies = HashMap::new();
        bodies.insert(actor.id().clone(), body(vec3(10.0, 0.0, 0.0), None));
        let mut live = HashSet::new();
        live.insert(actor.id().clone());
        let mut host = TestHost {
            bodies,
            live,
            ground_actor: None,
            edition: Q2MotionEdition::Classic,
            water: Q2NewTossWater {
                water_level: 0.0,
                water_type: 0,
            },
            contents: 0,
            fly_moves: Vec::new(),
            angular: Vec::new(),
            written_water: Vec::new(),
            sounds: Vec::new(),
            linked: Vec::new(),
            triggers: 0,
        };
        let result = step_q2_new_toss(&actor, 0.1, motion(), &Binary64Numeric, &mut host);
        assert_eq!(result, Q2NewTossResult::Moved);
        assert_eq!(host.fly_moves, vec![0.1]);
        assert_eq!(host.linked.len(), 1);
        assert_eq!(host.triggers, 1);
        let moved = host.body(actor.id()).unwrap();
        assert!(moved.velocity.x >= 0.0);
        assert!(moved.velocity.z != 0.0);
    }

    #[test]
    fn water_sound_emitted_on_entering_water() {
        let owner = create_identity_owner("new-toss-water");
        let actor = owner.owned_actor(owner.actor(1, 1), "q2".to_string());
        let mut bodies = HashMap::new();
        bodies.insert(actor.id().clone(), body(vec3(1.0, 0.0, 0.0), None));
        let mut live = HashSet::new();
        live.insert(actor.id().clone());
        let mut host = TestHost {
            bodies,
            live,
            ground_actor: None,
            edition: Q2MotionEdition::Classic,
            water: Q2NewTossWater {
                water_level: 0.0,
                water_type: 0,
            },
            contents: 32,
            fly_moves: Vec::new(),
            angular: Vec::new(),
            written_water: Vec::new(),
            sounds: Vec::new(),
            linked: Vec::new(),
            triggers: 0,
        };
        let result = step_q2_new_toss(&actor, 0.1, motion(), &Binary64Numeric, &mut host);
        assert_eq!(result, Q2NewTossResult::Moved);
        assert_eq!(host.sounds.len(), 1);
        assert_eq!(host.written_water, vec![(1.0, 32)]);
    }
}
