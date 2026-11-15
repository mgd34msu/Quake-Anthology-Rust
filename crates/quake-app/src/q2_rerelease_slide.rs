// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease fly move adapter.
//! Port of `createQ2RereleaseFlyMove` from
//! `src/app/bootstrap/simulation/q2-rerelease-slide.ts`: the shared
//! rererelease `PM_StepSlideMove_Generic` movement is exposed through
//! a live body host, with impacts after all bumps in first-contact
//! order.

use quake_contracts::identity::{same_actor, ActorId, OwnedActor};
use quake_contracts::math::{vec3, Plane, Vec3, ZERO_VEC3};
use quake_contracts::numeric::NumericOperations;
use quake_contracts::scene::BspPlane;
use quake_contracts::scene_trace::{
    Q2SurfaceInfo, TraceContact, TraceFields, TraceHit, TraceResult,
};
use quake_movement::q2_math::{Edition, MovementMath};
use quake_movement::q2_rerelease::{step_slide_move_generic, RereleaseMovementContext, TouchList};
use quake_movement::q2_types::{plane, CplaneT, CsurfaceT, MovementEntity, TraceT};
use quake_movement::q2_types::Vec3 as SourceVec3;
use quake_world::body::BodyState;

pub trait Q2RereleaseFlyMoveHost {
    fn body(&self, actor: &ActorId) -> Option<BodyState>;

    fn is_live(&self, actor: &ActorId) -> bool;

    fn write_body(&mut self, actor: &OwnedActor, body: BodyState);

    fn trace(&mut self, start: Vec3, end: Vec3, bounds: quake_contracts::math::Bounds) -> TraceResult;

    fn hit_actor(&self, trace: &TraceResult) -> Option<ActorId>;

    fn impact(&mut self, trace: &TraceResult);

    fn take_kill_velocity(&mut self) -> bool;
}

pub struct Q2RereleaseFlyMove<N: NumericOperations> {
    numeric: N,
    context: RereleaseMovementContext,
}

fn source_vector(value: Vec3) -> SourceVec3 {
    [value.x as f64, value.y as f64, value.z as f64]
}

fn vector(value: SourceVec3) -> Vec3 {
    vec3(value[0] as f32, value[1] as f32, value[2] as f32)
}

fn source_plane(value: &BspPlane) -> CplaneT {
    CplaneT {
        normal: source_vector(value.plane.normal),
        dist: value.plane.distance as f64,
        kind: value.plane_type,
        signbits: value.signbits,
    }
}

fn scene_plane(value: &CplaneT) -> BspPlane {
    BspPlane {
        plane: Plane {
            normal: vector(value.normal),
            distance: value.dist as f32,
        },
        plane_type: value.kind,
        signbits: value.signbits,
    }
}

fn source_surface(value: Option<Q2SurfaceInfo>) -> Option<CsurfaceT> {
    value.map(|surface| CsurfaceT {
        name: surface.name,
        flags: surface.flags,
        value: surface.value,
        material: surface.material,
    })
}

fn scene_surface(value: Option<CsurfaceT>) -> Option<Q2SurfaceInfo> {
    value.map(|surface| Q2SurfaceInfo {
        name: surface.name,
        flags: surface.flags,
        value: surface.value,
        material: surface.material,
    })
}

fn dummy_trace() -> TraceT {
    TraceT {
        all_solid: false,
        start_solid: false,
        fraction: 1.0,
        end_pos: [0.0, 0.0, 0.0],
        plane: plane(),
        surface: None,
        contents: 0,
        ent: None,
        plane2: plane(),
        surface2: None,
        source: TraceResult::Q2 {
            fields: TraceFields {
                fraction: 1.0,
                end: ZERO_VEC3,
                start_solid: false,
                all_solid: false,
                contact: TraceContact::None,
                hit: TraceHit::None,
            },
            contents: 0,
            surface: None,
            source_plane: BspPlane::default(),
            secondary: None,
        },
    }
}

fn canonical_hit(
    hit: &TraceHit,
    entities: &mut Vec<MovementEntity>,
) -> Option<MovementEntity> {
    if *hit == TraceHit::None {
        return None;
    }
    let existing = entities.iter().find(|candidate| match (candidate, hit) {
        (TraceHit::World { model: candidate }, TraceHit::World { model: other }) => {
            candidate == other
        }
        (TraceHit::Actor { actor: candidate }, TraceHit::Actor { actor: other }) => {
            same_actor(candidate, other)
        }
        _ => false,
    });
    if let Some(existing) = existing {
        return Some(existing.clone());
    }
    entities.push(hit.clone());
    Some(hit.clone())
}

impl<N: NumericOperations> Q2RereleaseFlyMove<N> {
    pub fn new(numeric: N) -> Self {
        Self {
            numeric,
            context: RereleaseMovementContext::default(),
        }
    }

    pub fn fly_move(
        &mut self,
        actor: &OwnedActor,
        elapsed: f64,
        host: &mut dyn Q2RereleaseFlyMoveHost,
    ) -> Result<(), String> {
        let actor_id = actor.id().clone();
        let Some(mut body) = host.body(&actor_id) else {
            return Ok(());
        };
        if !host.is_live(&actor_id) {
            return Ok(());
        }
        body.ground = None;
        host.write_body(actor, body.clone());

        let origin = source_vector(body.origin);
        let velocity = source_vector(body.velocity);
        let mins = source_vector(body.bounds.min);
        let maxs = source_vector(body.bounds.max);
        let mut touch = TouchList::default();
        let mut entities: Vec<MovementEntity> = Vec::new();
        let mut non_q2 = false;

        let math = MovementMath::new(&self.numeric, Edition::Rerelease);
        let mut trace = |start: SourceVec3, entity_mins: SourceVec3, entity_maxs: SourceVec3, end: SourceVec3| -> TraceT {
            let current = host.body(&actor_id);
            if let Some(current) = current {
                host.write_body(
                    actor,
                    BodyState {
                        origin: vector(origin),
                        velocity: vector(velocity),
                        ..current
                    },
                );
            }
            let result = host.trace(
                vector(start),
                vector(end),
                quake_contracts::math::Bounds {
                    min: vector(entity_mins),
                    max: vector(entity_maxs),
                },
            );
            let TraceResult::Q2 {
                fields,
                contents,
                surface,
                source_plane: primary_plane,
                secondary,
            } = result
            else {
                non_q2 = true;
                return dummy_trace();
            };
            let secondary_value = secondary.clone();
            let secondary_plane = secondary_value
                .as_ref()
                .map(|(plane, _)| source_plane(plane))
                .unwrap_or_else(plane);
            let secondary_surface = secondary_value
                .clone()
                .and_then(|(_, surface)| source_surface(surface));
            TraceT {
                all_solid: fields.all_solid,
                start_solid: fields.start_solid,
                fraction: fields.fraction as f64,
                end_pos: source_vector(fields.end),
                plane: source_plane(&primary_plane),
                surface: source_surface(surface.clone()),
                contents,
                ent: canonical_hit(&fields.hit, &mut entities),
                plane2: secondary_plane,
                surface2: secondary_surface,
                source: TraceResult::Q2 {
                    fields,
                    contents,
                    surface,
                    source_plane: primary_plane,
                    secondary: secondary_value,
                },
            }
        };

        let (next_origin, next_velocity) = step_slide_move_generic(
            origin,
            velocity,
            elapsed,
            mins,
            maxs,
            &math,
            &mut touch,
            false,
            &mut trace,
            &mut self.context,
        );
        if non_q2 {
            return Err("Rerelease sliding requires Q2 trace fields".to_string());
        }

        let Some(mut moved) = host.body(&actor_id) else {
            return Ok(());
        };
        if !host.is_live(&actor_id) {
            return Ok(());
        }
        moved.origin = vector(next_origin);
        moved.velocity = vector(next_velocity);
        host.write_body(actor, moved);

        for contact in touch.traces {
            if !host.is_live(&actor_id) {
                return Ok(());
            }
            let TraceResult::Q2 {
                fields,
                contents,
                surface: _,
                source_plane: _,
                secondary,
            } = &contact.source
            else {
                return Err("Rerelease contact lost its source trace".to_string());
            };
            let selected_plane = scene_plane(&contact.plane);
            let result = TraceResult::Q2 {
                fields: TraceFields {
                    fraction: fields.fraction,
                    end: fields.end,
                    start_solid: fields.start_solid,
                    all_solid: fields.all_solid,
                    contact: match fields.contact {
                        TraceContact::None => TraceContact::None,
                        TraceContact::Plane { .. } => TraceContact::Plane {
                            plane: selected_plane.plane,
                        },
                    },
                    hit: fields.hit.clone(),
                },
                contents: *contents,
                surface: scene_surface(contact.surface.clone()),
                source_plane: selected_plane,
                secondary: secondary.clone(),
            };
            let Some(other) = host.hit_actor(&result) else {
                continue;
            };
            if !host.is_live(&other) {
                continue;
            }
            let Some(mut current) = host.body(&actor_id) else {
                return Ok(());
            };
            if selected_plane.plane.normal.z as f64 > self.numeric.store(0.7) {
                current.ground = Some(other);
            }
            host.write_body(actor, current);
            host.impact(&result);
            if !host.is_live(&actor_id) {
                return Ok(());
            }
            if host.take_kill_velocity() {
                let Some(mut after_impact) = host.body(&actor_id) else {
                    return Ok(());
                };
                after_impact.velocity = ZERO_VEC3;
                host.write_body(actor, after_impact);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Bounds;
    use quake_contracts::numeric::Binary64Numeric;
    use std::collections::{HashMap, HashSet};

    struct TestHost {
        bodies: HashMap<ActorId, BodyState>,
        live: HashSet<ActorId>,
        ground_actor: ActorId,
        impacts: Vec<TraceResult>,
    }

    impl Q2RereleaseFlyMoveHost for TestHost {
        fn body(&self, actor: &ActorId) -> Option<BodyState> {
            self.bodies.get(actor).cloned()
        }

        fn is_live(&self, actor: &ActorId) -> bool {
            self.live.contains(actor)
        }

        fn write_body(&mut self, actor: &OwnedActor, body: BodyState) {
            self.bodies.insert(actor.id().clone(), body);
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
                    hit: TraceHit::Actor {
                        actor: self.ground_actor.clone(),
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

        fn impact(&mut self, trace: &TraceResult) {
            self.impacts.push(trace.clone());
        }

        fn take_kill_velocity(&mut self) -> bool {
            false
        }
    }

    fn body() -> BodyState {
        BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: ZERO_VEC3,
            velocity: vec3(10.0, 0.0, 0.0),
            bounds: Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            },
            ground: None,
        }
    }

    #[test]
    fn fly_move_updates_body_ground_and_impacts() {
        let owner = create_identity_owner("q2-rerelease-slide");
        let actor = owner.owned_actor(owner.actor(1, 1), "q2".to_string());
        let ground_actor = owner.actor(2, 1);
        let mut bodies = HashMap::new();
        bodies.insert(actor.id().clone(), body());
        let mut live = HashSet::new();
        live.insert(actor.id().clone());
        live.insert(ground_actor.clone());
        let mut host = TestHost {
            bodies,
            live,
            ground_actor,
            impacts: Vec::new(),
        };
        let mut fly = Q2RereleaseFlyMove::new(Binary64Numeric);
        fly.fly_move(&actor, 0.1, &mut host).unwrap();
        let moved = host.body(actor.id()).unwrap();
        assert_eq!(moved.origin.x, 1.0);
        assert_eq!(moved.velocity, vec3(10.0, 0.0, 0.0));
        assert!(host.ground_actor.equals(&moved.ground.unwrap()));
        assert!(!host.impacts.is_empty());
    }

    #[test]
    fn missing_body_is_noop() {
        let owner = create_identity_owner("q2-rerelease-slide-missing");
        let actor = owner.owned_actor(owner.actor(1, 1), "q2".to_string());
        let mut host = TestHost {
            bodies: HashMap::new(),
            live: HashSet::new(),
            ground_actor: owner.actor(2, 1),
            impacts: Vec::new(),
        };
        let mut fly = Q2RereleaseFlyMove::new(Binary64Numeric);
        assert!(fly.fly_move(&actor, 0.1, &mut host).is_ok());
        assert!(host.impacts.is_empty());
    }
}
