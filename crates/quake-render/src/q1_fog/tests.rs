// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::submissions::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, CullMode, DepthTest,
    RenderState, RenderVertex, TextureBinding,
};
use quake_contracts::math::{Vec2, Vec3, Vec4};
use std::rc::Rc;

mod q1_fog_goldens;
use q1_fog_goldens::OBS;

fn state(destination: BlendFactor) -> RenderState {
    RenderState {
        blend_source: BlendFactor::SrcAlpha,
        blend_destination: destination,
        depth_test: DepthTest::LessEqual,
        depth_write: true,
        alpha_test: AlphaTest::None,
        cull: CullMode::None,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
    }
}

fn batch(destination: BlendFactor, fog: Option<BatchFog>) -> DrawBatch {
    DrawBatch {
        fog,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0],
        texture: Rc::new(TextureBinding::RetainCurrentTexture),
        state: state(destination),
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single {
            vertices: vec![RenderVertex {
                position: Vec4 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 1.0,
                },
                tex_coord: Vec2 { x: 0.0, y: 0.0 },
                color: Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                    w: 1.0,
                },
            }],
        },
    }
}

fn fog_text(fog: &BatchFog) -> String {
    match fog {
        BatchFog::Exp2 { density, color, .. } => format!(
            "{{\"kind\":\"exp2\",\"density\":{},\"color\":{{\"x\":{},\"y\":{},\"z\":{}}}}}",
            density, color.x, color.y, color.z
        ),
        BatchFog::Constant { color, amount } => format!(
            "{{\"kind\":\"constant\",\"color\":{{\"x\":{},\"y\":{},\"z\":{}}},\"amount\":{}}}",
            color.x, color.y, color.z, amount
        ),
    }
}

fn fog_input() -> Q1SceneFog {
    Q1SceneFog {
        density: 0.02,
        color: [10.0, 20.0, 30.0],
    }
}

#[test]
fn fog_application_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "fog-applied" => {
                let operations = fog_scene_operations(
                    &[RenderOperation::Draw {
                        batches: vec![
                            batch(BlendFactor::OneMinusSrcAlpha, None),
                            batch(BlendFactor::One, None),
                            batch(
                                BlendFactor::OneMinusSrcAlpha,
                                Some(BatchFog::Constant {
                                    color: Vec3 {
                                        x: 1.0,
                                        y: 1.0,
                                        z: 1.0,
                                    },
                                    amount: 0.5,
                                }),
                            ),
                        ],
                    }],
                    Some(fog_input()),
                );
                match &operations[0] {
                    RenderOperation::Draw { batches } => {
                        let text = batches
                            .iter()
                            .map(|batch| fog_text(batch.fog.as_ref().unwrap()))
                            .collect::<Vec<_>>()
                            .join(",");
                        assert_eq!(format!("[{text}]"), *expected, "{key}");
                    }
                    _ => panic!("{key}"),
                }
            }
            "fog-off" => {
                let result = fog_scene_operations(
                    &[RenderOperation::Draw {
                        batches: vec![batch(BlendFactor::One, None)],
                    }],
                    None,
                );
                assert_eq!(result.len(), 1, "{key}");
            }
            "fog-zero" => {
                let result = fog_scene_operations(
                    &[RenderOperation::Draw {
                        batches: vec![batch(BlendFactor::One, None)],
                    }],
                    Some(Q1SceneFog {
                        density: 0.0,
                        color: [10.0, 20.0, 30.0],
                    }),
                );
                match &result[0] {
                    RenderOperation::Draw { batches } => assert!(batches[0].fog.is_none(), "{key}"),
                    _ => panic!("{key}"),
                }
            }
            "fog-passthru" => {
                let result = fog_scene_operations(
                    &[RenderOperation::DepthRange { range: [0.0, 1.0] }],
                    Some(fog_input()),
                );
                assert!(
                    matches!(result[0], RenderOperation::DepthRange { .. }),
                    "{key}"
                );
            }
            "fog-opacity" => {
                let result = fog_scene_operations(
                    &[RenderOperation::ObjectOpacity {
                        opacity: 0.5,
                        batches: vec![batch(BlendFactor::One, None)],
                    }],
                    Some(fog_input()),
                );
                match &result[0] {
                    RenderOperation::ObjectOpacity { batches, .. } => {
                        assert!(
                            matches!(batches[0].fog, Some(BatchFog::Exp2 { .. })),
                            "{key}"
                        );
                    }
                    _ => panic!("{key}"),
                }
            }
            _ => {}
        }
    }
}
