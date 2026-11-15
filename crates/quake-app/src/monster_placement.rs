// SPDX-License-Identifier: GPL-2.0-or-later
//! Nearby monster placement.
//! Port of `nearbyMonsterPlacement` from
//! `src/app/bootstrap/simulation/monster-placement.ts`: keep the
//! authored encounter reachable by its original hull while fitting
//! the selected hull.

use std::collections::HashSet;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene_trace::{
    Q1MoveKind, TraceContact, TraceHit, TracePolicy, TraceQuery, TraceResult, TraceShape,
};
use quake_world::body::BodyState;
use quake_world::placement_offsets::offsets_within;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterLocomotion {
    Walk,
    Fly,
    Swim,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredMonsterPlacement {
    pub origin: Vec3,
    pub bounds: Bounds,
    pub locomotion: MonsterLocomotion,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NearbyMonsterPlacement {
    pub origin: Vec3,
    pub ground: Option<ActorId>,
}

fn set_shape(query: &TraceQuery, start: Vec3, end: Vec3, shape: TraceShape) -> TraceQuery {
    TraceQuery {
        start,
        end,
        shape,
        ..query.clone()
    }
}

fn box_shape(bounds: Bounds) -> TraceShape {
    TraceShape::Box { bounds }
}

fn contact_normal_z(result: &TraceResult) -> f32 {
    match &result.fields().contact {
        TraceContact::Plane { plane } => plane.normal.z,
        TraceContact::None => 0.0,
    }
}

fn hit_actor(result: &TraceResult) -> Option<ActorId> {
    match &result.fields().hit {
        TraceHit::Actor { actor } => Some(actor.clone()),
        _ => None,
    }
}

fn is_world_hit(result: &TraceResult) -> bool {
    matches!(result.fields().hit, TraceHit::World { .. })
}

fn reachable(
    query: &TraceQuery,
    trace: &dyn Fn(&TraceQuery) -> TraceResult,
    blocked_by: Option<&dyn Fn(&ActorId)>,
    source_origin: Vec3,
    authored_bounds: Bounds,
    end: Vec3,
) -> bool {
    let route = route_trace(
        query,
        trace,
        blocked_by,
        source_origin,
        end,
        box_shape(authored_bounds),
    );
    if route.fields().all_solid || route.fields().fraction != 1.0 {
        return false;
    }
    if !route.fields().start_solid {
        return true;
    }

    // Authored hulls can overlap a wall: require a clear center route
    // and a full-hull exit.
    let center = route_trace(
        query,
        trace,
        blocked_by,
        source_origin,
        end,
        TraceShape::Point,
    );
    let exit = route_trace(query, trace, blocked_by, end, end, box_shape(authored_bounds));
    !center.fields().start_solid
        && !center.fields().all_solid
        && center.fields().fraction == 1.0
        && !exit.fields().start_solid
        && !exit.fields().all_solid
}

fn route_trace(
    query: &TraceQuery,
    trace: &dyn Fn(&TraceQuery) -> TraceResult,
    blocked_by: Option<&dyn Fn(&ActorId)>,
    start: Vec3,
    end: Vec3,
    shape: TraceShape,
) -> TraceResult {
    let mut next = set_shape(query, start, end, shape);
    if let TracePolicy::Q1 { movement, .. } = &mut next.policy {
        *movement = Q1MoveKind::NoMonsters;
    }
    let result = trace(&next);
    if result.fields().fraction < 1.0 {
        if let Some(actor) = hit_actor(&result) {
            if let Some(blocked_by) = blocked_by {
                blocked_by(&actor);
            }
        }
    }
    result
}

/// `preservesAuthoredQ1Placement` map/definition gate: official Q1 maps
/// with a classic or rerelease id1 monster definition.
pub fn q1_placement_gate(
    entities_provider: &str,
    definition_provider: &str,
    map_content: &str,
    definition_content: &str,
    geometry_content: &str,
    authored_present: bool,
) -> bool {
    entities_provider == "q1:official"
        && (definition_provider == "q1:monsters/classic/id1"
            || definition_provider == "q1:monsters/rerelease/id1")
        && map_content == definition_content
        && geometry_content == definition_content
        && authored_present
}

/// `preservesAuthoredQ2Placement` map/definition gate: official classic Q2.
pub fn q2_placement_gate(
    entities_provider: &str,
    definition_provider: &str,
    map_content: &str,
    definition_content: &str,
    geometry_content: &str,
    edition: &str,
    authored_present: bool,
    native_present: bool,
) -> bool {
    entities_provider == "q2:official"
        && definition_provider == "q2:monsters/classic/baseq2"
        && map_content == definition_content
        && geometry_content == definition_content
        && edition == "classic"
        && authored_present
        && native_present
}

/// `nearbyMonsterPlacement`.
pub fn nearby_monster_placement(
    body: &BodyState,
    locomotion: MonsterLocomotion,
    world_actor: Option<ActorId>,
    query: &TraceQuery,
    authored: &AuthoredMonsterPlacement,
    trace: &dyn Fn(&TraceQuery) -> TraceResult,
    same_medium: &dyn Fn(Vec3) -> bool,
    blocked_by: Option<&dyn Fn(&ActorId)>,
) -> Option<NearbyMonsterPlacement> {
    let source_start = vec3(authored.origin.x, authored.origin.y, authored.origin.z + 1.0);
    let source_floor = route_trace(
        query,
        trace,
        blocked_by,
        source_start,
        vec3(source_start.x, source_start.y, source_start.z - 256.0),
        box_shape(authored.bounds),
    );
    let supported = !source_floor.fields().start_solid
        && !source_floor.fields().all_solid
        && source_floor.fields().fraction < 1.0;
    let source_origin = if supported && authored.locomotion == MonsterLocomotion::Walk {
        source_floor.fields().end
    } else {
        authored.origin
    };

    let can_reach = |end: Vec3| {
        reachable(
            query,
            trace,
            blocked_by,
            source_origin,
            authored.bounds,
            end,
        )
    };

    let feet = source_origin.z + authored.bounds.min.z;
    let anchor = vec3(
        source_floor.fields().end.x,
        source_floor.fields().end.y,
        feet - body.bounds.min.z,
    );
    let radius = 2.0
        * (body.bounds.max.x - body.bounds.min.x)
            .max(body.bounds.max.y - body.bounds.min.y)
            .max(authored.bounds.max.x - authored.bounds.min.x)
            .max(authored.bounds.max.y - authored.bounds.min.y);
    let offsets = offsets_within(radius as f64);

    if locomotion != MonsterLocomotion::Walk {
        let mut vertical = vec![0.0];
        let mut z = 4.0;
        while z <= body.bounds.max.z - body.bounds.min.z {
            vertical.push(-z);
            vertical.push(z);
            z += 4.0;
        }
        for offset in &offsets {
            for z in &vertical {
                let origin = vec3(
                    body.origin.x + offset.0 as f32,
                    body.origin.y + offset.1 as f32,
                    body.origin.z + z,
                );
                if !same_medium(origin) {
                    continue;
                }
                let fit = trace(&set_shape(query, origin, origin, box_shape(body.bounds)));
                if fit.fields().start_solid || fit.fields().all_solid {
                    continue;
                }
                let source_end = vec3(
                    origin.x,
                    origin.y,
                    origin.z + body.bounds.min.z - authored.bounds.min.z,
                );
                if can_reach(source_end) {
                    return Some(NearbyMonsterPlacement {
                        origin,
                        ground: None,
                    });
                }
            }
        }
    }

    if locomotion == MonsterLocomotion::Walk {
        for offset in &offsets {
            for lift in [1.0, 18.0] {
                let start = vec3(
                    anchor.x + offset.0 as f32,
                    anchor.y + offset.1 as f32,
                    anchor.z + lift,
                );
                let floor_end = vec3(
                    start.x,
                    start.y,
                    anchor.z - if supported && authored.locomotion == MonsterLocomotion::Walk {
                        18.0
                    } else {
                        256.0
                    },
                );
                let floor = trace(&set_shape(query, start, floor_end, box_shape(body.bounds)));
                if floor.fields().start_solid
                    || floor.fields().all_solid
                    || floor.fields().fraction == 1.0
                    || !matches!(floor.fields().contact, TraceContact::Plane { .. })
                    || contact_normal_z(&floor) < 0.7
                {
                    continue;
                }
                let floor_end = floor.fields().end;
                if !same_medium(floor_end) {
                    continue;
                }
                let fit = trace(&set_shape(query, floor_end, floor_end, box_shape(body.bounds)));
                if fit.fields().start_solid || fit.fields().all_solid {
                    continue;
                }
                let source_end = vec3(
                    floor_end.x,
                    floor_end.y,
                    floor_end.z + body.bounds.min.z - authored.bounds.min.z,
                );
                if !can_reach(source_end) {
                    continue;
                }
                return Some(NearbyMonsterPlacement {
                    origin: floor_end,
                    ground: hit_actor(&floor).or(world_actor),
                });
            }
        }
    }

    if !supported || authored.locomotion != MonsterLocomotion::Walk {
        return None;
    }

    let mut pending = vec![source_origin];
    let mut visited = HashSet::from(["0,0".to_string()]);
    let reach = 512.0_f32.max(radius);
    let mut index = 0;
    while index < pending.len() && index < 4096 {
        let current = pending[index];
        index += 1;
        for direction in [(8.0, 0.0), (-8.0, 0.0), (0.0, 8.0), (0.0, -8.0)] {
            let x = current.x + direction.0;
            let y = current.y + direction.1;
            let key = format!("{},{}", x - source_origin.x, y - source_origin.y);
            if visited.contains(&key)
                || ((x - source_origin.x).powi(2) + (y - source_origin.y).powi(2)).sqrt() > reach
            {
                continue;
            }
            for lift in [0.0, 18.0] {
                let start = vec3(x, y, current.z + lift);
                let raised = route_trace(
                    query,
                    trace,
                    blocked_by,
                    current,
                    start,
                    box_shape(authored.bounds),
                );
                if raised.fields().start_solid || raised.fields().all_solid || raised.fields().fraction != 1.0 {
                    continue;
                }
                let across = route_trace(
                    query,
                    trace,
                    blocked_by,
                    start,
                    vec3(x, y, start.z),
                    box_shape(authored.bounds),
                );
                if across.fields().start_solid || across.fields().all_solid || across.fields().fraction != 1.0 {
                    continue;
                }
                let floor = route_trace(
                    query,
                    trace,
                    blocked_by,
                    across.fields().end,
                    vec3(x, y, current.z - 18.0),
                    box_shape(authored.bounds),
                );
                if floor.fields().start_solid
                    || floor.fields().all_solid
                    || floor.fields().fraction == 1.0
                    || !matches!(floor.fields().contact, TraceContact::Plane { .. })
                    || contact_normal_z(&floor) < 0.7
                {
                    continue;
                }
                visited.insert(key);
                pending.push(floor.fields().end);
                let origin = vec3(
                    floor.fields().end.x,
                    floor.fields().end.y,
                    floor.fields().end.z + authored.bounds.min.z - body.bounds.min.z,
                );
                if same_medium(origin) {
                    let fit = trace(&set_shape(query, origin, origin, box_shape(body.bounds)));
                    if !fit.fields().start_solid && !fit.fields().all_solid {
                        return Some(NearbyMonsterPlacement {
                            origin,
                            ground: if locomotion != MonsterLocomotion::Walk {
                                None
                            } else {
                                hit_actor(&floor).or(world_actor)
                            },
                        });
                    }
                }
                break;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Plane;
    use quake_contracts::scene::BspPlane;
    use quake_contracts::scene_trace::{LeafContentsKind, TraceFields};

    fn trace_result(fraction: f32, end: Vec3, plane_normal: Option<f32>) -> TraceResult {
        TraceResult::Q2 {
            fields: TraceFields {
                fraction,
                end,
                start_solid: false,
                all_solid: false,
                contact: match plane_normal {
                    Some(z) => TraceContact::Plane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, z),
                            distance: end.z,
                        },
                    },
                    None => TraceContact::None,
                },
                hit: TraceHit::World { model: 0 },
            },
            contents: 0,
            surface: None,
            source_plane: BspPlane::default(),
            secondary: None,
        }
    }

    fn query() -> TraceQuery {
        TraceQuery {
            start: vec3(0.0, 0.0, 1.0),
            end: vec3(0.0, 0.0, -255.0),
            shape: TraceShape::Point,
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: TracePolicy::Q2 {
                contents_mask: 0,
                leaf_contents: LeafContentsKind::Stored,
            },
            pass_actor: None,
        }
    }

    fn body() -> BodyState {
        BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            bounds: Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            },
            ground: None,
        }
    }

    #[test]
    fn walk_placement_uses_first_clear_offset() {
        let authored = AuthoredMonsterPlacement {
            origin: vec3(0.0, 0.0, 0.0),
            bounds: Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            },
            locomotion: MonsterLocomotion::Walk,
        };
        let trace = |query: &TraceQuery| {
            if query.start == vec3(0.0, 0.0, 1.0) && query.end.z < 0.0 {
                trace_result(0.5, vec3(0.0, 0.0, 10.0), Some(1.0))
            } else if query.start == query.end {
                trace_result(1.0, query.start, None)
            } else if query.start.z > query.end.z {
                trace_result(0.5, vec3(query.start.x, query.start.y, 10.0), Some(1.0))
            } else {
                trace_result(1.0, query.end, None)
            }
        };
        let placement = nearby_monster_placement(
            &body(),
            MonsterLocomotion::Walk,
            None,
            &query(),
            &authored,
            &trace,
            &|_| true,
            None,
        )
        .unwrap();
        assert_eq!(placement.origin, vec3(0.0, 0.0, 10.0));
        assert!(is_world_hit(&trace_result(1.0, vec3(0.0, 0.0, 0.0), None)));
    }

    #[test]
    fn unsupported_authored_floor_returns_none() {
        let authored = AuthoredMonsterPlacement {
            origin: vec3(2.0, 3.0, 4.0),
            bounds: Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            },
            locomotion: MonsterLocomotion::Walk,
        };
        let trace = |query: &TraceQuery| trace_result(1.0, query.end, None);
        let placement = nearby_monster_placement(
            &body(),
            MonsterLocomotion::Walk,
            None,
            &query(),
            &authored,
            &trace,
            &|_| true,
            None,
        );
        assert!(placement.is_none());
    }

    #[test]
    fn world_actor_is_used_when_floor_is_world() {
        let owner = create_identity_owner("monster-placement");
        let actor = owner.actor(1, 1);
        let authored = AuthoredMonsterPlacement {
            origin: vec3(0.0, 0.0, 0.0),
            bounds: Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            },
            locomotion: MonsterLocomotion::Walk,
        };
        let trace = |query: &TraceQuery| {
            if query.start == vec3(0.0, 0.0, 1.0) && query.end.z < 0.0 {
                trace_result(0.5, vec3(0.0, 0.0, 10.0), Some(1.0))
            } else if query.start == query.end {
                trace_result(1.0, query.start, None)
            } else if query.start.z > query.end.z {
                trace_result(0.5, vec3(query.start.x, query.start.y, 10.0), Some(1.0))
            } else {
                trace_result(1.0, query.end, None)
            }
        };
        let placement = nearby_monster_placement(
            &body(),
            MonsterLocomotion::Walk,
            Some(actor.clone()),
            &query(),
            &authored,
            &trace,
            &|_| true,
            None,
        )
        .unwrap();
        assert!(actor.equals(&placement.ground.unwrap()));
    }

    #[test]
    fn authored_placement_gates() {
        assert!(q1_placement_gate(
            "q1:official",
            "q1:monsters/classic/id1",
            "id1",
            "id1",
            "id1",
            true
        ));
        assert!(!q1_placement_gate(
            "q1:official",
            "q1:monsters/classic/id1",
            "id1",
            "rogue",
            "id1",
            true
        ));
        assert!(q2_placement_gate(
            "q2:official",
            "q2:monsters/classic/baseq2",
            "baseq2",
            "baseq2",
            "baseq2",
            "classic",
            true,
            true
        ));
        assert!(!q2_placement_gate(
            "q2:official",
            "q2:monsters/classic/baseq2",
            "baseq2",
            "baseq2",
            "baseq2",
            "rerelease",
            true,
            true
        ));
    }
}
