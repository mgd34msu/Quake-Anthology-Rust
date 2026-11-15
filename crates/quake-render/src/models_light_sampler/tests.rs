// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::lighting::TextureProjection;

mod sampler_goldens;
use sampler_goldens::EXPECTED;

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

fn fmt(sample: &ModelLightSample) -> String {
    let mut out = format!(
        "{},{},{}",
        fmt15(sample.color.x),
        fmt15(sample.color.y),
        fmt15(sample.color.z)
    );
    if let Some(floor) = &sample.floor {
        out.push_str(&format!(
            "|floor:{},{},{}|{},{},{}",
            fmt15(floor.point.x),
            fmt15(floor.point.y),
            fmt15(floor.point.z),
            fmt15(floor.plane.normal.x),
            fmt15(floor.plane.normal.y),
            fmt15(floor.plane.normal.z),
        ));
    }
    out
}

fn classic(samples: Vec<u8>) -> LightmapFace {
    LightmapFace {
        width: 2.0,
        height: 2.0,
        plane: Plane {
            normal: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        },
        projection: LightmapProjection::Classic {
            texture: TextureProjection {
                s: crate::vmath::Vec4f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
                t: crate::vmath::Vec4f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                    w: 0.0,
                },
            },
            texture_mins: Vec2f64 { x: 0.0, y: 0.0 },
        },
        lighting: Some(BspLighting::Luminance8 { samples }),
        offset: 0,
        styles: vec![0],
    }
}

fn base_map() -> LegacyBspMap {
    LegacyBspMap {
        kind: 0,
        planes: vec![
            BspPlane {
                normal: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 10.0,
            },
            BspPlane {
                normal: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: -20.0,
            },
        ],
        vertices: vec![
            Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 32.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 32.0,
                y: 32.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 0.0,
                y: 32.0,
                z: 0.0,
            },
        ],
        edges: vec![
            BspEdge { vertices: [0, 1] },
            BspEdge { vertices: [1, 2] },
            BspEdge { vertices: [2, 3] },
            BspEdge { vertices: [3, 0] },
        ],
        surface_edges: vec![0, 1, 2, 3],
        nodes: vec![
            BspNode {
                plane: 0,
                children: [BspChild::Leaf { index: 0 }, BspChild::Node { index: 1 }],
                faces: IndexRange { first: 0, count: 0 },
            },
            BspNode {
                plane: 1,
                children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 0 }],
                faces: IndexRange { first: 0, count: 1 },
            },
        ],
        faces: vec![BspFace {
            plane: 0,
            back: false,
            edges: IndexRange { first: 0, count: 4 },
            texture_info: 0,
            styles: vec![0],
            lighting_offset: Some(2),
        }],
        texture_info: vec![LegacyTextureInfo::Q1 {
            projection: TextureProjection {
                s: crate::vmath::Vec4f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
                t: crate::vmath::Vec4f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                    w: 0.0,
                },
            },
            texture: 0,
            flags: 0,
        }],
        lighting: BspLighting::Luminance8 {
            samples: vec![7; 64],
        },
        lightgrid: None,
        decoupled_lightmaps: Vec::new(),
    }
}

fn surface(lightmap: Option<LightmapFace>) -> SamplerSurface {
    SamplerSurface::Legacy {
        index: 0,
        material: SamplerSurfaceMaterial::Q1 {
            surface: "ordinary".to_string(),
        },
        lightmap,
    }
}

fn world(map: LegacyBspMap, surfaces: Vec<SamplerSurface>) -> SamplerWorld {
    SamplerWorld {
        map: SamplerMap::Legacy(map),
        surfaces,
        q3_lightmap_overbright: None,
        q2_light_modulate: None,
        sun_direction: None,
    }
}

fn input() -> SamplerInput<'static> {
    static Q1_STYLES: [f64; 1] = [256.0];
    SamplerInput {
        q1_styles: Some(&Q1_STYLES),
        ..Default::default()
    }
}

#[test]
fn golden_sampler() {
    let point = Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let sampler = ModelLightSampler::new(world(
        base_map(),
        vec![surface(Some(classic(vec![100, 50, 25, 75])))],
    ))
    .expect("sampler");
    assert_eq!(
        fmt(&sampler.sample(point, &input(), false).expect("sample")),
        EXPECTED[0]
    );
    static LIGHT: [SurfaceDynamicLight; 1] = [SurfaceDynamicLight {
        origin: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: -20.0,
        },
        radius: 256.0,
        minimum: 0.0,
        color: Vec3f64 {
            x: 0.5,
            y: 0.25,
            z: 0.125,
        },
    }];
    let dynamic_input = SamplerInput {
        lights: &LIGHT,
        ..input()
    };
    assert_eq!(
        fmt(&sampler.sample(point, &dynamic_input, true).expect("sample")),
        EXPECTED[1]
    );
    let mut unlit_map = base_map();
    unlit_map.lighting = BspLighting::Rgb8 {
        samples: (0..100).map(|i| if i == 6 { 90 } else { 0 }).collect(),
        source: crate::materials::lighting::Rgb8Source::Bsp,
    };
    let unlit = ModelLightSampler::new(world(unlit_map, vec![surface(None)])).expect("sampler");
    assert_eq!(
        fmt(&unlit.sample(point, &input(), false).expect("sample")),
        EXPECTED[2]
    );
    let mut black_face = classic(Vec::new());
    black_face.lighting = None;
    let black = ModelLightSampler::new(world(base_map(), vec![surface(Some(black_face))]))
        .expect("sampler");
    assert_eq!(
        fmt(&black.sample(point, &input(), false).expect("sample")),
        EXPECTED[3]
    );
    let mut no_nodes = base_map();
    no_nodes.nodes.clear();
    let empty = ModelLightSampler::new(world(
        no_nodes,
        vec![surface(Some(classic(vec![100, 50, 25, 75])))],
    ))
    .expect("sampler");
    assert_eq!(
        fmt(&empty.sample(point, &input(), false).expect("sample")),
        EXPECTED[4]
    );
    let mut missing = base_map();
    missing.nodes = vec![BspNode {
        plane: 0,
        children: [BspChild::Leaf { index: 0 }, BspChild::Node { index: 99 }],
        faces: IndexRange { first: 0, count: 0 },
    }];
    let missing_sampler = ModelLightSampler::new(world(
        missing,
        vec![surface(Some(classic(vec![100, 50, 25, 75])))],
    ))
    .expect("sampler");
    assert_eq!(
        missing_sampler
            .sample(point, &input(), false)
            .err()
            .expect("error"),
        "Missing light-trace BSP node 99",
        "EXPECTED ERR: {}",
        EXPECTED[5]
    );
    let mut empty_samples = base_map();
    empty_samples.lighting = BspLighting::Luminance8 {
        samples: Vec::new(),
    };
    let white = ModelLightSampler::new(world(
        empty_samples,
        vec![surface(Some(classic(vec![100, 50, 25, 75])))],
    ))
    .expect("sampler");
    assert_eq!(
        fmt(&white.sample(point, &input(), false).expect("sample")),
        EXPECTED[6]
    );
    let entity = SamplerEntity {
        transform: SamplerEntityTransform {
            origin: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: [
                Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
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
            ],
            scale: Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        },
        lighting_origin: Vec3f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        flags: EntityFlags::Q1 { bits: 0 },
    };
    let lighting = sampler
        .entity_lighting(&entity, &input(), false)
        .expect("entity");
    assert_eq!(
        format!(
            "{},{},{}|{}",
            fmt15(lighting.ambient_light.x),
            fmt15(lighting.ambient_light.y),
            fmt15(lighting.ambient_light.z),
            lighting.ambient_light_int
        ),
        EXPECTED[7]
    );
}

#[test]
fn golden_q2_grid() {
    use crate::materials::q2_lightgrid::{
        Q2Lightgrid, Q2LightgridChild, Q2LightgridLeaf, Q2LightgridSample,
    };
    use quake_contracts::math::Vec3;
    let v = |x: f32, y: f32, z: f32| Vec3 { x, y, z };
    let mut samples = Vec::new();
    for i in 0..8 {
        samples.push(Q2LightgridSample {
            style: 0,
            rgb: v((i * 10) as f32, (i * 20) as f32, (i * 30) as f32),
        });
    }
    let lightgrid = Q2Lightgrid {
        spacing: v(16.0, 16.0, 16.0),
        scale: v(1.0, 1.0, 1.0),
        min: v(0.0, 0.0, 0.0),
        size: v(2.0, 2.0, 2.0),
        style_count: 1,
        root: Q2LightgridChild::Leaf { index: 0 },
        nodes: Vec::new(),
        leaves: vec![Q2LightgridLeaf {
            min: v(0.0, 0.0, 0.0),
            size: v(2.0, 2.0, 2.0),
            first_sample: 0,
            point_count: 8,
        }],
        samples,
    };
    let mut map = base_map();
    map.kind = 1;
    map.nodes.clear();
    map.lightgrid = Some(lightgrid);
    map.lighting = BspLighting::Rgb8 {
        samples: vec![7; 64],
        source: crate::materials::lighting::Rgb8Source::Bsp,
    };
    let mut sampler_world = world(map, vec![surface(Some(classic(vec![100, 50, 25, 75])))]);
    sampler_world.q2_light_modulate = Some(2.0);
    let sampler = ModelLightSampler::new(sampler_world).expect("sampler");
    let point = Vec3f64 {
        x: 0.5,
        y: 0.5,
        z: 0.5,
    };
    assert_eq!(
        fmt(&sampler.sample(point, &input(), false).expect("sample")),
        EXPECTED[8]
    );
}
