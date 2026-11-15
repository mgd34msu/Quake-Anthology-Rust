// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the geometry port.

use super::*;
#[path = "tests/geometry_goldens.rs"]
mod geometry_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let mut text = format!("{n}");
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    let s = format!("{n:e}");
    if let Some(pos) = s.find('e') {
        let (mant, exp) = s.split_at(pos);
        let exp = &exp[1..];
        if exp.starts_with('-') {
            format!("{mant}e{exp}")
        } else {
            format!("{mant}e+{exp}")
        }
    } else {
        s
    }
}

fn f64v(p: Vec3f64) -> String {
    format!("{},{},{}", js_num(p.x), js_num(p.y), js_num(p.z))
}

fn f32v(p: Vec3) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| js_num(f64::from(*c)))
        .collect::<Vec<_>>()
        .join(",")
}

fn from_f32(points: &[(f32, f32, f32)]) -> Vec<Vec3f64> {
    points
        .iter()
        .map(|p| Vec3f64 {
            x: f64::from(p.0),
            y: f64::from(p.1),
            z: f64::from(p.2),
        })
        .collect()
}

fn v3f(x: f64, y: f64, z: f64) -> crate::vmath::Vec3f64 {
    crate::vmath::Vec3f64 { x, y, z }
}

fn v4f(x: f64, y: f64, z: f64, w: f64) -> crate::vmath::Vec4f64 {
    crate::vmath::Vec4f64 { x, y, z, w }
}

fn brush_quad_map() -> crate::models_light_sampler::LegacyBspMap {
    use crate::materials::lighting::{BspLighting, TextureProjection};
    use crate::models_light_sampler::{
        BspEdge, BspFace, BspPlane, IndexRange, LegacyBspMap, LegacyTextureInfo,
    };
    LegacyBspMap {
        kind: 1,
        planes: vec![BspPlane {
            normal: v3f(0.0, 0.0, 1.0),
            distance: 0.0,
        }],
        vertices: vec![
            v3f(0.0, 0.0, 0.0),
            v3f(100.0, 0.0, 0.0),
            v3f(100.0, 100.0, 0.0),
            v3f(0.0, 100.0, 0.0),
        ],
        edges: vec![
            BspEdge { vertices: [0, 1] },
            BspEdge { vertices: [1, 2] },
            BspEdge { vertices: [2, 3] },
            BspEdge { vertices: [3, 0] },
        ],
        surface_edges: vec![0, 1, 2, 3],
        nodes: Vec::new(),
        faces: vec![BspFace {
            plane: 0,
            back: false,
            edges: IndexRange { first: 0, count: 4 },
            texture_info: 0,
            styles: vec![0],
            lighting_offset: Some(7),
        }],
        texture_info: vec![LegacyTextureInfo::Q2 {
            projection: TextureProjection {
                s: v4f(1.0, 0.0, 0.0, 0.0),
                t: v4f(0.0, 1.0, 0.0, 0.0),
            },
            name: "test".to_string(),
            flags: 0,
            value: 0,
            material: "test".to_string(),
            next: None,
        }],
        lighting: BspLighting::Luminance8 {
            samples: vec![0u8; 256],
        },
        lightgrid: None,
        decoupled_lightmaps: Vec::new(),
    }
}

fn brush_text(prepared: &PreparedBrushFace) -> String {
    let verts = prepared
        .geometry
        .vertices
        .iter()
        .map(|v| {
            format!(
                "{},{},{}|{},{},{}|{},{}|{},{}|{},{},{},{}",
                js_num(v.position.x),
                js_num(v.position.y),
                js_num(v.position.z),
                js_num(v.normal.x),
                js_num(v.normal.y),
                js_num(v.normal.z),
                js_num(v.tex_coord.x),
                js_num(v.tex_coord.y),
                js_num(v.lightmap_coord.x),
                js_num(v.lightmap_coord.y),
                js_num(v.color.x),
                js_num(v.color.y),
                js_num(v.color.z),
                js_num(v.color.w),
            )
        })
        .collect::<Vec<_>>()
        .join(";");
    let idx = prepared
        .geometry
        .indices
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let lm = &prepared.lightmap;
    format!(
        "plane={},{},{}:{} verts={} idx={} lm={},{},{},{},{},{}",
        js_num(prepared.plane.normal.x),
        js_num(prepared.plane.normal.y),
        js_num(prepared.plane.normal.z),
        js_num(prepared.plane.distance),
        if verts.is_empty() {
            "empty".to_string()
        } else {
            verts
        },
        if idx.is_empty() {
            "empty".to_string()
        } else {
            idx
        },
        js_num(lm.width),
        js_num(lm.height),
        js_num(lm.offset as f64),
        if lm.lighting.is_none() {
            "none".to_string()
        } else {
            "some".to_string()
        },
        format!(
            "[{}]",
            lm.styles
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        prepared.decoupled,
    )
}

fn split_text(polygons: &[Vec<Vec3f64>]) -> String {
    polygons
        .iter()
        .map(|poly| {
            format!(
                "[{}]",
                poly.iter().map(|p| f64v(*p)).collect::<Vec<_>>().join(";")
            )
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

#[test]
fn geometry_oracle() {
    let observed: Vec<(String, String)> =
        vec![
            (
                "bounds".into(),
                format!(
                "{{\"min\":{{\"x\":{},\"y\":{},\"z\":{}}},\"max\":{{\"x\":{},\"y\":{},\"z\":{}}}}}",
                js_num(f64::from(geometry_bounds(&[]).min.x)),
                js_num(f64::from(geometry_bounds(&[]).min.y)),
                js_num(f64::from(geometry_bounds(&[]).min.z)),
                js_num(f64::from(geometry_bounds(&[]).max.x)),
                js_num(f64::from(geometry_bounds(&[]).max.y)),
                js_num(f64::from(geometry_bounds(&[]).max.z)),
            ),
            ),
            (
                "bounds-minmax".into(),
                format!(
                "{{\"min\":{{\"x\":{},\"y\":{},\"z\":{}}},\"max\":{{\"x\":{},\"y\":{},\"z\":{}}}}}",
                js_num(f64::from(
                    geometry_bounds(&[
                        Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        Vec3 { x: -4.0, y: 0.5, z: 9.0 },
                    ])
                    .min
                    .x
                )),
                js_num(f64::from(
                    geometry_bounds(&[
                        Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        Vec3 { x: -4.0, y: 0.5, z: 9.0 },
                    ])
                    .min
                    .y
                )),
                js_num(f64::from(
                    geometry_bounds(&[
                        Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        Vec3 { x: -4.0, y: 0.5, z: 9.0 },
                    ])
                    .min
                    .z
                )),
                js_num(f64::from(
                    geometry_bounds(&[
                        Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        Vec3 { x: -4.0, y: 0.5, z: 9.0 },
                    ])
                    .max
                    .x
                )),
                js_num(f64::from(
                    geometry_bounds(&[
                        Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        Vec3 { x: -4.0, y: 0.5, z: 9.0 },
                    ])
                    .max
                    .y
                )),
                js_num(f64::from(
                    geometry_bounds(&[
                        Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                        Vec3 { x: -4.0, y: 0.5, z: 9.0 },
                    ])
                    .max
                    .z
                )),
            ),
            ),
            (
                "water-x".into(),
                split_text(&split_water(
                    &from_f32(&[
                        (0.0, 0.0, 0.0),
                        (100.0, 0.0, 0.0),
                        (100.0, 10.0, 0.0),
                        (0.0, 10.0, 0.0),
                    ]),
                    64.0,
                )),
            ),
            (
                "water-small".into(),
                split_text(&split_water(
                    &from_f32(&[
                        (0.0, 0.0, 0.0),
                        (5.0, 0.0, 0.0),
                        (5.0, 5.0, 0.0),
                        (0.0, 5.0, 0.0),
                    ]),
                    64.0,
                )),
            ),
            (
                "water-y".into(),
                split_text(&split_water(
                    &from_f32(&[
                        (0.0, 0.0, 0.0),
                        (10.0, 0.0, 0.0),
                        (10.0, 100.0, 0.0),
                        (0.0, 100.0, 0.0),
                    ]),
                    64.0,
                )),
            ),
            (
                "water-z".into(),
                split_text(&split_water(
                    &from_f32(&[
                        (0.0, 0.0, -50.0),
                        (10.0, 0.0, -50.0),
                        (10.0, 10.0, 50.0),
                        (0.0, 10.0, 50.0),
                    ]),
                    64.0,
                )),
            ),
            (
                "water-big".into(),
                split_text(&split_water(
                    &from_f32(&[
                        (-100.0, -100.0, 0.0),
                        (100.0, -100.0, 0.0),
                        (100.0, 100.0, 0.0),
                        (-100.0, 100.0, 0.0),
                    ]),
                    64.0,
                )),
            ),
            (
                "water-empty".into(),
                format!("[{}]", split_text(&split_water(&[], 64.0))),
            ),
        ];
    let brush: Vec<(String, String)> = {
        use crate::materials::lighting::{BspLighting, DecoupledLightmap, Rgb8Source};
        let image_size = crate::vmath::Vec2f64 { x: 256.0, y: 256.0 };
        let mut observed: Vec<(String, String)> = Vec::new();
        let map = brush_quad_map();
        let face = map.faces[0].clone();
        observed.push((
            "classic-nowarp".into(),
            brush_text(&prepare_brush_face(&map, &face, 0, image_size, false, 64.0).unwrap()),
        ));
        observed.push((
            "classic-warp".into(),
            brush_text(&prepare_brush_face(&map, &face, 0, image_size, true, 64.0).unwrap()),
        ));
        let mut map2 = brush_quad_map();
        map2.faces[0].back = true;
        map2.faces[0].lighting_offset = Some(3);
        map2.decoupled_lightmaps = vec![Some(DecoupledLightmap {
            width: 9.0,
            height: 5.0,
            lighting_offset: None,
            axes: [v3f(0.5, 0.0, 0.0), v3f(0.0, 0.25, 0.0)],
            offset: crate::vmath::Vec2f64 { x: 1.0, y: 2.0 },
        })];
        let face2 = map2.faces[0].clone();
        observed.push((
            "decoupled".into(),
            brush_text(&prepare_brush_face(&map2, &face2, 0, image_size, false, 64.0).unwrap()),
        ));
        let mut map3 = brush_quad_map();
        map3.kind = 0;
        map3.lighting = BspLighting::Rgb8 {
            samples: vec![0u8; 768],
            source: Rgb8Source::Bsp,
        };
        map3.faces[0].lighting_offset = Some(4);
        let face3 = map3.faces[0].clone();
        observed.push((
            "q1rgb".into(),
            brush_text(&prepare_brush_face(&map3, &face3, 0, image_size, false, 64.0).unwrap()),
        ));
        observed
    };
    assert_eq!(brush.len(), geometry_goldens::BRUSH_OBS.len());
    for (actual, expected) in brush.iter().zip(geometry_goldens::BRUSH_OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
    // (brush assertions above share the same golden file)
    assert_eq!(observed.len(), geometry_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(geometry_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
