// SPDX-License-Identifier: GPL-2.0-or-later
//! CM collision records (`world/collision/q3/map-resource.ts`).
//! Decoded Q3 geometry shares the same records as source CM_LoadMap.

use crate::q3_clip_models::CollisionDebugSurface;
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::{BspChild, BspPlane, Q3WorldGeometry};
use std::cell::Cell;

fn at<T>(values: &[T], index: usize) -> &T {
    values
        .get(index)
        .unwrap_or_else(|| panic!("CM source record {index} outside allocation"))
}

/// Indexed record view (`CollisionIndexes`).
#[derive(Clone, Debug)]
pub struct Indexes {
    values: Vec<i32>,
}

impl Indexes {
    pub fn from(values: &[i32]) -> Self {
        Self {
            values: values.to_vec(),
        }
    }

    pub fn at(&self, index: usize) -> i32 {
        *at(&self.values, index)
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CollisionLeaf {
    pub cluster: i32,
    pub area: i32,
    pub first_brush: usize,
    pub brush_count: usize,
    pub first_surface: usize,
    pub surface_count: usize,
}

#[derive(Clone, Debug)]
pub struct CollisionBrush {
    pub shader: i32,
    pub contents: i32,
    pub bounds: Bounds,
    pub first_side: usize,
    pub side_count: usize,
    pub check_count: Cell<i32>,
}

#[derive(Clone, Copy, Debug)]
pub struct CollisionBrushSide {
    pub plane: i32,
    pub shader: i32,
    pub surface_flags: i32,
}

#[derive(Clone, Debug)]
pub struct CollisionModel {
    pub bounds: Bounds,
    pub brushes: Indexes,
    pub surfaces: Indexes,
}

#[derive(Clone, Debug)]
pub struct CollisionArea {
    pub flood: Cell<i32>,
    pub flood_valid: Cell<i32>,
}

/// CM collision map (`CollisionMapData`). Patches and the box storage are
/// not represented yet (next phase).
pub struct CollisionMapData {
    pub check_count: Cell<i32>,
    pub planes: Vec<BspPlane>,
    pub nodes: Vec<(i32, [i32; 2])>,
    pub leaves: Vec<CollisionLeaf>,
    pub leaf_brushes: Indexes,
    pub leaf_surfaces: Indexes,
    pub brushes: Vec<CollisionBrush>,
    pub brush_sides: Vec<CollisionBrushSide>,
    pub models: Vec<CollisionModel>,
    pub areas: Vec<CollisionArea>,
    pub portals: Vec<Cell<i32>>,
    pub cluster_count: i32,
    pub visibility: Vec<u8>,
    pub visibility_row_bytes: Option<i32>,
    /// Patch surfaces by surface index (`None` for non-patch surfaces).
    pub patches: Vec<Option<CollisionPatch>>,
}

impl CollisionMapData {
    /// `CollisionMapData.patch` in `q3/map-resource.ts`.
    pub fn patch(&self, index: usize) -> Option<&CollisionPatch> {
        let _ = at(&self.patches, index);
        self.patches[index].as_ref()
    }
}

fn brush_bounds(map: &Q3WorldGeometry, planes: &[BspPlane], first: usize) -> Bounds {
    let distance = |side: usize| -> f32 {
        let index = at(&map.brush_sides, first + side).plane;
        at(planes, index as usize).plane.distance
    };
    Bounds {
        min: vec3(-distance(0), -distance(2), -distance(4)),
        max: vec3(distance(1), distance(3), distance(5)),
    }
}

/// `CollisionPatch` in `q3/map-resource.ts`: a decoded patch surface.
pub struct CollisionPatch {
    pub contents: i32,
    pub surface_flags: i32,
    pub collide: crate::q3_patch::PatchCollide,
    pub check_count: Cell<i32>,
}

/// `decodedCollisionMap` in `q3/map-resource.ts` (no debug surface).
pub fn decoded_collision_map(map: &Q3WorldGeometry) -> CollisionMapData {
    decoded_collision_map_with_debug(map, None)
}

/// `decodedCollisionMap` in `q3/map-resource.ts` with an optional debug
/// surface (`debug: CollisionDebugSurface | null` in TS); `None` matches
/// the [`decoded_collision_map`] path.
pub fn decoded_collision_map_with_debug(
    map: &Q3WorldGeometry,
    mut debug: Option<&mut CollisionDebugSurface>,
) -> CollisionMapData {
    let planes: Vec<BspPlane> = map
        .planes
        .iter()
        .map(|value| {
            let normal = value.plane.normal;
            BspPlane {
                plane: value.plane,
                plane_type: if normal.x == 1.0 {
                    0
                } else if normal.y == 1.0 {
                    1
                } else if normal.z == 1.0 {
                    2
                } else {
                    3
                },
                signbits: (if normal.x < 0.0 { 1 } else { 0 })
                    | (if normal.y < 0.0 { 2 } else { 0 })
                    | (if normal.z < 0.0 { 4 } else { 0 }),
            }
        })
        .collect();
    let mut area_count = 0usize;
    let mut cluster_count = 0usize;
    for leaf in &map.leaves {
        area_count = area_count.max((leaf.area + 1) as usize);
        cluster_count = cluster_count.max((leaf.cluster + 1) as usize);
    }
    let visibility = match &map.visibility {
        None => vec![255u8; (cluster_count + 31) & !31],
        Some(vis) => {
            let mut bytes = vec![0u8; vis.bits.len() + 8];
            bytes[..vis.bits.len()].copy_from_slice(&vis.bits);
            bytes
        }
    };
    let brushes = map
        .brushes
        .iter()
        .map(|brush| CollisionBrush {
            shader: brush.shader,
            first_side: brush.sides.0 as usize,
            side_count: brush.sides.1 as usize,
            check_count: Cell::new(0),
            contents: at(&map.shaders, brush.shader as usize).content_flags,
            bounds: brush_bounds(map, &planes, brush.sides.0 as usize),
        })
        .collect::<Vec<_>>();
    let patches: Vec<Option<CollisionPatch>> = map
        .surfaces
        .iter()
        .map(|surface| {
            if surface.kind != quake_contracts::scene::Q3BspSurfaceKind::Patch {
                return None;
            }
            let shader = at(&map.shaders, surface.shader as usize);
            let (first, count) = surface.vertices;
            let points: Vec<Vec3> = map.vertices[first as usize..(first + count) as usize]
                .iter()
                .map(|vertex| vertex.position)
                .collect();
            Some(CollisionPatch {
                contents: shader.content_flags,
                surface_flags: shader.surface_flags,
                collide: crate::q3_patch::generate_patch_collide_with_debug(
                    surface.width as usize,
                    surface.height as usize,
                    &points,
                    debug.as_deref_mut(),
                ),
                check_count: Cell::new(0),
            })
        })
        .collect();
    CollisionMapData {
        check_count: Cell::new(0),
        planes,
        nodes: map
            .nodes
            .iter()
            .map(|node| {
                let cm_child = |child: &BspChild| -> i32 {
                    match child {
                        BspChild::Node { index } => *index as i32,
                        BspChild::Leaf { index } => -1 - *index as i32,
                    }
                };
                (
                    node.plane,
                    [cm_child(&node.children[0]), cm_child(&node.children[1])],
                )
            })
            .collect(),
        leaves: map
            .leaves
            .iter()
            .map(|leaf| CollisionLeaf {
                cluster: leaf.cluster,
                area: leaf.area,
                first_brush: leaf.brushes.0 as usize,
                brush_count: leaf.brushes.1 as usize,
                first_surface: leaf.surfaces.0 as usize,
                surface_count: leaf.surfaces.1 as usize,
            })
            .collect(),
        leaf_brushes: Indexes::from(&map.leaf_brushes),
        leaf_surfaces: Indexes::from(&map.leaf_surfaces),
        brushes,
        brush_sides: map
            .brush_sides
            .iter()
            .map(|side| CollisionBrushSide {
                plane: side.plane,
                shader: side.shader,
                surface_flags: at(&map.shaders, side.shader as usize).surface_flags,
            })
            .collect(),
        models: map
            .models
            .iter()
            .map(|model| CollisionModel {
                bounds: Bounds {
                    min: vec3(
                        model.bounds.min.x - 1.0,
                        model.bounds.min.y - 1.0,
                        model.bounds.min.z - 1.0,
                    ),
                    max: vec3(
                        model.bounds.max.x + 1.0,
                        model.bounds.max.y + 1.0,
                        model.bounds.max.z + 1.0,
                    ),
                },
                brushes: Indexes::from(
                    &(0..model.brushes.1)
                        .map(|i| model.brushes.0 + i)
                        .collect::<Vec<_>>(),
                ),
                surfaces: Indexes::from(
                    &(0..model.surfaces.1)
                        .map(|i| model.surfaces.0 + i)
                        .collect::<Vec<_>>(),
                ),
            })
            .collect(),
        areas: (0..area_count)
            .map(|_| CollisionArea {
                flood: Cell::new(0),
                flood_valid: Cell::new(0),
            })
            .collect(),
        portals: (0..area_count * area_count).map(|_| Cell::new(0)).collect(),
        cluster_count: map
            .visibility
            .as_ref()
            .map(|vis| vis.cluster_count)
            .unwrap_or(cluster_count as i32),
        visibility,
        visibility_row_bytes: map.visibility.as_ref().map(|vis| vis.bytes_per_cluster),
        patches,
    }
}
