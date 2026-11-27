// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1/Q2 source host world queries.
//! Port of `src/app/bootstrap/simulation/source-hosts.ts`: actor
//! trace, contents, visibility, area and nearby queries projected
//! over a shared scene-query world, plus the actor-host runtime seam.

use std::cmp::Ordering;

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::numeric::NumericProfile;
use quake_contracts::scene_trace::{
    LeafContentsKind, PointContentsQuery, PointContentsResult, Q1MoveKind, QueryTarget, TraceHit,
    TracePolicy, TraceQuery, TraceResult,
};

use crate::random::SourceRandom;

/// `ActorHostRuntime` in `source-hosts.ts`: the numeric profile,
/// source random stream, clock, and think scheduler handed to
/// `createQ1ActorHost` / `createQ2ActorHost` by the simulation
/// runtime. Live-host seam: the session owns the profile, stream,
/// clock, and scheduler.
pub trait ActorHostRuntime {
    /// `numeric` in `source-hosts.ts`.
    fn numeric(&self) -> &NumericProfile;

    /// `random` in `source-hosts.ts`.
    fn random(&mut self) -> &mut SourceRandom;

    /// `now()` in `source-hosts.ts`: current source time in seconds.
    fn now(&self) -> f64;

    /// `frameSeconds()` in `source-hosts.ts`.
    fn frame_seconds(&self) -> f64;

    /// `schedule(actor, dueSeconds)` in `source-hosts.ts`; `None`
    /// cancels the actor's pending think.
    fn schedule(&mut self, actor: &OwnedActor, due_seconds: Option<f64>);
}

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
pub fn q1_actor_contents(
    world: &dyn SourceWorldScene,
    point: Vec3,
) -> Result<&'static str, String> {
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
pub fn q2_actor_trace(
    world: &dyn SourceWorldScene,
    request: &Q2ActorTraceRequest,
    leaf_contents: SourceLeafContents,
) -> TraceResult {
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
pub fn q2_actor_point_contents(
    world: &dyn SourceWorldScene,
    point: Vec3,
    leaf_contents: SourceLeafContents,
) -> Result<i32, String> {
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
    world.cluster_visible(
        world.leaf_cluster(world.point_leaf(first)),
        world.leaf_cluster(world.point_leaf(second)),
        phs,
    ) && world.areas_connected(
        world.leaf_area(world.point_leaf(first)),
        world.leaf_area(world.point_leaf(second)),
    )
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
    world.areas_connected(
        world.leaf_area(world.point_leaf(first)),
        world.leaf_area(world.point_leaf(second)),
    )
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
                ((body.x - origin.x).powi(2)
                    + (body.y - origin.y).powi(2)
                    + (body.z - origin.z).powi(2))
                .sqrt()
                    <= radius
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
