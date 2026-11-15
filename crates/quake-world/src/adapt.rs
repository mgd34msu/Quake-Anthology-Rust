// SPDX-License-Identifier: GPL-2.0-or-later
//! Trace adaptation (`world/collision/contents.ts` adapt fns).
//! Cross-family trace/point-contents conversion at the gameplay boundary.

use crate::collision2::{convert_contents, convert_surface_flags, CollisionFamily};
use quake_contracts::scene::{BspPlane, CollisionFamily as ContractsFamily};
use quake_contracts::scene_trace::{
    PointContentsResult, Q2SurfaceInfo, TraceContact, TracePolicy, TraceResult,
};

#[path = "adapt_goldens.rs"]
#[allow(dead_code)]
mod adapt_goldens;

fn family(policy: &TracePolicy) -> CollisionFamily {
    match policy {
        TracePolicy::Q1 { .. } => CollisionFamily::Q1,
        TracePolicy::Q2 { .. } => CollisionFamily::Q2,
        TracePolicy::Q3 { .. } => CollisionFamily::Q3,
    }
}

fn contracts_to_collision(family: ContractsFamily) -> CollisionFamily {
    match family {
        ContractsFamily::Q1 => CollisionFamily::Q1,
        ContractsFamily::Q2 => CollisionFamily::Q2,
        ContractsFamily::Q3 => CollisionFamily::Q3,
    }
}

fn plane_with_type(result: &TraceResult) -> BspPlane {
    match result {
        TraceResult::Q2 { source_plane, .. } => *source_plane,
        TraceResult::Q3 { source_plane, .. } => *source_plane,
        TraceResult::Q1 { source_plane, .. } => {
            let normal = match result.fields().contact {
                TraceContact::Plane { plane } => plane.normal,
                TraceContact::None => source_plane.normal,
            };
            BspPlane {
                plane: *source_plane,
                plane_type: if normal.x == 1.0 {
                    0
                } else if normal.y == 1.0 {
                    1
                } else if normal.z == 1.0 {
                    2
                } else {
                    3
                },
                signbits: i32::from(normal.x < 0.0)
                    | (i32::from(normal.y < 0.0) << 1)
                    | (i32::from(normal.z < 0.0) << 2),
            }
        }
    }
}

/// `Q2_NULL_SURFACE` in `src/world/collision/contents.ts`.
pub fn q2_null_surface() -> Q2SurfaceInfo {
    Q2SurfaceInfo {
        name: String::new(),
        flags: 0,
        value: 0,
        material: String::new(),
    }
}

fn sky_surface() -> Q2SurfaceInfo {
    Q2SurfaceInfo {
        name: "sky".to_string(),
        flags: 4,
        value: 0,
        material: String::new(),
    }
}

fn empty_surface() -> Q2SurfaceInfo {
    Q2SurfaceInfo {
        name: String::new(),
        flags: 0,
        value: 0,
        material: String::new(),
    }
}

/// `adaptTraceResult` in `src/world/collision/contents.ts`.
pub fn adapt_trace_result(result: &TraceResult, policy: &TracePolicy) -> TraceResult {
    let source_family = contracts_to_collision(result.kind_family());
    let target_family = family(policy);
    if source_family == target_family {
        return result.clone();
    }
    let fields = result.fields().clone();
    let native_contents = match result {
        TraceResult::Q1 { contents, .. } => contents.unwrap_or(
            if fields.start_solid
                || !matches!(fields.hit, quake_contracts::scene_trace::TraceHit::None)
            {
                -2
            } else {
                -1
            },
        ),
        TraceResult::Q2 { contents, .. } => *contents,
        TraceResult::Q3 { contents, .. } => *contents,
    };
    let contents = convert_contents(native_contents, source_family, target_family);
    let source_plane = plane_with_type(result);
    let in_open = !fields.all_solid;
    match target_family {
        CollisionFamily::Q1 => {
            let surface_flags = match result {
                TraceResult::Q2 { surface, .. } => {
                    surface.as_ref().map_or(0, |surface| surface.flags)
                }
                TraceResult::Q3 { surface_flags, .. } => *surface_flags,
                TraceResult::Q1 { surface_flags, .. } => surface_flags.unwrap_or(0),
            } | if matches!(result, TraceResult::Q2 { contents, .. } if contents & 0x2000_0000 != 0)
            {
                8
            } else {
                0
            };
            TraceResult::Q1 {
                fields,
                in_open,
                in_water: (native_contents & 56) != 0,
                source_plane: source_plane.plane,
                surface_flags: Some(surface_flags),
                contents: None,
            }
        }
        CollisionFamily::Q2 => {
            let sky = matches!(result, TraceResult::Q1 { contents, .. } if *contents == Some(-6))
                || matches!(result, TraceResult::Q1 { surface_flags, .. } if surface_flags.unwrap_or(0) & 4 != 0);
            let surface = match result {
                TraceResult::Q3 { surface_flags, .. } => Some(Q2SurfaceInfo {
                    name: String::new(),
                    flags: convert_surface_flags(
                        *surface_flags,
                        CollisionFamily::Q3,
                        CollisionFamily::Q2,
                    ),
                    value: 0,
                    material: String::new(),
                }),
                _ if sky => Some(sky_surface()),
                _ if !matches!(fields.hit, quake_contracts::scene_trace::TraceHit::None) => {
                    Some(empty_surface())
                }
                _ => None,
            };
            let ladder = if matches!(result, TraceResult::Q3 { surface_flags, .. } if surface_flags & 8 != 0)
            {
                0x2000_0000
            } else {
                0
            };
            TraceResult::Q2 {
                fields,
                contents: contents | ladder,
                surface,
                source_plane,
                secondary: None,
            }
        }
        CollisionFamily::Q3 => {
            let surface_flags = (match result {
                TraceResult::Q2 { surface, .. } => surface.as_ref().map_or(0, |surface| {
                    convert_surface_flags(surface.flags, CollisionFamily::Q2, CollisionFamily::Q3)
                }),
                TraceResult::Q1 {
                    contents,
                    surface_flags,
                    ..
                } if *contents == Some(-6) || surface_flags.unwrap_or(0) & 4 != 0 => 4 | 16,
                _ => 0,
            }) | if matches!(result, TraceResult::Q2 { contents, .. } if contents & 0x2000_0000 != 0)
            {
                8
            } else {
                0
            };
            TraceResult::Q3 {
                fields,
                contents,
                surface_flags,
                source_plane,
            }
        }
    }
}

/// `adaptPointContents` in `src/world/collision/contents.ts`.
pub fn adapt_point_contents(
    result: &PointContentsResult,
    policy: &TracePolicy,
) -> PointContentsResult {
    let source_family = contracts_to_collision(result.kind_family());
    let target_family = family(policy);
    if source_family == target_family {
        return result.clone();
    }
    let source = match result {
        PointContentsResult::Q2 { merged, .. } => *merged,
        PointContentsResult::Q1 { contents } => *contents,
        PointContentsResult::Q3 { contents } => *contents,
    };
    let contents = convert_contents(source, source_family, target_family);
    match target_family {
        CollisionFamily::Q2 => PointContentsResult::Q2 {
            stored: contents,
            merged: contents,
        },
        CollisionFamily::Q1 => PointContentsResult::Q1 { contents },
        CollisionFamily::Q3 => PointContentsResult::Q3 { contents },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Plane};
    use quake_contracts::scene_trace::{TraceFields, TraceHit, TracePolicy as Policy};

    fn trace_fields(
        fraction: f32,
        start_solid: bool,
        all_solid: bool,
        hit: TraceHit,
    ) -> TraceFields {
        TraceFields {
            fraction,
            end: vec3(0.0, 0.0, 5.0),
            start_solid,
            all_solid,
            contact: TraceContact::Plane {
                plane: Plane {
                    normal: vec3(0.0, 0.0, 1.0),
                    distance: 10.0,
                },
            },
            hit,
        }
    }

    fn result_string(result: &TraceResult) -> String {
        let fields = result.fields();
        let base = format!(
            "fraction={},allSolid={},startSolid={}",
            num(fields.fraction),
            fields.all_solid,
            fields.start_solid
        );
        match result {
            TraceResult::Q1 { in_open, in_water, surface_flags, contents, source_plane, .. } => format!(
                "{base},kind=q1,inOpen={in_open},inWater={in_water},surfaceFlags={},contents={},plane={},{},{};{}",
                surface_flags.map_or("undef".to_string(), |v| v.to_string()),
                contents.map_or("undef".to_string(), |v| v.to_string()),
                num(source_plane.normal.x),
                num(source_plane.normal.y),
                num(source_plane.normal.z),
                num(source_plane.distance),
            ),
            TraceResult::Q2 { contents, surface, secondary, .. } => format!(
                "{base},kind=q2,contents={contents},surface={},secondary={}",
                surface.as_ref().map_or("null".to_string(), |s| format!("{}|{}", s.name, s.flags)),
                if secondary.is_none() { "null" } else { "set" }
            ),
            TraceResult::Q3 { contents, surface_flags, .. } => {
                format!("{base},kind=q3,contents={contents},surfaceFlags={surface_flags}")
            }
        }
    }

    fn point_string(result: &PointContentsResult) -> String {
        match result {
            PointContentsResult::Q2 { stored, merged } => {
                format!("kind=q2,stored={stored},merged={merged}")
            }
            PointContentsResult::Q1 { contents } => format!("kind=q1,contents={contents}"),
            PointContentsResult::Q3 { contents } => format!("kind=q3,contents={contents}"),
        }
    }

    fn num(value: f32) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        format!("{value}")
    }

    fn run_case(case: &adapt_goldens::AdaptCase) -> Vec<(String, String)> {
        let owner = quake_contracts::identity::create_identity_owner("adapt-test");
        let mut out = Vec::new();
        let q2_policy = Policy::Q2 {
            contents_mask: 0x1,
            leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Stored,
        };
        let q1_policy = Policy::Q1 {
            movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
            hull: None,
            derived: false,
        };
        let q3_policy = Policy::Q3 {
            contents_mask: 0x1,
            curves: false,
            player_curve_clip: false,
        };
        match case.name {
            "adapt" => {
                let q1_solid = TraceResult::Q1 {
                    fields: trace_fields(0.5, false, false, TraceHit::World { model: 0 }),
                    in_open: true,
                    in_water: false,
                    source_plane: Plane {
                        normal: vec3(0.0, 0.0, 1.0),
                        distance: 10.0,
                    },
                    surface_flags: None,
                    contents: None,
                };
                out.push((
                    "adapt-q1-solid-q2".to_string(),
                    result_string(&adapt_trace_result(&q1_solid, &q2_policy)),
                ));
                let q1_sky = TraceResult::Q1 {
                    fields: trace_fields(1.0, false, false, TraceHit::None),
                    in_open: true,
                    in_water: false,
                    source_plane: Plane {
                        normal: vec3(0.0, 0.0, 1.0),
                        distance: 10.0,
                    },
                    surface_flags: None,
                    contents: Some(-6),
                };
                out.push((
                    "adapt-q1-sky-q2".to_string(),
                    result_string(&adapt_trace_result(&q1_sky, &q2_policy)),
                ));
                let q2_ladder = TraceResult::Q2 {
                    fields: trace_fields(0.5, false, false, TraceHit::World { model: 0 }),
                    contents: 0x2000_0000 | 1,
                    surface: Some(Q2SurfaceInfo {
                        name: "x".to_string(),
                        flags: 0,
                        value: 0,
                        material: "m".to_string(),
                    }),
                    source_plane: BspPlane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 10.0,
                        },
                        plane_type: 2,
                        signbits: 0,
                    },
                    secondary: None,
                };
                out.push((
                    "adapt-q2-ladder-q1".to_string(),
                    result_string(&adapt_trace_result(&q2_ladder, &q1_policy)),
                ));
                let q2_surface = TraceResult::Q2 {
                    fields: trace_fields(0.5, false, false, TraceHit::World { model: 0 }),
                    contents: 1,
                    surface: Some(Q2SurfaceInfo {
                        name: "x".to_string(),
                        flags: 0x82,
                        value: 0,
                        material: "m".to_string(),
                    }),
                    source_plane: BspPlane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 10.0,
                        },
                        plane_type: 2,
                        signbits: 0,
                    },
                    secondary: None,
                };
                out.push((
                    "adapt-q2-surface-q3".to_string(),
                    result_string(&adapt_trace_result(&q2_surface, &q3_policy)),
                ));
                let q3_hit = TraceResult::Q3 {
                    fields: trace_fields(
                        0.25,
                        false,
                        false,
                        TraceHit::Actor {
                            actor: owner.actor(1, 1),
                        },
                    ),
                    contents: 32,
                    surface_flags: 8,
                    source_plane: BspPlane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 10.0,
                        },
                        plane_type: 2,
                        signbits: 0,
                    },
                };
                out.push((
                    "adapt-q3-hit-q1".to_string(),
                    result_string(&adapt_trace_result(&q3_hit, &q1_policy)),
                ));
                out.push((
                    "adapt-q3-hit-q2".to_string(),
                    result_string(&adapt_trace_result(&q3_hit, &q2_policy)),
                ));
                let q3_same = TraceResult::Q3 {
                    fields: trace_fields(0.25, false, false, TraceHit::None),
                    contents: 1,
                    surface_flags: 0,
                    source_plane: BspPlane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 10.0,
                        },
                        plane_type: 2,
                        signbits: 0,
                    },
                };
                out.push((
                    "adapt-identity".to_string(),
                    if adapt_trace_result(&q3_same, &q3_policy) == q3_same {
                        "identity".to_string()
                    } else {
                        "changed".to_string()
                    },
                ));
                let pc_q2 = PointContentsResult::Q2 {
                    stored: 0x10,
                    merged: 0x10,
                };
                out.push((
                    "adapt-pc-q2-q1".to_string(),
                    point_string(&adapt_point_contents(&pc_q2, &q1_policy)),
                ));
                let pc_q1 = PointContentsResult::Q1 { contents: -4 };
                out.push((
                    "adapt-pc-q1-q2".to_string(),
                    point_string(&adapt_point_contents(&pc_q1, &q2_policy)),
                ));
                out.push((
                    "adapt-pc-identity".to_string(),
                    if adapt_point_contents(&pc_q2, &q2_policy) == pc_q2 {
                        "identity".to_string()
                    } else {
                        "changed".to_string()
                    },
                ));
            }
            _ => panic!("unknown case {}", case.name),
        }
        out
    }

    #[test]
    fn adapt_match_oracle() {
        for &case in adapt_goldens::ADAPT_CASES {
            let got = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(got, expected, "adapt case {}", case.name);
        }
    }
}
