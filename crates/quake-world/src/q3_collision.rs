// SPDX-License-Identifier: GPL-2.0-or-later
//! Dispatcher (`world/collision/q3/index.ts`): the `Q3Collision` scene
//! queries over `CollisionWorld`, plus the shared map cvars
//! (`q3/settings.ts`).

use crate::collision2::CollisionFamily;
use crate::q3_world::{CollisionWorld, TraceQuery, TraceShape};
use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, TraceContact, TraceFields, TraceHit,
    TraceQuery as ContractTraceQuery, TraceResult,
};
use std::cell::RefCell;
use std::collections::HashMap;

pub struct Q3Collision<'a> {
    world: CollisionWorld<'a>,
    /// `Q3Collision.pvs_phs_cache` equivalent for cluster pairs.
    phs_cache: RefCell<HashMap<i32, Vec<u8>>>,
}

impl<'a> Q3Collision<'a> {
    /// `createQ3Collision` in `q3/index.ts` (decoded map expected):
    /// `Q3Collision::from_world(CollisionWorld::new(&map))`.
    pub fn from_world(world: CollisionWorld<'a>) -> Self {
        Self {
            world,
            phs_cache: RefCell::new(HashMap::new()),
        }
    }

    pub fn new(map: &'a crate::q3_map::CollisionMapData) -> Self {
        Self {
            world: CollisionWorld::new(map),
            phs_cache: RefCell::new(HashMap::new()),
        }
    }

    pub fn world(&self) -> &CollisionWorld<'a> {
        &self.world
    }

    pub fn point_leaf(&self, point: Vec3) -> i32 {
        self.world.point_leafnum(point)
    }

    pub fn leaf_area(&self, index: i32) -> i32 {
        self.world.leaf_area(index as usize)
    }

    pub fn leaf_cluster(&self, index: i32) -> i32 {
        self.world.leaf_cluster(index as usize)
    }

    pub fn model_bounds(&self, index: usize) -> Bounds {
        self.world.model_bounds(index)
    }

    pub fn box_leaves(&self, bounds: &Bounds, limit: usize) -> LeafQueryResult {
        let result = self.world.box_leafnums(bounds, limit);
        LeafQueryResult {
            leaves: result.leaves,
            topnode: result.topnode,
            overflowed: result.overflowed,
        }
    }

    pub fn areas_connected(&self, first: i32, second: i32) -> bool {
        self.world.areas_connected(first, second)
    }

    pub fn area_bits(&self, area: i32) -> Vec<u8> {
        let count = self.world.area_count() as usize;
        let mut buffer = vec![0u8; (count + 7) >> 3];
        self.world.area_bits(area, &mut buffer);
        buffer
    }

    pub fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        if !phs {
            return self.world.cluster_visible(from, to);
        }
        if to < 0 || to >= self.world.cluster_count() {
            return false;
        }
        let count = self.world.cluster_count() as usize;
        if let Some(row) = self.phs_cache.borrow().get(&from) {
            return row[to as usize >> 3] & (1 << (to & 7)) != 0;
        }
        let row_len = (count + 7) >> 3;
        let mut row = vec![0u8; row_len];
        let from_row = self.world.cluster_byte_row(from);
        row[..row_len.min(from_row.len())]
            .copy_from_slice(&from_row[..row_len.min(from_row.len())]);
        for cluster in 0..count {
            if !self.world.cluster_visible(from, cluster as i32) {
                continue;
            }
            let adjacent = self.world.cluster_byte_row(cluster as i32);
            for i in 0..row_len.min(adjacent.len()) {
                row[i] |= adjacent[i];
            }
        }
        let visible = row[to as usize >> 3] & (1 << (to & 7)) != 0;
        self.phs_cache.borrow_mut().insert(from, row);
        visible
    }

    pub fn adjust_area_portal_state(&self, first: i32, second: i32, open: bool) {
        self.world.adjust_area_portal_state(first, second, open);
    }

    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        match &query.target {
            QueryTarget::World => PointContentsResult::Q3 {
                contents: self.world.point_contents_model(query.point, 0),
            },
            QueryTarget::Model {
                model,
                origin,
                angles,
            } => PointContentsResult::Q3 {
                contents: self.world.transformed_point_contents(
                    query.point,
                    *model as i32,
                    *origin,
                    *angles,
                ),
            },
        }
    }

    pub fn trace(&self, query: &ContractTraceQuery) -> TraceResult {
        let (target, model) = match &query.target {
            QueryTarget::World => (query_target_none(), 0i32),
            QueryTarget::Model {
                model,
                origin,
                angles,
            } => (Some((*origin, *angles)), *model as i32),
        };
        let (mask, curves, player_curve_clip) = policy_mask_and_flags(&query.policy);
        let shape = match query.shape {
            quake_contracts::scene_trace::TraceShape::Point => TraceShape::Point,
            quake_contracts::scene_trace::TraceShape::Box { bounds } => TraceShape::Box {
                mins: bounds.min,
                maxs: bounds.max,
            },
            quake_contracts::scene_trace::TraceShape::Capsule { bounds } => TraceShape::Capsule {
                mins: bounds.min,
                maxs: bounds.max,
            },
        };
        let local = TraceQuery {
            start: query.start,
            end: query.end,
            shape,
            mask,
            model_index: Some(model),
            curves: Some(curves),
            player_curve_clip: Some(player_curve_clip),
        };
        let result = match target {
            None => self.world.trace_source(&local),
            Some((origin, angles)) => self.world.transformed_trace_source(&local, origin, angles),
        };
        let view = crate::q3_world::source_trace_view(&result);
        let contact = match view.contact {
            crate::q3_world::TraceContact::Plane(plane) => TraceContact::Plane { plane },
            crate::q3_world::TraceContact::None => TraceContact::None,
        };
        let fields = TraceFields {
            fraction: result.fraction as f32,
            end: result.end,
            start_solid: result.start_solid,
            all_solid: result.all_solid,
            contact,
            hit: if result.fraction < 1.0 || result.start_solid {
                TraceHit::World {
                    model: model as u32,
                }
            } else {
                TraceHit::None
            },
        };
        TraceResult::Q3 {
            fields,
            contents: result.contents,
            surface_flags: result.surface_flags,
            source_plane: quake_contracts::scene::BspPlane {
                plane: Plane {
                    normal: result.plane.normal,
                    distance: result.plane.distance,
                },
                plane_type: result.plane.plane_type,
                signbits: result.plane.signbits,
            },
        }
    }

    /// `traceMedia` in `world/collision/q3/index.ts`.
    pub fn trace_media(&self, query: &ContractTraceQuery, fraction: f32) -> crate::media::TraceMedia {
        let model = match &query.target {
            QueryTarget::World => 0i32,
            QueryTarget::Model { model, .. } => *model as i32,
        };
        let (mask, _, _) = policy_mask_and_flags(&query.policy);
        let shape = match query.shape {
            quake_contracts::scene_trace::TraceShape::Point => TraceShape::Point,
            quake_contracts::scene_trace::TraceShape::Box { bounds } => TraceShape::Box {
                mins: bounds.min,
                maxs: bounds.max,
            },
            quake_contracts::scene_trace::TraceShape::Capsule { bounds } => TraceShape::Capsule {
                mins: bounds.min,
                maxs: bounds.max,
            },
        };
        let local = TraceQuery {
            start: query.start,
            end: query.end,
            shape,
            mask,
            model_index: Some(model),
            curves: None,
            player_curve_clip: None,
        };
        self.world.trace_media(&local, fraction)
    }
}

#[cfg(test)]
mod q3_collision_tests {
    use super::*;
    use quake_contracts::math::{bounds, plane, vec3};
    use quake_contracts::scene::{BspChild, BspNode, BspPlane, Q3BspBrush, Q3BspBrushSide, Q3BspLeaf, Q3BspModel, Q3BspShader, Q3WorldGeometry};
    use quake_contracts::scene_trace::{PointContentsQuery, TracePolicy, TraceShape as ContractShape};

    fn map() -> crate::q3_map::CollisionMapData {
        let plane = |normal: Vec3, distance: f32, plane_type: i32| BspPlane {
            plane: plane(normal, distance),
            plane_type,
            signbits: 0,
        };
        let envelope = bounds(vec3(-64.0, -64.0, -64.0), vec3(64.0, 64.0, 64.0));
        let geometry = Q3WorldGeometry {
            entities: String::new(),
            shaders: vec![Q3BspShader { name: "solid".to_string(), surface_flags: 16, content_flags: 1 }],
            planes: vec![
                plane(vec3(0.0, 0.0, -1.0), 0.0, 5),
                plane(vec3(0.0, 0.0, 1.0), 10.0, 2),
                plane(vec3(1.0, 0.0, 0.0), 64.0, 0),
                plane(vec3(-1.0, 0.0, 0.0), 64.0, 3),
                plane(vec3(0.0, 1.0, 0.0), 64.0, 1),
                plane(vec3(0.0, -1.0, 0.0), 64.0, 4),
            ],
            nodes: vec![BspNode { plane: 1, children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }] }],
            leaves: vec![
                Q3BspLeaf { cluster: 0, area: 0, bounds: envelope, surfaces: (0, 0), brushes: (0, 1) },
                Q3BspLeaf { cluster: 1, area: 1, bounds: envelope, surfaces: (0, 0), brushes: (0, 0) },
            ],
            leaf_surfaces: vec![],
            leaf_brushes: vec![0],
            models: vec![Q3BspModel { bounds: envelope, surfaces: (0, 0), brushes: (0, 0) }],
            brushes: vec![Q3BspBrush { sides: (0, 6), shader: 0 }],
            brush_sides: vec![
                Q3BspBrushSide { plane: 0, shader: 0 },
                Q3BspBrushSide { plane: 1, shader: 0 },
                Q3BspBrushSide { plane: 2, shader: 0 },
                Q3BspBrushSide { plane: 3, shader: 0 },
                Q3BspBrushSide { plane: 4, shader: 0 },
                Q3BspBrushSide { plane: 5, shader: 0 },
            ],
            vertices: vec![],
            indices: vec![],
            surfaces: vec![],
            visibility: None,
        };
        crate::q3_map::decoded_collision_map(&geometry)
    }

    #[test]
    fn dispatcher_trace_hit_and_miss() {
        let data = map();
        let collision = Q3Collision::new(&data);
        let query = ContractTraceQuery {
            start: vec3(0.0, 0.0, 10.0),
            end: vec3(0.0, 0.0, -10.0),
            shape: ContractShape::Point,
            policy: TracePolicy::Q3 { contents_mask: 1, curves: true, player_curve_clip: true },
            target: QueryTarget::World,
            pass_actor: None,
        };
        let result = collision.trace(&query);
        match result {
            TraceResult::Q3 { fields, contents, .. } => {
                assert!(fields.fraction < 1.0);
                assert_eq!(contents, 1);
            }
            _ => panic!("expected q3 trace"),
        }
        let point_query = PointContentsQuery {
            point: vec3(0.0, 0.0, 5.0),
            target: QueryTarget::World,
            policy: TracePolicy::Q3 { contents_mask: 1, curves: true, player_curve_clip: true },
            pass_actor: None,
        };
        let contents = collision.point_contents(&point_query);
        match contents {
            PointContentsResult::Q3 { contents } => assert_eq!(contents, 1),
            _ => panic!("expected q3 contents"),
        }
    }

    #[test]
    fn dispatcher_media_open() {
        let data = map();
        let collision = Q3Collision::new(&data);
        let query = ContractTraceQuery {
            start: vec3(0.0, 0.0, 20.0),
            end: vec3(0.0, 0.0, 30.0),
            shape: ContractShape::Point,
            policy: TracePolicy::Q3 { contents_mask: 1, curves: true, player_curve_clip: true },
            target: QueryTarget::World,
            pass_actor: None,
        };
        let media = collision.trace_media(&query, 1.0);
        assert!(media.in_open);
    }
}

fn query_target_none() -> Option<(Vec3, Vec3)> {
    None
}

fn policy_mask_and_flags(policy: &quake_contracts::scene_trace::TracePolicy) -> (i32, bool, bool) {
    match policy {
        quake_contracts::scene_trace::TracePolicy::Q3 {
            contents_mask,
            curves,
            player_curve_clip,
        } => (*contents_mask, *curves, *player_curve_clip),
        quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask, .. } => {
            let converted = crate::collision2::geometry_mask(
                crate::collision2::TracePolicy::Q2 {
                    contents_mask: *contents_mask,
                },
                CollisionFamily::Q3,
            );
            (converted, true, true)
        }
        quake_contracts::scene_trace::TracePolicy::Q1 { .. } => {
            let converted = crate::collision2::geometry_mask(
                crate::collision2::TracePolicy::Q1,
                CollisionFamily::Q3,
            );
            (converted, true, true)
        }
    }
}

pub struct LeafQueryResult {
    pub leaves: Vec<usize>,
    pub topnode: Option<usize>,
    pub overflowed: bool,
}
