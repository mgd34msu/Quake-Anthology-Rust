// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::transform::ModelTransform;
use quake_contracts::math::{Axis, Vec4};
use quake_formats::md3::{
    DecodedMd3Model, Md3Frame, Md3Shader, Md3Surface, Md3Tag, Md3Triangle, Md3Vertex,
};
use quake_formats::mdl::{Q1AliasFrame, Q1AliasFrameSet, Q1TexCoord, Q1Triangle};
use quake_formats::q12_common::{BoundsF64, PackedAliasVertex, SyncType, TimedFrames};
use quake_formats::quaternion::Vec3f64 as QVec3;
use quake_formats::quaternion::Vec3f64;
use quake_formats::sprite::SpriteFrame;

mod prepare_goldens;
use prepare_goldens::EXPECTED;

fn fmt15(value: f64) -> String {
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let wide = format!("{value:.40e}");
    let (wmant, wexp) = wide.split_once('e').expect("scientific");
    let wexp: i32 = wexp.parse().expect("exponent");
    let negative = wmant.starts_with('-');
    let mut wdigits: Vec<u8> = wmant.bytes().filter(|b| b.is_ascii_digit()).collect();
    let mut exponent = wexp;
    if wdigits.len() > 15 && wdigits[15] >= b'5' {
        let mut i = 14usize;
        loop {
            if wdigits[i] == b'9' {
                wdigits[i] = b'0';
                if i == 0 {
                    wdigits.insert(0, b'1');
                    exponent += 1;
                    break;
                }
                i -= 1;
            } else {
                wdigits[i] += 1;
                break;
            }
        }
    }
    let digits: String = wdigits.iter().take(15).map(|b| *b as char).collect();
    let point = exponent + 1;
    let sci_exp = exponent;
    if sci_exp < -6 || sci_exp >= 15 {
        let sign = if negative { "-" } else { "" };
        let frac = &digits[1..];
        let exp_sign = if sci_exp >= 0 { "+" } else { "-" };
        return format!("{sign}{}.{frac}e{exp_sign}{}", &digits[..1], sci_exp.abs());
    }
    let body = if point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), digits)
    } else if (point as usize) >= digits.len() {
        format!("{}{}", digits, "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{}{}", if negative { "-" } else { "" }, body)
}

fn identity() -> ModelTransform {
    ModelTransform {
        origin: Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        },
        axis: Axis {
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
        },
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

fn fmt_prepared(p: &PreparedModelEntity) -> String {
    let s = p.surfaces.first();
    let bounds = match &p.bounds {
        None => "null".to_string(),
        Some(b) => format!(
            "[\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\"]",
            fmt15(f64::from(b.min.x)),
            fmt15(f64::from(b.min.y)),
            fmt15(f64::from(b.min.z)),
            fmt15(f64::from(b.max.x)),
            fmt15(f64::from(b.max.y)),
            fmt15(f64::from(b.max.z)),
        ),
    };
    let cull = match p.cull {
        CullState::In => "\"in\"",
        CullState::Clip => "\"clip\"",
        CullState::Out => "\"out\"",
    };
    let missing = format!(
        "[{}]",
        p.missing_attachments
            .iter()
            .map(|m| format!("\"{m}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    let fog = match s.and_then(|s| s.fog_sphere) {
        None => "null".to_string(),
        Some((origin, radius)) => format!("[\"{}\",\"{}\"]", fmt15(origin.x), fmt15(radius)),
    };
    // JSON.stringify omits undefined fields in the Bun oracle; v0/c0
    // are explicitly null even with no surfaces, while the other
    // surface-derived keys are absent.
    let surface_keys = match s {
        None => ",\"v0\":null,\"c0\":null".to_string(),
        Some(s) => {
            let v0 = format!(
                "[\"{}\",\"{}\",\"{}\"]",
                fmt15(s.geometry.vertices[0].position.x),
                fmt15(s.geometry.vertices[0].position.y),
                fmt15(s.geometry.vertices[0].position.z),
            );
            let c0 = format!(
                "[\"{}\",\"{}\",\"{}\",\"{}\"]",
                fmt15(s.geometry.vertices[0].color.x),
                fmt15(s.geometry.vertices[0].color.y),
                fmt15(s.geometry.vertices[0].color.z),
                fmt15(s.geometry.vertices[0].color.w),
            );
            let (image_kind, image_name) = match &s.image {
                ModelImageSelection::Indexed { name, .. } => {
                    ("\"indexed\"".to_string(), format!("\"{name}\""))
                }
                ModelImageSelection::External { name } => {
                    ("\"external\"".to_string(), format!("\"{name}\""))
                }
                ModelImageSelection::White => ("\"white\"".to_string(), "null".to_string()),
                ModelImageSelection::Default { .. } => {
                    ("\"default\"".to_string(), "null".to_string())
                }
            };
            let indices = format!(
                "[{}]",
                s.geometry
                    .indices
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            let fcull = match s.cull {
                CullKind::None => "\"none\"",
                CullKind::Front => "\"front\"",
                CullKind::Back => "\"back\"",
            };
            let atest = match s.alpha_test {
                AlphaTest::None => "\"none\"",
                AlphaTest::GtZero => "\"gt0\"",
                AlphaTest::Ge128 => "\"ge128\"",
            };
            format!(
                ",\"name\":\"{}\",\"image\":{},\"imageName\":{},\"v0\":{},\"c0\":{},\"idx\":{},\"depth\":[0,1],\"fcull\":{},\"atest\":{},\"unlit\":{},\"transp\":{},\"mirror\":{}",
                s.name, image_kind, image_name, v0, c0, indices, fcull, atest, s.unlit, s.translucent, s.mirror_weapon,
            )
        }
    };
    let head = format!(
        "{{\"frame\":{},\"previousFrame\":{},\"fallback\":{},\"lod\":{},\"cull\":{},\"personal\":{},\"bounds\":{},\"surfaces\":{}",
        p.frame,
        p.previous_frame,
        p.frame_fallback,
        p.lod,
        cull,
        p.personal_model,
        bounds,
        p.surfaces.len(),
    );
    let tail = format!(
        ",\"attach\":{},\"missing\":{},\"flags\":{},\"fog\":{}}}",
        p.attachments.len(),
        missing,
        p.model_effect_flags,
        fog,
    );
    format!("{head}{surface_keys}{tail}")
}

fn vert(x: f32, y: f32, z: f32) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 { x, y, z }
}

fn bounds64(min: [f64; 3], max: [f64; 3]) -> BoundsF64 {
    BoundsF64 {
        min: QVec3 {
            x: min[0],
            y: min[1],
            z: min[2],
        },
        max: QVec3 {
            x: max[0],
            y: max[1],
            z: max[2],
        },
    }
}

fn q1_model() -> Q1AliasModel {
    Q1AliasModel {
        bounds: bounds64([0.0, 0.0, 0.0], [2.0, 1.0, 0.0]),
        flags: 0,
        sync: SyncType::Synchronized,
        eye_position: vert(0.0, 0.0, 0.0),
        scale: vert(0.1, 0.1, 0.1),
        scale_origin: vert(0.0, 0.0, 0.0),
        bounding_radius: 1.0,
        size: 1.0,
        skin_width: 4,
        skin_height: 4,
        skins: vec![TimedFrames::Single {
            frame: vec![1, 2, 3, 4],
        }],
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
                bounds: bounds64([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
                origin: vert(0.0, 0.0, 0.0),
                vertices: vec![
                    ModelVertex {
                        position: vert(0.0, 0.0, 0.0),
                        normal: vert(0.0, 0.0, 1.0),
                    },
                    ModelVertex {
                        position: vert(1.0, 0.0, 0.0),
                        normal: vert(0.0, 0.0, 1.0),
                    },
                    ModelVertex {
                        position: vert(0.0, 1.0, 0.0),
                        normal: vert(0.0, 0.0, 1.0),
                    },
                ],
                compressed_bounds: [
                    PackedAliasVertex {
                        position: [0, 0, 0],
                        normal_index: 0,
                    },
                    PackedAliasVertex {
                        position: [0, 0, 0],
                        normal_index: 0,
                    },
                ],
                compressed_vertices: Vec::new(),
            },
        }],
    }
}

fn md3_model() -> DecodedMd3Model {
    DecodedMd3Model {
        source: "test".to_string(),
        byte_length: 0,
        name: "m".to_string(),
        flags: 0,
        skin_count: 1,
        frames: vec![Md3Frame {
            bounds: Bounds {
                min: vert(0.0, 0.0, 0.0),
                max: vert(1.0, 1.0, 1.0),
            },
            origin: vert(0.0, 0.0, 0.0),
            radius: 2.0,
            name: "f".to_string(),
        }],
        tags: vec![vec![Md3Tag {
            name: "hand".to_string(),
            origin: vert(1.0, 1.0, 1.0),
            axes: identity().axis,
        }]],
        surfaces: vec![Md3Surface {
            name: "surf".to_string(),
            flags: 0,
            shaders: vec![Md3Shader {
                name: "shader".to_string(),
                index: 0,
            }],
            triangles: vec![Md3Triangle { indices: [0, 1, 2] }],
            tex_coords: vec![
                quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                quake_contracts::math::Vec2 { x: 0.0, y: 1.0 },
                quake_contracts::math::Vec2 { x: 1.0, y: 1.0 },
            ],
            frames: vec![vec![
                Md3Vertex {
                    position: vert(0.0, 0.0, 0.0),
                    normal: vert(0.0, 0.0, 1.0),
                },
                Md3Vertex {
                    position: vert(1.0, 0.0, 0.0),
                    normal: vert(0.0, 0.0, 1.0),
                },
                Md3Vertex {
                    position: vert(0.0, 1.0, 0.0),
                    normal: vert(0.0, 0.0, 1.0),
                },
            ]],
        }],
    }
}

fn md2_model() -> Q2AliasModel {
    Q2AliasModel {
        bounds: bounds64([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        skin_width: 4,
        skin_height: 4,
        skins: vec!["base".to_string()],
        texture_coordinates: vec![
            quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
            quake_contracts::math::Vec2 { x: 1.0, y: 0.0 },
            quake_contracts::math::Vec2 { x: 0.0, y: 1.0 },
        ],
        triangles: vec![quake_formats::md2::Q2Triangle {
            vertices: [0, 1, 2],
            tex_coords: [0, 1, 2],
        }],
        frames: vec![quake_formats::md2::Q2AliasFrame {
            name: "f".to_string(),
            bounds: bounds64([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
            origin: vert(0.0, 0.0, 0.0),
            vertices: vec![
                ModelVertex {
                    position: vert(0.0, 0.0, 0.0),
                    normal: vert(0.0, 0.0, 1.0),
                },
                ModelVertex {
                    position: vert(1.0, 0.0, 0.0),
                    normal: vert(0.0, 0.0, 1.0),
                },
                ModelVertex {
                    position: vert(0.0, 1.0, 0.0),
                    normal: vert(0.0, 0.0, 1.0),
                },
            ],
            scale: vert(0.1, 0.1, 0.1),
            translation: vert(0.0, 0.0, 0.0),
            compressed_vertices: vec![
                PackedAliasVertex {
                    position: [10, 0, 0],
                    normal_index: 0,
                },
                PackedAliasVertex {
                    position: [20, 0, 0],
                    normal_index: 0,
                },
                PackedAliasVertex {
                    position: [0, 30, 0],
                    normal_index: 0,
                },
            ],
        }],
        gl_commands: Vec::new(),
    }
}

fn entity<'a>(model: DecodedModel<'a>) -> SceneEntity<'a> {
    SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "r".to_string(),
        model,
        transform: identity(),
        previous_origin: vert(10.0, 20.0, 30.0),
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
        flags: EntityFlags::Q1 { bits: 0 },
        lighting_origin: vert(0.0, 0.0, 0.0),
        attachments: Vec::new(),
    }
}

fn context() -> ModelPreparationContext {
    ModelPreparationContext::default()
}

#[test]
fn golden_prepare() {
    let q1 = q1_model();
    let entity_q1 = entity(DecodedModel::Q1Mdl {
        model: &q1,
        replacement: None,
    });
    let ctx_default = context();
    let out = prepare_scene_entity(&entity_q1, &ctx_default).expect("q1");
    assert_eq!(fmt_prepared(&out), EXPECTED[0]);
    let mut skin9 = entity(DecodedModel::Q1Mdl {
        model: &q1,
        replacement: None,
    });
    skin9.skin = 9;
    let skin9_ctx = context();
    let out = prepare_scene_entity(&skin9, &skin9_ctx).expect("q1-skin9");
    assert_eq!(fmt_prepared(&out), EXPECTED[1]);
    let md2 = md2_model();
    let mut q2_entity = entity(DecodedModel::Q2Md2 {
        model: &md2,
        replacement: None,
    });
    q2_entity.flags = EntityFlags::Q2 { bits: 0 };
    let q2_ctx = context();
    let out = prepare_scene_entity(&q2_entity, &q2_ctx).expect("q2");
    assert_eq!(fmt_prepared(&out), EXPECTED[2]);
    let md3 = md3_model();
    let mut q3_entity = entity(DecodedModel::Q3Md3(&md3));
    q3_entity.flags = EntityFlags::Q3 { bits: 0 };
    let q3_ctx = context();
    let out = prepare_scene_entity(&q3_entity, &q3_ctx).expect("q3");
    assert_eq!(fmt_prepared(&out), EXPECTED[3]);
    let mut beam = entity(DecodedModel::Q1Mdl {
        model: &q1,
        replacement: None,
    });
    beam.previous_origin = vert(70.0, 20.0, 30.0);
    let mut beam_context = context();
    beam_context.options.model_beam = Some(30.0);
    let out = prepare_scene_entity(&beam, &beam_context).expect("beam");
    assert_eq!(fmt_prepared(&out), EXPECTED[4]);
    let mut beam0 = entity(DecodedModel::Q1Mdl {
        model: &q1,
        replacement: None,
    });
    beam0.previous_origin = vert(70.0, 20.0, 30.0);
    let mut beam0_context = context();
    beam0_context.options.model_beam = Some(0.0);
    let out = prepare_scene_entity(&beam0, &beam0_context).expect("beam-bad");
    assert_eq!(fmt_prepared(&out), EXPECTED[5]);
    let mut beam_neg = entity(DecodedModel::Q1Mdl {
        model: &q1,
        replacement: None,
    });
    beam_neg.previous_origin = vert(70.0, 20.0, 30.0);
    let mut beam_neg_context = context();
    beam_neg_context.options.model_beam = Some(-5.0);
    let err = prepare_scene_entity(&beam_neg, &beam_neg_context)
        .err()
        .expect("beam-neg err");
    assert_eq!(format!("err:{err}"), EXPECTED[6]);
    let child = entity(DecodedModel::Q3Md3(&md3));
    let child = child.with_resource("c");
    let mut parent = entity(DecodedModel::Q3Md3(&md3));
    parent.attachments = vec![SceneAttachment {
        tag: "hand".to_string(),
        entity: child,
    }];
    let attach_ctx = context();
    let out = prepare_scene_entity(&parent, &attach_ctx).expect("attach");
    assert_eq!(fmt_prepared(&out), EXPECTED[7]);
    let mut child2 = entity(DecodedModel::Q3Md3(&md3)).with_resource("c");
    let mut parent2 = entity(DecodedModel::Q3Md3(&md3));
    parent2.attachments = vec![SceneAttachment {
        tag: "nope".to_string(),
        entity: child2,
    }];
    let attach_ctx = context();
    let out = prepare_scene_entity(&parent2, &attach_ctx).expect("attach-missing");
    assert_eq!(fmt_prepared(&out), EXPECTED[8]);
    let mut q2beam = entity(DecodedModel::Q2Md2 {
        model: &md2,
        replacement: None,
    });
    q2beam.flags = EntityFlags::Q2 { bits: 128 };
    let err = prepare_scene_entity(&q2beam, &context())
        .err()
        .expect("q2beam err");
    assert_eq!(format!("err:{err}"), EXPECTED[9]);
}

impl<'a> SceneEntity<'a> {
    fn with_resource(mut self, id: &str) -> Self {
        self.resource_id = id.to_string();
        self
    }
}
