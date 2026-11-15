// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::transform::ModelTransform;
use quake_contracts::math::Axis;
use quake_formats::md2::{Q2AliasFrame, Q2AliasModel};
use quake_formats::mdl::ModelVertex;
use quake_formats::q12_common::{BoundsF64, PackedAliasVertex};
use quake_formats::quaternion::Vec3f64;

mod pose_goldens;
use pose_goldens::EXPECTED;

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

fn entity(model: DecodedModelLite, flags: EntityFlags, pose: ScenePose) -> StagedEntity {
    StagedEntity {
        pose,
        flags,
        model,
        transform: identity(),
        previous_origin: Vec3::default(),
    }
}

fn repair_line(entity: &StagedEntity) -> String {
    match repair_frames(entity) {
        Ok(r) => format!(
            "{},{},{},{}",
            r.frame, r.previous_frame, r.back_lerp, r.fallback
        ),
        Err(message) => format!("err:{message}"),
    }
}

#[test]
fn golden_repair() {
    let q1 = EntityFlags::Q1 { bits: 0 };
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            q1,
            ScenePose::Skeleton
        )),
        EXPECTED[0]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: 1,
                previous_frame: 2,
                back_lerp: 0.5
            }
        )),
        EXPECTED[1]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            EntityFlags::Q2 { bits: 128 },
            ScenePose::Frame {
                frame: 99,
                previous_frame: 98,
                back_lerp: 0.7
            }
        )),
        EXPECTED[2]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Md5 {
                frames: 3,
                skin: Md5SkinKind::Q2Md2Replacement {
                    source_frame_count: 5
                }
            },
            q1,
            ScenePose::Frame {
                frame: 7,
                previous_frame: 1,
                back_lerp: 0.3
            }
        )),
        EXPECTED[3]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Md5 {
                frames: 3,
                skin: Md5SkinKind::Q2Md2Replacement {
                    source_frame_count: 5
                }
            },
            q1,
            ScenePose::Frame {
                frame: 2,
                previous_frame: 1,
                back_lerp: 0.3
            }
        )),
        EXPECTED[4]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q2Sp2 { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: 7,
                previous_frame: 9,
                back_lerp: 0.2
            }
        )),
        EXPECTED[5]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q2Sp2 { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: -1,
                previous_frame: 2,
                back_lerp: 0.2
            }
        )),
        EXPECTED[6]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q2Md2 { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: 9,
                previous_frame: 1,
                back_lerp: 0.4
            }
        )),
        EXPECTED[7]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: 9,
                previous_frame: -2,
                back_lerp: 0.4
            }
        )),
        EXPECTED[8]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            EntityFlags::Q3 { bits: 512 },
            ScenePose::Frame {
                frame: 6,
                previous_frame: 1,
                back_lerp: 0.4
            }
        )),
        EXPECTED[9]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            EntityFlags::Q3 { bits: 0 },
            ScenePose::Frame {
                frame: 6,
                previous_frame: 1,
                back_lerp: 0.4
            }
        )),
        EXPECTED[10]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Md5 {
                frames: 2,
                skin: Md5SkinKind::MeshShaders
            },
            q1,
            ScenePose::Frame {
                frame: 1,
                previous_frame: 1,
                back_lerp: 0.6
            }
        )),
        EXPECTED[11]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q2Md2 { frames: 2 },
            q1,
            ScenePose::Frame {
                frame: 1,
                previous_frame: 1,
                back_lerp: 0.6
            }
        )),
        EXPECTED[12]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::BrushModel,
            q1,
            ScenePose::Frame {
                frame: 5,
                previous_frame: 0,
                back_lerp: 0.4
            }
        )),
        EXPECTED[13]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Other { frames: 0 },
            q1,
            ScenePose::Frame {
                frame: 0,
                previous_frame: 0,
                back_lerp: 0.0
            }
        )),
        EXPECTED[14]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: 1,
                previous_frame: 1,
                back_lerp: f64::NAN
            }
        )),
        EXPECTED[15]
    );
    assert_eq!(
        repair_line(&entity(
            DecodedModelLite::Q1Mdl { frames: 4 },
            q1,
            ScenePose::Frame {
                frame: 1,
                previous_frame: 1,
                back_lerp: f64::INFINITY
            }
        )),
        EXPECTED[16]
    );
}

fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn packed(list: [[u8; 3]; 3]) -> Vec<PackedAliasVertex> {
    list.into_iter()
        .map(|position| PackedAliasVertex {
            position,
            normal_index: 0,
        })
        .collect()
}

fn vert(list: [[f32; 3]; 3], normals: [[f32; 3]; 3]) -> Vec<ModelVertex> {
    (0..3)
        .map(|i| ModelVertex {
            position: v3(list[i][0], list[i][1], list[i][2]),
            normal: v3(normals[i][0], normals[i][1], normals[i][2]),
        })
        .collect()
}

fn bounds() -> BoundsF64 {
    BoundsF64 {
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
    }
}

fn fixture_model() -> Q2AliasModel {
    Q2AliasModel {
        bounds: bounds(),
        skin_width: 1,
        skin_height: 1,
        skins: Vec::new(),
        texture_coordinates: Vec::new(),
        triangles: Vec::new(),
        frames: vec![
            Q2AliasFrame {
                name: "a".to_string(),
                bounds: bounds(),
                origin: v3(0.0, 0.0, 0.0),
                vertices: vert(
                    [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                ),
                scale: v3(0.1, 0.2, 0.3),
                translation: v3(1.0, 2.0, 3.0),
                compressed_vertices: packed([[10, 20, 30], [40, 50, 60], [70, 80, 90]]),
            },
            Q2AliasFrame {
                name: "b".to_string(),
                bounds: bounds(),
                origin: v3(0.0, 0.0, 0.0),
                vertices: vert(
                    [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
                    [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                ),
                scale: v3(0.5, 0.25, 0.125),
                translation: v3(-1.0, 0.5, 2.0),
                compressed_vertices: packed([[5, 6, 7], [8, 9, 10], [11, 12, 13]]),
            },
        ],
        gl_commands: Vec::new(),
    }
}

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

fn interp_line(model: &Q2AliasModel, frame: i64, old: i64, bl: f64, shell: bool) -> String {
    let mut t = identity();
    t.origin = v3(1.0, 2.0, 3.0);
    match interpolate_scene_md2(model, &t, v3(4.0, 6.0, 8.0), frame, old, bl, shell) {
        Ok(vertices) => vertices
            .iter()
            .map(|v| {
                format!(
                    "{},{},{}|{},{},{}",
                    fmt15(f64::from(v.position.x)),
                    fmt15(f64::from(v.position.y)),
                    fmt15(f64::from(v.position.z)),
                    fmt15(f64::from(v.normal.x)),
                    fmt15(f64::from(v.normal.y)),
                    fmt15(f64::from(v.normal.z))
                )
            })
            .collect::<Vec<_>>()
            .join(";"),
        Err(message) => format!("err:{message}"),
    }
}

#[test]
fn golden_interpolate() {
    let model = fixture_model();
    assert_eq!(interp_line(&model, 1, 0, 0.0, false), EXPECTED[17]);
    assert_eq!(interp_line(&model, 1, 0, 0.5, false), EXPECTED[18]);
    assert_eq!(interp_line(&model, 1, 0, 0.25, true), EXPECTED[19]);
    assert_eq!(interp_line(&model, 1, 1, 0.5, false), EXPECTED[20]);
    assert_eq!(interp_line(&model, 5, 0, 0.5, false), EXPECTED[21]);
    assert_eq!(interp_line(&model, 0, -1, 0.5, false), EXPECTED[22]);
    let mut mismatch = model.clone();
    mismatch.frames[1].compressed_vertices.clear();
    assert_eq!(interp_line(&mismatch, 1, 0, 0.5, false), EXPECTED[23]);
}
