// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::q3_model_text::ModelVector;

mod md5_goldens;
use md5_goldens::OBS;

const MESH: &str = "MD5Version 10 commandline \"cmd\"\nnumJoints 2\nnumMeshes 1\njoints {\n  torso -1 ( 0 0 0 ) ( 0 0 0 )\n  head 0 ( 1 2 3 ) ( 0 0 0 )\n}\nmesh {\n  shader torso_body\n  numverts 3\n  vert 2 ( 0.5 0.25 ) 0 1\n  vert 0 ( 0 0 ) 1 1\n  vert 1 ( 1 1 ) 0 2\n  numtris 1\n  tri 0 0 1 2\n  numweights 4\n  weight 0 0 1 ( 0 0 0 )\n  weight 1 1 1 ( 1 1 1 )\n  weight 2 0 0.5 ( 2 0 0 )\n  weight 3 1 0.5 ( 0 2 2 )\n}\n";

const ANIM: &str = "MD5Version 10 commandline \"anim\"\nnumFrames 2\nnumJoints 2\nframeRate 30\nnumAnimatedComponents 8\nhierarchy {\n  torso -1 0 0\n  head 0 63 0\n}\nbounds {\n  ( -1 -1 -1 ) ( 1 1 1 )\n  ( -2 -2 -2 ) ( 2 2 2 )\n}\nbaseframe {\n  ( 0 0 0 ) ( 0 0 0 )\n  ( 1 2 3 ) ( 0 0 0 )\n}\nframe 0 { 0.5 0.25 0.25 0.5 0.1 0.2 0.3 0.4 }\nframe 1 { 1 1 1 0.5 0.5 0.5 0.5 0.5 }\n";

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

fn vec3(v: &Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: &Vec4f64) -> String {
    [v.x, v.y, v.z, v.w]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn pose(label: &str, p: &SkeletonJointPose) -> String {
    format!(
        "{label}:{}{}|{}",
        vec3(&p.position),
        vec4(&p.orientation),
        fmt15(p.scale)
    )
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let mesh = parse_md5_mesh(MESH, "test-md5mesh").expect("mesh");
    got.push(format!(
        "mesh|{}:{}|j:{}|bp:{}|m:{}",
        mesh.source,
        mesh.command_line,
        mesh.joints
            .iter()
            .map(|j: &Md5Joint| format!("{}:{}", j.name, j.parent))
            .collect::<Vec<_>>()
            .join(";"),
        mesh.bind_pose
            .iter()
            .map(|p| pose("p", p))
            .collect::<Vec<_>>()
            .join(";"),
        mesh.meshes
            .iter()
            .map(|m| {
                format!(
                    "{}|v:{}|i:{}|w:{}",
                    m.shader,
                    m.vertices
                        .iter()
                        .map(|v| {
                            format!(
                                "{},{}|{},{}|{}",
                                v.tex_coord.x,
                                v.tex_coord.y,
                                v.weights.first,
                                v.weights.count,
                                vec3(&v.normal)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(";"),
                    m.indices
                        .iter()
                        .map(|i| i.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                    m.weights
                        .iter()
                        .map(|w| format!("{},{},{}", w.joint, fmt15(w.bias), vec3(&w.position)))
                        .collect::<Vec<_>>()
                        .join(";"),
                )
            })
            .collect::<Vec<_>>()
            .join(";"),
    ));
    let anim = parse_md5_anim(ANIM, "test-md5anim", None).expect("anim");
    let vec3s = |x: quake_core::math::Vec3Out| -> String {
        [f64::from(x.x), f64::from(x.y), f64::from(x.z)]
            .iter()
            .map(|n| fmt15(*n))
            .collect::<Vec<_>>()
            .join(",")
    };
    got.push(format!(
        "anim|{}:{}|fr:{}|h:{}|bf:{}|f:{}",
        anim.source,
        anim.command_line,
        anim.frame_rate,
        anim.hierarchy
            .iter()
            .map(|h| format!("{}:{}:{}:{}", h.name, h.parent, h.flags, h.start_index))
            .collect::<Vec<_>>()
            .join(";"),
        anim.base_frame
            .iter()
            .map(|p| pose("b", p))
            .collect::<Vec<_>>()
            .join(";"),
        anim.frames
            .iter()
            .map(|f| {
                format!(
                    "{}|{}|{}|lj:{}|j:{}",
                    vec3s(f.bounds.min),
                    vec3s(f.bounds.max),
                    f.components
                        .iter()
                        .map(|c| fmt15(*c))
                        .collect::<Vec<_>>()
                        .join(","),
                    f.local_joints
                        .iter()
                        .map(|p| pose("lj", p))
                        .collect::<Vec<_>>()
                        .join(";"),
                    f.joints
                        .iter()
                        .map(|p| pose("j", p))
                        .collect::<Vec<_>>()
                        .join(";"),
                )
            })
            .collect::<Vec<_>>()
            .join(";"),
    ));
    let model = create_md5_model(mesh.clone(), anim.clone()).expect("model");
    got.push(format!(
        "sample|{}",
        sample_md5_pose(&model, 1, 0, 0.3)
            .expect("s1")
            .iter()
            .map(|p| pose("s", p))
            .collect::<Vec<_>>()
            .join(";")
    ));
    got.push(format!(
        "sampleSame|{}",
        sample_md5_pose(&model, 1, 1, 0.8)
            .expect("s2")
            .iter()
            .map(|p| pose("s", p))
            .collect::<Vec<_>>()
            .join(";")
    ));
    let skinned = skin_md5_mesh(&mesh.meshes[0], &anim.frames[1].joints);
    got.push(format!(
        "skinned|{}",
        skinned
            .iter()
            .map(|(position, normal)| format!("{}>{}", vec3(position), vec3(normal)))
            .collect::<Vec<_>>()
            .join(";")
    ));
    got.push(format!("diag|{}", anim.diagnostics.join(";")));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
