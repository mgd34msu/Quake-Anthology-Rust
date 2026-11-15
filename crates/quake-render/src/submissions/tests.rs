// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_contracts::math::{Vec2, Vec3, Vec4};
use std::rc::Rc;

mod submissions_goldens;
use submissions_goldens::OBS;

fn vertex() -> RenderVertex {
    RenderVertex {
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
    }
}

fn state() -> RenderState {
    RenderState {
        blend_source: BlendFactor::One,
        blend_destination: BlendFactor::Zero,
        depth_test: DepthTest::LessEqual,
        depth_write: true,
        alpha_test: AlphaTest::None,
        cull: CullMode::Back,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
    }
}

fn batch_texture(ordinal: u32) -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0, 1],
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(RendererImage { ordinal }),
        }),
        state: state(),
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single {
            vertices: vec![vertex()],
        },
    }
}

fn batch() -> DrawBatch {
    batch_texture(7)
}

fn err_text(error: &str) -> String {
    error.to_string()
}

fn finish_kinds(operations: &[RenderOperation]) -> Vec<String> {
    operations
        .iter()
        .map(|operation| match operation {
            RenderOperation::Draw { .. } => "draw".to_string(),
            RenderOperation::Cull { .. } => "cull".to_string(),
            RenderOperation::DepthRange { .. } => "depth-range".to_string(),
            _ => "other".to_string(),
        })
        .collect()
}

fn batch_count(operations: &[RenderOperation]) -> Vec<usize> {
    operations
        .iter()
        .map(|operation| match operation {
            RenderOperation::Draw { batches } => batches.len(),
            _ => 0,
        })
        .collect()
}

fn single_vertices(operation: &RenderOperation) -> (usize, usize, Vec<u32>) {
    match operation {
        RenderOperation::Draw { batches } => match &batches[0].texturing {
            BatchTexturing::Single { vertices } => {
                (batches.len(), vertices.len(), batches[0].indices.clone())
            }
            _ => (batches.len(), 0, vec![]),
        },
        _ => (0, 0, vec![]),
    }
}

#[test]
fn finish_ordering_matches_oracle() {
    for (key, expected) in OBS {
        if *key == "finish-order" {
            let sorted_b = compiled_draw_group(
                CompiledMaterial { finished_sort: 5.0 },
                vec![batch(), batch()],
            );
            let sorted_a =
                compiled_draw_group(CompiledMaterial { finished_sort: 1.0 }, vec![batch()]);
            let opaque =
                sequence_draw_group(SequencePhase::Opaque, vec![batch(), batch(), batch()]);
            let sky = sequence_draw_group(SequencePhase::Sky, vec![batch()]);
            let translucent =
                sequence_draw_group(SequencePhase::Translucent, vec![batch(), batch()]);
            let input = [
                SceneOperation::Group(sorted_b),
                SceneOperation::Group(opaque),
                SceneOperation::Group(sorted_a),
                SceneOperation::Group(translucent),
                SceneOperation::Group(sky),
            ];
            let result = finish_scene_operations(&input).unwrap();
            assert_eq!(
                batch_count(&result)
                    .iter()
                    .map(|count| count.to_string())
                    .collect::<Vec<_>>()
                    .join("-"),
                *expected,
                "{key}"
            );
        }
        if *key == "finish-flush" {
            let first = compiled_draw_group(CompiledMaterial { finished_sort: 5.0 }, vec![batch()]);
            let second =
                compiled_draw_group(CompiledMaterial { finished_sort: 1.0 }, vec![batch()]);
            let input = [
                SceneOperation::Group(first),
                SceneOperation::Operation(RenderOperation::Cull {
                    cull: CullMode::None,
                }),
                SceneOperation::Group(second),
            ];
            let result = finish_scene_operations(&input).unwrap();
            let (kinds, draws) = (finish_kinds(&result).join(","), result.len());
            assert_eq!(kinds, *expected.split('|').next().unwrap(), "{key}");
            assert_eq!(draws, 3, "{key}");
        }
    }
}

#[test]
fn merge_matches_oracle() {
    for (key, expected) in OBS {
        match *key {
            "merge-vertex" => {
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![batch(), batch()],
                }]);
                let (count, vertices, indices) = single_vertices(&result[0]);
                assert_eq!(
                    format!(
                        "{count},{vertices},{}",
                        indices
                            .iter()
                            .map(|i| i.to_string())
                            .collect::<Vec<_>>()
                            .join("-")
                    ),
                    *expected,
                    "{key}"
                );
            }
            "merge-block" => {
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![batch(), batch_texture(8)],
                }]);
                let (count, _, _) = single_vertices(&result[0]);
                assert_eq!(count, 2, "{key}");
            }
            "merge-lines" => {
                let mut first = batch();
                first.primitive = Rc::new(BatchPrimitive::Lines {
                    line_width: Some(1.0),
                });
                let mut second = batch();
                second.primitive = Rc::new(BatchPrimitive::Lines {
                    line_width: Some(2.0),
                });
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![first, second],
                }]);
                let (count, _, _) = single_vertices(&result[0]);
                assert_eq!(count, 2, "{key}");
            }
            "merge-fog" => {
                let fog = BatchFog::Exp2 {
                    effect: Some(FogEffect::Color),
                    color: Vec3 {
                        x: 1.0,
                        y: 2.0,
                        z: 3.0,
                    },
                    density: 0.5,
                };
                let mut first = batch();
                first.fog = Some(fog.clone());
                let mut second = batch();
                second.fog = Some(fog);
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![first, second],
                }]);
                let (count, _, _) = single_vertices(&result[0]);
                assert_eq!(count, 2, "{key}");
            }
            "merge-shared" => {
                let primitive = Rc::new(BatchPrimitive::Triangles);
                let texture = Rc::new(TextureBinding::BindImage {
                    image: Rc::new(RendererImage { ordinal: 7 }),
                });
                let mut first = batch();
                first.primitive = primitive.clone();
                first.texture = texture.clone();
                let mut second = batch();
                second.primitive = primitive;
                second.texture = texture;
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![first, second],
                }]);
                let (count, vertices, indices) = single_vertices(&result[0]);
                assert_eq!(
                    format!(
                        "{count},{vertices},{}",
                        indices
                            .iter()
                            .map(|i| i.to_string())
                            .collect::<Vec<_>>()
                            .join("-")
                    ),
                    *expected,
                    "{key}"
                );
            }
            "merge-diffprim" => {
                let primitive = Rc::new(BatchPrimitive::Triangles);
                let mut first = batch();
                first.primitive = primitive.clone();
                let second = batch_texture(7);
                let mut second = second;
                second.primitive = primitive;
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![first, second],
                }]);
                let (count, _, _) = single_vertices(&result[0]);
                assert_eq!(count, 2, "{key}");
            }
            "merge-pair" => {
                let pair = || {
                    let mut batch = batch();
                    batch.texturing = BatchTexturing::Pair {
                        vertices: vec![MultitextureVertex {
                            base: vertex(),
                            tex_coord2: Vec2 { x: 0.0, y: 0.0 },
                        }],
                        second: TextureBundle {
                            binding: Rc::new(TextureBinding::RetainCurrentTexture),
                            environment: BlendEnvironment::Modulate,
                        },
                    };
                    batch
                };
                let result = merge_draw_operations(&[RenderOperation::Draw {
                    batches: vec![pair(), pair()],
                }]);
                let (count, _, _) = single_vertices(&result[0]);
                assert_eq!(count, 2, "{key}");
            }
            "merge-passthru" => {
                let result = merge_draw_operations(&[
                    RenderOperation::Draw {
                        batches: vec![batch()],
                    },
                    RenderOperation::DepthRange { range: [0.0, 1.0] },
                    RenderOperation::Draw {
                        batches: vec![batch()],
                    },
                ]);
                assert_eq!(finish_kinds(&result).join(","), *expected, "{key}");
            }
            _ => {}
        }
    }
}

fn registry(identity: u32, ids: &[u32]) -> Rc<SceneMaterialRegistrations> {
    let provider = Rc::new(ProviderIdentity { owner: identity });
    let snapshot = ids
        .iter()
        .map(|id| {
            Rc::new(RegisteredSceneMaterial {
                registration: ShaderRegistration {
                    id: *id,
                    provider: provider.clone(),
                },
                finished_sort: 1.0,
            })
        })
        .collect();
    Rc::new(SceneMaterialRegistrations { snapshot, identity })
}

fn material(reg: &Rc<SceneMaterialRegistrations>, id: u32, sort: f64) -> RegisteredSceneMaterial {
    RegisteredSceneMaterial {
        registration: ShaderRegistration {
            id,
            provider: Rc::new(ProviderIdentity {
                owner: reg.identity,
            }),
        },
        finished_sort: sort,
    }
}

fn surface(view: &SourceViewOrder, surface: f64, fog: f64, dlight: f64) -> SourceSurfaceOrder {
    SourceSurfaceOrder {
        view: view.clone(),
        entity: SourceEntityOrder::World,
        surface,
        fog,
        dlight,
    }
}

#[test]
fn reservation_matches_oracle() {
    let reg = registry(1, &[]);
    let view = create_source_scene_order(reg.clone());
    assert_eq!(
        view.reserve_source_entity_range(100.0).unwrap(),
        0,
        "reserve-ok"
    );
    for (key, count) in [
        ("reserve-over", 1000.0),
        ("reserve-frac", 1.5),
        ("reserve-neg", -1.0),
    ] {
        let error = view.reserve_source_entity_range(count).unwrap_err();
        assert_eq!(
            err_text(&format!("RangeError:{error}")),
            "RangeError:Source view exceeds the refentity draw-sort field",
            "{key}"
        );
    }
}

#[test]
fn source_group_matches_oracle() {
    let reg = registry(1, &[1]);
    let view = create_source_scene_order(reg.clone());
    let mat = material(&reg, 1, 1.0);
    let ok = source_draw_group(mat.clone(), surface(&view, 3.0, 2.0, 1.0), vec![batch()]).unwrap();
    assert!(matches!(ok.order, SceneGroupOrder::Source { .. }), "src-ok");
    let error =
        source_draw_group(mat.clone(), surface(&view, -1.0, 2.0, 1.0), vec![batch()]).unwrap_err();
    assert_eq!(
        format!("RangeError:{error}"),
        "RangeError:Source surface index must be nonnegative",
        "src-surf"
    );
    let mut ref_surface = surface(&view, 3.0, 2.0, 1.0);
    ref_surface.entity = SourceEntityOrder::RefEntity { index: 1022.0 };
    let error = source_draw_group(mat.clone(), ref_surface, vec![batch()]).unwrap_err();
    assert_eq!(
        format!("RangeError:{error}"),
        "RangeError:Source refentity index exceeds the draw-sort field",
        "src-ref"
    );
    let error =
        source_draw_group(mat.clone(), surface(&view, 3.0, 32.0, 1.0), vec![batch()]).unwrap_err();
    assert_eq!(
        format!("RangeError:{error}"),
        "RangeError:Source fog index exceeds the draw-sort field",
        "src-fog"
    );
    let error =
        source_draw_group(mat.clone(), surface(&view, 3.0, 2.0, 4.0), vec![batch()]).unwrap_err();
    assert_eq!(
        format!("RangeError:{error}"),
        "RangeError:Source light flag exceeds the draw-sort field",
        "src-dl"
    );
    let alien = RegisteredSceneMaterial {
        registration: ShaderRegistration {
            id: 1,
            provider: Rc::new(ProviderIdentity { owner: 99 }),
        },
        finished_sort: 1.0,
    };
    let error = source_draw_group(alien, surface(&view, 3.0, 2.0, 1.0), vec![batch()]).unwrap_err();
    assert_eq!(
        error, "Source material belongs to another scene",
        "src-alien"
    );
    let empty = source_draw_group(mat, surface(&view, 3.0, 2.0, 1.0), vec![]).unwrap();
    assert_eq!(empty.operations.len(), 0, "src-empty");
}

#[test]
fn source_finish_matches_oracle() {
    let reg = registry(2, &[1, 2]);
    let view = create_source_scene_order(reg.clone());
    let material_b = material(&reg, 2, 9.0);
    let material_a = material(&reg, 1, 9.0);
    let mut surface_b = surface(&view, 1.0, 0.0, 0.0);
    surface_b.entity = SourceEntityOrder::RefEntity { index: 5.0 };
    let mut surface_a = surface(&view, 1.0, 0.0, 0.0);
    surface_a.entity = SourceEntityOrder::RefEntity { index: 3.0 };
    let group_b = source_draw_group(material_b, surface_b, vec![batch_texture(11)]).unwrap();
    let group_a = source_draw_group(material_a, surface_a, vec![batch_texture(22)]).unwrap();
    let result = finish_scene_operations(&[
        SceneOperation::Group(group_b),
        SceneOperation::Group(group_a),
    ])
    .unwrap();
    let ordinals: Vec<String> = result
        .iter()
        .filter_map(|operation| match operation {
            RenderOperation::Draw { batches } => match &*batches[0].texture {
                TextureBinding::BindImage { image } => Some(image.ordinal.to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(ordinals.join("-"), "22-11", "finish-source");
    assert_eq!(result.len(), 2, "finish-source-len");
    let ghost = material(&reg, 7, 1.0);
    let group_ghost =
        source_draw_group(ghost, surface(&view, 0.0, 0.0, 0.0), vec![batch()]).unwrap();
    let error = finish_scene_operations(&[SceneOperation::Group(group_ghost)]).unwrap_err();
    assert_eq!(
        error, "Source material has no published shader rank",
        "finish-ghost"
    );
}

#[test]
fn shadow_groups_match_oracle() {
    let reg = registry(1, &[1]);
    let view = create_source_scene_order(reg.clone());
    let mat = material(&reg, 1, 1.0);
    let volume = || ShadowVolume {
        positions: vec![Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }],
        indices: vec![0],
        mirror: false,
        white_image: RendererImage { ordinal: 1 },
    };
    let compiled = shadow_volume_group(mat.clone(), None, volume()).unwrap();
    assert!(
        matches!(compiled.order, SceneGroupOrder::Compiled { .. }),
        "shadow-compiled"
    );
    assert_eq!(compiled.operations.len(), 1, "shadow-compiled");
    let mut mirror = volume();
    mirror.mirror = true;
    let source = shadow_volume_group(mat, Some(surface(&view, 3.0, 2.0, 1.0)), mirror).unwrap();
    match (&source.order, &source.operations[0]) {
        (SceneGroupOrder::Source { .. }, RenderOperation::ShadowVolume(inner)) => {
            assert!(inner.mirror, "shadow-source")
        }
        _ => panic!("shadow-source"),
    }
    let group = source_draw_group(
        material(&reg, 1, 1.0),
        surface(&view, 3.0, 2.0, 1.0),
        vec![batch()],
    )
    .unwrap();
    let groups = [group];
    let batches = scene_model_batches(&groups);
    assert_eq!(batches.len(), 1, "model-batches");
}

#[test]
fn q2_lighting_merge() {
    let atlas = Rc::new(Q2ShadowAtlas {
        id: 3,
        texel_size: 1.0 / 2048.0,
        near_plane: 4.0,
    });
    let lights = Rc::new(vec![Q2FragmentLight {
        origin: Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        radius: 100.0,
        color: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        scale: 1.0,
        cone: None,
        fraction: None,
        shadow: Q2ShadowProjection::None,
    }]);
    let primitive = Rc::new(BatchPrimitive::Triangles);
    let texture = Rc::new(TextureBinding::BindImage {
        image: Rc::new(RendererImage { ordinal: 7 }),
    });
    let mut first = batch();
    first.primitive = primitive.clone();
    first.texture = texture.clone();
    first.lighting = BatchLighting::Q2World {
        pass: Q2WorldPass::Texture,
        atlas: Some(atlas.clone()),
        lights: lights.clone(),
        world_positions: vec![Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }],
        normals: vec![Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }],
        shade_scale: None,
    };
    let mut second = batch();
    second.primitive = primitive;
    second.texture = texture;
    second.lighting = BatchLighting::Q2World {
        pass: Q2WorldPass::Texture,
        atlas: Some(atlas),
        lights,
        world_positions: vec![Vec3 {
            x: 5.0,
            y: 5.0,
            z: 5.0,
        }],
        normals: vec![Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        }],
        shade_scale: None,
    };
    let result = merge_draw_operations(&[RenderOperation::Draw {
        batches: vec![first, second],
    }]);
    if let RenderOperation::Draw { batches } = &result[0] {
        assert_eq!(batches.len(), 1);
        match &batches[0].lighting {
            BatchLighting::Q2World {
                world_positions,
                normals,
                ..
            } => {
                assert_eq!(world_positions.len(), 2);
                assert_eq!(normals.len(), 2);
            }
            _ => panic!("q2-lighting-merge"),
        }
    } else {
        panic!("q2-lighting-merge");
    }
}
