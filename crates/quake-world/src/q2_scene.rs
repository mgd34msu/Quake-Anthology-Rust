// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 scene query dispatcher (`world/collision/index.ts` over `Q2Collision`).
//! Geometry-only: the shared dispatcher traces actors only against Q1
//! geometry, so Q2 queries never run the actor loop.

use crate::q2_provider::Q2Collision;
use crate::scene_queries::BoxLeaves;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene::Q2WorldGeometry;
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, TraceQuery, TraceResult,
};
use quake_core::numeric::NumericOperations;

#[path = "sceneq2_goldens.rs"]
#[allow(dead_code)]
mod sceneq2_goldens;

pub struct Q2SceneQueries<'a> {
    pub collision: Q2Collision<'a>,
    numeric: NumericOperations,
}

impl<'a> Q2SceneQueries<'a> {
    pub fn new(geometry: &'a Q2WorldGeometry, numeric: NumericOperations) -> Self {
        Self {
            collision: Q2Collision::new(geometry),
            numeric,
        }
    }

    pub fn trace(&mut self, query: &TraceQuery) -> TraceResult {
        self.collision.trace(query, &self.numeric)
    }

    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        self.collision.point_contents(query, &self.numeric)
    }

    pub fn point_leaf(&self, point: Vec3) -> u32 {
        self.collision.point_leaf(point, 0) as u32
    }

    pub fn leaf_cluster(&self, leaf: u32) -> i32 {
        self.collision.leaf_cluster(leaf as usize)
    }

    pub fn leaf_area(&self, leaf: u32) -> i32 {
        self.collision.leaf_area(leaf as usize)
    }

    pub fn model_bounds(&self, model: usize) -> Bounds {
        self.collision.model_bounds(model)
    }

    /// `boxLeaves` + `topnode` (the world headnode is the default headnode).
    pub fn box_leaves(&self, bounds: &Bounds, limit: usize) -> BoxLeaves {
        let (leaves, topnode, overflow) = self.collision.box_leaves(bounds, limit, 0);
        BoxLeaves {
            leaves: leaves.into_iter().map(|leaf| leaf as u32).collect(),
            topnode,
            overflow,
        }
    }

    pub fn areas_connected(&self, first: u32, second: u32) -> bool {
        self.collision
            .areas_connected(first as usize, second as usize)
    }

    pub fn area_bits(&self, area: u32) -> Vec<u8> {
        self.collision.area_bits(area as i32)
    }

    /// `kind: "pvs" | "phs"` in `src/world/collision/index.ts`.
    pub fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        self.collision.cluster_visible(from, to, phs)
    }

    pub fn set_area_portal_state(&mut self, portal: i32, open: bool) {
        self.collision.set_area_portal_state(portal, open);
    }

    pub fn portal_state(&self) -> Vec<i32> {
        self.collision.portal_state()
    }

    pub fn restore_portal_state(&mut self, open: &[i32]) {
        self.collision.restore_portal_state(open);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Plane};
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::scene::{
        BspChild, BspNode, BspPlane, Q2Area, Q2AreaPortal, Q2Brush, Q2BrushSide, Q2Leaf,
        Q2TextureInfo, Q2Visibility, Q2WorldModel,
    };
    use quake_contracts::scene_trace::{LeafContentsKind, QueryTarget, TracePolicy, TraceShape};

    fn num(value: f32) -> String {
        format!("{}", value as f64)
    }

    /// Oracle geometry from `/tmp/sceneq2_golden.ts` (same as the Q2 oracle).
    fn geometry() -> Q2WorldGeometry {
        let plane = |normal: Vec3, distance: i32, plane_type: i32| BspPlane {
            plane: Plane {
                normal,
                distance: distance as f32,
            },
            plane_type,
            signbits: 0,
        };
        let envelope = Bounds {
            min: vec3(-16.0, -16.0, -16.0),
            max: vec3(16.0, 16.0, 16.0),
        };
        Q2WorldGeometry {
            planes: vec![
                plane(vec3(1.0, 0.0, 0.0), 2, 0),
                plane(vec3(-1.0, 0.0, 0.0), 2, 3),
                plane(vec3(0.0, 1.0, 0.0), 2, 1),
                plane(vec3(0.0, -1.0, 0.0), 2, 4),
                plane(vec3(0.0, 0.0, 1.0), 2, 2),
                plane(vec3(0.0, 0.0, -1.0), 2, 5),
            ],
            nodes: vec![BspNode {
                plane: 0,
                children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }],
            }],
            leaves: vec![
                Q2Leaf {
                    contents: 0,
                    merged_contents: 0,
                    cluster: 0,
                    area: 1,
                    brushes: (0, 1),
                },
                Q2Leaf {
                    contents: 1,
                    merged_contents: 1,
                    cluster: 0,
                    area: 1,
                    brushes: (0, 1),
                },
            ],
            leaf_brushes: vec![0, 0],
            texture_info: vec![Q2TextureInfo {
                name: "bspbrick".to_string(),
                flags: 0,
                value: 0,
                material: String::new(),
            }],
            brushes: vec![Q2Brush {
                sides: (0, 6),
                contents: 1,
            }],
            brush_sides: vec![
                Q2BrushSide {
                    plane: 0,
                    texture_info: 0,
                },
                Q2BrushSide {
                    plane: 1,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 2,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 3,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 4,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 5,
                    texture_info: -1,
                },
            ],
            models: vec![Q2WorldModel {
                bounds: envelope,
                headnode: 0,
            }],
            areas: vec![Q2Area { portals: (0, 1) }, Q2Area { portals: (0, 1) }],
            area_portals: vec![Q2AreaPortal {
                portal: 1,
                other_area: 1,
            }],
            visibility: Some(Q2Visibility {
                clusters: vec![(0, -1), (0, -1)],
                compressed: vec![0b1010],
            }),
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

    #[test]
    fn q2_scene_match_oracle() {
        let geometry = geometry();
        let mut scene = Q2SceneQueries::new(
            &geometry,
            NumericOperations::new(NumericProfile::q3_binary32()),
        );
        let policy = TracePolicy::Q2 {
            contents_mask: 0x1,
            leaf_contents: LeafContentsKind::Stored,
        };
        let query = |start: Vec3, end: Vec3| TraceQuery {
            start,
            end,
            shape: TraceShape::Point,
            target: QueryTarget::World,
            policy: policy.clone(),
            pass_actor: None,
        };
        let got = vec![
            (
                "disp-q2-trace-hit".to_string(),
                result_string(&scene.trace(&query(vec3(-8.0, 0.0, 0.0), vec3(8.0, 0.0, 0.0)))),
            ),
            (
                "disp-q2-trace-miss".to_string(),
                result_string(&scene.trace(&query(vec3(-8.0, 10.0, 0.0), vec3(8.0, 10.0, 0.0)))),
            ),
            (
                "disp-q2-pc".to_string(),
                match scene.point_contents(&PointContentsQuery {
                    point: vec3(0.0, 0.0, 0.0),
                    target: QueryTarget::World,
                    policy: policy.clone(),
                    pass_actor: None,
                }) {
                    PointContentsResult::Q2 { stored, merged } => {
                        format!("{stored},{merged}")
                    }
                    _ => "wrong-kind".to_string(),
                },
            ),
            (
                "disp-q2-point-leaf".to_string(),
                scene.point_leaf(vec3(8.0, 0.0, 0.0)).to_string(),
            ),
            (
                "disp-q2-leaf-cluster".to_string(),
                scene.leaf_cluster(1).to_string(),
            ),
            (
                "disp-q2-leaf-area".to_string(),
                scene.leaf_area(1).to_string(),
            ),
            ("disp-q2-box-leaves".to_string(), {
                let leaves = scene.box_leaves(
                    &Bounds {
                        min: vec3(-4.0, -4.0, -4.0),
                        max: vec3(4.0, 4.0, 4.0),
                    },
                    10,
                );
                format!(
                    "{}|top={}|ov={}",
                    leaves
                        .leaves
                        .iter()
                        .map(|leaf| leaf.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                    leaves
                        .topnode
                        .map_or("null".to_string(), |top| top.to_string()),
                    leaves.overflow
                )
            }),
            (
                "disp-q2-areas".to_string(),
                scene.areas_connected(1, 1).to_string(),
            ),
            (
                "disp-q2-cv".to_string(),
                scene.cluster_visible(0, 1, false).to_string(),
            ),
            (
                "disp-q2-bits".to_string(),
                scene
                    .area_bits(1)
                    .iter()
                    .map(|b| b.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        ];
        let expected: Vec<(String, String)> = sceneq2_goldens::SCENEQ2_CASES[0]
            .obs
            .iter()
            .map(|obs| (obs.key.to_string(), obs.value.to_string()))
            .collect();
        assert_eq!(got, expected, "sceneq2 case");
    }
}
