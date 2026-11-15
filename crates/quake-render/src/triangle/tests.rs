// SPDX-License-Identifier: GPL-2.0-or-later
//! Goldens test for the CPU triangle kernel + lighting.

use crate::lighting::{
    cull_triangle_lights, interpolate_world, shade_q2_fragment, shadow_visibility, BatchLighting,
    CpuLighting, CpuTriangleLighting, DepthImageLevel, Q2Cone, Q2FragmentLight, Q2ShadowAtlas,
    Q2ShadowProjection, Q2WorldPass, Q2WorldPassKind,
};
use crate::q2_lighting::{
    calc_dynamic_light_contribution, point_light_falloff, spot_cone_attenuation,
};
use crate::triangle::{
    blend, byte, clamp, color_word, passes_alpha, run_triangle_rows, sample_bound,
    sample_line_bound, stencil_fragment, texture_color, texture_has_alpha, AlphaTest, BlendFactor,
    BlendState, BoundTexture, ConstantTexture, Framebuffer, ImageInternalFormat,
    LineTextureDerivative, MipMapping, Sample, StencilFunction, StencilOperation,
    TextureEnvironment, TexturePlaneDerivative, TextureStorage, TextureWrap, TriangleSetup,
    UploadedTexture,
};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};

#[path = "tests/kernel_goldens.rs"]
mod kernel_goldens;

fn js_num(value: f64) -> String {
    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if value != 0.0 && (value.abs() < 1e-6 || value.abs() >= 1e21) {
        format!("{value:e}")
    } else {
        format!("{value}")
    }
}

fn vec_str(color: &Vec3f64) -> String {
    format!(
        "({},{},{})",
        js_num(color.x),
        js_num(color.y),
        js_num(color.z)
    )
}

fn sample_str(sample: &Sample) -> String {
    format!(
        "({},{},{},{})",
        js_num(sample.r),
        js_num(sample.g),
        js_num(sample.b),
        js_num(sample.a)
    )
}

fn storage(
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    internal_format: ImageInternalFormat,
) -> TextureStorage {
    TextureStorage::new(width, height, pixels, internal_format)
}

fn uploaded(
    levels: Vec<TextureStorage>,
    wrap: TextureWrap,
    mipmapping: MipMapping,
) -> BoundTexture {
    BoundTexture::Uploaded(UploadedTexture {
        internal_format: ImageInternalFormat::Rgba8,
        wrap,
        minify_linear: true,
        magnify_linear: true,
        mipmapping,
        magnification_limit: 1.0,
        levels,
        border_color: Vec4f64 {
            x: 0.25,
            y: 0.5,
            z: 0.75,
            w: 1.0,
        },
    })
}

fn base_setup() -> TriangleSetup {
    let (a, b, c) = ((0.0, 0.0), (4.0, 0.0), (0.0, 4.0));
    let double_area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let inverse_area = 1.0 / double_area;
    // Barycentric gradients matching the oracle setup exactly.
    let (ax, ay, ca) = (
        (c.1 - a.1) * inverse_area,
        (a.0 - c.0) * inverse_area,
        (c.0 * a.1 - c.1 * a.0) * inverse_area,
    );
    let (bx, by, cb) = (
        (a.1 - b.1) * inverse_area,
        (b.0 - a.0) * inverse_area,
        (a.0 * b.1 - a.1 * b.0) * inverse_area,
    );
    let (cx, cy, ccc) = (
        (b.1 - c.1) * inverse_area,
        (c.0 - b.0) * inverse_area,
        (b.0 * c.1 - b.1 * c.0) * inverse_area,
    );
    TriangleSetup {
        fog_depth_scale: 1.0,
        fog: None,
        texture_effect_luminance_alpha: false,
        lighting: CpuTriangleLighting {
            parameters: BatchLighting::Vertex,
            depth: None,
            positions: [Vec3f64::default(); 3],
            normals: [
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            ],
        },
        min_x: 0.0,
        max_x: 3.0,
        min_y: 0.0,
        max_y: 3.0,
        inverse_area,
        depth_near: 0.0,
        depth_far: 1.0,
        edge_a_x: ax,
        edge_a_y: ay,
        edge_a_c: ca,
        edge_b_x: bx,
        edge_b_y: by,
        edge_b_c: cb,
        edge_c_x: cx,
        edge_c_y: cy,
        edge_c_c: ccc,
        attribute_a_x: ax,
        attribute_a_y: ay,
        attribute_a_c: ca,
        attribute_b_x: bx,
        attribute_b_y: by,
        attribute_b_c: cb,
        attribute_c_x: cx,
        attribute_c_y: cy,
        attribute_c_c: ccc,
        az: 0.0,
        bz: 0.0,
        cz: 0.0,
        polygon_depth_offset: 0.0,
        plane_depth: 0.5,
        aiw: 1.0,
        biw: 0.0,
        ciw: 0.0,
        au: 0.1,
        bu: 0.2,
        cu: 0.3,
        av: 0.3,
        bv: 0.2,
        cv: 0.1,
        au2: 0.0,
        bu2: 0.0,
        cu2: 0.0,
        av2: 0.0,
        bv2: 0.0,
        cv2: 0.0,
        ar: 1.0,
        br: 0.0,
        cr: 0.0,
        ag: 0.0,
        bg: 1.0,
        cg: 0.0,
        ab: 0.0,
        bb: 0.0,
        cb: 1.0,
        aa: 1.0,
        ba: 0.0,
        ca: 0.0,
        edge_a_inclusive: true,
        edge_b_inclusive: true,
        edge_c_inclusive: true,
        white: false,
        depth_write: true,
        stencil_enabled: false,
        color_write: true,
        texture_consumed: true,
        primary_alpha: true,
        secondary_alpha: false,
        constant_depth: true,
        width: 4.0,
        height: 4.0,
        state: BlendState {
            source: BlendFactor::SrcAlpha,
            destination: BlendFactor::OneMinusSrcAlpha,
        },
        alpha_bits: 8,
        blending: crate::triangle::Blending::Opaque,
        depth_test: crate::triangle::DepthTest::LessEqual,
        alpha_test: AlphaTest::None,
        secondary_environment: None,
        texture: BoundTexture::Constant(ConstantTexture {
            internal_format: ImageInternalFormat::Rgba8,
            sample: Sample {
                r: 0.5,
                g: 0.5,
                b: 0.5,
                a: 1.0,
            },
        }),
        secondary_texture: BoundTexture::Incomplete,
        derivative: TexturePlaneDerivative {
            u_anchor: 0.0,
            v_anchor: 0.0,
            u_dx: 0.0,
            v_dx: 0.0,
            q_dx: 0.0,
            u_dy: 0.0,
            v_dy: 0.0,
            q_dy: 0.0,
        },
        secondary_derivative: TexturePlaneDerivative {
            u_anchor: 0.0,
            v_anchor: 0.0,
            u_dx: 0.0,
            v_dx: 0.0,
            q_dx: 0.0,
            u_dy: 0.0,
            v_dy: 0.0,
            q_dy: 0.0,
        },
        stencil_function: StencilFunction::Always,
        stencil_compare_mask: 0,
        stencil_write_mask: 0,
        stencil_maximum: 255,
        stencil_depth_fail: StencilOperation::Keep,
        stencil_depth_pass: StencilOperation::Keep,
    }
}

fn make_frame(width: u32, height: u32) -> Framebuffer {
    Framebuffer {
        width,
        height,
        pixels: vec![0u8; (width * height * 4) as usize],
        color_words: vec![0; (width * height) as usize],
        depth: vec![f64::INFINITY; (width * height) as usize],
        stencil: None,
        origin_x: 0,
        origin_y: 0,
        stride: width as i32,
    }
}

/// Oracle observations from `/tmp/kernel_golden.ts` (Bun; exact doubles).
#[test]
fn kernel_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();

    for v in [-0.5, 0.0, 0.25, 0.5, 1.0, 1.5] {
        got.push((format!("clamp-{v}"), js_num(clamp(v))));
        got.push((format!("byte-{v}"), byte(v).to_string()));
        got.push((
            format!("word-{v}"),
            color_word(v, 0.25, 0.5, 0.75).to_string(),
        ));
    }
    let blends = [
        (BlendFactor::SrcColor, BlendFactor::One),
        (BlendFactor::OneMinusSrcColor, BlendFactor::SrcAlpha),
        (BlendFactor::DstAlpha, BlendFactor::OneMinusDstAlpha),
        (BlendFactor::SrcAlphaSaturate, BlendFactor::Zero),
        (BlendFactor::One, BlendFactor::One),
    ];
    let blend_key = |factor: &BlendFactor| match factor {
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
    for (src, dst) in &blends {
        let key = blend_key(src);
        for (srcv, dstv, sav, dav) in [
            (0.5, 0.25, 0.75, 0.5),
            (1.0, 0.0, 0.3, 0.7),
            (0.0, 1.0, 0.0, 0.0),
        ] {
            let state = BlendState {
                source: *src,
                destination: *dst,
            };
            got.push((
                format!("blend-{key}-{srcv}"),
                blend(srcv, dstv, sav, dav, &state, false).to_string(),
            ));
            got.push((
                format!("blend-alpha-{key}-{srcv}"),
                blend(srcv, dstv, sav, dav, &state, true).to_string(),
            ));
        }
    }
    for test in [
        AlphaTest::None,
        AlphaTest::Gt0,
        AlphaTest::Lt128,
        AlphaTest::Ge128,
    ] {
        let key = match test {
            AlphaTest::None => "none",
            AlphaTest::Gt0 => "gt0",
            AlphaTest::Lt128 => "lt128",
            AlphaTest::Ge128 => "ge128",
        };
        for alpha in [0.0, 0.5, 0.6, 0.49] {
            got.push((
                format!("alpha-{key}-{alpha}"),
                passes_alpha(alpha, test).to_string(),
            ));
        }
    }
    for env in [
        TextureEnvironment::Modulate,
        TextureEnvironment::Add,
        TextureEnvironment::Replace,
    ] {
        let key = match env {
            TextureEnvironment::Modulate => "modulate",
            TextureEnvironment::Add => "add",
            TextureEnvironment::Replace => "replace",
        };
        got.push((
            format!("texcolor-{key}"),
            js_num(texture_color(0.5, 0.9, env)),
        ));
        got.push((
            format!("texcolor-{key}-clamp"),
            js_num(texture_color(0.8, 0.8, env)),
        ));
    }
    for format in [ImageInternalFormat::Rgb8, ImageInternalFormat::Rgba8] {
        let key = match format {
            ImageInternalFormat::Rgb8 => "rgb8",
            ImageInternalFormat::Rgba8 => "rgba8",
        };
        got.push((
            format!("hasalpha-{key}"),
            texture_has_alpha(format).to_string(),
        ));
    }

    let mut pixels4 = vec![0u8; 64];
    for i in 0..16 {
        pixels4[i * 4] = (i * 16) as u8;
        pixels4[i * 4 + 1] = (255 - i * 16) as u8;
        pixels4[i * 4 + 2] = (i * 8) as u8;
        pixels4[i * 4 + 3] = (128 + i) as u8;
    }
    {
        let t = uploaded(
            vec![storage(4, 4, pixels4.clone(), ImageInternalFormat::Rgba8)],
            TextureWrap::Repeat,
            MipMapping::None,
        );
        for (u, v) in [
            (0.1, 0.2),
            (0.5, 0.5),
            (0.99, 0.01),
            (2.3, -0.4),
            (1.0, 1.0),
        ] {
            let mut o = Sample {
                r: -1.0,
                g: -1.0,
                b: -1.0,
                a: -1.0,
            };
            sample_bound(&t, u, v, 0.0, &mut o);
            got.push((format!("nearest-{u}-{v}"), sample_str(&o)));
        }
    }
    {
        let t = uploaded(
            vec![storage(4, 4, pixels4.clone(), ImageInternalFormat::Rgba8)],
            TextureWrap::Clamp,
            MipMapping::None,
        );
        let mut o = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&t, 0.3, 0.7, 0.0, &mut o);
        got.push(("nearest-clamp".to_string(), sample_str(&o)));
        let mut o2 = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&t, 1.5, -0.5, 0.0, &mut o2);
        got.push(("nearest-clamp-edge".to_string(), sample_str(&o2)));
    }
    {
        let c = BoundTexture::Constant(ConstantTexture {
            internal_format: ImageInternalFormat::Rgba8,
            sample: Sample {
                r: 0.11,
                g: 0.22,
                b: 0.33,
                a: 0.44,
            },
        });
        let mut o = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&c, 0.5, 0.5, 0.0, &mut o);
        got.push(("constant".to_string(), sample_str(&o)));
    }
    {
        let t = uploaded(
            vec![storage(4, 4, pixels4.clone(), ImageInternalFormat::Rgba8)],
            TextureWrap::Repeat,
            MipMapping::None,
        );
        let mut o = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_line_bound(
            &t,
            Vec2f64 { x: 0.4, y: 0.6 },
            LineTextureDerivative {
                ds_per_pixel: 0.25,
                dt_per_pixel: 0.5,
            },
            &mut o,
        );
        got.push(("line-bound".to_string(), sample_str(&o)));
    }
    {
        let small = storage(
            2,
            2,
            vec![
                200, 100, 50, 255, 10, 20, 30, 40, 90, 80, 70, 60, 1, 2, 3, 4,
            ],
            ImageInternalFormat::Rgba8,
        );
        let t = uploaded(
            vec![
                storage(4, 4, pixels4.clone(), ImageInternalFormat::Rgba8),
                small.clone(),
            ],
            TextureWrap::Repeat,
            MipMapping::Linear,
        );
        let mut o = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&t, 0.4, 0.4, 4.0, &mut o);
        got.push(("mip-linear".to_string(), sample_str(&o)));
        let mut o2 = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&t, 0.4, 0.4, 0.5, &mut o2);
        got.push(("mip-magnify".to_string(), sample_str(&o2)));
        let t2 = uploaded(
            vec![
                storage(4, 4, pixels4.clone(), ImageInternalFormat::Rgba8),
                small,
            ],
            TextureWrap::Repeat,
            MipMapping::Nearest,
        );
        let mut o3 = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&t2, 0.4, 0.4, 3.0, &mut o3);
        got.push(("mip-nearest".to_string(), sample_str(&o3)));
    }
    {
        let t = uploaded(
            vec![storage(4, 4, pixels4.clone(), ImageInternalFormat::Rgba8)],
            TextureWrap::Clamp,
            MipMapping::None,
        );
        let mut o = Sample {
            r: -1.0,
            g: -1.0,
            b: -1.0,
            a: -1.0,
        };
        sample_bound(&t, 0.0, 0.5, 0.0, &mut o);
        got.push(("clamp-border".to_string(), sample_str(&o)));
    }

    {
        let mut stencil = vec![5u32, 0];
        let r1 = stencil_fragment(
            &mut stencil,
            0,
            true,
            StencilFunction::NonZero,
            0xff,
            0xff,
            255,
            StencilOperation::Keep,
            StencilOperation::Increment,
        );
        got.push(("stencil-1".to_string(), format!("{r1}:{}", stencil[0])));
        let r2 = stencil_fragment(
            &mut stencil,
            0,
            false,
            StencilFunction::NonZero,
            0xff,
            0xff,
            255,
            StencilOperation::Increment,
            StencilOperation::Keep,
        );
        got.push(("stencil-2".to_string(), format!("{r2}:{}", stencil[0])));
        let r3 = stencil_fragment(
            &mut stencil,
            1,
            true,
            StencilFunction::NonZero,
            0xff,
            0xff,
            255,
            StencilOperation::Keep,
            StencilOperation::Increment,
        );
        got.push(("stencil-3".to_string(), format!("{r3}:{}", stencil[1])));
        let r4 = stencil_fragment(
            &mut stencil,
            0,
            true,
            StencilFunction::Always,
            0,
            0x0f,
            255,
            StencilOperation::Keep,
            StencilOperation::Increment,
        );
        got.push(("stencil-4".to_string(), format!("{r4}:{}", stencil[0])));
        let mut st = vec![255u32];
        let value = stencil_fragment(
            &mut st,
            0,
            true,
            StencilFunction::Always,
            0xff,
            0xff,
            255,
            StencilOperation::Keep,
            StencilOperation::Increment,
        );
        got.push(("stencil-saturate".to_string(), format!("{value}:{}", st[0])));
    }

    for (distance, radius) in [(0.0, 100.0), (64.0, 100.0), (100.0, 100.0), (164.0, 100.0)] {
        got.push((
            format!("falloff-{distance}"),
            js_num(point_light_falloff(distance, radius)),
        ));
    }
    for (cos, cx, cy, cz) in [
        (0.5, 1.0, 0.0, 0.0),
        (0.9, 0.0, 1.0, 0.0),
        (1.0, 1.0, 0.0, 0.0),
        (0.0, 0.0, 0.0, 1.0),
    ] {
        got.push((
            format!("cone-{cos}-{cx}"),
            js_num(spot_cone_attenuation(
                Vec3f64 {
                    x: cx,
                    y: cy,
                    z: cz,
                },
                Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                cos,
            )),
        ));
    }
    {
        let light = Q2FragmentLight {
            origin: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 10.0,
            },
            radius: 100.0,
            color: Vec3f64 {
                x: 0.5,
                y: 0.25,
                z: 0.125,
            },
            scale: 1.0,
            cone: None,
            shadow: Q2ShadowProjection::None,
        };
        got.push((
            "dynlight-below".to_string(),
            vec_str(&calc_dynamic_light_contribution(
                &light,
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            )),
        ));
        got.push((
            "dynlight-side".to_string(),
            vec_str(&calc_dynamic_light_contribution(
                &light,
                Vec3f64 {
                    x: 50.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            )),
        ));
        got.push((
            "dynlight-zero".to_string(),
            vec_str(&calc_dynamic_light_contribution(
                &light,
                Vec3f64 {
                    x: 10000.0,
                    y: 0.0,
                    z: 100.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            )),
        ));
        got.push((
            "dynlight-fullbright".to_string(),
            vec_str(&calc_dynamic_light_contribution(
                &Q2FragmentLight {
                    color: Vec3f64 {
                        x: -1.0,
                        y: 0.5,
                        z: 0.5,
                    },
                    ..light.clone()
                },
                Vec3f64 {
                    x: 30.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            )),
        ));
        got.push((
            "dynlight-cone".to_string(),
            vec_str(&calc_dynamic_light_contribution(
                &Q2FragmentLight {
                    cone: Some(Q2Cone {
                        direction: Vec3f64 {
                            x: 0.0,
                            y: 0.0,
                            z: -1.0,
                        },
                        cos_half_angle: 0.5,
                    }),
                    ..light.clone()
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: -20.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            )),
        ));
    }
    {
        let lighting = CpuLighting {
            parameters: BatchLighting::Vertex,
            depth: None,
        };
        got.push((
            "shade-vertex".to_string(),
            sample_str(&shade_q2_fragment(
                &lighting,
                Vec3f64::default(),
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                Vec4f64 {
                    x: 0.5,
                    y: 0.25,
                    z: 0.75,
                    w: 0.5,
                },
                &Sample {
                    r: 0.8,
                    g: 0.9,
                    b: 0.6,
                    a: 0.4,
                },
            )),
        ));
    }
    {
        let light = Q2FragmentLight {
            origin: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 10.0,
            },
            radius: 100.0,
            color: Vec3f64 {
                x: 0.5,
                y: 0.25,
                z: 0.125,
            },
            scale: 1.0,
            cone: None,
            shadow: Q2ShadowProjection::None,
        };
        for kind in [
            Q2WorldPassKind::Lightmap,
            Q2WorldPassKind::Texture,
            Q2WorldPassKind::MaterialLightmap,
        ] {
            let key = match kind {
                Q2WorldPassKind::Lightmap => "lightmap",
                Q2WorldPassKind::Texture => "texture",
                Q2WorldPassKind::MaterialLightmap => "material-lightmap",
            };
            let lighting = CpuLighting {
                parameters: BatchLighting::Q2World {
                    world_positions: vec![],
                    normals: vec![],
                    atlas: None,
                    pass: Q2WorldPass::Simple {
                        kind,
                        lights: vec![light.clone()],
                    },
                },
                depth: None,
            };
            got.push((
                format!("shade-{key}"),
                sample_str(&shade_q2_fragment(
                    &lighting,
                    Vec3f64::default(),
                    Vec3f64 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                    Vec4f64 {
                        x: 0.5,
                        y: 0.5,
                        z: 0.5,
                        w: 1.0,
                    },
                    &Sample {
                        r: 0.8,
                        g: 0.9,
                        b: 0.6,
                        a: 0.4,
                    },
                )),
            ));
        }
        let lighting = CpuLighting {
            parameters: BatchLighting::Q2World {
                world_positions: vec![],
                normals: vec![],
                atlas: None,
                pass: Q2WorldPass::Model {
                    lights: vec![crate::lighting::Q2FragmentLightWithFraction {
                        light: light.clone(),
                        fraction: Vec3f64 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                        },
                    }],
                    shade_scale: None,
                },
            },
            depth: None,
        };
        got.push((
            "shade-model".to_string(),
            sample_str(&shade_q2_fragment(
                &lighting,
                Vec3f64::default(),
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                Vec4f64 {
                    x: 0.5,
                    y: 0.5,
                    z: 0.5,
                    w: 1.0,
                },
                &Sample {
                    r: 0.8,
                    g: 0.9,
                    b: 0.6,
                    a: 0.4,
                },
            )),
        ));
    }
    {
        let a = Vec3f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let b = Vec3f64 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let c = Vec3f64 {
            x: 7.0,
            y: 8.0,
            z: 9.0,
        };
        got.push((
            "interp".to_string(),
            vec_str(&interpolate_world(a, b, c, 0.25, 0.5, 0.25)),
        ));
    }
    {
        let near = Q2FragmentLight {
            origin: Vec3f64::default(),
            radius: 10.0,
            color: Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            scale: 1.0,
            cone: None,
            shadow: Q2ShadowProjection::None,
        };
        let far = Q2FragmentLight {
            origin: Vec3f64 {
                x: 1000.0,
                y: 1000.0,
                z: 1000.0,
            },
            ..near.clone()
        };
        let dead = Q2FragmentLight {
            scale: 0.0,
            ..near.clone()
        };
        let lighting = CpuTriangleLighting {
            parameters: BatchLighting::Q2World {
                world_positions: vec![],
                normals: vec![],
                atlas: None,
                pass: Q2WorldPass::Simple {
                    kind: Q2WorldPassKind::Texture,
                    lights: vec![near, far, dead],
                },
            },
            depth: None,
            positions: [
                Vec3f64::default(),
                Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
                Vec3f64 {
                    x: 0.5,
                    y: 0.5,
                    z: 0.5,
                },
            ],
            normals: [Vec3f64::default(); 3],
        };
        let result = cull_triangle_lights(&lighting);
        let count = match &result.parameters {
            BatchLighting::Q2World {
                pass: Q2WorldPass::Simple { lights, .. },
                ..
            } => lights.len(),
            _ => 0,
        };
        got.push(("cull".to_string(), count.to_string()));
    }
    {
        let depth = DepthImageLevel {
            width: 4,
            height: 4,
            pixels: vec![0.5; 16],
        };
        let identity = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let cone = Q2ShadowProjection::Cone {
            matrix: identity,
            atlas_rect: Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
                w: 1.0,
            },
        };
        let atlas = Q2ShadowAtlas {
            texel_size: 0.25,
            near_plane: 1.0,
        };
        got.push((
            "shadow-cone-lit".to_string(),
            js_num(shadow_visibility(
                Vec3f64::default(),
                Vec3f64::default(),
                10.0,
                &cone,
                &atlas,
                &depth,
                false,
            )),
        ));
        let point = Q2ShadowProjection::Point {
            atlas_rect: Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
                w: 1.0,
            },
        };
        got.push((
            "shadow-cube-lit".to_string(),
            js_num(shadow_visibility(
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 5.0,
                },
                Vec3f64::default(),
                10.0,
                &point,
                &atlas,
                &depth,
                false,
            )),
        ));
        got.push((
            "shadow-none".to_string(),
            js_num(shadow_visibility(
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 5.0,
                },
                Vec3f64::default(),
                10.0,
                &Q2ShadowProjection::None,
                &atlas,
                &depth,
                false,
            )),
        ));
    }
    {
        let mut frame = make_frame(4, 4);
        let mut sampled = Sample::default();
        let did = run_triangle_rows(&base_setup(), &mut frame, &mut sampled);
        got.push(("tri-did".to_string(), did.to_string()));
        got.push((
            "tri-words".to_string(),
            frame
                .color_words
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        got.push((
            "tri-depth".to_string(),
            frame
                .depth
                .iter()
                .map(|v| js_num(*v))
                .collect::<Vec<_>>()
                .join(","),
        ));
        got.push(("tri-sampled".to_string(), sample_str(&sampled)));
    }
    {
        let mut frame = make_frame(4, 4);
        let mut sampled = Sample::default();
        let mut setup = base_setup();
        setup.blending = crate::triangle::Blending::Alpha;
        setup.alpha_test = AlphaTest::Gt0;
        let did = run_triangle_rows(&setup, &mut frame, &mut sampled);
        got.push(("tri-alpha-did".to_string(), did.to_string()));
        got.push((
            "tri-alpha-words".to_string(),
            frame
                .color_words
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
    }
    {
        let mut frame = make_frame(4, 4);
        let mut sampled = Sample::default();
        let mut setup = base_setup();
        setup.texture_consumed = false;
        setup.color_write = false;
        setup.constant_depth = false;
        setup.az = 0.2;
        setup.bz = 0.3;
        setup.cz = 0.4;
        let did = run_triangle_rows(&setup, &mut frame, &mut sampled);
        got.push(("tri-depth-did".to_string(), did.to_string()));
        got.push((
            "tri-depth-depth".to_string(),
            frame
                .depth
                .iter()
                .map(|v| js_num(*v))
                .collect::<Vec<_>>()
                .join(","),
        ));
        got.push((
            "tri-depth-words".to_string(),
            frame
                .color_words
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
    }
    {
        let mut frame = make_frame(4, 4);
        let mut sampled = Sample::default();
        let mut setup = base_setup();
        setup.blending = crate::triangle::Blending::Alpha;
        setup.alpha_test = AlphaTest::Gt0;
        setup.fog = Some(crate::triangle::BatchFog::Exp2 {
            effect: crate::triangle::FogEffect::Color,
            color: Vec4f64 {
                x: 0.1,
                y: 0.2,
                z: 0.3,
                w: 1.0,
            },
            density: 0.5,
        });
        let did = run_triangle_rows(&setup, &mut frame, &mut sampled);
        got.push(("tri-fog-did".to_string(), did.to_string()));
        got.push((
            "tri-fog-words".to_string(),
            frame
                .color_words
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
    }

    let want: Vec<(String, String)> = kernel_goldens::KERNEL_CASES
        .iter()
        .flat_map(|case| {
            case.obs
                .iter()
                .map(|o| (o.key.to_string(), o.value.to_string()))
        })
        .collect();
    assert_eq!(got, want);
}
