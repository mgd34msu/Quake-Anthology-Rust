// SPDX-License-Identifier: GPL-2.0-or-later
//! Portal cameras and offscreen surf tests (port of
//! `src/render/scene/portal.ts`, from Q3 tr_main.c `R_GetPortalOrientations`
//! and `SurfIsOffscreen`). All math is f32 with per-operation rounding,
//! matching the TS `Math.fround` pipeline.

use crate::view::{
    create_view_projector, world_point, world_vector, SceneCamera, ViewModelTransform,
};
use quake_contracts::math::{Axis, Plane, Vec3};
use quake_core::math::{
    add3, cross3, dot3, normalize3, perpendicular_vector, rotate_point_around_vector, scale3, sub3,
    vec3,
};

fn f(value: f64) -> f32 {
    value as f32
}

/// `PortalEntity` in `render/scene/portal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PortalEntity {
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub axis: Axis,
    pub frame: f32,
    pub old_frame: f32,
    pub skin_num: f32,
}

/// `PortalCamera` in `render/scene/portal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PortalCamera {
    pub camera: SceneCamera,
    pub pvs_origin: Vec3,
    pub mirror: bool,
}

fn transform(vector: Vec3, surface: &Axis, camera: &Axis) -> Vec3 {
    let mut result = vec3(0.0, 0.0, 0.0);
    let rows = [surface.forward, surface.left, surface.up];
    let cols = [camera.forward, camera.left, camera.up];
    for index in 0..3 {
        result = add3(result, scale3(cols[index], dot3(vector, rows[index])));
    }
    result
}

/// `portalCamera` in `render/scene/portal.ts`: the first source entity
/// within 64 units wins, including a translated inline plane.
#[allow(clippy::too_many_arguments)]
pub fn portal_camera(
    original: &Plane,
    entities: &[PortalEntity],
    view: &SceneCamera,
    milliseconds: f32,
    model: Option<&ViewModelTransform>,
) -> Result<Option<PortalCamera>, String> {
    let normal = match model {
        None => original.normal,
        Some(model) => normalize3(world_vector(original.normal, model)?),
    };
    let distance = match model {
        None => original.distance,
        Some(model) => dot3(
            normal,
            world_point(scale3(original.normal, original.distance), model)?,
        ),
    };
    let entity = entities
        .iter()
        .find(|candidate| (f64::from(dot3(candidate.origin, normal) - distance)).abs() <= 64.0);
    let Some(entity) = entity else {
        return Ok(None);
    };
    let side = perpendicular_vector(normal);
    let surface_axis = Axis {
        forward: normal,
        left: side,
        up: cross3(normal, side),
    };
    let mirror = entity.origin.x == entity.old_origin.x
        && entity.origin.y == entity.old_origin.y
        && entity.origin.z == entity.old_origin.z;
    let (surface_origin, camera_origin, camera_axis) = if mirror {
        let surface_origin = scale3(normal, distance);
        let camera_axis = Axis {
            forward: scale3(normal, -1.0),
            left: surface_axis.left,
            up: surface_axis.up,
        };
        (surface_origin, surface_origin, camera_axis)
    } else {
        let surface_origin = add3(
            entity.origin,
            scale3(
                normal,
                -f(f64::from(dot3(entity.origin, normal) - distance)),
            ),
        );
        let camera_origin = entity.old_origin;
        let forward = scale3(entity.axis.forward, -1.0);
        let left = scale3(entity.axis.left, -1.0);
        let mut angle: Option<f32> = None;
        if entity.old_frame != 0.0 {
            angle = Some(if entity.frame != 0.0 {
                // f(f(f(ms) / 1000) * f(frame)): f32 inputs are already frounded.
                f(f64::from(f(f64::from(milliseconds) / 1000.0)) * f64::from(entity.frame))
            } else {
                // f(f(skinNum) + f(f(sin(f(f(ms) * f(0.003)))) * 4))
                f(f64::from(entity.skin_num)
                    + f64::from(
                        f(f64::from(f(f64::from(milliseconds) * f64::from(0.003f32))).sin()) * 4.0,
                    ))
            });
        } else if entity.skin_num != 0.0 {
            angle = Some(entity.skin_num);
        }
        let rotated = match angle {
            None => left,
            Some(angle) => rotate_point_around_vector(forward, left, angle),
        };
        let camera_axis = Axis {
            forward,
            left: rotated,
            up: match angle {
                None => entity.axis.up,
                Some(_) => cross3(forward, rotated),
            },
        };
        (surface_origin, camera_origin, camera_axis)
    };
    let plane_normal = scale3(camera_axis.forward, -1.0);
    Ok(Some(PortalCamera {
        camera: SceneCamera {
            origin: add3(
                transform(
                    sub3(view.origin, surface_origin),
                    &surface_axis,
                    &camera_axis,
                ),
                camera_origin,
            ),
            axis: Axis {
                forward: transform(view.axis.forward, &surface_axis, &camera_axis),
                left: transform(view.axis.left, &surface_axis, &camera_axis),
                up: transform(view.axis.up, &surface_axis, &camera_axis),
            },
            projection: view.projection,
            clip: crate::view::ClipKind::Portal {
                mirror,
                plane: Plane {
                    normal: plane_normal,
                    distance: dot3(camera_origin, plane_normal),
                },
            },
        },
        pvs_origin: entity.old_origin,
        mirror,
    }))
}

/// `MaterialGeometry` vertex subset for the offscreen test.
#[derive(Clone, Debug)]
pub struct PortalVertex {
    pub position: Vec3,
    pub normal: Vec3,
}

/// `portalSurfaceOffscreen` in `render/scene/portal.ts` (`SurfIsOffscreen`).
pub fn portal_surface_offscreen(
    vertices: &[PortalVertex],
    indices: &[usize],
    camera: &SceneCamera,
    range: f32,
    mirror: bool,
) -> Result<bool, String> {
    let project = create_view_projector(camera, None)?;
    let mut point_and: i32 = -1;
    for vertex in vertices {
        let clip = project.point(vertex.position);
        let mut flags = 0i32;
        for (index, component) in [clip.x, clip.y, clip.z].iter().enumerate() {
            if component >= &clip.w {
                flags |= 1 << (index * 2);
            } else if component <= &-clip.w {
                flags |= 1 << (index * 2 + 1);
            }
        }
        point_and &= flags;
    }
    if point_and != 0 {
        return Ok(true);
    }
    // TS divides the index count by 3 as a Number, so a non-multiple-of-3
    // length yields a fractional count that can never reach exactly zero.
    let mut triangles = indices.len() as f64 / 3.0;
    let mut shortest = 100000000.0f32;
    let mut index = 0;
    while index < indices.len() {
        let vertex = vertices
            .get(indices[index])
            .ok_or_else(|| "Portal triangle index is outside its vertices".to_string())?;
        let relative = sub3(vertex.position, camera.origin);
        shortest = shortest.min(dot3(relative, relative));
        if dot3(relative, vertex.normal) >= 0.0 {
            triangles -= 1.0;
        }
        index += 3;
    }
    Ok(triangles == 0.0 || (!mirror && shortest > f(f64::from(range) * f64::from(range))))
}
