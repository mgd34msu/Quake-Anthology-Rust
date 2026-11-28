// SPDX-License-Identifier: GPL-2.0-or-later
//! Trace adaptation (`world/collision/contents.ts` adapt fns).
//! Cross-family trace/point-contents conversion at the gameplay boundary.

use crate::collision2::{convert_contents, convert_surface_flags, CollisionFamily};
use quake_contracts::scene::{BspPlane, CollisionFamily as ContractsFamily};
use quake_contracts::scene_trace::{
    PointContentsResult, Q2SurfaceInfo, TraceContact, TracePolicy, TraceResult,
};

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
