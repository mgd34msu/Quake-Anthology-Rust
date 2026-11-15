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

#[path = "actor_goldens.rs"]
#[allow(dead_code)]
mod actor_goldens;

#[path = "actor2_goldens.rs"]
#[allow(dead_code)]
mod actor2_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::numeric::NumericProfile;

    fn num(value: f32) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        format!("{}", value as f64)
    }

    fn result_string(result: &TraceResult) -> String {
        let fields = result.fields();
        let base = format!(
            "fraction={},allSolid={},startSolid={},hit={}",
            num(fields.fraction),
            fields.all_solid,
            fields.start_solid,
            match fields.hit {
                TraceHit::None => "none",
                TraceHit::World { .. } => "world",
                TraceHit::Actor { .. } => "actor",
            }
        );
        match result {
            TraceResult::Q1 {
                in_open, in_water, ..
            } => format!(
                "{base},inOpen={in_open},inWater={in_water},contact={},end={},{},{}",
                match fields.contact {
                    TraceContact::Plane { .. } => "plane",
                    TraceContact::None => "none",
                },
                num(fields.end.x),
                num(fields.end.y),
                num(fields.end.z)
            ),
            TraceResult::Q2 {
                contents,
                surface,
                secondary,
                ..
            } => format!(
                "{base},contents={contents},surface={},secondary={}",
                if surface.is_none() { "null" } else { "set" },
                if secondary.is_none() { "null" } else { "set" }
            ),
            _ => base,
        }
    }

    fn test_actor(owner: &quake_contracts::identity::IdentityOwner) -> SpatialActor {
        use crate::body::{BodyState, LinkedBody};
        let origin = vec3(0.0, 0.0, 0.0);
        SpatialActor {
            body: LinkedBody {
                actor: owner.actor(1, 1),
                state: BodyState {
                    origin,
                    angles: vec3(0.0, 0.0, 0.0),
                    velocity: vec3(0.0, 0.0, 0.0),
                    bounds: Bounds {
                        min: vec3(-2.0, -2.0, -2.0),
                        max: vec3(2.0, 2.0, 2.0),
                    },
                    ground: None,
                },
                absolute_bounds: Bounds {
                    min: vec3(-2.0, -2.0, -2.0),
                    max: vec3(2.0, 2.0, 2.0),
                },
                link_count: 1,
            },
            collision: crate::spatial::ActorCollision {
                family: CollisionFamily::Q1,
                shape: ActorCollisionShape::Box,
                contents: -2,
                owner: None,
                q3_owner: None,
                role: crate::spatial::CollisionRole::Solid,
                monster: false,
                dead_monster: false,
                q1_corpse: false,
            },
        }
    }

    fn run_case(case: &actor_goldens::ActorCase) -> Vec<(String, String)> {
        let owner = create_identity_owner("actor-test");
        let numeric = NumericOperations::new(NumericProfile::q3_binary32());
        let mut out = Vec::new();
        match case.name {
            "q1" => {
                let q1_policy = TracePolicy::Q1 {
                    movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
                    hull: None,
                    derived: false,
                };
                for (key, start, end) in [
                    ("q1-box-hit", vec3(-8.0, 0.0, 0.0), vec3(8.0, 0.0, 0.0)),
                    ("q1-box-miss", vec3(-8.0, 10.0, 0.0), vec3(8.0, 10.0, 0.0)),
                    ("q1-box-inside", vec3(0.0, 0.0, 0.0), vec3(8.0, 0.0, 0.0)),
                ] {
                    let query = TraceQuery {
                        start,
                        end,
                        shape: quake_contracts::scene_trace::TraceShape::Point,
                        target: quake_contracts::scene_trace::QueryTarget::World,
                        policy: q1_policy.clone(),
                        pass_actor: None,
                    };
                    out.push((
                        key.to_string(),
                        result_string(&trace_actor_body(&query, &test_actor(&owner), &numeric)),
                    ));
                }
            }
            "q2" => {
                let q2_policy = TracePolicy::Q2 {
                    contents_mask: 0x1,
                    leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Stored,
                };
                for (key, start, end) in [
                    ("q2-box-hit", vec3(-8.0, 0.0, 0.0), vec3(8.0, 0.0, 0.0)),
                    ("q2-box-miss", vec3(-8.0, 10.0, 0.0), vec3(8.0, 10.0, 0.0)),
                ] {
                    let query = TraceQuery {
                        start,
                        end,
                        shape: quake_contracts::scene_trace::TraceShape::Point,
                        target: quake_contracts::scene_trace::QueryTarget::World,
                        policy: q2_policy.clone(),
                        pass_actor: None,
                    };
                    out.push((
                        key.to_string(),
                        result_string(&trace_actor_body(&query, &test_actor(&owner), &numeric)),
                    ));
                }
            }
            _ => panic!("unknown case {}", case.name),
        }
        out
    }

    #[test]
    fn actor_trace_match_oracle() {
        for &case in actor_goldens::ACTOR_CASES {
            let got = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(got, expected, "actor case {}", case.name);
        }
    }

    /// Actor builder for the capsule/model oracle cases (family + shape +
    /// contents vary per case, mirroring `/tmp/actor2_golden.ts`).
    fn test_actor2(
        owner: &quake_contracts::identity::IdentityOwner,
        family: CollisionFamily,
        shape: ActorCollisionShape,
        contents: i32,
    ) -> SpatialActor {
        use crate::body::{BodyState, LinkedBody};
        let origin = vec3(0.0, 0.0, 0.0);
        SpatialActor {
            body: LinkedBody {
                actor: owner.actor(1, 1),
                state: BodyState {
                    origin,
                    angles: vec3(0.0, 0.0, 0.0),
                    velocity: vec3(0.0, 0.0, 0.0),
                    bounds: Bounds {
                        min: vec3(-2.0, -2.0, -2.0),
                        max: vec3(2.0, 2.0, 2.0),
                    },
                    ground: None,
                },
                absolute_bounds: Bounds {
                    min: vec3(-2.0, -2.0, -2.0),
                    max: vec3(2.0, 2.0, 2.0),
                },
                link_count: 1,
            },
            collision: crate::spatial::ActorCollision {
                family,
                shape,
                contents,
                owner: None,
                q3_owner: None,
                role: crate::spatial::CollisionRole::Solid,
                monster: false,
                dead_monster: false,
                q1_corpse: false,
            },
        }
    }

    fn result_string2(result: &TraceResult) -> String {
        let fields = result.fields();
        let base = format!(
            "fraction={},allSolid={},startSolid={},hit={}",
            num(fields.fraction),
            fields.all_solid,
            fields.start_solid,
            match fields.hit {
                TraceHit::None => "none",
                TraceHit::World { .. } => "world",
                TraceHit::Actor { .. } => "actor",
            }
        );
        match result {
            TraceResult::Q1 {
                in_open, in_water, ..
            } => format!(
                "{base},inOpen={in_open},inWater={in_water},contact={},end={},{},{}",
                match fields.contact {
                    TraceContact::Plane { .. } => "plane",
                    TraceContact::None => "none",
                },
                num(fields.end.x),
                num(fields.end.y),
                num(fields.end.z)
            ),
            TraceResult::Q2 {
                contents,
                surface,
                secondary,
                ..
            } => format!(
                "{base},contents={contents},surface={},secondary={}",
                if surface.is_none() { "null" } else { "set" },
                if secondary.is_none() { "null" } else { "set" }
            ),
            TraceResult::Q3 {
                contents,
                surface_flags,
                ..
            } => format!("{base},contents={contents},surfaceFlags={surface_flags}"),
        }
    }

    #[test]
    fn actor_capsule_match_oracle() {
        use quake_contracts::scene_trace::{Q1MoveKind, TraceShape};
        let owner = create_identity_owner("actor2-test");
        let numeric = NumericOperations::new(NumericProfile::q3_binary32());
        let q1_policy = TracePolicy::Q1 {
            movement: Q1MoveKind::Normal,
            hull: None,
            derived: false,
        };
        let q3_policy = TracePolicy::Q3 {
            contents_mask: 0x0200_0000,
            curves: false,
            player_curve_clip: false,
        };
        let capsule1 = TraceShape::Capsule {
            bounds: Bounds {
                min: vec3(-1.0, -1.0, -1.0),
                max: vec3(1.0, 1.0, 1.0),
            },
        };
        let box1 = TraceShape::Box {
            bounds: Bounds {
                min: vec3(-1.0, -1.0, -1.0),
                max: vec3(1.0, 1.0, 1.0),
            },
        };
        let cases: &[(&str, TraceQuery, CollisionFamily, ActorCollisionShape, i32)] = &[
            (
                "q1-capsule-box-hit",
                TraceQuery {
                    start: vec3(-8.0, 0.0, 0.0),
                    end: vec3(8.0, 0.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Box,
                -2,
            ),
            (
                "q1-capsule-box-miss",
                TraceQuery {
                    start: vec3(-8.0, 10.0, 0.0),
                    end: vec3(8.0, 10.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Box,
                -2,
            ),
            (
                "q1-capsule-box-stationary",
                TraceQuery {
                    start: vec3(0.0, 0.0, 0.0),
                    end: vec3(0.0, 0.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Box,
                -2,
            ),
            (
                "q1-point-capsule-hit",
                TraceQuery {
                    start: vec3(-8.0, 0.0, 0.0),
                    end: vec3(8.0, 0.0, 0.0),
                    shape: TraceShape::Point,
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Capsule,
                -2,
            ),
            (
                "q1-box-capsule-hit",
                TraceQuery {
                    start: vec3(-8.0, 0.0, 0.0),
                    end: vec3(8.0, 0.0, 0.0),
                    shape: box1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Capsule,
                -2,
            ),
            (
                "q1-capsule-capsule-hit",
                TraceQuery {
                    start: vec3(-8.0, 0.0, 0.0),
                    end: vec3(8.0, 0.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Capsule,
                -2,
            ),
            (
                "q1-capsule-capsule-stationary",
                TraceQuery {
                    start: vec3(0.0, 0.0, 0.0),
                    end: vec3(0.0, 0.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Capsule,
                -2,
            ),
            (
                "q1-point-capsule-stationary",
                TraceQuery {
                    start: vec3(0.0, 0.0, 0.0),
                    end: vec3(0.0, 0.0, 0.0),
                    shape: TraceShape::Point,
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q1_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Capsule,
                -2,
            ),
            (
                "q3-capsule-box-hit",
                TraceQuery {
                    start: vec3(-8.0, 0.0, 0.0),
                    end: vec3(8.0, 0.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q3_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q1,
                ActorCollisionShape::Box,
                -2,
            ),
            (
                "q3-capsule-capsule-hit",
                TraceQuery {
                    start: vec3(-8.0, 0.0, 0.0),
                    end: vec3(8.0, 0.0, 0.0),
                    shape: capsule1.clone(),
                    target: quake_contracts::scene_trace::QueryTarget::World,
                    policy: q3_policy.clone(),
                    pass_actor: None,
                },
                CollisionFamily::Q3,
                ActorCollisionShape::Capsule,
                0x0200_0000,
            ),
        ];
        let expected: Vec<(String, String)> = actor2_goldens::ACTOR2_CASES[0]
            .obs
            .iter()
            .map(|obs| (obs.key.to_string(), obs.value.to_string()))
            .collect();
        let got: Vec<(String, String)> = cases
            .iter()
            .map(|(key, query, family, shape, contents)| {
                let actor = test_actor2(&owner, *family, shape.clone(), *contents);
                (
                    key.to_string(),
                    result_string2(&trace_actor_body(query, &actor, &numeric)),
                )
            })
            .collect();
        assert_eq!(got, expected, "actor2 cases");
    }
}
