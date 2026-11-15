// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1/Q2 source host world queries.
//! Port of `src/app/bootstrap/simulation/source-hosts.ts`: actor
//! trace, contents, visibility, area and nearby queries projected
//! over a shared scene-query world.

use std::cmp::Ordering;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::{
    LeafContentsKind, PointContentsQuery, PointContentsResult, Q1MoveKind, QueryTarget,
    TraceHit, TracePolicy, TraceQuery, TraceResult,
};

pub trait SourceWorldScene {
    fn trace(&self, query: &TraceQuery) -> TraceResult;

    fn trace_excluding(&self, query: &TraceQuery, excluded: &[ActorId]) -> TraceResult {
        let _ = excluded;
        self.trace(query)
    }

    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult;

    fn point_leaf(&self, point: Vec3) -> i32;

    fn leaf_cluster(&self, leaf: i32) -> i32;

    fn leaf_area(&self, leaf: i32) -> i32;

    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool;

    fn areas_connected(&self, first: i32, second: i32) -> bool;

    fn model_bounds(&self, model: i32) -> Bounds;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1ActorTraceRequest {
    pub start: Vec3,
    pub end: Vec3,
    pub bounds: Bounds,
    pub ignore: Option<ActorId>,
    pub missile: bool,
    pub monsters: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1ActorTraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub normal: Vec3,
    pub actor: Option<ActorId>,
    pub start_solid: bool,
    pub all_solid: bool,
    pub sky: bool,
    pub in_open: bool,
    pub in_water: bool,
}

/// `createQ1ActorHost` trace wrapper.
pub fn q1_actor_trace(
    world: &dyn SourceWorldScene,
    request: &Q1ActorTraceRequest,
    world_actor: Option<ActorId>,
) -> Result<Q1ActorTraceResult, String> {
    let movement = if request.missile {
        Q1MoveKind::Missile
    } else if request.monsters {
        Q1MoveKind::Normal
    } else {
        Q1MoveKind::NoMonsters
    };
    let result = world.trace(&TraceQuery {
        start: request.start,
        end: request.end,
        shape: quake_contracts::scene_trace::TraceShape::Box {
            bounds: request.bounds,
        },
        target: QueryTarget::World,
        policy: TracePolicy::Q1 {
            movement,
            hull: None,
            derived: false,
        },
        pass_actor: request.ignore.clone(),
    });
    let TraceResult::Q1 {
        fields,
        in_open,
        in_water,
        source_plane,
        surface_flags,
        ..
    } = &result
    else {
        return Err("Q1 actor trace returned another source representation".to_string());
    };
    let sky = *surface_flags.as_ref().unwrap_or(&0) & 4 != 0
        || (fields.fraction < 1.0
            && matches!(
                world.point_contents(&PointContentsQuery {
                    point: fields.end,
                    target: QueryTarget::World,
                    policy: TracePolicy::Q1 {
                        movement: Q1MoveKind::Normal,
                        hull: None,
                        derived: false,
                    },
                    pass_actor: request.ignore.clone(),
                }),
                PointContentsResult::Q1 { contents: -6 }
            ));
    let actor = match &fields.hit {
        TraceHit::Actor { actor } => Some(actor.clone()),
        TraceHit::World { .. } => world_actor,
        TraceHit::None => None,
    };
    Ok(Q1ActorTraceResult {
        fraction: fields.fraction,
        end: fields.end,
        normal: source_plane.normal,
        actor,
        start_solid: fields.start_solid,
        all_solid: fields.all_solid,
        sky,
        in_open: *in_open,
        in_water: *in_water,
    })
}

/// `createQ1ActorHost` contents wrapper.
pub fn q1_actor_contents(world: &dyn SourceWorldScene, point: Vec3) -> Result<&'static str, String> {
    let result = world.point_contents(&PointContentsQuery {
        point,
        target: QueryTarget::World,
        policy: TracePolicy::Q1 {
            movement: Q1MoveKind::Normal,
            hull: None,
            derived: false,
        },
        pass_actor: None,
    });
    let PointContentsResult::Q1 { contents } = result else {
        return Err("Q1 actor contents returned another source representation".to_string());
    };
    Ok(match contents {
        -2 => "solid",
        -3 => "water",
        -4 => "slime",
        -5 => "lava",
        -6 => "sky",
        _ => "empty",
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLeafContents {
    Stored,
    Merged,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2ActorTraceRequest {
    pub start: Vec3,
    pub end: Vec3,
    pub bounds: Option<Bounds>,
    pub mask: i32,
    pub ignore: Option<ActorId>,
    pub exclude: Vec<ActorId>,
}

/// `createQ2ActorHost` trace wrapper.
pub fn q2_actor_trace(world: &dyn SourceWorldScene, request: &Q2ActorTraceRequest, leaf_contents: SourceLeafContents) -> TraceResult {
    let leaf_contents = match leaf_contents {
        SourceLeafContents::Stored => LeafContentsKind::Stored,
        SourceLeafContents::Merged => LeafContentsKind::Merged,
    };
    let query = TraceQuery {
        start: request.start,
        end: request.end,
        shape: request
            .bounds
            .map(|bounds| quake_contracts::scene_trace::TraceShape::Box { bounds })
            .unwrap_or(quake_contracts::scene_trace::TraceShape::Point),
        target: QueryTarget::World,
        policy: TracePolicy::Q2 {
            contents_mask: request.mask,
            leaf_contents,
        },
        pass_actor: request.ignore.clone(),
    };
    if request.exclude.is_empty() {
        world.trace(&query)
    } else {
        world.trace_excluding(&query, &request.exclude)
    }
}

/// `createQ2ActorHost` contents wrapper.
pub fn q2_actor_point_contents(world: &dyn SourceWorldScene, point: Vec3, leaf_contents: SourceLeafContents) -> Result<i32, String> {
    let kind = match leaf_contents {
        SourceLeafContents::Stored => LeafContentsKind::Stored,
        SourceLeafContents::Merged => LeafContentsKind::Merged,
    };
    let result = world.point_contents(&PointContentsQuery {
        point,
        target: QueryTarget::World,
        policy: TracePolicy::Q2 {
            contents_mask: -1,
            leaf_contents: kind,
        },
        pass_actor: None,
    });
    let PointContentsResult::Q2 { stored, merged } = result else {
        return Err("Q2 actor contents returned another source representation".to_string());
    };
    Ok(match leaf_contents {
        SourceLeafContents::Stored => stored,
        SourceLeafContents::Merged => merged,
    })
}

fn q2_visible(world: &dyn SourceWorldScene, first: Vec3, second: Vec3, phs: bool) -> bool {
    world.cluster_visible(world.leaf_cluster(world.point_leaf(first)), world.leaf_cluster(world.point_leaf(second)), phs)
        && world.areas_connected(world.leaf_area(world.point_leaf(first)), world.leaf_area(world.point_leaf(second)))
}

/// `Q2FoundationHost.inPvs`.
pub fn q2_actor_in_pvs(world: &dyn SourceWorldScene, first: Vec3, second: Vec3) -> bool {
    q2_visible(world, first, second, false)
}

/// `Q2FoundationHost.inPhs`.
pub fn q2_actor_in_phs(world: &dyn SourceWorldScene, first: Vec3, second: Vec3) -> bool {
    q2_visible(world, first, second, true)
}

/// `Q2FoundationHost.areasConnected` from points.
pub fn q2_actor_areas_connected(world: &dyn SourceWorldScene, first: Vec3, second: Vec3) -> bool {
    world.areas_connected(world.leaf_area(world.point_leaf(first)), world.leaf_area(world.point_leaf(second)))
}

/// `Q2FoundationHost.nearby`: actors with bodies near the origin,
/// in caller-supplied source order.
pub fn q2_actor_nearby(
    actors: &[ActorId],
    body_origin: &dyn Fn(&ActorId) -> Option<Vec3>,
    origin: Vec3,
    radius: f32,
    source_order: &dyn Fn(&ActorId, &ActorId) -> Ordering,
) -> Vec<ActorId> {
    let mut result: Vec<ActorId> = actors
        .iter()
        .filter(|actor| {
            body_origin(actor).is_some_and(|body| {
                ((body.x - origin.x).powi(2) + (body.y - origin.y).powi(2) + (body.z - origin.z).powi(2)).sqrt() <= radius
            })
        })
        .cloned()
        .collect();
    result.sort_by(source_order);
    result
}

/// `Q2FoundationHost.inlineModelBounds`.
pub fn q2_actor_inline_model_bounds(world: &dyn SourceWorldScene, model: i32) -> Bounds {
    world.model_bounds(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Plane};
    use quake_contracts::scene::BspPlane;
    use quake_contracts::scene_trace::{TraceFields, TraceHit};

    struct World {
        contents: i32,
    }

    impl SourceWorldScene for World {
        fn trace(&self, query: &TraceQuery) -> TraceResult {
            TraceResult::Q1 {
                fields: TraceFields {
                    fraction: 0.5,
                    end: query.end,
                    start_solid: false,
                    all_solid: false,
                    contact: quake_contracts::scene_trace::TraceContact::Plane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 0.0,
                        },
                    },
                    hit: TraceHit::World { model: 0 },
                },
                in_open: true,
                in_water: false,
                source_plane: Plane {
                    normal: vec3(0.0, 0.0, 1.0),
                    distance: 0.0,
                },
                surface_flags: Some(0),
                contents: None,
            }
        }

        fn point_contents(&self, _query: &PointContentsQuery) -> PointContentsResult {
            PointContentsResult::Q1 { contents: self.contents }
        }

        fn point_leaf(&self, _point: Vec3) -> i32 { 0 }
        fn leaf_cluster(&self, _leaf: i32) -> i32 { 0 }
        fn leaf_area(&self, _leaf: i32) -> i32 { 0 }
        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool { true }
        fn areas_connected(&self, _first: i32, _second: i32) -> bool { true }
        fn model_bounds(&self, _model: i32) -> Bounds { Bounds { min: vec3(0.0, 0.0, 0.0), max: vec3(0.0, 0.0, 0.0) } }
    }

    #[test]
    fn q1_trace_detects_sky_contents() {
        let world = World { contents: -6 };
        let result = q1_actor_trace(
            &world,
            &Q1ActorTraceRequest {
                start: vec3(0.0, 0.0, 0.0),
                end: vec3(10.0, 0.0, 0.0),
                bounds: Bounds { min: vec3(0.0, 0.0, 0.0), max: vec3(1.0, 1.0, 1.0) },
                ignore: None,
                missile: false,
                monsters: false,
            },
            None,
        )
        .unwrap();
        assert!(result.sky);
    }

    #[test]
    fn q1_contents_names() {
        let world = World { contents: -3 };
        assert_eq!(q1_actor_contents(&world, vec3(0.0, 0.0, 0.0)).unwrap(), "water");
    }

    #[test]
    fn q2_nearby_uses_radius_and_order() {
        let owner = quake_contracts::identity::create_identity_owner("source-host-nearby");
        let near = owner.actor(1, 1);
        let far = owner.actor(2, 1);
        let actors = vec![far.clone(), near.clone()];
        let result = q2_actor_nearby(
            &actors,
            &|actor| if actor.equals(&near) { Some(vec3(1.0, 0.0, 0.0)) } else { Some(vec3(10.0, 0.0, 0.0)) },
            vec3(0.0, 0.0, 0.0),
            2.0,
            &|first, second| first.slot().cmp(&second.slot()),
        );
        assert_eq!(result, vec![near]);
    }
}
