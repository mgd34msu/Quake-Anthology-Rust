// SPDX-License-Identifier: GPL-2.0-or-later
//! Actor body tracing (`world/collision/body.ts`, box branches).
//! Actor boxes are throwaway models; capsule/model traces go through the
//! Q3 temporary-model trace (`q3/model.ts`, `crate::q3_model`).

use crate::adapt::q2_null_surface;
use crate::cells::FVec3;
use crate::collision::{trace_point, Q1ClipChild, Q1ClipNode, Q1Hull};
use crate::collision2::actor_contents;
use crate::collision2::CollisionFamily;
use crate::q3_model::{source_trace_view, TempModel, TempShape};
use crate::spatial::{ActorCollisionShape, SpatialActor};
use quake_contracts::math::{vec3, Bounds, Plane, Vec3};
use quake_contracts::scene::BspPlane;
use quake_contracts::scene_trace::{
    TraceContact, TraceFields, TraceHit, TracePolicy, TraceQuery, TraceResult,
};
use quake_core::numeric::NumericOperations;

const AXIS_NORMALS: [Vec3; 3] = [
    Vec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    },
    Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    },
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    },
];

fn box_hull(bounds: &Bounds) -> Q1Hull {
    let empty = Q1ClipChild::Contents { value: -1 };
    let clipnodes: Vec<Q1ClipNode> = (0..6)
        .map(|index| {
            let next = if index == 5 {
                Q1ClipChild::Contents { value: -2 }
            } else {
                Q1ClipChild::ClipNode { index: index + 1 }
            };
            Q1ClipNode {
                plane: index as i32,
                children: if index % 2 == 0 {
                    [empty, next]
                } else {
                    [next, empty]
                },
            }
        })
        .collect();
    let planes = vec![
        Plane {
            normal: AXIS_NORMALS[0],
            distance: bounds.max.x,
        },
        Plane {
            normal: AXIS_NORMALS[0],
            distance: bounds.min.x,
        },
        Plane {
            normal: AXIS_NORMALS[1],
            distance: bounds.max.y,
        },
        Plane {
            normal: AXIS_NORMALS[1],
            distance: bounds.min.y,
        },
        Plane {
            normal: AXIS_NORMALS[2],
            distance: bounds.max.z,
        },
        Plane {
            normal: AXIS_NORMALS[2],
            distance: bounds.min.z,
        },
    ];
    Q1Hull {
        planes,
        clipnodes,
        first_clipnode: 0,
        last_clipnode: 5,
        clip_bounds: Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(0.0, 0.0, 0.0),
        },
    }
}

fn moving_bounds(query: &TraceQuery) -> Bounds {
    match &query.shape {
        quake_contracts::scene_trace::TraceShape::Point => Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(0.0, 0.0, 0.0),
        },
        quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
    }
}

fn is_box(collision: &crate::spatial::ActorCollision) -> bool {
    matches!(collision.shape, ActorCollisionShape::Box)
}

/// `traceActorBody` box branches, plus the temporary-model third branch.
pub fn trace_actor_body(
    query: &TraceQuery,
    actor: &SpatialActor,
    numeric: &NumericOperations,
) -> TraceResult {
    let origin = actor.body.state.origin;
    let bounds = actor.body.state.bounds;
    match &query.policy {
        TracePolicy::Q1 { .. }
            if !matches!(
                query.shape,
                quake_contracts::scene_trace::TraceShape::Capsule { .. }
            ) && is_box(&actor.collision) =>
        {
            let moving = moving_bounds(query);
            let expanded = Bounds {
                min: vec3(
                    bounds.min.x - moving.max.x,
                    bounds.min.y - moving.max.y,
                    bounds.min.z - moving.max.z,
                ),
                max: vec3(
                    bounds.max.x - moving.min.x,
                    bounds.max.y - moving.min.y,
                    bounds.max.z - moving.min.z,
                ),
            };
            let local = |p: Vec3| vec3(p.x - origin.x, p.y - origin.y, p.z - origin.z);
            let result = trace_point(&box_hull(&expanded), local(query.start), local(query.end));
            let end = if result.fraction == 1.0 {
                query.end
            } else {
                vec3(
                    result.endpos.x + origin.x,
                    result.endpos.y + origin.y,
                    result.endpos.z + origin.z,
                )
            };
            let hit = if result.fraction < 1.0 || result.startsolid {
                TraceHit::Actor {
                    actor: actor.body.actor.clone(),
                }
            } else {
                TraceHit::None
            };
            let contact = if result.fraction < 1.0 {
                TraceContact::Plane {
                    plane: result.plane.unwrap_or_default(),
                }
            } else {
                TraceContact::None
            };
            TraceResult::Q1 {
                fields: TraceFields {
                    fraction: result.fraction,
                    end,
                    start_solid: result.startsolid,
                    all_solid: result.allsolid,
                    contact,
                    hit,
                },
                in_open: result.in_open,
                in_water: result.in_water,
                source_plane: result.plane.unwrap_or_default(),
                surface_flags: None,
                contents: None,
            }
        }
        TracePolicy::Q2 { .. }
            if !matches!(
                query.shape,
                quake_contracts::scene_trace::TraceShape::Capsule { .. }
            ) && is_box(&actor.collision) =>
        {
            trace_q2_box(query, actor, numeric)
        }
        _ => trace_actor_temp_model(query, actor),
    }
}

/// Third branch of `traceActorBody`: capsule/model actors, capsule query
/// shapes, and Q3 policies go through a throwaway Q3 temporary model.
fn trace_actor_temp_model(query: &TraceQuery, actor: &SpatialActor) -> TraceResult {
    let origin = actor.body.state.origin;
    let bounds = actor.body.state.bounds;
    let model = if matches!(actor.collision.shape, ActorCollisionShape::Capsule) {
        TempModel::new_capsule(bounds)
    } else {
        TempModel::new_box(bounds)
    };
    let mask = match (&query.policy, actor.collision.family) {
        (TracePolicy::Q3 { contents_mask, .. }, CollisionFamily::Q3) => *contents_mask,
        _ => 0x0200_0000,
    };
    let shape = match &query.shape {
        quake_contracts::scene_trace::TraceShape::Point => TempShape::point(),
        quake_contracts::scene_trace::TraceShape::Box { bounds } => {
            TempShape::from_bounds(FVec3::from(bounds.min), FVec3::from(bounds.max), false)
        }
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => {
            TempShape::from_bounds(FVec3::from(bounds.min), FVec3::from(bounds.max), true)
        }
    };
    let result = model.trace_source(query.start, query.end, shape, mask, origin);
    let view = source_trace_view(&result);
    let contents = match (&query.policy, actor.collision.family) {
        (TracePolicy::Q3 { .. }, CollisionFamily::Q3) => result.contents,
        _ => actor_contents(
            actor.collision.family,
            &actor.collision.shape,
            actor.collision.contents,
            actor.collision.dead_monster,
            CollisionFamily::Q3,
        ),
    };
    let hit = if result.fraction < 1.0 || result.start_solid {
        TraceHit::Actor {
            actor: actor.body.actor.clone(),
        }
    } else {
        TraceHit::None
    };
    let contact = match view.contact {
        Some((normal, distance)) => TraceContact::Plane {
            plane: Plane { normal, distance },
        },
        None => TraceContact::None,
    };
    let q3 = TraceResult::Q3 {
        fields: TraceFields {
            fraction: view.fraction,
            end: view.end,
            start_solid: result.start_solid,
            all_solid: result.all_solid,
            contact,
            hit,
        },
        contents,
        surface_flags: 0,
        source_plane: BspPlane {
            plane: Plane {
                normal: vec3(
                    result.plane.normal.x as f32,
                    result.plane.normal.y as f32,
                    result.plane.normal.z as f32,
                ),
                distance: result.plane.distance as f32,
            },
            plane_type: result.plane.plane_type,
            signbits: result.plane.signbits,
        },
    };
    crate::adapt::adapt_trace_result(&q3, &query.policy)
}

fn trace_q2_box(query: &TraceQuery, actor: &SpatialActor, n: &NumericOperations) -> TraceResult {
    let origin = actor.body.state.origin;
    let bounds = actor.body.state.bounds;
    let moving = moving_bounds(query);
    let expanded = Bounds {
        min: vec3(
            bounds.min.x - moving.max.x,
            bounds.min.y - moving.max.y,
            bounds.min.z - moving.max.z,
        ),
        max: vec3(
            bounds.max.x - moving.min.x,
            bounds.max.y - moving.min.y,
            bounds.max.z - moving.min.z,
        ),
    };
    let planes = box_hull(&expanded).planes;
    let mut enter = -1.0f32;
    let mut enter2 = -1.0f32;
    let mut leave = 1.0f32;
    let mut start_out = false;
    let mut get_out = false;
    let mut plane = BspPlane {
        plane: Plane::default(),
        plane_type: 0,
        signbits: 0,
    };
    let mut secondary: Option<BspPlane> = None;
    let stationary = query.start.x == query.end.x
        && query.start.y == query.end.y
        && query.start.z == query.end.z;
    let mut misses = false;
    let leaf_contents_merged = matches!(
        &query.policy,
        TracePolicy::Q2 {
            leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Merged,
            ..
        }
    );
    for (index, current) in planes.iter().enumerate() {
        let axis = if current.normal.x != 0.0 {
            0
        } else if current.normal.y != 0.0 {
            1
        } else {
            2
        };
        let sign = if index % 2 == 0 { 1.0 } else { -1.0 };
        let type_ = if axis == 0 {
            0
        } else if axis == 1 {
            1
        } else {
            2
        };
        let start_c = component(query.start, axis);
        let end_c = component(query.end, axis);
        let distance = if sign > 0.0 {
            component(bounds.max, axis)
        } else {
            -component(bounds.min, axis)
        };
        let d1 = n.multiply(
            n.subtract(
                n.subtract(start_c, origin_component(origin, axis)),
                current.distance,
            ),
            sign,
        );
        let d2 = n.multiply(
            n.subtract(
                n.subtract(end_c, origin_component(origin, axis)),
                current.distance,
            ),
            sign,
        );
        if d1 > 0.0 {
            start_out = true;
        }
        if d2 > 0.0 {
            get_out = true;
        }
        if d1 > 0.0 && (d2 >= 0.03125 || d2 >= d1) {
            misses = true;
            break;
        }
        if d1 <= 0.0 && d2 <= 0.0 {
            continue;
        }
        if d1 > d2 {
            let raw = n.divide(n.subtract(d1, 0.03125), n.subtract(d1, d2));
            let f = if !leaf_contents_merged {
                raw
            } else {
                raw.max(0.0)
            };
            let source_plane = BspPlane {
                plane: Plane {
                    normal: vec3(
                        if axis == 0 { sign } else { 0.0 },
                        if axis == 1 { sign } else { 0.0 },
                        if axis == 2 { sign } else { 0.0 },
                    ),
                    distance,
                },
                plane_type: if sign < 0.0 { type_ + 3 } else { type_ },
                signbits: if sign < 0.0 { 1 << type_ } else { 0 },
            };
            if f > enter {
                enter = f;
                plane = source_plane;
            } else if f > enter2 {
                enter2 = f;
                secondary = Some(source_plane);
            }
        } else {
            leave = leave.min(n.divide(n.add(d1, 0.03125), n.subtract(d1, d2)).min(1.0));
        }
    }
    let start_solid = !misses && !start_out;
    let all_solid = start_solid && !get_out;
    let fraction = if misses {
        1.0
    } else if all_solid && (stationary || leaf_contents_merged) {
        0.0
    } else if start_solid {
        1.0
    } else if enter < leave && enter > -1.0 {
        enter.max(0.0)
    } else {
        1.0
    };
    let contents = if fraction < 1.0 {
        actor_contents(
            actor.collision.family,
            &actor.collision.shape,
            actor.collision.contents,
            actor.collision.dead_monster,
            CollisionFamily::Q2,
        )
    } else {
        0
    };
    let selected_plane = if misses || start_solid || fraction == 1.0 {
        BspPlane {
            plane: Plane::default(),
            plane_type: 0,
            signbits: 0,
        }
    } else {
        plane
    };
    let hit = if fraction < 1.0 || start_solid {
        TraceHit::Actor {
            actor: actor.body.actor.clone(),
        }
    } else {
        TraceHit::None
    };
    let contact = if fraction < 1.0 && !all_solid {
        TraceContact::Plane {
            plane: selected_plane.plane,
        }
    } else {
        TraceContact::None
    };
    TraceResult::Q2 {
        fields: TraceFields {
            fraction,
            end: vec3(
                n.add(
                    query.start.x,
                    n.multiply(fraction, n.subtract(query.end.x, query.start.x)),
                ),
                n.add(
                    query.start.y,
                    n.multiply(fraction, n.subtract(query.end.y, query.start.y)),
                ),
                n.add(
                    query.start.z,
                    n.multiply(fraction, n.subtract(query.end.z, query.start.z)),
                ),
            ),
            start_solid,
            all_solid,
            contact,
            hit,
        },
        contents,
        surface: Some(q2_null_surface()),
        source_plane: selected_plane,
        secondary: secondary
            .filter(|_| fraction != 1.0 && !start_solid)
            .map(|plane| (plane, Some(q2_null_surface()))),
    }
}

fn component(v: Vec3, axis: u8) -> f32 {
    match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

fn origin_component(v: Vec3, axis: u8) -> f32 {
    component(v, axis)
}
