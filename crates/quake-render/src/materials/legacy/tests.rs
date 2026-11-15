// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::geometry::MaterialVertex;
use crate::submissions::Q2WorldPass;
use std::panic::{catch_unwind, AssertUnwindSafe};

mod legacy_goldens;
use legacy_goldens::OBS;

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

fn vec2(v: Vec2f64) -> String {
    [v.x, v.y]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn err<T, F: FnOnce() -> T>(f: F) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => "ok".to_string(),
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                text.to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            format!("Error:{}", message.trim().split('\n').next().unwrap_or(""))
        }
    }
}

fn img(o: u32) -> RendererImage {
    RendererImage { ordinal: o }
}

fn kind_str(kind: Q1SurfaceKind) -> &'static str {
    match kind {
        Q1SurfaceKind::Ordinary => "ordinary",
        Q1SurfaceKind::Sky => "sky",
        Q1SurfaceKind::Water => "water",
        Q1SurfaceKind::Slime => "slime",
        Q1SurfaceKind::Lava => "lava",
        Q1SurfaceKind::Teleport => "teleport",
        Q1SurfaceKind::Fence => "fence",
    }
}

fn unlit() -> SurfaceLighting {
    SurfaceLighting::Unlit
}

fn summarize(batches: &[LegacyDrawBatch]) -> String {
    batches
        .iter()
        .map(|bt| {
            let lighting = match &bt.lighting {
                BatchLighting::Q2World { pass, .. } => match pass {
                    Q2WorldPass::Lightmap => "q2w-lightmap".to_string(),
                    Q2WorldPass::Texture => "q2w-texture".to_string(),
                    Q2WorldPass::MaterialLightmap => "q2w-material-lightmap".to_string(),
                    Q2WorldPass::Model => "q2w-model".to_string(),
                },
                BatchLighting::Vertex => "vertex".to_string(),
                BatchLighting::Q2ModelShadow { .. } => "q2-model-shadow".to_string(),
            };
            let (texturing, verts) = match &bt.texturing {
                LegacyBatchTexturing::Single { vertices } => (
                    "single",
                    vertices
                        .iter()
                        .map(|v| {
                            format!(
                                "{},{},{},{},{},{},{},{},{},{}",
                                fmt15(v.position.x),
                                fmt15(v.position.y),
                                fmt15(v.position.z),
                                fmt15(v.position.w),
                                fmt15(v.tex_coord.x),
                                fmt15(v.tex_coord.y),
                                fmt15(v.color.x),
                                fmt15(v.color.y),
                                fmt15(v.color.z),
                                fmt15(v.color.w)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(";"),
                ),
                LegacyBatchTexturing::Pair { vertices, second } => (
                    "pair",
                    vertices
                        .iter()
                        .map(|v| {
                            format!(
                                "{},{},{},{},{},{},{},{},{},{}",
                                fmt15(v.base.position.x),
                                fmt15(v.base.position.y),
                                fmt15(v.base.position.z),
                                fmt15(v.base.position.w),
                                fmt15(v.base.tex_coord.x),
                                fmt15(v.base.tex_coord.y),
                                fmt15(v.base.color.x),
                                fmt15(v.base.color.y),
                                fmt15(v.base.color.z),
                                fmt15(v.base.color.w)
                            ) + "/"
                                + &vec2(v.tex_coord2)
                        })
                        .collect::<Vec<_>>()
                        .join(";"),
                ),
            };
            let texture = match &*bt.texture {
                TextureBinding::BindImage { image } => image.ordinal,
                _ => u32::MAX,
            };
            let second = match &bt.texturing {
                LegacyBatchTexturing::Pair { second, .. } => match &*second.binding {
                    TextureBinding::BindImage { image } => format!("{}/modulate", image.ordinal),
                    _ => "other".to_string(),
                },
                _ => "none".to_string(),
            };
            let blend = |f: BlendFactor| match f {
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
            };
            let depth = |d: DepthTest| match d {
                DepthTest::LessEqual => "less-equal",
                DepthTest::Equal => "equal",
                DepthTest::Always => "always",
            };
            let alpha_test = match bt.state.alpha_test {
                AlphaTest::None => "none",
                AlphaTest::Gt0 => "gt0",
                AlphaTest::Lt128 => "lt128",
                AlphaTest::Ge128 => "ge128",
            };
            format!(
                "{lighting}|{texturing}|tex:{texture}|second:{second}|state:{}/{}/{}/{}/{}|verts:{verts}",
                blend(bt.state.blend_source),
                blend(bt.state.blend_destination),
                depth(bt.state.depth_test),
                bt.state.depth_write,
                alpha_test,
            )
        })
        .collect::<Vec<_>>()
        .join(" ;; ")
}

fn vtx(
    x: f64,
    y: f64,
    z: f64,
    u: f64,
    v: f64,
    lu: f64,
    lv: f64,
    r: f64,
    g: f64,
    b: f64,
    a: f64,
) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 { x, y, z },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        tex_coord: Vec2f64 { x: u, y: v },
        lightmap_coord: Vec2f64 { x: lu, y: lv },
        color: Vec4f64 {
            x: r,
            y: g,
            z: b,
            w: a,
        },
    }
}

fn geom() -> MaterialGeometry {
    MaterialGeometry {
        vertices: vec![
            vtx(
                1.0, 2.0, 3.0, 10.0, 20.0, 0.5, 0.25, 100.0, 150.0, 200.0, 255.0,
            ),
            vtx(4.0, 5.0, 6.0, 30.0, 40.0, 1.0, 1.0, 50.0, 60.0, 70.0, 255.0),
        ],
        indices: vec![0, 1, 0],
    }
}

fn project(p: Vec3f64) -> Vec4f64 {
    Vec4f64 {
        x: p.x,
        y: p.y,
        z: p.z,
        w: 2.5,
    }
}

fn ctx_base<'a>(project: &'a dyn Fn(Vec3f64) -> Vec4f64) -> LegacyMaterialDrawContext<'a> {
    LegacyMaterialDrawContext {
        entity_rgba: None,
        time: 0.7,
        animation_frame: 1.0,
        alternate_animation: false,
        fullbright: None,
        q1_fog_active: false,
        q1_lightmap_encoding: BuiltLightmapEncoding::Rgb,
        translucent_lightmap: None,
        fragment_lighting: None,
        cull: CullMode::Back,
        depth_range: [0.0, 100.0],
        project,
    }
}

fn frag() -> BatchLighting {
    BatchLighting::Q2World {
        pass: Q2WorldPass::Model,
        atlas: None,
        lights: Rc::new(Vec::new()),
        world_positions: vec![quake_contracts::math::Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        }],
        normals: vec![quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }],
        shade_scale: None,
    }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    for name in [
        "skyrock", "{fence", "solid", "*lava1", "*slime2", "*tele3", "*water1", "*sky",
    ] {
        got.push(format!("kind-{name}|{}", kind_str(q1_surface_kind(name))));
    }
    let m1 = create_q1_material("solid", img(1), unlit(), None, Vec::new(), Vec::new());
    got.push(format!(
        "mkq1|q1|{}|{}|{}|{}|{}|{}",
        m1.name,
        m1.texture.ordinal,
        kind_str(m1.surface),
        fmt15(m1.alpha),
        m1.animation.len(),
        m1.alternate_animation.len()
    ));
    let m1b = create_q1_material("skyx", img(2), unlit(), Some(0.4), Vec::new(), Vec::new());
    got.push(format!(
        "mkq1b|{}|{}",
        kind_str(m1b.surface),
        fmt15(m1b.alpha)
    ));
    let named = |name: &str, o: u32| (name.to_string(), img(o));
    let tex = vec![
        named("+0", 10),
        named("+1", 11),
        named("+2", 12),
        named("+A", 20),
        named("+B", 21),
        named("solid", 1),
    ];
    for name in ["+0", "+A", "+4", "solid"] {
        let (animation, alternate_animation) = q1_texture_animations(name, &tex);
        let sum = |fs: &Vec<Q1AnimationFrame>| {
            fs.iter()
                .map(|f| format!("{}:{}-{}", f.image.ordinal, f.start_tenths, f.end_tenths))
                .collect::<Vec<_>>()
                .join(";")
        };
        got.push(format!(
            "anim-{name}|{}|{}",
            sum(&animation),
            sum(&alternate_animation)
        ));
    }
    got.push(format!(
        "anim-bad|{}",
        err(|| {
            let mut bad = tex.clone();
            bad.push(named("+Z", 99));
            q1_texture_animations("+0", &bad)
        })
    ));
    got.push(format!(
        "anim-miss|{}",
        err(|| q1_texture_animations("+0", &[named("+0", 10), named("+2", 12)]))
    ));
    let mat = Q1Material {
        name: "+0".to_string(),
        texture: img(1),
        lighting: unlit(),
        surface: q1_surface_kind("+0"),
        alpha: 1.0,
        animation: vec![
            Q1AnimationFrame {
                image: img(10),
                start_tenths: 0,
                end_tenths: 2,
            },
            Q1AnimationFrame {
                image: img(11),
                start_tenths: 2,
                end_tenths: 4,
            },
            Q1AnimationFrame {
                image: img(12),
                start_tenths: 4,
                end_tenths: 6,
            },
        ],
        alternate_animation: vec![Q1AnimationFrame {
            image: img(20),
            start_tenths: 0,
            end_tenths: 4,
        }],
    };
    for (time, alt) in [
        (0.0, false),
        (0.2, false),
        (0.55, false),
        (-0.1, false),
        (0.0, true),
        (0.9, true),
    ] {
        got.push(format!(
            "animtex-{time}-{alt}|{}",
            q1_animated_texture(&mat, time, alt).ordinal
        ));
    }
    got.push(format!(
        "animtex-empty|{}",
        q1_animated_texture(
            &create_q1_material("solid", img(5), unlit(), None, Vec::new(), Vec::new()),
            3.7,
            false
        )
        .ordinal
    ));
    got.push(format!(
        "animtex-alt-empty|{}",
        q1_animated_texture(&mat, 3.7, true).ordinal
    ));
    let q2a = create_q2_material("q2tex", vec![img(30), img(31)], unlit(), 0.0, "");
    got.push(format!(
        "mkq2|{}|{}|{}",
        q2a.flowing,
        q2a.warp,
        fmt15(q2a.alpha)
    ));
    let q2b = create_q2_material(
        "q2texb",
        vec![img(30)],
        unlit(),
        (64 | 16 | 8 | 32) as f64,
        "",
    );
    got.push(format!(
        "mkq2b|{}|{}|{}",
        q2b.flowing,
        q2b.warp,
        fmt15(q2b.alpha)
    ));
    let q2c = create_q2_material("q2texc", vec![img(30)], unlit(), 32.0, "");
    got.push(format!("mkq2c|{}", fmt15(q2c.alpha)));
    got.push(format!(
        "mkq2-empty|{}",
        err(|| create_q2_material("x", Vec::new(), unlit(), 0.0, ""))
    ));
    for frame in [0.0, 1.0, 7.0, -1.0] {
        got.push(format!(
            "q2anim-{frame}|{}",
            q2_animated_texture(&q2a, frame).ordinal
        ));
    }
    let uv = Vec2f64 { x: 128.3, y: 64.7 };
    got.push(format!(
        "liquid-q1|{}",
        vec2(liquid_tex_coords(uv, 1.25, false, false))
    ));
    got.push(format!(
        "liquid-q2|{}",
        vec2(liquid_tex_coords(uv, 1.25, true, false))
    ));
    got.push(format!(
        "liquid-q2flow|{}",
        vec2(liquid_tex_coords(uv, 1.25, true, true))
    ));
    got.push(format!("flow-41|{}", vec2(q2_flowing_tex_coords(uv, 41.0))));
    got.push(format!("flow-40|{}", vec2(q2_flowing_tex_coords(uv, 40.0))));
    got.push(format!(
        "skycoord-solid|{}",
        vec2(q1_sky_tex_coords(
            Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 30.0
            },
            Vec3f64 {
                x: 1.0,
                y: 2.0,
                z: 3.0
            },
            1.5,
            false
        ))
    ));
    got.push(format!(
        "skycoord-overlay|{}",
        vec2(q1_sky_tex_coords(
            Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 30.0
            },
            Vec3f64 {
                x: 1.0,
                y: 2.0,
                z: 3.0
            },
            1.5,
            true
        ))
    ));
    let geom = geom();
    got.push(format!(
        "batch-a|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q1(m1.clone()),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-a2|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q1(create_q1_material(
                "solid",
                img(1),
                SurfaceLighting::Vertex,
                None,
                Vec::new(),
                Vec::new()
            )),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-b|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q1(create_q1_material(
                "*water",
                img(9),
                unlit(),
                None,
                Vec::new(),
                Vec::new()
            )),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-c|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q1(create_q1_material(
                "{fence",
                img(9),
                unlit(),
                None,
                Vec::new(),
                Vec::new()
            )),
            &geom,
            &ctx_base(&project)
        ))
    ));
    let lm_mat = |alpha: Option<f64>| {
        LegacyMaterial::Q1(create_q1_material(
            "solid",
            img(1),
            SurfaceLighting::Lightmap {
                image: img(40),
                styles: vec![0.0],
            },
            alpha,
            Vec::new(),
            Vec::new(),
        ))
    };
    got.push(format!(
        "batch-d|{}",
        summarize(&prepare_legacy_material_batches(
            &lm_mat(None),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-e|{}",
        summarize(&prepare_legacy_material_batches(
            &lm_mat(None),
            &geom,
            &LegacyMaterialDrawContext {
                q1_lightmap_encoding: BuiltLightmapEncoding::InvertedLuminance,
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-f|{}",
        summarize(&prepare_legacy_material_batches(
            &lm_mat(None),
            &geom,
            &LegacyMaterialDrawContext {
                q1_lightmap_encoding: BuiltLightmapEncoding::InvertedAlpha,
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-g|{}",
        summarize(&prepare_legacy_material_batches(
            &lm_mat(Some(0.5)),
            &geom,
            &LegacyMaterialDrawContext {
                translucent_lightmap: Some(img(41)),
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-g-missing|{}",
        err(|| prepare_legacy_material_batches(&lm_mat(Some(0.5)), &geom, &ctx_base(&project)))
    ));
    got.push(format!(
        "batch-h|{}",
        summarize(&prepare_legacy_material_batches(
            &lm_mat(None),
            &geom,
            &LegacyMaterialDrawContext {
                fragment_lighting: Some(frag()),
                translucent_lightmap: Some(img(41)),
                q1_fog_active: true,
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-i-missing|{}",
        err(|| prepare_legacy_material_batches(
            &lm_mat(None),
            &geom,
            &LegacyMaterialDrawContext {
                fragment_lighting: Some(frag()),
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-i|{}",
        summarize(&prepare_legacy_material_batches(
            &lm_mat(None),
            &geom,
            &LegacyMaterialDrawContext {
                fragment_lighting: Some(frag()),
                translucent_lightmap: Some(img(41)),
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-j|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q1(m1.clone()),
            &geom,
            &LegacyMaterialDrawContext {
                fullbright: Some(img(50)),
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-k|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q2(create_q2_material(
                "w",
                vec![img(30)],
                SurfaceLighting::Lightmap {
                    image: img(40),
                    styles: vec![0.0]
                },
                8.0,
                ""
            )),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-k2|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q2(create_q2_material("f", vec![img(30)], unlit(), 64.0, "")),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-tint|{}",
        summarize(&prepare_legacy_material_batches(
            &LegacyMaterial::Q1(m1.clone()),
            &geom,
            &LegacyMaterialDrawContext {
                entity_rgba: Some(Vec4f64 {
                    x: 128.0,
                    y: 64.0,
                    z: 32.0,
                    w: 100.0
                }),
                ..ctx_base(&project)
            }
        ))
    ));
    got.push(format!(
        "batch-sky|{}",
        err(|| prepare_legacy_material_batches(
            &LegacyMaterial::Q1(create_q1_material(
                "sky01",
                img(1),
                unlit(),
                None,
                Vec::new(),
                Vec::new()
            )),
            &geom,
            &ctx_base(&project)
        ))
    ));
    got.push(format!(
        "batch-skyq2|{}",
        err(|| prepare_legacy_material_batches(
            &LegacyMaterial::Q2(create_q2_material("s", vec![img(30)], unlit(), 4.0, "")),
            &geom,
            &ctx_base(&project)
        ))
    ));
    {
        let mut pixels = vec![0u8; 256 * 128 * 4];
        for y in 0..128 {
            for x in 0..256 {
                let o = (y * 256 + x) * 4;
                pixels[o] = x as u8;
                pixels[o + 1] = y as u8;
                pixels[o + 2] = ((x + y) % 256) as u8;
                pixels[o + 3] = 200;
            }
        }
        let sky = split_q1_sky_texture(&RenderImage::Rgba8 {
            levels: vec![ImageLevel {
                width: 256,
                height: 128,
                pixels,
            }],
        });
        got.push(format!(
            "sky-rgba|{}x{}|{}|{}|{}",
            sky.solid.width,
            sky.solid.height,
            sky.solid.pixels[..16]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
            sky.overlay.pixels[..16]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
            sky.solid.pixels[sky.solid.pixels.len() - 4..]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    {
        let mut pixels = vec![0u8; 256 * 128];
        for y in 0..128 {
            for x in 0..256 {
                pixels[y * 256 + x] = ((x + y * 13) % 40) as u8;
            }
        }
        let mut colors = vec![0u8; 40 * 3];
        for i in 0..40 {
            colors[i * 3] = i as u8;
            colors[i * 3 + 1] = (i * 2) as u8;
            colors[i * 3 + 2] = (i * 3) as u8;
        }
        let sky = split_q1_sky_texture(&RenderImage::Indexed8 {
            levels: vec![ImageLevel {
                width: 256,
                height: 128,
                pixels,
            }],
            palette_colors: colors,
        });
        got.push(format!(
            "sky-idx|{}|{}|{}",
            sky.solid.pixels[..16]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
            sky.overlay.pixels[..16]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
            sky.overlay.pixels[sky.overlay.pixels.len() - 4..]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    got.push(format!(
        "sky-small|{}",
        err(|| split_q1_sky_texture(&RenderImage::Rgba8 {
            levels: vec![ImageLevel {
                width: 10,
                height: 10,
                pixels: vec![0u8; 400]
            }],
        }))
    ));
    {
        let mut pixels = vec![0u8; 8 * 4];
        for i in 0..32 {
            pixels[i] = (i % 10) as u8;
        }
        let mut colors = vec![0u8; 10 * 3];
        for i in 0..10 {
            colors[i * 3] = (10 + i) as u8;
            colors[i * 3 + 1] = (20 + i) as u8;
            colors[i * 3 + 2] = (30 + i) as u8;
        }
        let sky = split_q64_sky_texture(&RenderImage::Indexed8 {
            levels: vec![ImageLevel {
                width: 8,
                height: 4,
                pixels,
            }],
            palette_colors: colors,
        });
        got.push(format!(
            "sky-q64|{}x{}|{}|{}",
            sky.solid.width,
            sky.solid.height,
            sky.solid
                .pixels
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
            sky.overlay
                .pixels
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    got.push(format!(
        "sky-q64-rgba|{}",
        err(|| split_q64_sky_texture(&RenderImage::Rgba8 {
            levels: vec![ImageLevel {
                width: 8,
                height: 4,
                pixels: vec![0u8; 128]
            }],
        }))
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
