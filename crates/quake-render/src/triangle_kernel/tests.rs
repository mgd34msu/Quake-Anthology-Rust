// SPDX-License-Identifier: GPL-2.0-or-later
//! Kernel slice-A oracle tests: Bun output against the real
//! `triangle-kernel.ts` exports.

use crate::cpu_lines::LineTextureDerivative;
use crate::submissions::AlphaTest;
use crate::submissions::BlendFactor;
use crate::triangle_kernel::{
    blend, byte, clamp, color_word, passes_alpha, sample_bound, sample_line_bound,
    stencil_fragment, texture_color, texture_has_alpha, BoundTexture, ImageInternalFormat,
    Mipmapping, StencilFunction, StencilOperation, TextureEnvironment, TextureStorage,
    UploadedTexture,
};
use quake_contracts::math::{Vec2, Vec4};

#[test]
fn color_helpers() {
    assert_eq!(clamp(-0.5), 0.0);
    assert_eq!(clamp(0.25), 0.25);
    assert_eq!(clamp(2.0), 1.0);
    assert_eq!(byte(0.5), 128);
    assert_eq!(byte(0.0), 0);
    assert_eq!(byte(1.0), 255);
    assert_eq!(byte(0.25), 64);
    assert_eq!(color_word(1.0, 0.5, 0.0, 1.0), -16744193);
    assert_eq!(color_word(0.0, 0.0, 0.0, 0.0), 0);
}

#[test]
fn blend_and_alpha_test() {
    assert_eq!(
        blend(
            100.0,
            50.0,
            0.5,
            1.0,
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            true,
        ),
        255
    );
    assert_eq!(
        blend(
            1.0,
            1.0,
            0.25,
            0.75,
            BlendFactor::SrcAlphaSaturate,
            BlendFactor::OneMinusSrcAlpha,
            false,
        ),
        255
    );
    assert!(passes_alpha(0.5, AlphaTest::Ge128));
    assert!(!passes_alpha(0.5, AlphaTest::Lt128));
    assert!(!passes_alpha(0.0, AlphaTest::Gt0));
    assert!(passes_alpha(0.75, AlphaTest::None));
}

#[test]
fn texture_color_modes() {
    assert_eq!(
        texture_color(0.5, 0.25, TextureEnvironment::Modulate),
        0.125
    );
    assert_eq!(texture_color(0.5, 0.25, TextureEnvironment::Add), 0.75);
    assert_eq!(texture_color(0.5, 0.25, TextureEnvironment::Replace), 0.25);
    assert!(texture_has_alpha(ImageInternalFormat::Rgba8));
    assert!(!texture_has_alpha(ImageInternalFormat::Rgb8));
}

fn storage() -> TextureStorage {
    TextureStorage {
        width: 2,
        height: 1,
        pixels: vec![255, 0, 0, 128, 0, 0, 255, 64],
        internal_format: ImageInternalFormat::Rgba8,
        has_alpha: true,
        component_maximum: 255.0,
    }
}

#[test]
fn sample_bound_oracle() {
    let texture = UploadedTexture {
        internal_format: ImageInternalFormat::Rgba8,
        wrap_repeat: true,
        minify_linear: true,
        magnify_linear: true,
        mipmapping: Mipmapping::None,
        magnification_limit: 1.0,
        levels: vec![storage()],
        border_color: Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    };
    let bound = BoundTexture::Uploaded(texture);
    let mut out = crate::triangle_kernel::Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    sample_bound(&bound, 0.25, 0.5, 0.0, &mut out).expect("sample");
    assert_eq!(
        out,
        crate::triangle_kernel::Sample {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 0.5019607843137255,
        }
    );
    sample_bound(&bound, 0.0, 0.5, 0.0, &mut out).expect("sample edge");
    assert_eq!(
        out,
        crate::triangle_kernel::Sample {
            r: 0.5,
            g: 0.0,
            b: 0.5,
            a: 0.3764705882352941,
        }
    );
}

#[test]
fn sample_clamp_and_const_and_line() {
    let texture = UploadedTexture {
        internal_format: ImageInternalFormat::Rgba8,
        wrap_repeat: false,
        minify_linear: true,
        magnify_linear: false,
        mipmapping: Mipmapping::None,
        magnification_limit: 1.0,
        levels: vec![storage()],
        border_color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
    };
    let bound = BoundTexture::Uploaded(texture);
    let mut out = crate::triangle_kernel::Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    sample_bound(&bound, 0.25, 0.5, 0.0, &mut out).expect("clamp sample");
    assert_eq!(out.r, 1.0);
    assert_eq!(out.a, 0.5019607843137255);

    let mut out = crate::triangle_kernel::Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    sample_bound(
        &BoundTexture::Constant(crate::triangle_kernel::ConstantTexture {
            internal_format: ImageInternalFormat::Rgba8,
            sample: crate::triangle_kernel::Sample {
                r: 0.5,
                g: 0.25,
                b: 0.125,
                a: 1.0,
            },
        }),
        9.0,
        9.0,
        9.0,
        &mut out,
    )
    .expect("const sample");
    assert_eq!(out.r, 0.5);
    assert_eq!(out.g, 0.25);

    let mut out = crate::triangle_kernel::Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    sample_line_bound(
        &BoundTexture::Uploaded(UploadedTexture {
            internal_format: ImageInternalFormat::Rgba8,
            wrap_repeat: true,
            minify_linear: true,
            magnify_linear: true,
            mipmapping: Mipmapping::None,
            magnification_limit: 1.0,
            levels: vec![storage()],
            border_color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            },
        }),
        Vec2 { x: 0.25, y: 0.5 },
        &LineTextureDerivative {
            ds_per_pixel: 0.0,
            dt_per_pixel: 0.0,
        },
        &mut out,
    )
    .expect("line sample");
    assert_eq!(out.r, 1.0);
    assert_eq!(out.a, 0.5019607843137255);
}

#[test]
fn stencil_compound_update() {
    let mut stencil: Option<Vec<u32>> = Some(vec![3]);
    assert_eq!(
        stencil_fragment(
            &mut stencil,
            0,
            true,
            StencilFunction::Always,
            0xFF,
            0xFF,
            10,
            StencilOperation::Keep,
            StencilOperation::Increment,
        ),
        Ok(true)
    );
    assert_eq!(stencil, Some(vec![4]));
    assert_eq!(
        stencil_fragment(
            &mut stencil,
            0,
            false,
            StencilFunction::Nonzero,
            0xFF,
            0x0F,
            10,
            StencilOperation::Decrement,
            StencilOperation::Keep,
        ),
        Ok(false)
    );
    assert_eq!(stencil, Some(vec![3]));
}

fn row_setup(fog: Option<crate::submissions::BatchFog>) -> crate::triangle_kernel::TriangleSetup {
    crate::triangle_kernel::TriangleSetup {
        fog_depth_scale: 1.0,
        fog,
        luminance_alpha: false,
        lighting: crate::cpu_lighting::CpuTriangleLighting {
            parameters: crate::submissions::BatchLighting::Vertex,
            depth: None,
            positions: [
                quake_contracts::math::Vec3::default(),
                quake_contracts::math::Vec3::default(),
                quake_contracts::math::Vec3::default(),
            ],
            normals: [quake_contracts::math::Vec3::default(); 3],
        },
        min_x: 0,
        max_x: 2,
        min_y: 0,
        max_y: 2,
        inverse_area: 1.0,
        depth_near: 0.0,
        depth_far: 1.0,
        edge_ax: -0.5,
        edge_ay: -0.5,
        edge_ac: 1.0,
        edge_bx: 0.5,
        edge_by: 0.0,
        edge_bc: 0.0,
        edge_cx: 0.0,
        edge_cy: 0.5,
        edge_cc: 0.0,
        attribute_ax: -0.5,
        attribute_ay: -0.5,
        attribute_ac: 1.0,
        attribute_bx: 0.5,
        attribute_by: 0.0,
        attribute_bc: 0.0,
        attribute_cx: 0.0,
        attribute_cy: 0.5,
        attribute_cc: 0.0,
        az: 0.0,
        bz: 0.0,
        cz: 0.0,
        polygon_depth_offset: 0.0,
        plane_depth: 0.75,
        aiw: 1.0,
        biw: 1.0,
        ciw: 1.0,
        au: 1.0,
        bu: 0.0,
        cu: 0.0,
        av: 0.0,
        bv: 0.0,
        cv: 0.0,
        au2: 0.0,
        bu2: 0.0,
        cu2: 0.0,
        av2: 0.0,
        bv2: 0.0,
        cv2: 0.0,
        ar: 1.0,
        br: 1.0,
        cr: 1.0,
        ag: 1.0,
        bg: 1.0,
        cg: 1.0,
        ab: 1.0,
        bb: 1.0,
        cb: 1.0,
        aa: 1.0,
        ba: 1.0,
        ca: 1.0,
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
        width: 3,
        height: 3,
        blend_source: crate::submissions::BlendFactor::SrcAlpha,
        blend_destination: crate::submissions::BlendFactor::OneMinusSrcAlpha,
        alpha_bits: 8,
        blending: crate::triangle_kernel::Blending::Opaque,
        depth_test: crate::submissions::DepthTest::LessEqual,
        alpha_test: crate::submissions::AlphaTest::None,
        secondary_environment: None,
        texture: crate::triangle_kernel::BoundTexture::Constant(
            crate::triangle_kernel::ConstantTexture {
                internal_format: crate::triangle_kernel::ImageInternalFormat::Rgba8,
                sample: crate::triangle_kernel::Sample {
                    r: 0.5,
                    g: 0.25,
                    b: 0.125,
                    a: 1.0,
                },
            },
        ),
        secondary_texture: crate::triangle_kernel::BoundTexture::Incomplete,
        derivative: crate::triangle_kernel::TexturePlaneDerivative {
            u_anchor: 0.0,
            v_anchor: 0.0,
            u_dx: 0.0,
            v_dx: 0.0,
            q_dx: 0.0,
            u_dy: 0.0,
            v_dy: 0.0,
            q_dy: 0.0,
        },
        secondary_derivative: crate::triangle_kernel::TexturePlaneDerivative {
            u_anchor: 0.0,
            v_anchor: 0.0,
            u_dx: 0.0,
            v_dx: 0.0,
            q_dx: 0.0,
            u_dy: 0.0,
            v_dy: 0.0,
            q_dy: 0.0,
        },
        stencil_function: crate::triangle_kernel::StencilFunction::Always,
        stencil_compare_mask: 0,
        stencil_write_mask: 0,
        stencil_maximum: 0,
        stencil_depth_fail: crate::triangle_kernel::StencilOperation::Keep,
        stencil_depth_pass: crate::triangle_kernel::StencilOperation::Keep,
    }
}

fn row_frame() -> crate::triangle_kernel::Framebuffer {
    let mut frame = crate::triangle_kernel::Framebuffer::new(3, 3, 1.0);
    frame
}

#[test]
fn opaque_rows_match_oracle() {
    let mut setup = row_setup(None);
    let mut frame = row_frame();
    let mut sampled = crate::triangle_kernel::Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    let did =
        crate::triangle_kernel::run_triangle_rows(&mut setup, &mut frame, &mut sampled, None, None)
            .expect("rows");
    assert!(did);
    assert_eq!(
        frame.color_words,
        vec![-14663552, -14663552, 0, -14663552, 0, 0, 0, 0, 0]
    );
    let hits: Vec<bool> = frame.depth.iter().map(|d| *d == 0.75).collect();
    assert_eq!(
        hits,
        vec![true, true, false, true, false, false, false, false, false]
    );
    assert_eq!(sampled.r, 0.5);
    assert_eq!(sampled.g, 0.25);
}

#[test]
fn general_rows_with_exp2_fog_match_oracle() {
    let fog = crate::submissions::BatchFog::Exp2 {
        effect: Some(crate::submissions::FogEffect::Color),
        color: quake_contracts::math::Vec3 {
            x: 0.25,
            y: 0.5,
            z: 0.75,
        },
        density: 1.0,
    };
    let mut setup = row_setup(Some(fog));
    let mut frame = row_frame();
    let mut sampled = crate::triangle_kernel::Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    let did =
        crate::triangle_kernel::run_triangle_rows(&mut setup, &mut frame, &mut sampled, None, None)
            .expect("fog rows");
    assert!(did);
    assert_eq!(
        frame.color_words,
        vec![-14663553, -14663553, 0, -14663553, 0, 0, 0, 0, 0]
    );
}
