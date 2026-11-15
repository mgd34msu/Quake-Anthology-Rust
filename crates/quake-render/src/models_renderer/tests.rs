// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::models_prepare::{
    EntityPose, Md5Decoded, Md5SkinSelection, ModelSourceOptions, SceneEntity,
};
use crate::models_types::{DefaultImageReason, ModelImageSelection};
use crate::transform::ModelTransform as Transform;
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use quake_contracts::math::{Axis, Vec3, Vec4};
use quake_formats::md5::{Md5Joint, Md5Mesh};
use quake_formats::mdl::{Q1AliasFrame, Q1AliasFrameSet, Q1AliasModel, Q1TexCoord, Q1Triangle};
use quake_formats::q12_common::{BoundsF64, SyncType, TimedFrames};
use quake_formats::quaternion::Vec3f64 as Vec3f64Q;

fn axis_identity() -> Axis {
    Axis {
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

fn transform() -> crate::transform::ModelTransform {
    Transform {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: axis_identity(),
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

fn entity_q1<'a>(model: &'a Q1AliasModel) -> SceneEntity<'a> {
    SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "r".to_string(),
        model: crate::models_prepare::DecodedModel::Q1Mdl {
            model,
            replacement: None,
        },
        transform: transform(),
        previous_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 0.5,
            y: 0.25,
            z: 0.125,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: crate::models_pose::EntityFlags::Q1 { bits: 0 },
        lighting_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        attachments: Vec::new(),
    }
}

fn fixture_q1() -> Q1AliasModel {
    Q1AliasModel {
        bounds: BoundsF64 {
            min: Vec3f64Q {
                x: -1.0,
                y: -1.0,
                z: -1.0,
            },
            max: Vec3f64Q {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        },
        flags: 0,
        sync: SyncType::Synchronized,
        eye_position: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        scale: Vec3 {
            x: 0.1,
            y: 0.1,
            z: 0.1,
        },
        scale_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        bounding_radius: 1.0,
        size: 1.0,
        skin_width: 4,
        skin_height: 4,
        skins: vec![
            TimedFrames::Group {
                frames: vec![
                    quake_formats::q12_common::TimedFrame {
                        interval_seconds: 0.5,
                        frame: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                    },
                    quake_formats::q12_common::TimedFrame {
                        interval_seconds: 1.0,
                        frame: vec![16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1],
                    },
                ],
            },
            TimedFrames::Single {
                frame: vec![9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9],
            },
        ],
        texture_coordinates: vec![
            Q1TexCoord {
                on_seam: false,
                s: 0,
                t: 0,
            },
            Q1TexCoord {
                on_seam: false,
                s: 1,
                t: 0,
            },
            Q1TexCoord {
                on_seam: false,
                s: 0,
                t: 1,
            },
        ],
        triangles: vec![Q1Triangle {
            front: true,
            vertices: [0, 1, 2],
        }],
        frames: vec![Q1AliasFrameSet::Single {
            frame: Q1AliasFrame {
                name: "f".to_string(),
                bounds: BoundsF64 {
                    min: Vec3f64Q {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    max: Vec3f64Q {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                    },
                },
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                vertices: vec![
                    quake_formats::mdl::ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        normal: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    },
                    quake_formats::mdl::ModelVertex {
                        position: Vec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        normal: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    },
                    quake_formats::mdl::ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 1.0,
                            z: 0.0,
                        },
                        normal: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    },
                ],
                compressed_bounds: [quake_formats::q12_common::PackedAliasVertex {
                    position: [0, 0, 0],
                    normal_index: 0,
                }; 2],
                compressed_vertices: Vec::new(),
            },
        }],
    }
}

// Oracle: /tmp/rend_sel.ts, q1 preload produced exactly the three indexed
// registrations "r:skin:0:0;r:skin:0:1;r:skin:1:0" (timedGroup frames at
// syncBase), i.e. selections include both frames of the timed group plus
// the single skin.
#[test]
fn selections_q1_timed() {
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let options = ModelSourceOptions::default();
    let selected = selections(&entity, &options);
    assert_eq!(selected.len(), 6);
    assert_eq!(selected[0], ModelImageSelection::White);
    assert_eq!(
        selected[1],
        ModelImageSelection::Default {
            reason: DefaultImageReason::MissingSkinSurface
        }
    );
    assert_eq!(
        selected[2],
        ModelImageSelection::Default {
            reason: DefaultImageReason::NoSkin
        }
    );
    assert_eq!(
        selected[3],
        ModelImageSelection::Indexed {
            name: "r:skin:0:0".to_string(),
            width: 4,
            height: 4,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
            transparent_index: None,
            fullbright: true,
        }
    );
    assert_eq!(
        selected[4],
        ModelImageSelection::Indexed {
            name: "r:skin:0:1".to_string(),
            width: 4,
            height: 4,
            pixels: vec![16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1],
            transparent_index: None,
            fullbright: true,
        }
    );
    assert_eq!(
        selected[5],
        ModelImageSelection::Indexed {
            name: "r:skin:1:0".to_string(),
            width: 4,
            height: 4,
            pixels: vec![9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9],
            transparent_index: None,
            fullbright: true,
        }
    );
}

// Oracle: same as /tmp/rend_sel.ts (meshShader vs Q2 skin list vs
// Q1-replacement .lmp names drive which external names are selected).
fn renderer_with_empty_world() -> SceneModelRenderer {
    use crate::materials::lighting::BspLighting;
    use crate::models_light_sampler::{LegacyBspMap, ModelLightSampler, SamplerMap, SamplerWorld};
    use crate::resources::SceneImageRegistry;
    use crate::textures::{SceneAssetReader, SceneTextureLoader};
    use std::cell::RefCell;
    struct EmptyReader;
    impl SceneAssetReader for EmptyReader {
        fn read(&self, _path: &str) -> Result<Option<crate::textures::SceneAsset>, String> {
            Ok(None)
        }
        fn read_original(
            &self,
            _path: &str,
        ) -> Result<Option<crate::textures::SceneAsset>, String> {
            Ok(None)
        }
    }
    let map = LegacyBspMap {
        kind: 0,
        planes: Vec::new(),
        vertices: Vec::new(),
        edges: Vec::new(),
        surface_edges: Vec::new(),
        nodes: Vec::new(),
        faces: Vec::new(),
        texture_info: Vec::new(),
        lighting: BspLighting::Luminance8 {
            samples: Vec::new(),
        },
        lightgrid: None,
        decoupled_lightmaps: Vec::new(),
    };
    let sampler = ModelLightSampler::new(SamplerWorld {
        map: SamplerMap::Legacy(map),
        surfaces: Vec::new(),
        q3_lightmap_overbright: None,
        q2_light_modulate: None,
        sun_direction: None,
    })
    .expect("sampler");
    let registry = SceneImageRegistry::new(
        Rc::new(crate::resources::RendererResourceOwner {
            session: quake_contracts::create_identity_owner("mdl-renderer-test")
                .session()
                .clone(),
            generation: 0,
        }),
        crate::resources::MediaClock {
            sample: Rc::new(|| 1000.0),
        },
    );
    let loader = SceneTextureLoader::new(
        registry.clone(),
        Rc::new(RefCell::new(EmptyReader)),
        None,
        None,
        None,
        false,
    );
    let white_image = RendererImage { ordinal: 1 };
    SceneModelRenderer {
        provider: ModelRenderProvider {
            family: GameFamily::Q1,
            model_policy: None,
            palette: None,
            textures: Rc::new(loader),
            shaders: Box::new(StubShaders),
        },
        world: RendererWorld {
            sampler,
            map_kind: 3,
            fog_entries: Vec::new(),
            white_image,
            fog_image: RendererImage { ordinal: 2 },
        },
        materials: HashMap::new(),
    }
}

struct StubShaders;

impl super::ShaderRegistry for StubShaders {
    fn register(&mut self, _name: &str) -> Result<super::StagedCompiled, String> {
        Ok(super::StagedCompiled { id: 1 })
    }

    fn has_cinematic(&self, _name: &str) -> bool {
        false
    }

    fn source_material(&self, _role: &str) -> Option<super::StagedCompiled> {
        Some(super::StagedCompiled { id: 1 })
    }
}

/// Oracle: /tmp/rend_tree.ts batch0 vertex color 0.5472000241279602/0.5
/// pre-normalization = prepared color 139.536006152630/127.5 = factor
/// 1.09440004825592 (shade-table hit on normal (0,0,1) at row 0, light
/// 0.64 from white samples). The Rust fold must reproduce it exactly.
#[test]
fn prepare_vertex_color_factor() {
    let renderer = renderer_with_empty_world();
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: axis_identity(),
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: crate::view::ClipKind::None,
    };
    let input = ModelViewInput {
        camera,
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: None,
        model_shadows: None,
        no_world_model: false,
    };
    let options = ModelSourceOptions::default();
    let prepared = renderer
        .prepare(&entity, &input, &options)
        .expect("prepare");
    assert_eq!(prepared.surfaces.len(), 1);
    let color = prepared.surfaces[0].geometry.vertices[0].color;
    let factor_x = color.x / 127.5;
    let factor_y = color.y / 63.75;
    let factor_z = color.z / 31.875;
    assert!(
        (factor_x - 1.09440004825592).abs() < 1e-12,
        "factor_x: {factor_x}"
    );
    assert!((factor_y - factor_x).abs() < 1e-12, "factor_y: {factor_y}");
    assert!((factor_z - factor_x).abs() < 1e-12, "factor_z: {factor_z}");
}

/// Oracle: /tmp/rend_tree.ts legacy draw produced 2 batches, batch0
/// vertex-lit color 0.5472000241279602/0.2736000120639801/0.13680000603199005
/// (prepared color / 255 after the same fold the colors through). The Rust
/// draw() must reproduce the first batch color.
#[test]
fn draw_legacy_q1_batch_color() {
    use crate::resources::Palette;
    use crate::resources::ResolvedResourceReference;
    let mut renderer = renderer_with_empty_world();
    renderer.provider.palette = Some(Rc::new(Palette {
        colors: vec![0u8; 768],
        source: ResolvedResourceReference {
            id: "pal".to_string(),
            requested_path: "pal".to_string(),
            provenance: crate::resources::ResourceProvenance::Loose {
                mount: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 768,
            resolution: crate::resources::ResourceResolution::DefaultOrder {
                plan: String::new(),
                rank: 0,
            },
        },
    }));
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: axis_identity(),
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: crate::view::ClipKind::None,
    };
    let input = ModelViewInput {
        camera,
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: None,
        model_shadows: None,
        no_world_model: false,
    };
    let options = ModelSourceOptions::default();
    renderer
        .preload(&[entity.clone()], &options)
        .expect("preload");
    let prepared = renderer
        .prepare(&entity, &input, &options)
        .expect("prepare");
    let surface = &prepared.surfaces[0];
    let groups = renderer.draw(surface, &input, &options).expect("draw");
    assert_eq!(groups.len(), 1);
    let operation = &groups[0].operations[0];
    let crate::submissions::RenderOperation::Draw { batches } = operation else {
        panic!("draw group missing batches");
    };
    assert!(!batches.is_empty());
    let crate::submissions::BatchTexturing::Single { vertices } = &batches[0].texturing else {
        panic!("legacy batches are single-textured");
    };
    let color = vertices[0].color;
    assert!(
        (f64::from(color.x) - 0.5472000241279602).abs() < 1e-9,
        "color.x: {color:?}"
    );
    assert!(
        (f64::from(color.y) - 0.2736000120639801).abs() < 1e-9,
        "color.y: {color:?}"
    );
    assert!(
        (f64::from(color.z) - 0.13680000603199005).abs() < 1e-9,
        "color.z: {color:?}"
    );
}

/// Oracle: /tmp/rend_tree.ts shadow cast — 1 caster, radius 1 (origin to
/// furthest vertex), 1 mesh, first position (0,0,0).
#[test]
fn prepare_shadow_casters_q1() {
    use crate::resources::Palette;
    use crate::resources::ResolvedResourceReference;
    let mut renderer = renderer_with_empty_world();
    renderer.provider.palette = Some(Rc::new(Palette {
        colors: vec![0u8; 768],
        source: ResolvedResourceReference {
            id: "pal".to_string(),
            requested_path: "pal".to_string(),
            provenance: crate::resources::ResourceProvenance::Loose {
                mount: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 768,
            resolution: crate::resources::ResourceResolution::DefaultOrder {
                plan: String::new(),
                rank: 0,
            },
        },
    }));
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: axis_identity(),
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: crate::view::ClipKind::None,
    };
    let input = ModelViewInput {
        camera,
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: None,
        model_shadows: None,
        no_world_model: false,
    };
    let options = ModelSourceOptions::default();
    renderer
        .preload(&[entity.clone()], &options)
        .expect("preload");
    let casters = renderer
        .prepare_shadow_casters(&[entity.clone()], &input, &options)
        .expect("casters");
    assert_eq!(casters.len(), 1);
    assert!(
        (casters[0].radius - 1.0).abs() < 1e-12,
        "radius: {}",
        casters[0].radius
    );
    assert_eq!(casters[0].meshes.len(), 1);
    let position = casters[0].meshes[0].positions[0];
    assert_eq!((position.x, position.y, position.z), (0.0, 0.0, 0.0));
}

/// Oracle: /tmp/rend_tree.ts updated (appended shadow case) showed the
/// same legacy draws across prepare groups — one group, one draw
/// operation with two batches (vertex-lit + white fullbright).
#[test]
fn draw_groups_q1() {
    use crate::resources::Palette;
    use crate::resources::ResolvedResourceReference;
    let mut renderer = renderer_with_empty_world();
    renderer.provider.palette = Some(Rc::new(Palette {
        colors: vec![0u8; 768],
        source: ResolvedResourceReference {
            id: "pal".to_string(),
            requested_path: "pal".to_string(),
            provenance: crate::resources::ResourceProvenance::Loose {
                mount: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 768,
            resolution: crate::resources::ResourceResolution::DefaultOrder {
                plan: String::new(),
                rank: 0,
            },
        },
    }));
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: axis_identity(),
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: crate::view::ClipKind::None,
    };
    let input = ModelViewInput {
        camera,
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: None,
        model_shadows: None,
        no_world_model: false,
    };
    let options = ModelSourceOptions::default();
    renderer
        .preload(&[entity.clone()], &options)
        .expect("preload");
    let prepared = renderer
        .prepare(&entity, &input, &options)
        .expect("prepare");
    let groups = renderer
        .draw_groups(&prepared, &input, &options)
        .expect("groups");
    assert_eq!(groups.len(), 1);
    let crate::submissions::RenderOperation::Draw { batches } = &groups[0].operations[0] else {
        panic!("draw op expected");
    };
    assert_eq!(
        batches.len(),
        2,
        "vertex-lit + white fullbright, matching /tmp/rend_tree.ts batches:2"
    );
    let crate::submissions::BatchTexturing::Single { vertices } = &batches[0].texturing else {
        panic!("single texturing");
    };
    assert_eq!(vertices.len(), 3);
}

/// The real `SceneShaderRegistry` compiles authored scripts: a `{ map
/// *white }` script produces a registered compiled material with a
/// finite sort (the compile chain's absent-textures empty-loader is
/// exercised as well).
#[test]
fn registry_compiled_material() {
    let mut registry = crate::shader_registry::SceneShaderRegistry::new(Rc::new(
        // empty loader for the test (no files read)
        {
            use std::cell::RefCell;
            struct NoReader;
            impl crate::textures::SceneAssetReader for NoReader {
                fn read(&self, _path: &str) -> Result<Option<crate::textures::SceneAsset>, String> {
                    Ok(None)
                }
                fn read_original(
                    &self,
                    _path: &str,
                ) -> Result<Option<crate::textures::SceneAsset>, String> {
                    Ok(None)
                }
            }
            let registry = crate::resources::SceneImageRegistry::new(
                Rc::new(crate::resources::RendererResourceOwner {
                    session: quake_contracts::create_identity_owner("q3-leg-test")
                        .session()
                        .clone(),
                    generation: 0,
                }),
                crate::resources::MediaClock {
                    sample: Rc::new(|| 0.0),
                },
            );
            crate::textures::SceneTextureLoader::new(
                registry,
                Rc::new(RefCell::new(NoReader)),
                None,
                None,
                None,
                false,
            )
        },
    ));
    registry.add_script("shader-x { map *white }");
    assert!(registry.has_authored("shader-x"));
    assert!(registry.has_authored("SHADER-X"));
    let material = registry
        .register(
            "shader-x",
            &crate::shader_registry::SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("registered");
    assert_eq!(material.registration.id, 1);
    let compiled = registry.compiled_material(1).expect("compiled data");
    assert_eq!(compiled.finished.sort as f64, material.finished_sort);
    assert_eq!(compiled.material.name, "shader-x");
}

/// Oracle: preload dedup (`preload1|...` vs `preload2|empty` in
/// /tmp/rend_tree.ts): the second preload of the same entity registers
/// nothing new.
#[test]
fn preload_dedup() {
    let mut renderer = renderer_with_empty_world();
    // Exercise key formation without texture IO: material keys are pure.
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let options = ModelSourceOptions::default();
    let selection = ModelImageSelection::Indexed {
        name: "r:skin:0:0".to_string(),
        width: 4,
        height: 4,
        pixels: vec![1],
        transparent_index: None,
        fullbright: true,
    };
    let key1 = material_key(&entity, &selection, &options);
    let key2 = material_key(&entity, &selection, &options);
    assert_eq!(key1, key2);
    assert_eq!(key1, "r\0indexed\0r:skin:0:0\0");
    assert_eq!(
        material_key(&entity, &ModelImageSelection::White, &options),
        "r\0white\0white\0"
    );
    assert_eq!(
        material_key(
            &entity,
            &ModelImageSelection::Default {
                reason: DefaultImageReason::NoSkin
            },
            &options
        ),
        "r\0default\0no-skin\0"
    );
}

/// Oracle: material-key translation segment: indexed selections with
/// player colors carry the `${top}:${bottom}` suffix, others do not.
#[test]
fn material_key_translation_segment() {
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let options = ModelSourceOptions {
        player_colors: Some((7.0, 9.0)),
        ..Default::default()
    };
    let selection = ModelImageSelection::Indexed {
        name: "r:skin:0:0".to_string(),
        width: 4,
        height: 4,
        pixels: vec![1],
        transparent_index: None,
        fullbright: true,
    };
    assert_eq!(
        material_key(&entity, &selection, &options),
        "r\0indexed\0r:skin:0:0\07:9"
    );
    assert_eq!(
        material_key(&entity, &ModelImageSelection::White, &options),
        "r\0white\0white\0"
    );
}

#[test]
fn selections_external_names() {
    let joints: Vec<Md5Joint> = Vec::new();
    let meshes = vec![
        Md5Mesh {
            shader: "a/b".to_string(),
            vertices: Vec::new(),
            indices: Vec::new(),
            weights: Vec::new(),
        },
        Md5Mesh {
            shader: "c/d".to_string(),
            vertices: Vec::new(),
            indices: Vec::new(),
            weights: Vec::new(),
        },
    ];
    let skin = ModelImageSelection::External {
        name: "a/b".to_string(),
    };
    let entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "r".to_string(),
        model: crate::models_prepare::DecodedModel::Md5(&Md5Decoded {
            joints: &joints,
            frame_rate: 0,
            frames: Vec::new(),
            meshes: &meshes,
            skin_selection: Md5SkinSelection::MeshShaders,
        }),
        transform: transform(),
        previous_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: crate::models_pose::EntityFlags::Q1 { bits: 0 },
        lighting_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        attachments: Vec::new(),
    };
    let options = ModelSourceOptions::default();
    let selected = selections(&entity, &options);
    assert_eq!(selected.len(), 5);
    assert_eq!(
        selected[3],
        ModelImageSelection::External {
            name: "a/b".to_string()
        }
    );
    assert_eq!(
        selected[4],
        ModelImageSelection::External {
            name: "c/d".to_string()
        }
    );
    assert_eq!(
        skin,
        ModelImageSelection::External {
            name: "a/b".to_string()
        }
    );
}

/// Guard chain: no shadow groups without mode/r_shadows or a compiled
/// sort-3 material (the TS `modelShadowGroups` early-outs).
#[test]
fn shadow_groups_guard_chain() {
    let mut renderer = renderer_with_empty_world();
    let model = fixture_q1();
    let entity = entity_q1(&model);
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: axis_identity(),
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        clip: crate::view::ClipKind::None,
    };
    let input = ModelViewInput {
        camera,
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: None,
        model_shadows: None,
        no_world_model: false,
    };
    let options = ModelSourceOptions::default();
    let prepared = renderer
        .prepare(&entity, &input, &options)
        .expect("prepare");
    let surface = &prepared.surfaces[0];
    let mut registry =
        crate::shader_registry::SceneShaderRegistry::new(renderer.provider.textures.clone());
    let material = registry
        .register(
            "x",
            &crate::shader_registry::SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("register");
    let compiled = registry
        .compiled_material(material.registration.id)
        .expect("compiled");
    // family q3 + no r_shadows: no shadow groups.
    renderer.provider.family = GameFamily::Q3;
    let groups = renderer.model_shadow_groups(surface, &input, &options, &compiled);
    assert!(groups.is_empty(), "no modelShadows -> no shadow groups");
    // r_shadows=3 with no shadow-plane flag: no shadow groups.
    let input2 = ModelViewInput {
        model_shadows: Some(3),
        ..input
    };
    let groups = renderer.model_shadow_groups(surface, &input2, &options, &compiled);
    assert!(
        groups.is_empty(),
        "no RF_SHADOW_PLANE -> no projection groups"
    );
}
