// SPDX-License-Identifier: GPL-2.0-or-later
//! Row-parallel triangle setup codec.
//! Port of `encodeRowSetup` / `decodeRowSetup` from
//! `src/render/cpu/row-parallel.ts`. Setups are encoded into a shared flat
//! f64 buffer; texture/lighting/depth parameters register once per worker
//! by id.

use crate::resources::DepthImageLevel;
use crate::submissions::{AlphaTest, BatchFog, BatchLighting, BlendFactor, DepthTest, FogEffect};
use crate::triangle_kernel::{
    Blending, BoundTexture, StencilFunction, StencilOperation, TextureEnvironment, TriangleSetup,
};
use quake_contracts::math::Vec3;

/// `ROW_SETUP_STRIDE`.
pub const ROW_SETUP_STRIDE: usize = 129;

/// `RowSharedFramebuffer` in `render/cpu/row-parallel.ts`.
///
/// Shared framebuffer layout used to create the row-parallel pool.
/// `color` holds RGBA bytes, `depth` holds f32 depths, and `stencil`
/// is `None` when stencil is disabled.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSharedFramebuffer {
    pub width: usize,
    pub height: usize,
    pub color: Vec<u8>,
    pub depth: Vec<f32>,
    pub stencil: Option<Vec<u32>>,
}

/// `RowTextureRegistration` in `render/cpu/row-parallel.ts`.
///
/// Registration of one bound texture by numeric id. Texture
/// registrations cover a single job in TS; Rust holds the kernel
/// `BoundTexture` directly instead of the wire-serialized form.
#[derive(Clone, Debug, PartialEq)]
pub struct RowTextureRegistration {
    pub id: usize,
    pub texture: BoundTexture,
}

/// `RowLightingRegistration` in `render/cpu/row-parallel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RowLightingRegistration {
    pub id: usize,
    pub parameters: BatchLighting,
}

/// `RowLevelRegistration` in `render/cpu/row-parallel.ts`.
///
/// One mip level's storage held by workers across jobs.
#[derive(Clone, Debug, PartialEq)]
pub struct RowLevelRegistration {
    pub id: usize,
    pub level: crate::triangle_kernel::TextureStorage,
}

/// `RowLightingBase` in `render/cpu/row-parallel.ts`.
///
/// Per-vertex arrays shared by many triangles of one batch, sent once per job.
#[derive(Clone, Debug, PartialEq)]
pub struct RowLightingBase {
    pub id: usize,
    pub world_positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
}

/// `RowDepthRegistration` in `render/cpu/row-parallel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RowDepthRegistration {
    pub id: usize,
    pub depth: DepthImageLevel,
}

/// `RowJobMessage` in `render/cpu/row-parallel.ts`.
///
/// Job protocol message sent to every worker. `job_buffer` is the
/// flat f64 buffer holding `count * ROW_SETUP_STRIDE` encoded setups,
/// or `None` when it is unchanged from the previous job.
#[derive(Clone, Debug, PartialEq)]
pub struct RowJobMessage {
    pub count: usize,
    pub band_rows: usize,
    pub job_buffer: Option<Vec<f64>>,
    pub textures: Vec<RowTextureRegistration>,
    pub levels: Vec<RowLevelRegistration>,
    pub evict_levels: Vec<usize>,
    pub lighting_bases: Vec<RowLightingBase>,
    pub lightings: Vec<RowLightingRegistration>,
    pub depths: Vec<RowDepthRegistration>,
}

const BLEND_FACTORS: [BlendFactor; 11] = [
    BlendFactor::Zero,
    BlendFactor::One,
    BlendFactor::SrcColor,
    BlendFactor::OneMinusSrcColor,
    BlendFactor::DstColor,
    BlendFactor::OneMinusDstColor,
    BlendFactor::SrcAlpha,
    BlendFactor::OneMinusSrcAlpha,
    BlendFactor::DstAlpha,
    BlendFactor::OneMinusDstAlpha,
    BlendFactor::SrcAlphaSaturate,
];

const BLENDINGS: [Blending; 6] = [
    Blending::Opaque,
    Blending::Alpha,
    Blending::Add,
    Blending::Multiply,
    Blending::DstColorInverseDstAlpha,
    Blending::General,
];

const DEPTH_TESTS: [DepthTest; 3] = [DepthTest::LessEqual, DepthTest::Equal, DepthTest::Always];

const ALPHA_TESTS: [AlphaTest; 4] = [
    AlphaTest::None,
    AlphaTest::Gt0,
    AlphaTest::Lt128,
    AlphaTest::Ge128,
];

const STENCIL_OPS: [StencilOperation; 3] = [
    StencilOperation::Keep,
    StencilOperation::Increment,
    StencilOperation::Decrement,
];

const ENVIRONMENTS: [TextureEnvironment; 3] = [
    TextureEnvironment::Modulate,
    TextureEnvironment::Add,
    TextureEnvironment::Replace,
];

const FOG_EFFECTS: [FogEffect; 6] = [
    FogEffect::Color,
    FogEffect::None,
    FogEffect::Rgb,
    FogEffect::Alpha,
    FogEffect::Rgba,
    FogEffect::Overlay,
];

fn code<T: PartialEq>(values: &[T], value: &T) -> f64 {
    values
        .iter()
        .position(|entry| entry == value)
        .unwrap_or_else(|| panic!("Unknown row-parallel enum value")) as f64
}

fn uncode<T: Clone>(values: &[T], value: f64) -> T {
    values[value as usize].clone()
}

/// `RowRegistries` encode side: id lookups for texture, lighting, depth.
pub struct RowRegistries<'a> {
    pub texture_id: &'a (dyn Fn(&BoundTexture) -> f64 + 'a),
    pub lighting_id: &'a (dyn Fn(&BatchLighting) -> f64 + 'a),
    pub depth_id: &'a (dyn Fn(&Option<crate::resources::DepthImageLevel>) -> f64 + 'a),
}

/// `RowDecodeRegistries`: reverse lookups.
pub struct RowDecodeRegistries<'a> {
    pub texture: &'a (dyn Fn(f64) -> BoundTexture + 'a),
    pub lighting: &'a (dyn Fn(f64) -> BatchLighting + 'a),
    pub depth: &'a (dyn Fn(f64) -> Option<crate::resources::DepthImageLevel> + 'a),
}

/// `encodeRowSetup`.
pub fn encode_row_setup(
    data: &mut [f64],
    offset: usize,
    setup: &TriangleSetup,
    registries: &RowRegistries,
) {
    let d = data;
    d[offset] = setup.min_x as f64;
    d[offset + 1] = setup.max_x as f64;
    d[offset + 2] = setup.min_y as f64;
    d[offset + 3] = setup.max_y as f64;
    d[offset + 4] = setup.inverse_area;
    d[offset + 5] = setup.depth_near;
    d[offset + 6] = setup.depth_far;
    d[offset + 7] = setup.edge_ax;
    d[offset + 8] = setup.edge_ay;
    d[offset + 9] = setup.edge_ac;
    d[offset + 10] = setup.edge_bx;
    d[offset + 11] = setup.edge_by;
    d[offset + 12] = setup.edge_bc;
    d[offset + 13] = setup.edge_cx;
    d[offset + 14] = setup.edge_cy;
    d[offset + 15] = setup.edge_cc;
    d[offset + 16] = setup.attribute_ax;
    d[offset + 17] = setup.attribute_ay;
    d[offset + 18] = setup.attribute_ac;
    d[offset + 19] = setup.attribute_bx;
    d[offset + 20] = setup.attribute_by;
    d[offset + 21] = setup.attribute_bc;
    d[offset + 22] = setup.attribute_cx;
    d[offset + 23] = setup.attribute_cy;
    d[offset + 24] = setup.attribute_cc;
    d[offset + 25] = setup.az;
    d[offset + 26] = setup.bz;
    d[offset + 27] = setup.cz;
    d[offset + 28] = setup.polygon_depth_offset;
    d[offset + 29] = setup.plane_depth;
    d[offset + 30] = setup.aiw;
    d[offset + 31] = setup.biw;
    d[offset + 32] = setup.ciw;
    d[offset + 33] = setup.au;
    d[offset + 34] = setup.bu;
    d[offset + 35] = setup.cu;
    d[offset + 36] = setup.av;
    d[offset + 37] = setup.bv;
    d[offset + 38] = setup.cv;
    d[offset + 39] = setup.au2;
    d[offset + 40] = setup.bu2;
    d[offset + 41] = setup.cu2;
    d[offset + 42] = setup.av2;
    d[offset + 43] = setup.bv2;
    d[offset + 44] = setup.cv2;
    d[offset + 45] = setup.ar;
    d[offset + 46] = setup.br;
    d[offset + 47] = setup.cr;
    d[offset + 48] = setup.ag;
    d[offset + 49] = setup.bg;
    d[offset + 50] = setup.cg;
    d[offset + 51] = setup.ab;
    d[offset + 52] = setup.bb;
    d[offset + 53] = setup.cb;
    d[offset + 54] = setup.aa;
    d[offset + 55] = setup.ba;
    d[offset + 56] = setup.ca;
    d[offset + 57] = setup.edge_a_inclusive as u8 as f64;
    d[offset + 58] = setup.edge_b_inclusive as u8 as f64;
    d[offset + 59] = setup.edge_c_inclusive as u8 as f64;
    d[offset + 60] = setup.white as u8 as f64;
    d[offset + 61] = setup.depth_write as u8 as f64;
    d[offset + 62] = setup.stencil_enabled as u8 as f64;
    d[offset + 63] = setup.color_write as u8 as f64;
    d[offset + 64] = setup.texture_consumed as u8 as f64;
    d[offset + 65] = setup.primary_alpha as u8 as f64;
    d[offset + 66] = setup.secondary_alpha as u8 as f64;
    d[offset + 67] = setup.constant_depth as u8 as f64;
    d[offset + 68] = setup.width as f64;
    d[offset + 69] = setup.height as f64;
    d[offset + 70] = setup.alpha_bits as f64;
    d[offset + 71] = code(&BLENDINGS, &setup.blending);
    d[offset + 72] = code(&DEPTH_TESTS, &setup.depth_test);
    d[offset + 73] = code(&ALPHA_TESTS, &setup.alpha_test);
    d[offset + 74] = setup
        .secondary_environment
        .map_or(-1.0, |env| code(&ENVIRONMENTS, &env));
    d[offset + 75] = code(&BLEND_FACTORS, &setup.blend_source);
    d[offset + 76] = code(&BLEND_FACTORS, &setup.blend_destination);
    d[offset + 77] = (setup.stencil_function == StencilFunction::Nonzero) as u8 as f64;
    d[offset + 78] = setup.stencil_compare_mask as f64;
    d[offset + 79] = setup.stencil_write_mask as f64;
    d[offset + 80] = setup.stencil_maximum as f64;
    d[offset + 81] = code(&STENCIL_OPS, &setup.stencil_depth_fail);
    d[offset + 82] = code(&STENCIL_OPS, &setup.stencil_depth_pass);
    d[offset + 83] = (registries.texture_id)(&setup.texture);
    d[offset + 84] = (registries.texture_id)(&setup.secondary_texture);
    d[offset + 85] = (registries.lighting_id)(&setup.lighting.parameters);
    d[offset + 86] = (registries.depth_id)(&setup.lighting.depth);
    let derivative = &setup.derivative;
    let secondary = &setup.secondary_derivative;
    d[offset + 87] = derivative.u_anchor;
    d[offset + 88] = derivative.v_anchor;
    d[offset + 89] = derivative.u_dx;
    d[offset + 90] = derivative.v_dx;
    d[offset + 91] = derivative.q_dx;
    d[offset + 92] = derivative.u_dy;
    d[offset + 93] = derivative.v_dy;
    d[offset + 94] = derivative.q_dy;
    d[offset + 95] = secondary.u_anchor;
    d[offset + 96] = secondary.v_anchor;
    d[offset + 97] = secondary.u_dx;
    d[offset + 98] = secondary.v_dx;
    d[offset + 99] = secondary.q_dx;
    d[offset + 100] = secondary.u_dy;
    d[offset + 101] = secondary.v_dy;
    d[offset + 102] = secondary.q_dy;
    let fog = &setup.fog;
    d[offset + 103] = match fog {
        None => 0.0,
        Some(BatchFog::Exp2 { .. }) => 1.0,
        Some(BatchFog::Constant { .. }) => 2.0,
    };
    d[offset + 104] = match fog {
        Some(BatchFog::Exp2 { effect, .. }) => {
            code(&FOG_EFFECTS, &effect.unwrap_or(FogEffect::Color))
        }
        _ => 0.0,
    };
    d[offset + 105] = fog.as_ref().map_or(0.0, |fog| match fog {
        BatchFog::Exp2 { color, .. } | BatchFog::Constant { color, .. } => color.x as f64,
    });
    d[offset + 106] = fog.as_ref().map_or(0.0, |fog| match fog {
        BatchFog::Exp2 { color, .. } | BatchFog::Constant { color, .. } => color.y as f64,
    });
    d[offset + 107] = fog.as_ref().map_or(0.0, |fog| match fog {
        BatchFog::Exp2 { color, .. } | BatchFog::Constant { color, .. } => color.z as f64,
    });
    d[offset + 108] = match fog {
        None => 0.0,
        Some(BatchFog::Exp2 { density, .. }) => *density,
        Some(BatchFog::Constant { amount, .. }) => *amount,
    };
    d[offset + 109] = setup.fog_depth_scale;
    d[offset + 110] = setup.luminance_alpha as u8 as f64;
    let positions = &setup.lighting.positions;
    let normals = &setup.lighting.normals;
    for i in 0..3 {
        d[offset + 111 + i * 3] = positions[i].x as f64;
        d[offset + 112 + i * 3] = positions[i].y as f64;
        d[offset + 113 + i * 3] = positions[i].z as f64;
        d[offset + 120 + i * 3] = normals[i].x as f64;
        d[offset + 121 + i * 3] = normals[i].y as f64;
        d[offset + 122 + i * 3] = normals[i].z as f64;
    }
}

fn vec3(data: &[f64], offset: usize) -> Vec3 {
    Vec3 {
        x: data[offset] as f32,
        y: data[offset + 1] as f32,
        z: data[offset + 2] as f32,
    }
}

/// `decodeRowSetup`.
pub fn decode_row_setup(
    data: &[f64],
    offset: usize,
    registries: &RowDecodeRegistries,
) -> TriangleSetup {
    let n = |index: usize| data[offset + index];
    let b = |index: usize| n(index) != 0.0;
    let positions = [
        vec3(data, offset + 111),
        vec3(data, offset + 114),
        vec3(data, offset + 117),
    ];
    let normals = [
        vec3(data, offset + 120),
        vec3(data, offset + 123),
        vec3(data, offset + 126),
    ];
    let fog = match n(103) as i64 {
        1 => Some(BatchFog::Exp2 {
            effect: Some(uncode(&FOG_EFFECTS, n(104))),
            color: vec3(data, offset + 105),
            density: n(108),
        }),
        2 => Some(BatchFog::Constant {
            color: vec3(data, offset + 105),
            amount: n(108),
        }),
        _ => None,
    };
    TriangleSetup {
        fog,
        fog_depth_scale: n(109),
        luminance_alpha: b(110),
        lighting: crate::cpu_lighting::CpuTriangleLighting {
            parameters: (registries.lighting)(n(85)),
            depth: (registries.depth)(n(86)),
            positions,
            normals,
        },
        min_x: n(0) as i64,
        max_x: n(1) as i64,
        min_y: n(2) as i64,
        max_y: n(3) as i64,
        inverse_area: n(4),
        depth_near: n(5),
        depth_far: n(6),
        edge_ax: n(7),
        edge_ay: n(8),
        edge_ac: n(9),
        edge_bx: n(10),
        edge_by: n(11),
        edge_bc: n(12),
        edge_cx: n(13),
        edge_cy: n(14),
        edge_cc: n(15),
        attribute_ax: n(16),
        attribute_ay: n(17),
        attribute_ac: n(18),
        attribute_bx: n(19),
        attribute_by: n(20),
        attribute_bc: n(21),
        attribute_cx: n(22),
        attribute_cy: n(23),
        attribute_cc: n(24),
        az: n(25),
        bz: n(26),
        cz: n(27),
        polygon_depth_offset: n(28),
        plane_depth: n(29),
        aiw: n(30),
        biw: n(31),
        ciw: n(32),
        au: n(33),
        bu: n(34),
        cu: n(35),
        av: n(36),
        bv: n(37),
        cv: n(38),
        au2: n(39),
        bu2: n(40),
        cu2: n(41),
        av2: n(42),
        bv2: n(43),
        cv2: n(44),
        ar: n(45),
        br: n(46),
        cr: n(47),
        ag: n(48),
        bg: n(49),
        cg: n(50),
        ab: n(51),
        bb: n(52),
        cb: n(53),
        aa: n(54),
        ba: n(55),
        ca: n(56),
        edge_a_inclusive: b(57),
        edge_b_inclusive: b(58),
        edge_c_inclusive: b(59),
        white: b(60),
        depth_write: b(61),
        stencil_enabled: b(62),
        color_write: b(63),
        texture_consumed: b(64),
        primary_alpha: b(65),
        secondary_alpha: b(66),
        constant_depth: b(67),
        width: n(68) as i64,
        height: n(69) as i64,
        alpha_bits: n(70) as u32,
        blending: uncode(&BLENDINGS, n(71)),
        depth_test: uncode(&DEPTH_TESTS, n(72)),
        alpha_test: uncode(&ALPHA_TESTS, n(73)),
        secondary_environment: if n(74) < 0.0 {
            None
        } else {
            Some(uncode(&ENVIRONMENTS, n(74)))
        },
        blend_source: uncode(&BLEND_FACTORS, n(75)),
        blend_destination: uncode(&BLEND_FACTORS, n(76)),
        stencil_function: if n(77) == 0.0 {
            StencilFunction::Always
        } else {
            StencilFunction::Nonzero
        },
        stencil_compare_mask: n(78) as u32,
        stencil_write_mask: n(79) as u32,
        stencil_maximum: n(80) as u32,
        stencil_depth_fail: uncode(&STENCIL_OPS, n(81)),
        stencil_depth_pass: uncode(&STENCIL_OPS, n(82)),
        texture: (registries.texture)(n(83)),
        secondary_texture: (registries.texture)(n(84)),
        derivative: crate::triangle_kernel::TexturePlaneDerivative {
            u_anchor: n(87),
            v_anchor: n(88),
            u_dx: n(89),
            v_dx: n(90),
            q_dx: n(91),
            u_dy: n(92),
            v_dy: n(93),
            q_dy: n(94),
        },
        secondary_derivative: crate::triangle_kernel::TexturePlaneDerivative {
            u_anchor: n(95),
            v_anchor: n(96),
            u_dx: n(97),
            v_dx: n(98),
            q_dx: n(99),
            u_dy: n(100),
            v_dy: n(101),
            q_dy: n(102),
        },
    }
}

/// Zero-copy, shared-slice row-parallel rasterization over `&[TriangleSetup]`
/// writing disjoint horizontal framebuffer bands across scoped worker threads
/// without 129-`f64` marshaling or per-worker `TriangleSetup` cloning.
pub fn run_triangles_shared(
    setups: &[TriangleSetup],
    framebuffer: &mut crate::triangle_kernel::Framebuffer,
    sampled: &mut crate::triangle_kernel::Sample,
) -> Result<bool, String> {
    crate::triangle_kernel::run_triangle_batch_parallel(setups, framebuffer, sampled)
}
