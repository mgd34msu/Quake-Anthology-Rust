// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::geometry::MaterialVertex;
use crate::materials::material_iterator::MaterialIteratorKind;
use crate::vmath::Vec2f64;

mod dlight_goldens;
use dlight_goldens::OBS;

fn fmt15(value: f64) -> String {
    // Number.prototype.toPrecision(15) plus NaN/Infinity spellings.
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
    let text = format!("{value:.14e}");
    let (mant, exp) = text.split_once('e').expect("scientific");
    let exponent: i32 = exp.parse().expect("exponent");
    let negative = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let point = exponent + 1;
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

fn vec3(v: Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: Vec4f64) -> String {
    [v.x, v.y, v.z, v.w]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn axis() -> [Vec3f64; 3] {
    [
        Vec3f64 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        Vec3f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    ]
}

fn lights() -> Vec<DynamicLight> {
    vec![
        DynamicLight {
            origin: Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 30.0,
            },
            radius: 100.0,
            color: Vec3f64 {
                x: 1.0,
                y: 0.5,
                z: 0.25,
            },
            additive: false,
        },
        DynamicLight {
            origin: Vec3f64 {
                x: -100.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 10.0,
            color: Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            additive: true,
        },
        DynamicLight {
            origin: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: -40.0,
            },
            radius: 0.0,
            color: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            additive: false,
        },
    ]
}

fn plane() -> FogPlane {
    FogPlane {
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        distance: 5.0,
    }
}

fn bounds() -> Bounds {
    Bounds {
        min: quake_contracts::math::Vec3 {
            x: -10.0,
            y: -10.0,
            z: -10.0,
        },
        max: quake_contracts::math::Vec3 {
            x: 10.0,
            y: 10.0,
            z: 10.0,
        },
    }
}

fn mkmat(sort: f64, kind: MaterialIteratorKind, parms: &[&str]) -> DlightCompiledMaterial {
    DlightCompiledMaterial {
        sort,
        iterator_kind: kind,
        surface_parms: parms.iter().map(|s| s.to_string()).collect(),
    }
}

fn project(p: Vec3f64) -> Vec4f64 {
    Vec4f64 {
        x: p.x,
        y: p.y,
        z: p.z,
        w: 9.0,
    }
}

fn vtx(x: f64, y: f64, z: f64) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 { x, y, z },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        tex_coord: Vec2f64::default(),
        lightmap_coord: Vec2f64::default(),
        color: Vec4f64::default(),
    }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let lights = lights();
    {
        let t = transform_dlights(
            &lights,
            Vec3f64 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            &axis(),
        );
        got.push(format!(
            "transform|{}",
            t.iter()
                .map(|l| format!(
                    "{},{},{}",
                    vec3(l.origin),
                    l.radius,
                    if l.additive { "add" } else { "mod" }
                ))
                .collect::<Vec<_>>()
                .join(";")
        ));
    }
    {
        let (front, back) = split_dlight_mask(&lights, 0b111 as f64, &plane());
        got.push(format!("split|{front},{back}"));
    }
    {
        let (front, back) = split_dlight_mask(&lights, 0.0, &plane());
        got.push(format!("split-zero|{front},{back}"));
    }
    got.push(format!(
        "face|{}",
        face_dlight_mask(&lights, 0b111 as f64, &plane())
    ));
    got.push(format!(
        "face-part|{}",
        face_dlight_mask(&lights, 0b010 as f64, &plane())
    ));
    got.push(format!(
        "grid|{}",
        grid_dlight_mask(&lights, 0b111 as f64, &bounds())
    ));
    got.push(format!("bmodel|{}", bmodel_dlight_mask(&lights, &bounds())));
    got.push(format!(
        "recv-generic-noparm|{}",
        receives_projected_dlights(&mkmat(0.0, MaterialIteratorKind::Generic, &[]))
    ));
    got.push(format!(
        "recv-generic-nodlight|{}",
        receives_projected_dlights(&mkmat(0.0, MaterialIteratorKind::Generic, &["nodlight"]))
    ));
    got.push(format!(
        "recv-vlit-nodlight|{}",
        receives_projected_dlights(&mkmat(0.0, MaterialIteratorKind::VertexLit, &["nodlight"]))
    ));
    got.push(format!(
        "recv-sky|{}",
        receives_projected_dlights(&mkmat(0.0, MaterialIteratorKind::Sky, &[]))
    ));
    got.push(format!(
        "recv-lm-skyparm|{}",
        receives_projected_dlights(&mkmat(
            0.0,
            MaterialIteratorKind::LightmappedMultitexture,
            &["sky"]
        ))
    ));
    got.push(format!(
        "recv-sort4|{}",
        receives_projected_dlights(&mkmat(4.0, MaterialIteratorKind::VertexLit, &[]))
    ));

    let geom = MaterialGeometry {
        vertices: vec![
            vtx(0.0, 0.0, 0.0),
            vtx(50.0, 0.0, 0.0),
            vtx(0.0, 50.0, 0.0),
            vtx(5000.0, 0.0, 500.0),
            vtx(0.0, 5000.0, -500.0),
        ],
        indices: vec![0, 1, 2],
    };
    let image = RendererImage { ordinal: 7 };
    let batches =
        project_dlight_texture(&geom, 0b11 as f64, &lights, image, &project, CullMode::Back);
    got.push(format!("proj-count|{}", batches.len()));
    for batch in &batches {
        let texture = match &*batch.texture {
            crate::submissions::TextureBinding::BindImage { image } => image.ordinal,
            _ => u32::MAX,
        };
        got.push(format!(
            "proj-batch|{}|{}/{}/{}/{}/{}/{}",
            texture,
            match batch.state.blend_source {
                BlendFactor::One => "one",
                BlendFactor::DstColor => "dst-color",
                other => "other",
            },
            blend_dest(batch.state.blend_destination),
            depth(batch.state.depth_test),
            batch.state.depth_write,
            alpha_test(batch.state.alpha_test),
            match batch.state.cull {
                CullMode::None => "none",
                CullMode::Back => "back",
                CullMode::Front => "front",
            },
        ));
        got.push(format!(
            "proj-idx|{}",
            batch
                .indices
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
        let vertices = match &batch.texturing {
            LegacyBatchTexturing::Single { vertices } => vertices,
            LegacyBatchTexturing::Pair { .. } => panic!("expected single texturing"),
        };
        got.push(format!(
            "proj-verts|{}",
            vertices
                .iter()
                .map(|v| format!(
                    "{}/{},{}",
                    vec4(v.position),
                    fmt15(v.tex_coord.x),
                    fmt15(v.tex_coord.y),
                ) + "/"
                    + &vec4(v.color))
                .collect::<Vec<_>>()
                .join(";")
        ));
    }
    got.push(format!(
        "proj-empty|{}",
        project_dlight_texture(
            &geom,
            0b100 as f64,
            &lights,
            image,
            &project,
            CullMode::Back
        )
        .len()
    ));
    got.push(format!(
        "proj-mask0|{}",
        project_dlight_texture(&geom, 0.0, &lights, image, &project, CullMode::Back).len()
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}

fn blend_dest(f: BlendFactor) -> &'static str {
    match f {
        BlendFactor::Zero => "zero",
        BlendFactor::One => "one",
        BlendFactor::SrcColor => "src-color",
        BlendFactor::OneMinusSrcColor => "one-minus-src-color",
        BlendFactor::DstColor => "dst-color",
        BlendFactor::OneMinusDstColor => "one-minus-dst-color",
        BlendFactor::SrcAlpha => "src-alpha",
        BlendFactor::OneMinusSrcAlpha => "one-minus-src-alpha",
        BlendFactor::DstAlpha => "dst-alpha",
        BlendFactor::OneMinusDstAlpha => "one-minus-dst-alpha",
        BlendFactor::SrcAlphaSaturate => "src-alpha-saturate",
    }
}

fn depth(d: DepthTest) -> &'static str {
    match d {
        DepthTest::LessEqual => "less-equal",
        DepthTest::Equal => "equal",
        DepthTest::Always => "always",
    }
}

fn alpha_test(a: AlphaTest) -> &'static str {
    match a {
        AlphaTest::None => "none",
        AlphaTest::Gt0 => "gt0",
        AlphaTest::Lt128 => "lt128",
        AlphaTest::Ge128 => "ge128",
    }
}
