// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_contracts::math::{Axis, Bounds, Vec3};
use quake_core::math::BoundsOut;
use quake_formats::md2::Q2AliasFrame;
use quake_formats::md3::{DecodedMd3Model, Md3Frame, Md3Tag};
use quake_formats::md5::{DecodedMd5Model, Md5Animation, Md5AnimationFrame, Md5Joint};
use quake_formats::q12_common::{BoundsF64, PackedAliasVertex};
use quake_formats::quaternion::{Vec3f64, Vec4f64};

mod grip_goldens;
use grip_goldens::EXPECTED;

fn fmt15(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value == f64::INFINITY {
        return "Infinity".to_string();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_string();
    }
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
            x: 0.0,
            y: 0.0,
            z: 0.0,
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

fn fmt_t(t: &ModelTransform) -> String {
    let mut values = vec![
        fmt15(f64::from(t.origin.x)),
        fmt15(f64::from(t.origin.y)),
        fmt15(f64::from(t.origin.z)),
    ];
    for axis in [t.axis.forward, t.axis.left, t.axis.up] {
        values.push(fmt15(f64::from(axis.x)));
        values.push(fmt15(f64::from(axis.y)));
        values.push(fmt15(f64::from(axis.z)));
    }
    values.push(fmt15(f64::from(t.scale.x)));
    values.push(fmt15(f64::from(t.scale.y)));
    values.push(fmt15(f64::from(t.scale.z)));
    values.join(",")
}

fn fmt_tag(t: Option<&ModelAttachmentTag>) -> String {
    match t {
        None => "null".to_string(),
        Some(t) => {
            let mut values = vec![
                fmt15(f64::from(t.origin.x)),
                fmt15(f64::from(t.origin.y)),
                fmt15(f64::from(t.origin.z)),
            ];
            for axis in [t.axis.forward, t.axis.left, t.axis.up] {
                values.push(fmt15(f64::from(axis.x)));
                values.push(fmt15(f64::from(axis.y)));
                values.push(fmt15(f64::from(axis.z)));
            }
            values.push(fmt15(t.scale));
            values.join(",")
        }
    }
}

fn apply_line(grip: &ModelGrip, entity: &GripEntity) -> String {
    match apply_model_grip(grip, entity) {
        Ok(Some(t)) => fmt_t(&t),
        Ok(None) => "null".to_string(),
        Err(message) => format!("err:{message}"),
    }
}

fn create_line(result: Result<ModelGrip, String>) -> Result<ModelGrip, String> {
    result
}

fn bounds() -> Bounds {
    Bounds {
        min: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        max: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    }
}

fn md3_fixture() -> DecodedMd3Model {
    let tag = |x: f32, y: f32, z: f32| Md3Tag {
        name: "hand".to_string(),
        origin: Vec3 { x, y, z },
        axes: identity().axis,
    };
    DecodedMd3Model {
        source: "test".to_string(),
        byte_length: 0,
        name: "m".to_string(),
        flags: 0,
        skin_count: 1,
        frames: vec![
            Md3Frame {
                bounds: bounds(),
                origin: Vec3::default(),
                radius: 0.0,
                name: "a".to_string(),
            },
            Md3Frame {
                bounds: bounds(),
                origin: Vec3::default(),
                radius: 0.0,
                name: "b".to_string(),
            },
        ],
        tags: vec![vec![tag(1.0, 2.0, 3.0)], vec![tag(2.0, 4.0, 6.0)]],
        surfaces: Vec::new(),
    }
}

fn md5_fixture() -> DecodedMd5Model {
    let pose = |x: f64, z: f64, w: f64, scale: f64| SkeletonJointPose {
        position: Vec3f64 { x, y: 0.0, z: 0.0 },
        orientation: Vec4f64 {
            x: 0.0,
            y: 0.0,
            z,
            w,
        },
        scale,
    };
    DecodedMd5Model {
        mesh_source: "test".to_string(),
        mesh_command_line: String::new(),
        mesh_joints: vec![Md5Joint {
            name: "root".to_string(),
            parent: -1,
            scale_positions: false,
        }],
        bind_pose: vec![pose(1.0, 0.0, 1.0, 1.0)],
        animation: Md5Animation {
            source: "test".to_string(),
            command_line: String::new(),
            frame_rate: 30,
            hierarchy: Vec::new(),
            base_frame: Vec::new(),
            frames: vec![
                Md5AnimationFrame {
                    bounds: BoundsOut {
                        min: Vec3::default(),
                        max: Vec3::default(),
                    },
                    components: Vec::new(),
                    local_joints: Vec::new(),
                    joints: vec![pose(1.0, 0.0, 1.0, 1.0)],
                },
                Md5AnimationFrame {
                    bounds: BoundsOut {
                        min: Vec3::default(),
                        max: Vec3::default(),
                    },
                    components: Vec::new(),
                    local_joints: Vec::new(),
                    joints: vec![pose(
                        3.0,
                        std::f64::consts::FRAC_1_SQRT_2,
                        std::f64::consts::FRAC_1_SQRT_2,
                        2.0,
                    )],
                },
            ],
            scale_source: None,
            diagnostics: Vec::new(),
        },
    }
}

fn md2_fixture() -> Q2AliasModel {
    let vert = |x: f32, y: f32| quake_formats::mdl::ModelVertex {
        position: Vec3 { x, y, z: 0.0 },
        normal: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    };
    let packed = |x: u8, y: u8| PackedAliasVertex {
        position: [x, y, 0],
        normal_index: 0,
    };
    let bounds64 = BoundsF64 {
        min: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        max: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };
    let frame = |packed_vertices: [PackedAliasVertex; 3]| Q2AliasFrame {
        name: "a".to_string(),
        bounds: bounds64,
        origin: Vec3::default(),
        vertices: vec![vert(0.0, 0.0), vert(1.0, 0.0), vert(0.0, 1.0)],
        scale: Vec3 {
            x: 0.1,
            y: 0.1,
            z: 0.1,
        },
        translation: Vec3::default(),
        compressed_vertices: packed_vertices.to_vec(),
    };
    Q2AliasModel {
        bounds: bounds64,
        skin_width: 1,
        skin_height: 1,
        skins: Vec::new(),
        texture_coordinates: Vec::new(),
        triangles: Vec::new(),
        frames: vec![
            frame([packed(10, 0), packed(20, 0), packed(0, 30)]),
            frame([packed(30, 0), packed(40, 0), packed(0, 50)]),
        ],
        gl_commands: Vec::new(),
    }
}

fn entity<'a>(model: GripModel<'a>, pose: GripPose) -> GripEntity<'a> {
    GripEntity {
        resource_id: "r".to_string(),
        model,
        pose,
        transform: identity(),
        previous_origin: Vec3::default(),
        flags: EntityFlags::Q1 { bits: 0 },
    }
}

#[test]
fn golden_grips() {
    let md3 = md3_fixture();
    let def = AttachmentDefinition {
        digest: "sha256:abc".to_string(),
        grip: identity(),
        kind: AttachmentKind::Joint {
            name: "hand".to_string(),
        },
    };
    let grip = create_line(create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Q3Md3(&md3),
        &def,
    ))
    .expect("grip");
    assert_eq!(
        apply_line(
            &grip,
            &entity(
                GripModel::Q3Md3(&md3),
                GripPose::Frame {
                    frame: 1,
                    previous_frame: 0,
                    back_lerp: 0.25
                }
            )
        ),
        EXPECTED[0]
    );
    let bad_digest = create_line(create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Q3Md3(&md3),
        &AttachmentDefinition {
            digest: "sha256:zzz".to_string(),
            ..def
        },
    ))
    .err()
    .expect("digest err");
    assert_eq!(format!("err:{bad_digest}"), EXPECTED[1]);
    let mut changed = entity(
        GripModel::Q3Md3(&md3),
        GripPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
    );
    changed.resource_id = "other".to_string();
    assert_eq!(apply_line(&grip, &changed), EXPECTED[2]);
    let missing = create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Q3Md3(&md3),
        &AttachmentDefinition {
            digest: "sha256:abc".to_string(),
            grip: identity(),
            kind: AttachmentKind::Joint {
                name: "foot".to_string(),
            },
        },
    )
    .expect("grip missing");
    assert_eq!(
        apply_line(
            &missing,
            &entity(
                GripModel::Q3Md3(&md3),
                GripPose::Frame {
                    frame: 0,
                    previous_frame: 0,
                    back_lerp: 0.0
                }
            )
        ),
        EXPECTED[3]
    );
    let tag = model_attachment_tag(
        TagModel::Q3Md3(&md3),
        &TagPose::Frame {
            frame: 1,
            previous_frame: 0,
            back_lerp: 0.25,
        },
        "hand",
    )
    .expect("tag");
    assert_eq!(fmt_tag(tag.as_ref()), EXPECTED[4]);
    let no_tag = model_attachment_tag(
        TagModel::Q3Md3(&md3),
        &TagPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        "foot",
    )
    .expect("tag");
    assert_eq!(fmt_tag(no_tag.as_ref()), EXPECTED[5]);
    let md5 = md5_fixture();
    let grip5 = create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Md5(&md5, Some(Md5SkinKind::MeshShaders)),
        &AttachmentDefinition {
            digest: "sha256:abc".to_string(),
            grip: identity(),
            kind: AttachmentKind::Joint {
                name: "root".to_string(),
            },
        },
    )
    .expect("grip5");
    assert_eq!(
        apply_line(
            &grip5,
            &entity(
                GripModel::Md5(&md5, Some(Md5SkinKind::MeshShaders)),
                GripPose::Frame {
                    frame: 1,
                    previous_frame: 0,
                    back_lerp: 0.5
                }
            )
        ),
        EXPECTED[6]
    );
    let skeleton = vec![SkeletonJointPose {
        position: Vec3f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        orientation: Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: 1.5,
    }];
    let tag5 = model_attachment_tag(TagModel::Md5(&md5), &TagPose::Skeleton(&skeleton), "root")
        .expect("tag5");
    assert_eq!(fmt_tag(tag5.as_ref()), EXPECTED[7]);
    let md2 = md2_fixture();
    let gripm = create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Q2Md2(&md2),
        &AttachmentDefinition {
            digest: "sha256:abc".to_string(),
            grip: identity(),
            kind: AttachmentKind::Mesh {
                reference_frame: 0,
                vertices: [0, 1, 2],
            },
        },
    )
    .expect("grip mesh");
    assert_eq!(
        apply_line(
            &gripm,
            &entity(
                GripModel::Q2Md2(&md2),
                GripPose::Frame {
                    frame: 1,
                    previous_frame: 0,
                    back_lerp: 0.5
                }
            )
        ),
        EXPECTED[8]
    );
    let mut degen_model = md2.clone();
    for frame in &mut degen_model.frames {
        frame.vertices = vec![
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
                    x: 2.0,
                    y: 0.0,
                    z: 0.0,
                },
                normal: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            },
        ];
    }
    let degen = create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Q2Md2(&degen_model),
        &AttachmentDefinition {
            digest: "sha256:abc".to_string(),
            grip: identity(),
            kind: AttachmentKind::Mesh {
                reference_frame: 0,
                vertices: [0, 1, 2],
            },
        },
    )
    .err()
    .expect("degen err");
    assert_eq!(format!("err:{degen}"), EXPECTED[9]);
    assert_eq!(
        apply_line(
            &gripm,
            &entity(GripModel::Q2Md2(&md2), GripPose::Skeleton(Vec::new()))
        ),
        EXPECTED[10]
    );
    let not_md2 = create_model_grip(
        "r",
        "sha256:abc",
        &GripModel::Other { frames: 1 },
        &AttachmentDefinition {
            digest: "sha256:abc".to_string(),
            grip: identity(),
            kind: AttachmentKind::Mesh {
                reference_frame: 0,
                vertices: [0, 1, 2],
            },
        },
    )
    .err()
    .expect("not md2 err");
    assert_eq!(format!("err:{not_md2}"), EXPECTED[11]);
}
