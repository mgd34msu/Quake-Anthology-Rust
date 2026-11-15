// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the visibility primitives port.

use super::*;
use quake_contracts::math::{Bounds, Plane, Vec3};
#[path = "tests/visibility_goldens.rs"]
mod visibility_goldens;

fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn node(plane: usize, front: BspChild, back: BspChild) -> BspNode {
    BspNode {
        plane,
        children: [front, back],
        bounds: Bounds {
            min: v3(-100.0, -100.0, -100.0),
            max: v3(100.0, 100.0, 100.0),
        },
    }
}

fn leaf(index: usize) -> BspChild {
    BspChild::Leaf(index)
}

fn vis_leaf(
    contents: i64,
    cluster: i64,
    area: i64,
    min: Vec3,
    max: Vec3,
    first: i64,
    count: i64,
    vis_offset: Option<i64>,
) -> BspLeaf {
    BspLeaf {
        cluster,
        area,
        contents,
        bounds: Bounds { min, max },
        faces: IndexRange { first, count },
        vis_offset,
    }
}

fn vis_camera() -> SceneCamera {
    use crate::view::perspective_projection;
    use quake_contracts::math::Axis;
    SceneCamera {
        origin: v3(50.0, 50.0, 0.0),
        axis: Axis {
            forward: v3(1.0, 0.0, 0.0),
            left: v3(0.0, 1.0, 0.0),
            up: v3(0.0, 0.0, 1.0),
        },
        projection: perspective_projection(90.0, 90.0, 1000.0, None).unwrap(),
        clip: crate::view::ClipKind::None,
    }
}

fn vis_world(kind: WorldKind) -> VisibilityWorld {
    VisibilityWorld {
        kind,
        planes: vec![
            Plane {
                normal: v3(1.0, 0.0, 0.0),
                distance: 0.0,
            },
            Plane {
                normal: v3(0.0, 1.0, 0.0),
                distance: 0.0,
            },
        ],
        nodes: vec![
            node(0, BspChild::Leaf(0), BspChild::Node(1)),
            node(1, BspChild::Leaf(1), BspChild::Leaf(2)),
        ],
        leaves: vec![
            vis_leaf(
                0,
                0,
                0,
                v3(0.0, -100.0, -100.0),
                v3(100.0, 100.0, 100.0),
                0,
                2,
                Some(0),
            ),
            vis_leaf(
                0,
                1,
                1,
                v3(-100.0, 0.0, -100.0),
                v3(0.0, 100.0, 100.0),
                2,
                1,
                Some(0),
            ),
            vis_leaf(
                0,
                2,
                1,
                v3(-100.0, -100.0, -100.0),
                v3(0.0, 0.0, 100.0),
                3,
                0,
                Some(0),
            ),
        ],
        leaf_members: vec![10, 11, 20, 30],
        surface_count: 64,
        visibility: match kind {
            WorldKind::Q2 => WorldVisibilityData::Q2(Some(Q2Visibility {
                clusters: vec![Q2Cluster { pvs_offset: 0 }, Q2Cluster { pvs_offset: 1 }],
                compressed: vec![0xff, 0, 1],
            })),
            WorldKind::Q1 => WorldVisibilityData::Q1 {
                bytes: vec![255],
                visible_leaves: 2,
            },
            WorldKind::Q3 => WorldVisibilityData::Q3 {
                cluster_count: 3,
                bytes_per_cluster: 1,
                bits: vec![0b111],
            },
        },
    }
}

#[test]
fn world_matches_oracle() {
    use visibility_goldens::WORLD_OBS;
    let camera = vis_camera();
    for (key, expected) in WORLD_OBS {
        let result = match *key {
            "vis-q2" => visible_world(
                &vis_world(WorldKind::Q2),
                &camera,
                &VisibilityOptions::default(),
            )
            .unwrap(),
            "vis-novisl" => visible_world(
                &vis_world(WorldKind::Q2),
                &camera,
                &VisibilityOptions {
                    no_vis: true,
                    ..Default::default()
                },
            )
            .unwrap(),
            "vis-nocull" => visible_world(
                &vis_world(WorldKind::Q2),
                &camera,
                &VisibilityOptions {
                    visible_areas: Some(vec![0]),
                    ..Default::default()
                },
            )
            .unwrap(),
            "vis-q1" => visible_world(
                &vis_world(WorldKind::Q1),
                &camera,
                &VisibilityOptions::default(),
            )
            .unwrap(),
            _ => continue,
        };
        assert_eq!(vis_text(&result), *expected, "{key}");
    }
}

fn vis_text(result: &VisibleWorld) -> String {
    let mut mask_entries: Vec<(&usize, &i32)> = result.surface_dlight_masks.iter().collect();
    mask_entries.sort_by_key(|(k, _)| **k);
    let masks = mask_entries
        .iter()
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "leaf={} leaves={} surfaces={} masks={}",
        result.leaf,
        result
            .leaves
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(","),
        result
            .surfaces
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(","),
        masks,
    )
}

#[test]
fn visibility_oracle() {
    let planes = [
        Plane {
            normal: v3(1.0, 0.0, 0.0),
            distance: 0.0,
        },
        Plane {
            normal: v3(0.0, 1.0, 0.0),
            distance: 0.0,
        },
    ];
    let nodes = [
        node(0, leaf(0), BspChild::Node(1)),
        node(1, leaf(1), leaf(2)),
    ];
    let vis = || Q2Visibility {
        clusters: vec![Q2Cluster { pvs_offset: 0 }, Q2Cluster { pvs_offset: 1 }],
        compressed: vec![0xff, 0, 1],
    };
    let bytes_text = |result: Result<Option<Vec<u8>>, String>| -> String {
        match result {
            Ok(Some(bytes)) => bytes
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
            Ok(None) => "null".to_string(),
            Err(error) => format!("RangeError:{error}"),
        }
    };
    let mut observed: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: String| {
        observed.push((name.to_string(), value));
    };

    push(
        "leaf-l",
        world_point_leaf(&planes, &nodes, 3, v3(-5.0, 50.0, 0.0))
            .unwrap()
            .to_string(),
    );
    push(
        "leaf-n1",
        world_point_leaf(&planes, &nodes, 3, v3(5.0, 5.0, 0.0))
            .unwrap()
            .to_string(),
    );
    push(
        "leaf-n2",
        world_point_leaf(&planes, &nodes, 3, v3(5.0, -5.0, 0.0))
            .unwrap()
            .to_string(),
    );
    push(
        "leaf-empty",
        world_point_leaf(&planes, &[], 0, v3(0.0, 0.0, 0.0))
            .unwrap()
            .to_string(),
    );
    push(
        "leaf-emptyleaves",
        world_point_leaf(&planes, &[], 1, v3(0.0, 0.0, 0.0))
            .unwrap()
            .to_string(),
    );

    push("pvs-0", bytes_text(q2_pvs(&vis(), 0)));
    push("pvs-1", bytes_text(q2_pvs(&vis(), 1)));
    push("pvs-neg", bytes_text(q2_pvs(&vis(), -1)));
    push("pvs-trunc", bytes_text(q2_pvs(&vis(), 5)));
    push(
        "pvs-badrun",
        bytes_text(q2_pvs(
            &Q2Visibility {
                clusters: vec![Q2Cluster { pvs_offset: 0 }],
                compressed: vec![0],
            },
            0,
        )),
    );
    push(
        "pvs-badrun2",
        bytes_text(q2_pvs(
            &Q2Visibility {
                clusters: vec![Q2Cluster { pvs_offset: 0 }],
                compressed: vec![0, 9],
            },
            0,
        )),
    );
    push(
        "pvs-negnum",
        bytes_text(q2_pvs(
            &Q2Visibility {
                clusters: vec![Q2Cluster { pvs_offset: -1 }],
                compressed: vec![],
            },
            0,
        )),
    );

    push(
        "frustum-front",
        remaining_frustum_planes(
            Bounds {
                min: v3(0.0, 5.0, 0.0),
                max: v3(10.0, 10.0, 10.0),
            },
            &[
                Plane {
                    normal: v3(0.0, 1.0, 0.0),
                    distance: 0.0,
                },
                Plane {
                    normal: v3(-1.0, 0.0, 0.0),
                    distance: -20.0,
                },
            ],
            0b11,
        )
        .map(|bits| bits.to_string())
        .unwrap_or("null".to_string()),
    );
    push(
        "frustum-out",
        remaining_frustum_planes(
            Bounds {
                min: v3(0.0, -10.0, 0.0),
                max: v3(10.0, -5.0, 0.0),
            },
            &[Plane {
                normal: v3(0.0, 1.0, 0.0),
                distance: 0.0,
            }],
            1,
        )
        .map(|bits| bits.to_string())
        .unwrap_or("null".to_string()),
    );

    let index = build_ancestor_index(&nodes, 3, false);
    push(
        "anc-parents",
        format!(
            "[{}]/[{}]/{}",
            index
                .node_parents
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            index
                .leaf_parents
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            index.unsafe_
        ),
    );

    assert_eq!(observed.len(), visibility_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(visibility_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
