// SPDX-License-Identifier: GPL-2.0-or-later
//! Software rasterizer slice A: construction, views, clear, opacity
//! compositing, output gamma, retained state. Slice B: batch snapshot,
//! indexed vertices, per-batch setup constants and prepare validation.
//! Slice C: clipping/projection/triangle assembly (`drawTriangle`/
//! `triangle`, `drawBatch`, polygon outline, line rasterization).
//! Port of `src/render/cpu/rasterizer.ts` (SoftwareRenderer core).
//!
//! Row-parallel worker dispatches (`render/cpu/row-worker.ts` band
//! loop) run as a serial band loop over the same triangle setups:
//! disjoint bands cover the same pixels with the same per-pixel order,
//! so banded and serial output are identical. The `SharedArrayBuffer`
//! worker pool itself has no in-crate host and stays staged.
//! `Rgb` bytes are kept in sync with the aliased i32 words (TS shares
//! one buffer).

use crate::cpu_images::CpuImages;
use crate::cpu_lighting::cull_triangle_lights;
use crate::cpu_lighting::{world_attributes, CpuLighting};
use crate::cpu_lines::CpuVertex;
use crate::execution::RendererDrawBuffer;
use crate::resources::RendererResourceOwner;
use crate::submissions::{
    BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendEnvironment, BlendFactor,
    CullMode, DrawBatch, Rect, RenderOperation, RenderState, RenderVertex, TextureBinding,
};
use crate::triangle_kernel::{
    clamp, color_word, run_triangle_batch_parallel, run_triangle_rows, texture_has_alpha, Blending,
    BoundTexture, Framebuffer, Sample, TexturePlaneDerivative, TriangleSetup,
};
use quake_contracts::math::{Mat4, Vec2, Vec3, Vec4};
use std::rc::Rc;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `CPU_OPAQUE_STATE` in `render/cpu/rasterizer.ts`.
pub const CPU_OPAQUE_STATE: RenderState = RenderState {
    blend_source: crate::submissions::BlendFactor::One,
    blend_destination: crate::submissions::BlendFactor::Zero,
    depth_test: crate::submissions::DepthTest::LessEqual,
    depth_write: true,
    alpha_test: crate::submissions::AlphaTest::None,
    cull: crate::submissions::CullMode::None,
    depth_range: [0.0, 1.0],
    polygon_offset: None,
};

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value == value.trunc() && value.abs() <= MAX_SAFE_INTEGER
}

fn finite_vector(value: Vec4) -> bool {
    value.x.is_finite() && value.y.is_finite() && value.z.is_finite() && value.w.is_finite()
}

/// `CPU_OFFSET_DEPTH_BITS` in `render/cpu/rasterizer.ts` (24-bit depth).
const CPU_OFFSET_DEPTH_BITS: u32 = 24;

/// `ScreenVertex` in `render/cpu/rasterizer.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenVertex {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub inverse_w: f64,
    pub fog_depth_scale: f64,
    pub world_position: Vec3,
    pub world_normal: Vec3,
    pub tex_coord: quake_contracts::math::Vec2,
    pub tex_coord2: quake_contracts::math::Vec2,
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

/// `ClipPlane` in `render/cpu/rasterizer.ts` (six indexed planes or a
/// custom portal plane).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClipPlane {
    Left,
    Right,
    Bottom,
    Top,
    Near,
    Far,
    Custom(Vec4),
}

const CLIP_PLANES: [ClipPlane; 6] = [
    ClipPlane::Left,
    ClipPlane::Right,
    ClipPlane::Bottom,
    ClipPlane::Top,
    ClipPlane::Near,
    ClipPlane::Far,
];

/// `subpixel` in `render/cpu/rasterizer.ts` (round-half-even snap).
fn subpixel(value: f64, scale: f64) -> f64 {
    let scaled = (value as f32) as f64 * scale;
    let lower = scaled.floor();
    let fraction = scaled - lower;
    let round_up = fraction > 0.5 || (fraction == 0.5 && (lower as i64) % 2 != 0);
    (if round_up { lower + 1.0 } else { lower }) / scale
}

/// `project` in `render/cpu/rasterizer.ts`.
fn project(
    vertex: &CpuVertex,
    viewport: Rect,
    w_scale: f64,
    subpixel_scale: f64,
    fog_scale: f64,
) -> ScreenVertex {
    let p = vertex.position;
    let (px, py, pz, pw) = (p.x as f64, p.y as f64, p.z as f64, p.w as f64);
    let inverse_w = w_scale / pw;
    ScreenVertex {
        x: subpixel(
            viewport.x + (px / pw + 1.0) * viewport.width * 0.5,
            subpixel_scale,
        ),
        y: subpixel(
            viewport.y + (1.0 - py / pw) * viewport.height * 0.5,
            subpixel_scale,
        ),
        z: pz / pw,
        inverse_w,
        fog_depth_scale: w_scale * fog_scale,
        world_position: vertex.world_position,
        world_normal: vertex.world_normal,
        tex_coord: vertex.tex_coord,
        tex_coord2: vertex.tex_coord2,
        r: vertex.color.x as f64 * inverse_w,
        g: vertex.color.y as f64 * inverse_w,
        b: vertex.color.z as f64 * inverse_w,
        a: vertex.color.w as f64 * inverse_w,
    }
}

/// `edge` in `render/cpu/rasterizer.ts`.
fn edge(a: &ScreenVertex, b: &ScreenVertex, x: f64, y: f64) -> f64 {
    (a.y - b.y) * x + (b.x - a.x) * y + (a.x * b.y - a.y * b.x)
}

/// `lowerLeft` in `render/cpu/rasterizer.ts`.
fn lower_left(a: &ScreenVertex, b: &ScreenVertex) -> bool {
    b.y < a.y || (b.y == a.y && b.x < a.x)
}

/// `planeDistance` in `render/cpu/rasterizer.ts`.
fn plane_distance(vertex: &CpuVertex, plane: ClipPlane) -> f64 {
    let p = vertex.position;
    match plane {
        ClipPlane::Custom(plane) => {
            (p.x as f64) * plane.x as f64
                + (p.y as f64) * plane.y as f64
                + (p.z as f64) * plane.z as f64
                + (p.w as f64) * plane.w as f64
        }
        ClipPlane::Left => p.w as f64 + p.x as f64,
        ClipPlane::Right => p.w as f64 - p.x as f64,
        ClipPlane::Bottom => p.w as f64 + p.y as f64,
        ClipPlane::Top => p.w as f64 - p.y as f64,
        ClipPlane::Near => p.w as f64 + p.z as f64,
        ClipPlane::Far => p.w as f64 - p.z as f64,
    }
}

/// `intersect` in `render/cpu/rasterizer.ts` (symmetric weights).
fn intersect(a: &CpuVertex, b: &CpuVertex, da: f64, db: f64, plane: ClipPlane) -> CpuVertex {
    let scale = da.abs().max(db.abs());
    let (ad, bd) = (da.abs() / scale, db.abs() / scale);
    let (aw, bw) = (bd / (ad + bd), ad / (ad + bd));
    let coordinate = |left: f64, right: f64| -> f64 {
        let anchor = left.min(right);
        anchor + (left - anchor) * aw + (right - anchor) * bw
    };
    let w = (a.position.w as f64) * aw + (b.position.w as f64) * bw;
    let (mut x, mut y, mut z) = (
        (a.position.x as f64) * aw + (b.position.x as f64) * bw,
        (a.position.y as f64) * aw + (b.position.y as f64) * bw,
        (a.position.z as f64) * aw + (b.position.z as f64) * bw,
    );
    match plane {
        ClipPlane::Left => x = -w,
        ClipPlane::Right => x = w,
        ClipPlane::Bottom => y = -w,
        ClipPlane::Top => y = w,
        ClipPlane::Near => z = -w,
        ClipPlane::Far => z = w,
        ClipPlane::Custom(_) => {}
    }
    CpuVertex {
        position: narrow4([x, y, z, w]),
        world_position: Vec3 {
            x: ((a.world_position.x as f64) * aw + (b.world_position.x as f64) * bw) as f32,
            y: ((a.world_position.y as f64) * aw + (b.world_position.y as f64) * bw) as f32,
            z: ((a.world_position.z as f64) * aw + (b.world_position.z as f64) * bw) as f32,
        },
        world_normal: Vec3 {
            x: ((a.world_normal.x as f64) * aw + (b.world_normal.x as f64) * bw) as f32,
            y: ((a.world_normal.y as f64) * aw + (b.world_normal.y as f64) * bw) as f32,
            z: ((a.world_normal.z as f64) * aw + (b.world_normal.z as f64) * bw) as f32,
        },
        tex_coord: Vec2 {
            x: coordinate(a.tex_coord.x as f64, b.tex_coord.x as f64) as f32,
            y: coordinate(a.tex_coord.y as f64, b.tex_coord.y as f64) as f32,
        },
        tex_coord2: Vec2 {
            x: coordinate(a.tex_coord2.x as f64, b.tex_coord2.x as f64) as f32,
            y: coordinate(a.tex_coord2.y as f64, b.tex_coord2.y as f64) as f32,
        },
        color: narrow4([
            (a.color.x as f64) * aw + (b.color.x as f64) * bw,
            (a.color.y as f64) * aw + (b.color.y as f64) * bw,
            (a.color.z as f64) * aw + (b.color.z as f64) * bw,
            (a.color.w as f64) * aw + (b.color.w as f64) * bw,
        ]),
    }
}

fn narrow4(values: [f64; 4]) -> Vec4 {
    Vec4 {
        x: values[0] as f32,
        y: values[1] as f32,
        z: values[2] as f32,
        w: values[3] as f32,
    }
}

/// Stack-allocated polygon clip result (at most 3 + 7 = 10 vertices for a triangle
/// clipped by 6 frustum planes + 1 portal plane) — zero heap allocations on hot paths (Item 9).
struct ClippedPoly {
    verts: [CpuVertex; 16],
    len: usize,
}

impl ClippedPoly {
    #[inline]
    fn as_slice(&self) -> &[CpuVertex] {
        &self.verts[..self.len]
    }
}

/// Zero-allocation stack-based `clipPolygon` with fast trivial-accept check.
fn clip_polygon_stack(vertices: &[CpuVertex], extra_plane: Option<Vec4>) -> ClippedPoly {
    let mut out = ClippedPoly {
        verts: [vertices[0]; 16],
        len: 0,
    };
    // Fast trivial-accept: ~90% of triangles are strictly inside all 6 clip planes.
    if extra_plane.is_none() && vertices.len() <= 16 {
        let mut all_inside = true;
        for v in vertices {
            let p = v.position;
            let w = p.w as f64;
            if !(w > 0.0
                && (p.x as f64).abs() <= w
                && (p.y as f64).abs() <= w
                && (p.z as f64).abs() <= w
                && w <= f64::MAX / 4.0)
            {
                all_inside = false;
                break;
            }
        }
        if all_inside {
            out.verts[..vertices.len()].copy_from_slice(vertices);
            out.len = vertices.len();
            return out;
        }
    }
    let mut cur = [vertices[0]; 16];
    let mut cur_len = vertices.len().min(16);
    cur[..cur_len].copy_from_slice(&vertices[..cur_len]);

    let mut magnitude = 0.0f64;
    for vertex in &cur[..cur_len] {
        let p = vertex.position;
        magnitude = magnitude
            .max((p.x as f64).abs())
            .max((p.y as f64).abs())
            .max((p.z as f64).abs())
            .max((p.w as f64).abs());
    }
    if magnitude > f64::MAX / 4.0 {
        for vertex in &mut cur[..cur_len] {
            vertex.position = narrow4([
                (vertex.position.x as f64) / magnitude,
                (vertex.position.y as f64) / magnitude,
                (vertex.position.z as f64) / magnitude,
                (vertex.position.w as f64) / magnitude,
            ]);
        }
    }

    let mut next = [vertices[0]; 16];
    let mut distances = [0.0f64; 16];
    let clip_one = |src: &mut [CpuVertex; 16],
                    src_len: &mut usize,
                    dst: &mut [CpuVertex; 16],
                    dists: &mut [f64; 16],
                    plane: ClipPlane| {
        if *src_len == 0 {
            return;
        }
        let mut all_in = true;
        let mut any_in = false;
        for i in 0..*src_len {
            let d = plane_distance(&src[i], plane);
            dists[i] = d;
            if d < 0.0 {
                all_in = false;
            } else {
                any_in = true;
            }
        }
        if all_in {
            return;
        }
        if !any_in {
            *src_len = 0;
            return;
        }
        let mut dst_len = 0usize;
        let mut previous = src[*src_len - 1];
        let mut previous_distance = dists[*src_len - 1];
        for i in 0..*src_len {
            let current = src[i];
            let distance = dists[i];
            if (distance >= 0.0) != (previous_distance >= 0.0) && dst_len < 16 {
                dst[dst_len] = intersect(&previous, &current, previous_distance, distance, plane);
                dst_len += 1;
            }
            if distance >= 0.0 && dst_len < 16 {
                dst[dst_len] = current;
                dst_len += 1;
            }
            previous = current;
            previous_distance = distance;
        }
        src[..dst_len].copy_from_slice(&dst[..dst_len]);
        *src_len = dst_len;
    };

    for plane in CLIP_PLANES {
        if cur_len == 0 {
            return out;
        }
        clip_one(&mut cur, &mut cur_len, &mut next, &mut distances, plane);
    }
    if let Some(extra) = extra_plane {
        if cur_len > 0 {
            clip_one(
                &mut cur,
                &mut cur_len,
                &mut next,
                &mut distances,
                ClipPlane::Custom(extra),
            );
        }
    }
    let mut write = 0usize;
    for vertex in cur.iter().take(cur_len) {
        if (vertex.position.w as f64) > 0.0 {
            out.verts[write] = *vertex;
            write += 1;
        }
    }
    out.len = write;
    out
}

/// `validateDimensions` in `render/cpu/rasterizer.ts`.
fn validate_dimensions(width: usize, height: usize) -> Result<(), String> {
    let storage = width
        .checked_mul(height)
        .and_then(|count| count.checked_mul(8));
    if width == 0 || height == 0 || storage.is_none_or(|bytes| bytes as f64 > MAX_SAFE_INTEGER) {
        return Err(range_error(
            "Image dimensions must be positive integers with a safe storage size",
        ));
    }
    Ok(())
}

/// `SoftwareRenderer` in `render/cpu/rasterizer.ts` (slice A fields;
/// draw pipeline staged).
#[derive(Debug)]
pub struct SoftwareRenderer {
    pub width: usize,
    pub height: usize,
    pub owner: Rc<RendererResourceOwner>,
    pub stencil_maximum: i64,
    pub subpixel_scale: f64,
    pub subpixel_bits: u32,
    pub stencil_bits: u32,
    atlas_target: Option<Box<SoftwareRenderer>>,
    pub alpha_bits: u32,
    framebuffer: Framebuffer,
    opacity_framebuffer: Option<Framebuffer>,
    opacity_active: bool,
    viewport: Rect,
    clip_plane: Option<Vec4>,
    portal_view: bool,
    view_projection: Option<Mat4>,
    retained_state: RenderState,
    images: CpuImages,
    clear_color: Vec4,
    clear_depth: f64,
    color_write: bool,
    stencil_enabled: bool,
    stencil_function: StencilFunction,
    stencil_compare_mask: u32,
    stencil_write_mask: u32,
    stencil_depth_fail: StencilOperation,
    stencil_depth_pass: StencilOperation,
    polygon_mode: PolygonMode,
    line_width: f64,
    sampled: Sample,
    closed: bool,
    gamma_table: Option<Vec<u8>>,
    underwater_warp: f32,
    underwater_time: f64,
    output_pixels: Option<Vec<u8>>,
    /// Reusable pre-allocated triangle setup buffer for zero-allocation batch-parallel rasterization (Items 7 & 9).
    batch_setups: Vec<TriangleSetup>,
}

/// `polygonMode` in `render/cpu/rasterizer.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolygonMode {
    Fill,
    Line,
}

/// Stencil test function kept by `SoftwareRenderer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StencilFunction {
    Always,
    Nonzero,
}

/// Stencil depth-pass/fail operation kept by `SoftwareRenderer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StencilOperation {
    Keep,
    Increment,
    Decrement,
}

impl SoftwareRenderer {
    /// `new SoftwareRenderer(width, height, owner, subpixelBits = 8,
    /// stencilBits = 8, alphaBits = 8)` in `render/cpu/rasterizer.ts`.
    pub fn new(
        width: usize,
        height: usize,
        owner: Rc<RendererResourceOwner>,
        subpixel_bits: u32,
        stencil_bits: u32,
        alpha_bits: u32,
    ) -> Result<Self, String> {
        validate_dimensions(width, height)?;
        if !(4..=16).contains(&subpixel_bits) {
            return Err(range_error(
                "CPU subpixel precision must be between 4 and 16 bits",
            ));
        }
        if stencil_bits > 32 {
            return Err(range_error(
                "CPU stencil precision must be between 0 and 32 bits",
            ));
        }
        let mut framebuffer = Framebuffer {
            width,
            height,
            pixels: vec![0u8; width * height * 4],
            color_words: vec![0i32; width * height],
            depth: vec![1.0; width * height],
            stencil: if stencil_bits == 0 {
                None
            } else {
                Some(vec![0u32; width * height])
            },
            origin_x: 0,
            origin_y: 0,
            stride: width,
        };
        if alpha_bits == 0 {
            framebuffer.color_words.fill(color_word(0.0, 0.0, 0.0, 1.0));
            framebuffer.sync_pixels_to_words();
        }
        let images = CpuImages::new(owner.clone());
        Ok(SoftwareRenderer {
            width,
            height,
            owner,
            stencil_maximum: (1i64 << stencil_bits) - 1,
            subpixel_scale: 2f64.powi(subpixel_bits as i32),
            subpixel_bits,
            atlas_target: None,
            stencil_bits,
            alpha_bits,
            framebuffer,
            opacity_framebuffer: None,
            opacity_active: false,
            viewport: Rect {
                x: 0.0,
                y: 0.0,
                width: width as f64,
                height: height as f64,
            },
            clip_plane: None,
            portal_view: false,
            view_projection: None,
            retained_state: CPU_OPAQUE_STATE,
            images,
            clear_color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            },
            clear_depth: 1.0,
            color_write: true,
            stencil_enabled: false,
            stencil_function: StencilFunction::Always,
            stencil_compare_mask: u32::MAX,
            stencil_write_mask: u32::MAX,
            stencil_depth_fail: StencilOperation::Keep,
            stencil_depth_pass: StencilOperation::Keep,
            polygon_mode: PolygonMode::Fill,
            line_width: 1.0,
            sampled: Sample {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            closed: false,
            gamma_table: None,
            underwater_warp: 0.0,
            underwater_time: 0.0,
            output_pixels: None,
            batch_setups: Vec::with_capacity(256),
        })
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            return Err("CPU renderer is closed".to_string());
        }
        Ok(())
    }

    /// `pixels` in `render/cpu/rasterizer.ts`.
    pub fn pixels(&self) -> &[u8] {
        self.output_pixels
            .as_deref()
            .unwrap_or(&self.framebuffer.pixels)
    }

    /// Draw framebuffer backing `pixels()` in `render/cpu/commands.ts`.
    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    /// `framebuffer` ownership handle for tests.
    pub fn framebuffer_mut(&mut self) -> &mut Framebuffer {
        &mut self.framebuffer
    }

    /// `viewport` accessor.
    pub fn viewport(&self) -> Rect {
        self.viewport
    }

    /// `retainedState` accessor.
    pub fn retained_state(&self) -> RenderState {
        self.retained_state
    }

    /// `portalView` accessor.
    pub fn portal_view(&self) -> bool {
        self.portal_view
    }

    /// `withObjectOpacity` in `render/cpu/rasterizer.ts`.
    pub fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut SoftwareRenderer) -> Result<(), String>,
    ) -> Result<(), String> {
        self.assert_open()?;
        if !opacity.is_finite() || opacity < 0.0 || opacity > 1.0 {
            return Err(range_error("Object opacity must be in 0..1"));
        }
        if self.opacity_active {
            return Err("Object opacity scopes cannot nest".to_string());
        }
        if opacity == 0.0 {
            return Ok(());
        }
        if opacity == 1.0 {
            self.opacity_active = true;
            let result = draw(self);
            self.opacity_active = false;
            return result;
        }
        let viewport = self.viewport;
        if self.opacity_framebuffer.is_none() {
            self.opacity_framebuffer = Some(Framebuffer {
                width: self.width,
                height: self.height,
                pixels: vec![0u8; self.framebuffer.pixels.len()],
                color_words: vec![0i32; self.framebuffer.color_words.len()],
                depth: vec![0.0; self.framebuffer.depth.len()],
                stencil: self
                    .framebuffer
                    .stencil
                    .as_ref()
                    .map(|stencil| vec![0u32; stencil.len()]),
                origin_x: 0,
                origin_y: 0,
                stride: self.width,
            });
        }
        let mut scratch = self.opacity_framebuffer.take().unwrap();
        scratch.pixels.copy_from_slice(&self.framebuffer.pixels);
        scratch
            .color_words
            .copy_from_slice(&self.framebuffer.color_words);
        scratch.depth.copy_from_slice(&self.framebuffer.depth);
        if let (Some(scratch_stencil), Some(parent_stencil)) =
            (scratch.stencil.as_mut(), self.framebuffer.stencil.as_ref())
        {
            scratch_stencil.copy_from_slice(parent_stencil);
        }
        self.opacity_active = true;
        std::mem::swap(&mut self.framebuffer, &mut scratch);
        let result = draw(self);
        std::mem::swap(&mut self.framebuffer, &mut scratch);
        self.opacity_active = false;
        if let Err(error) = result {
            self.opacity_framebuffer = Some(scratch);
            return Err(error);
        }
        let left = viewport.x.max(0.0) as usize;
        let right = (viewport.x + viewport.width).min(self.width as f64) as usize;
        let top = viewport.y.max(0.0) as usize;
        let bottom = (viewport.y + viewport.height).min(self.height as f64) as usize;
        for y in top..bottom {
            for offset in (y * self.width + left) * 4..(y * self.width + right) * 4 {
                let backdrop = self.framebuffer.pixels[offset];
                let result = scratch.pixels[offset];
                let value = if self.alpha_bits == 0 && offset % 4 == 3 {
                    255
                } else {
                    (backdrop as f64 * (1.0 - opacity) + result as f64 * opacity).round() as u8
                };
                self.framebuffer.pixels[offset] = value;
            }
        }
        // Bytes are aliased with words in TS; recompose words from bytes.
        self.framebuffer.sync_words_to_pixels();
        self.opacity_framebuffer = Some(scratch);
        Ok(())
    }

    /// `setOutputGamma` in `render/cpu/rasterizer.ts`.
    pub fn set_output_gamma(&mut self, gamma: f64) -> Result<(), String> {
        self.assert_open()?;
        match quake_formats::palette::output_gamma_table(gamma) {
            Ok(table) => {
                self.gamma_table = table;
                let need_output = self.gamma_table.is_some() || self.underwater_warp > 0.0;
                if need_output {
                    if self
                        .output_pixels
                        .as_ref()
                        .is_none_or(|buf| buf.len() != self.framebuffer.pixels.len())
                    {
                        self.output_pixels = Some(self.framebuffer.pixels.clone());
                    }
                } else {
                    self.output_pixels = None;
                }
            }
            Err(quake_formats::palette::PaletteError::Range { message }) => {
                return Err(range_error(message));
            }
        }
        self.finish()
    }

    /// Configure opt-in underwater sinusoidal pixel warp post-processing for
    /// the CPU framebuffer. When `strength <= 0.0`, no warp is applied and
    /// Classic non-underwater rendering remains 100% pixel-identical.
    pub fn set_underwater_warp(&mut self, strength: f32, time_seconds: f64) -> Result<(), String> {
        self.assert_open()?;
        self.underwater_warp = if strength.is_finite() && strength > 0.0 {
            strength.clamp(0.0, 8.0)
        } else {
            0.0
        };
        self.underwater_time = if time_seconds.is_finite() {
            time_seconds
        } else {
            0.0
        };
        let need_output = self.gamma_table.is_some() || self.underwater_warp > 0.0;
        if need_output {
            if self
                .output_pixels
                .as_ref()
                .is_none_or(|buf| buf.len() != self.framebuffer.pixels.len())
            {
                self.output_pixels = Some(vec![0u8; self.framebuffer.pixels.len()]);
            }
        } else {
            self.output_pixels = None;
        }
        Ok(())
    }

    /// `finish` in `render/cpu/rasterizer.ts`.
    pub fn finish(&mut self) -> Result<(), String> {
        self.assert_open()?;
        // Triangle writes land in packed color words; the byte plane
        // (presentation/readback) aliases them in TS, so recompose it
        // before any post-process/gamma copy reads pixels.
        self.framebuffer.sync_pixels_to_words();
        let Some(output) = self.output_pixels.as_mut() else {
            return Ok(());
        };
        if self.underwater_warp > 0.0 {
            crate::output_gamma::apply_underwater_warp_rgba(
                &self.framebuffer.pixels,
                output,
                self.width,
                self.height,
                self.underwater_time,
                self.underwater_warp,
            );
            if let Some(table) = &self.gamma_table {
                for (offset, dst) in output.iter_mut().enumerate() {
                    if offset % 4 != 3 {
                        *dst = table[*dst as usize];
                    }
                }
            }
            return Ok(());
        }
        let Some(table) = &self.gamma_table else {
            return Ok(());
        };
        for (offset, (&value, dst)) in self
            .framebuffer
            .pixels
            .iter()
            .zip(output.iter_mut())
            .enumerate()
        {
            *dst = if offset % 4 == 3 {
                value
            } else {
                table[value as usize]
            };
        }
        Ok(())
    }

    /// Resize the CPU framebuffer in place while preserving all uploaded
    /// textures (`self.images`) and active output gamma table.
    pub fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
        self.assert_open()?;
        validate_dimensions(width, height)?;
        if width == self.width && height == self.height {
            return Ok(());
        }
        let mut framebuffer = Framebuffer {
            width,
            height,
            pixels: vec![0u8; width * height * 4],
            color_words: vec![0i32; width * height],
            depth: vec![1.0; width * height],
            stencil: if self.stencil_bits == 0 {
                None
            } else {
                Some(vec![0u32; width * height])
            },
            origin_x: 0,
            origin_y: 0,
            stride: width,
        };
        if self.alpha_bits == 0 {
            framebuffer.color_words.fill(color_word(0.0, 0.0, 0.0, 1.0));
            framebuffer.sync_pixels_to_words();
        }
        self.width = width;
        self.height = height;
        self.framebuffer = framebuffer;
        self.opacity_framebuffer = None;
        self.viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: width as f64,
            height: height as f64,
        };
        if self.gamma_table.is_some() || self.underwater_warp > 0.0 {
            self.output_pixels = Some(self.framebuffer.pixels.clone());
        }
        Ok(())
    }

    /// `close` in `render/cpu/rasterizer.ts` (atlas target staged out).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.images.clear();
        self.opacity_framebuffer = None;
        self.closed = true;
    }

    /// `applyImageResource` in `render/cpu/rasterizer.ts`.
    pub fn apply_image_resource(
        &mut self,
        operation: &crate::resources::ImageResourceOperation,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.images.apply(operation)
    }

    /// Bound-texture accessor for the geometry pipeline (slice C).
    pub fn bound_texture(&self, unit: usize) -> crate::triangle_kernel::BoundTexture {
        self.images.bound(unit)
    }

    /// Depth-image accessor for fragment lighting.
    pub fn depth_image(
        &self,
        image: &crate::resources::RendererImage,
    ) -> Result<crate::resources::DepthImageLevel, String> {
        self.images.depth_image(image)
    }

    /// Uploaded base-level dimensions by ordinal (for the
    /// `drawShowImage` proportional scale; the GL backend reads
    /// the same record through `record_for_ordinal`).
    pub fn image_dimensions(&self, ordinal: u32) -> Option<(usize, usize)> {
        self.images.level_dimensions(ordinal)
    }

    /// `setOverdrawMeasurement` in `render/cpu/rasterizer.ts`.
    pub fn set_overdraw_measurement(&mut self, enabled: bool) -> Result<(), String> {
        self.assert_open()?;
        if enabled && self.framebuffer.stencil.is_none() {
            return Err("CPU overdraw measurement requires stencil storage".to_string());
        }
        self.stencil_enabled = enabled;
        self.stencil_function = StencilFunction::Always;
        self.stencil_compare_mask = u32::MAX;
        self.stencil_write_mask = u32::MAX;
        self.stencil_depth_fail = StencilOperation::Increment;
        self.stencil_depth_pass = StencilOperation::Increment;
        Ok(())
    }

    /// `drawImmediate` in `render/cpu/rasterizer.ts` (minus the
    /// source-state arms, which ride the source path slice).
    pub fn draw_immediate(&mut self, operation: &RenderOperation) -> Result<(), String> {
        self.assert_open()?;
        match operation {
            RenderOperation::Draw { batches } => {
                for batch in batches {
                    self.draw(batch)?;
                }
                Ok(())
            }
            RenderOperation::ObjectOpacity { opacity, batches } => {
                let mut draw = |backend: &mut SoftwareRenderer| -> Result<(), String> {
                    for batch in batches {
                        backend.draw(batch)?;
                    }
                    Ok(())
                };
                self.with_object_opacity(*opacity, &mut draw)
            }
            RenderOperation::Q2Fog {
                camera,
                fog,
                far_depth,
                sky_drawn,
            } => crate::cpu_fog::apply_q2_depth_fog(
                &mut self.framebuffer,
                camera,
                fog,
                *far_depth,
                *sky_drawn,
                self.alpha_bits,
            ),
            RenderOperation::DepthAtlas { image, passes } => self.draw_depth_atlas(image, passes),
            RenderOperation::DisablePortalClip => self.set_clip_plane(None),
            RenderOperation::DepthRange { range } => self.set_depth_range(*range),
            RenderOperation::Cull { cull } => self.set_cull(*cull),
            RenderOperation::PolygonOffset { value } => self.set_polygon_offset(*value),
            RenderOperation::SkySide {
                image,
                color,
                strips,
            } => {
                for strip in strips {
                    if strip.len() < 2 || strip.len() % 2 != 0 {
                        return Err(range_error("CPU sky strips require paired row vertices"));
                    }
                    let mut indices = Vec::new();
                    for index in 0..strip.len().saturating_sub(2) {
                        indices.push((index + if index % 2 == 0 { 0 } else { 1 }) as u32);
                        indices.push((index + 1 - if index % 2 == 0 { 0 } else { 1 }) as u32);
                        indices.push((index + 2) as u32);
                    }
                    self.draw(&DrawBatch {
                        fog: None,
                        texture_effect: None,
                        space: BatchSpace::Clip,
                        primitive: Rc::new(BatchPrimitive::Triangles),
                        indices,
                        texture: Rc::new(TextureBinding::BindImage {
                            image: Rc::new(crate::submissions::RendererImage {
                                ordinal: image.ordinal,
                            }),
                        }),
                        state: RenderState {
                            blend_source: BlendFactor::One,
                            blend_destination: BlendFactor::Zero,
                            alpha_test: crate::submissions::AlphaTest::None,
                            ..self.retained_state
                        },
                        lighting: BatchLighting::Vertex,
                        texturing: BatchTexturing::Single {
                            vertices: strip
                                .iter()
                                .map(|vertex| RenderVertex {
                                    position: vertex.position,
                                    tex_coord: vertex.tex_coord,
                                    color: *color,
                                })
                                .collect(),
                        },
                    })?;
                }
                Ok(())
            }
            RenderOperation::ShadowVolume(volume) => self.draw_shadow(
                &volume.positions,
                &volume.indices,
                &volume.white_image,
                false,
                volume.mirror,
            ),
            RenderOperation::ShadowFinish {
                positions,
                white_image,
            } => self.draw_shadow(positions, &[0, 1, 2, 0, 2, 3], white_image, true, false),
        }
    }

    fn draw_shadow(
        &mut self,
        positions: &[Vec4],
        indices: &[u32],
        white_image: &crate::submissions::RendererImage,
        finishing: bool,
        mirror: bool,
    ) -> Result<(), String> {
        self.assert_open()?;
        if self.stencil_bits < 4 {
            return Ok(());
        }
        let shade = (if finishing { 0.6 } else { 0.2 } as f32) as f64;
        self.stencil_enabled = true;
        self.stencil_function = if finishing {
            StencilFunction::Nonzero
        } else {
            StencilFunction::Always
        };
        self.stencil_compare_mask = 255;
        self.stencil_depth_fail = StencilOperation::Keep;
        self.stencil_depth_pass = if finishing {
            StencilOperation::Keep
        } else {
            StencilOperation::Increment
        };
        self.color_write = finishing;
        if finishing {
            self.clip_plane = None;
        }
        let state = RenderState {
            alpha_test: crate::submissions::AlphaTest::None,
            depth_test: crate::submissions::DepthTest::LessEqual,
            depth_write: finishing,
            blend_source: if finishing {
                BlendFactor::DstColor
            } else {
                BlendFactor::One
            },
            blend_destination: BlendFactor::Zero,
            cull: if finishing {
                CullMode::None
            } else if mirror {
                CullMode::Front
            } else {
                CullMode::Back
            },
            ..self.retained_state
        };
        let batch = DrawBatch {
            fog: None,
            texture_effect: None,
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices: indices.to_vec(),
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(*white_image),
            }),
            state,
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single {
                vertices: positions
                    .iter()
                    .map(|position| RenderVertex {
                        position: *position,
                        tex_coord: quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                        color: Vec4 {
                            x: shade as f32,
                            y: shade as f32,
                            z: shade as f32,
                            w: 1.0,
                        },
                    })
                    .collect(),
            },
        };
        let mut result = self.draw(&batch);
        if result.is_ok() && !finishing {
            self.stencil_depth_pass = StencilOperation::Decrement;
            result = self.draw(&DrawBatch {
                state: RenderState {
                    cull: if state.cull == CullMode::Front {
                        CullMode::Back
                    } else {
                        CullMode::Front
                    },
                    ..state
                },
                ..batch.clone()
            });
        }
        self.color_write = true;
        if finishing {
            self.stencil_enabled = false;
        }
        result
    }

    /// `depth-atlas` arm of `drawImmediate` in
    /// `render/cpu/rasterizer.ts` (reused pass target).
    pub fn draw_depth_atlas(
        &mut self,
        image: &crate::submissions::RendererImage,
        passes: &[crate::submissions::DepthAtlasPass],
    ) -> Result<(), String> {
        self.assert_open()?;
        let atlas = self.images.depth_image_ordinal(image.ordinal as u64)?;
        let (image_width, image_height) = (atlas.width, atlas.height);
        if let Some(target) = &self.atlas_target {
            if target.width != image_width || target.height != image_height {
                self.atlas_target = None;
            }
        }
        if self.atlas_target.is_none() {
            let target = SoftwareRenderer::new(
                image_width,
                image_height,
                self.owner.clone(),
                self.subpixel_bits,
                0,
                self.alpha_bits,
            )?;
            self.atlas_target = Some(Box::new(target));
        }
        // TS copies viewport-clipped rows between the image pixels (f32)
        // and the target depth rows (f64) with a V flip.
        let rows = |viewport: Rect| {
            let x0 = (0.0f64.max(viewport.x)) as usize;
            let x1 = ((viewport.x + viewport.width).min(image_width as f64)) as usize;
            let y0 = (0.0f64.max(viewport.y)) as usize;
            let y1 = ((viewport.y + viewport.height).min(image_height as f64)) as usize;
            (x0, x1, y0, y1)
        };
        let mut pixels = atlas.pixels;
        for pass in passes {
            if pass.clear_depth.is_none() {
                let (x0, x1, y0, y1) = rows(pass.viewport);
                if x0 >= x1 {
                    continue;
                }
                let target = self.atlas_target.as_mut().unwrap();
                for y in y0..y1 {
                    let image_row = y * image_width;
                    let target_row = (image_height - 1 - y) * image_width;
                    target.framebuffer.depth[(target_row + x0)..(target_row + x1)]
                        .copy_from_slice(&pixels[(image_row + x0)..(image_row + x1)]);
                }
            }
        }
        for pass in passes {
            let target = self.atlas_target.as_mut().unwrap();
            target.begin_view(&crate::execution::RenderViewState {
                viewport: Rect {
                    x: pass.viewport.x,
                    y: image_height as f64 - pass.viewport.y - pass.viewport.height,
                    width: pass.viewport.width,
                    height: pass.viewport.height,
                },
                clear_depth: pass.clear_depth,
                clear_color: None,
                clear_stencil: false,
                clip_plane: None,
                view_projection: None,
            })?;
            for draw in &pass.draws {
                let mut vertices = Vec::new();
                for offset in (0..draw.positions.len()).step_by(4) {
                    let get = |i: usize| draw.positions.get(offset + i).copied().unwrap_or(0.0);
                    vertices.push(RenderVertex {
                        position: Vec4 {
                            x: get(0) as f32,
                            y: get(1) as f32,
                            z: get(2) as f32,
                            w: get(3) as f32,
                        },
                        tex_coord: quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                        color: Vec4 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                            w: 1.0,
                        },
                    });
                }
                target.draw(&DrawBatch {
                    fog: None,
                    texture_effect: None,
                    space: BatchSpace::Clip,
                    primitive: Rc::new(BatchPrimitive::Triangles),
                    indices: draw.indices.clone(),
                    texture: Rc::new(TextureBinding::RetainCurrentTexture),
                    state: RenderState {
                        cull: draw.cull,
                        polygon_offset: draw.polygon_offset,
                        ..CPU_OPAQUE_STATE
                    },
                    lighting: BatchLighting::Vertex,
                    texturing: BatchTexturing::Single { vertices },
                })?;
            }
        }
        for pass in passes {
            let (x0, x1, y0, y1) = rows(pass.viewport);
            if x0 >= x1 {
                continue;
            }
            let target = self.atlas_target.as_mut().unwrap();
            for y in y0..y1 {
                let image_row = y * image_width;
                let target_row = (image_height - 1 - y) * image_width;
                pixels[(image_row + x0)..(image_row + x1)].copy_from_slice(
                    &target.framebuffer.depth[(target_row + x0)..(target_row + x1)],
                );
            }
        }
        // TS mutates the registered level through shared memory; the
        // staged registry write-back happens here.
        self.images
            .store_depth_pixels_ordinal(image.ordinal as u64, &pixels)
    }

    /// `drawStretchPic` in `render/cpu/rasterizer.ts`.
    pub fn draw_stretch_pic(
        &mut self,
        image: &crate::submissions::RendererImage,
        rect: &Rect,
        uv: (f64, f64, f64, f64),
        color: Vec4,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.begin_view(&crate::execution::RenderViewState {
            viewport: Rect {
                x: 0.0,
                y: 0.0,
                width: self.width as f64,
                height: self.height as f64,
            },
            clear_depth: None,
            clear_color: None,
            clear_stencil: false,
            clip_plane: None,
            view_projection: None,
        })?;
        let point = |x: f64, y: f64, s: f64, t: f64| RenderVertex {
            position: Vec4 {
                x: ((x * 2.0) / self.width as f64 - 1.0) as f32,
                y: (1.0 - (y * 2.0) / self.height as f64) as f32,
                z: -1.0,
                w: 1.0,
            },
            tex_coord: quake_contracts::math::Vec2 {
                x: s as f32,
                y: t as f32,
            },
            color,
        };
        self.draw(&DrawBatch {
            fog: None,
            texture_effect: None,
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(*image),
            }),
            state: RenderState {
                blend_source: BlendFactor::SrcAlpha,
                blend_destination: BlendFactor::OneMinusSrcAlpha,
                depth_test: crate::submissions::DepthTest::Always,
                depth_write: false,
                ..CPU_OPAQUE_STATE
            },
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single {
                vertices: vec![
                    point(rect.x, rect.y, uv.0, uv.1),
                    point(rect.x + rect.width, rect.y, uv.2, uv.1),
                    point(rect.x + rect.width, rect.y + rect.height, uv.2, uv.3),
                    point(rect.x, rect.y + rect.height, uv.0, uv.3),
                ],
            },
        })
    }

    /// `beginView` in `render/cpu/rasterizer.ts`.
    pub fn begin_view(&mut self, view: &crate::execution::RenderViewState) -> Result<(), String> {
        self.assert_open()?;
        let (x, y, w, h) = (
            view.viewport.x,
            view.viewport.y,
            view.viewport.width,
            view.viewport.height,
        );
        if ![x, y, w, h].iter().all(|v| is_safe_integer(*v)) || w <= 0.0 || h <= 0.0 {
            return Err(range_error(
                "CPU viewport must have integer coordinates and positive dimensions",
            ));
        }
        if view.clip_plane.is_some_and(|plane| !finite_vector(plane)) {
            return Err(range_error("CPU clip plane must be finite"));
        }
        self.viewport = Rect {
            x,
            y,
            width: w,
            height: h,
        };
        self.clip_plane = view.clip_plane;
        self.view_projection = view.view_projection;
        self.portal_view = view.clip_plane.is_some();
        let (Some(depth), color, stencil) =
            (view.clear_depth, view.clear_color, view.clear_stencil)
        else {
            return Ok(());
        };
        if !depth.is_finite() || color.is_some_and(|color| !finite_vector(color)) {
            return Err(range_error("CPU clear values must be finite"));
        }
        self.clear_depth = clamp(depth);
        if let Some(color) = color {
            self.clear_color = color;
            self.clear_color_buffer()?;
        }
        let row_begin = (y.max(0.0)) as usize;
        let row_end = (y + h).min(self.height as f64) as usize;
        for row in row_begin..row_end {
            let begin = row * self.width + x.max(0.0) as usize;
            let end = row * self.width + (x + w).min(self.width as f64) as usize;
            if begin >= end {
                continue;
            }
            self.framebuffer.depth[begin..end].fill(self.clear_depth as f32);
            if stencil {
                if let Some(stencil_buf) = self.framebuffer.stencil.as_mut() {
                    stencil_buf[begin..end].fill(0);
                }
            }
        }
        Ok(())
    }

    /// `clearColorBuffer` in `render/cpu/rasterizer.ts`.
    pub fn clear_color_buffer(&mut self) -> Result<(), String> {
        self.assert_open()?;
        if !self.color_write {
            return Ok(());
        }
        let (x, y, w, h) = (
            self.viewport.x,
            self.viewport.y,
            self.viewport.width,
            self.viewport.height,
        );
        let color = self.clear_color;
        let alpha = if self.alpha_bits == 0 {
            1.0
        } else {
            color.w as f64
        };
        let word = color_word(color.x as f64, color.y as f64, color.z as f64, alpha);
        let row_begin = y.max(0.0) as usize;
        let row_end = (y + h).min(self.height as f64) as usize;
        for row in row_begin..row_end {
            let begin = row * self.width + x.max(0.0) as usize;
            let end = row * self.width + (x + w).min(self.width as f64) as usize;
            if begin < end {
                self.framebuffer.color_words[begin..end].fill(word);
            }
        }
        self.framebuffer.sync_pixels_to_words();
        Ok(())
    }

    /// `readDepthPixel` in `render/cpu/rasterizer.ts`.
    pub fn read_depth_pixel(&self, window_x: usize, window_y: usize) -> Result<f64, String> {
        self.assert_open()?;
        if window_x >= self.width || window_y >= self.height {
            return Err(range_error(
                "CPU depth readback coordinates must be inside the framebuffer",
            ));
        }
        let index = (self.height - 1 - window_y) * self.width + window_x;
        let Some(value) = self.framebuffer.depth.get(index) else {
            return Err(range_error("Missing CPU depth pixel"));
        };
        Ok(f64::from(*value))
    }

    /// `selectDrawBuffer` in `render/cpu/rasterizer.ts`.
    pub fn select_draw_buffer(
        &mut self,
        buffer: RendererDrawBuffer,
        clear: bool,
    ) -> Result<(), String> {
        self.assert_open()?;
        if !matches!(buffer, RendererDrawBuffer::Front | RendererDrawBuffer::Back) {
            return Err("CPU stereo draw buffers are unavailable".to_string());
        }
        if clear {
            let viewport = self.viewport;
            let clip_plane = self.clip_plane;
            self.begin_view(&crate::execution::RenderViewState {
                viewport,
                clear_depth: Some(1.0),
                clear_color: Some(Vec4 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.5,
                    w: 1.0,
                }),
                clear_stencil: false,
                clip_plane,
                view_projection: self.view_projection,
            })?;
        }
        Ok(())
    }

    /// Retained `depth-range` operation.
    pub fn set_depth_range(&mut self, range: [f64; 2]) -> Result<(), String> {
        self.assert_open()?;
        self.retained_state.depth_range = range;
        Ok(())
    }

    /// Retained `cull` operation.
    pub fn set_cull(&mut self, cull: CullMode) -> Result<(), String> {
        self.assert_open()?;
        self.retained_state.cull = cull;
        Ok(())
    }

    /// Retained `polygon-offset` operation.
    pub fn set_polygon_offset(&mut self, offset: Option<(f64, f64)>) -> Result<(), String> {
        self.assert_open()?;
        self.retained_state.polygon_offset = offset;
        Ok(())
    }

    /// `disable-portal-clip` operation.
    pub fn set_clip_plane(&mut self, plane: Option<Vec4>) -> Result<(), String> {
        self.assert_open()?;
        self.clip_plane = plane;
        self.portal_view = plane.is_some();
        Ok(())
    }

    /// `fragmentLighting` in `render/cpu/rasterizer.ts`. Resolves the
    /// depth-atlas carrier (`Q2ShadowAtlas.id` holds the image ordinal)
    /// through [`CpuImages::depth_image_ordinal`] so shadow visibility
    /// samples the same pixels `draw_depth_atlas` wrote back via
    /// `store_depth_pixels_ordinal`.
    pub fn fragment_lighting(&self, batch: &DrawBatch) -> CpuLighting {
        let depth = match &batch.lighting {
            BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => None,
            BatchLighting::Q2World { atlas, .. } => atlas
                .as_ref()
                .and_then(|atlas| self.images.depth_image_ordinal(atlas.id as u64).ok()),
            BatchLighting::Q2ModelShadow { atlas, .. } => {
                self.images.depth_image_ordinal(atlas.id as u64).ok()
            }
        };
        CpuLighting {
            parameters: batch.lighting.clone(),
            depth,
        }
    }

    /// `batchSetupConstants` in `render/cpu/rasterizer.ts`.
    pub fn batch_setup_constants(
        &self,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
    ) -> BatchSetupConstants {
        let state = batch.state;
        let blending = match (state.blend_source, state.blend_destination) {
            (BlendFactor::One, BlendFactor::Zero) => Blending::Opaque,
            (BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha) => Blending::Alpha,
            (BlendFactor::One, BlendFactor::One) => Blending::Add,
            (BlendFactor::DstColor, BlendFactor::Zero)
            | (BlendFactor::Zero, BlendFactor::SrcColor) => Blending::Multiply,
            (BlendFactor::DstColor, BlendFactor::OneMinusDstAlpha) => {
                Blending::DstColorInverseDstAlpha
            }
            _ => Blending::General,
        };
        let has_alpha = |texture: &BoundTexture| -> bool {
            match texture {
                BoundTexture::Uploaded(uploaded) => texture_has_alpha(uploaded.internal_format),
                BoundTexture::Constant(constant) => texture_has_alpha(constant.internal_format),
                BoundTexture::Incomplete => false,
            }
        };
        let secondary_environment = match &batch.texturing {
            BatchTexturing::Pair { second, .. } => Some(match second.environment {
                BlendEnvironment::Modulate => crate::triangle_kernel::TextureEnvironment::Modulate,
                BlendEnvironment::Add => crate::triangle_kernel::TextureEnvironment::Add,
                BlendEnvironment::Replace => crate::triangle_kernel::TextureEnvironment::Replace,
            }),
            BatchTexturing::Single { .. } => None,
        };
        let vertex_lighting = if matches!(
            batch.lighting,
            BatchLighting::Vertex | BatchLighting::VertexOverbright { .. }
        ) {
            Some(crate::cpu_lighting::CpuTriangleLighting {
                parameters: self.fragment_lighting(batch).parameters,
                depth: None,
                positions: [Vec3::default(); 3],
                normals: [Vec3::default(); 3],
            })
        } else {
            None
        };
        BatchSetupConstants {
            depth_near: clamp(state.depth_range[0]),
            depth_far: clamp(state.depth_range[1]),
            blending,
            texture_consumed: self.color_write
                || state.alpha_test != crate::submissions::AlphaTest::None,
            primary_alpha: has_alpha(texture),
            secondary_alpha: has_alpha(secondary),
            secondary_environment,
            vertex_lighting,
        }
    }
}

/// Setup derivations that cannot vary within one drawBatch
/// (`BatchSetupConstants` in `render/cpu/rasterizer.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct BatchSetupConstants {
    pub depth_near: f64,
    pub depth_far: f64,
    pub blending: Blending,
    pub texture_consumed: bool,
    pub primary_alpha: bool,
    pub secondary_alpha: bool,
    pub secondary_environment: Option<crate::triangle_kernel::TextureEnvironment>,
    pub vertex_lighting: Option<crate::cpu_lighting::CpuTriangleLighting>,
}

/// Vertex rows behind `BatchTexturing` (pair vertices keep their base).
fn batch_vertices(batch: &DrawBatch) -> Vec<RenderVertex> {
    match &batch.texturing {
        BatchTexturing::Single { vertices } => vertices.clone(),
        BatchTexturing::Pair { vertices, .. } => {
            vertices.iter().map(|vertex| vertex.base).collect()
        }
    }
}

/// `snapshotBatch` in `render/cpu/rasterizer.ts`.
pub fn snapshot_batch(
    batch: &DrawBatch,
    view_projection: Option<&Mat4>,
) -> Result<DrawBatch, String> {
    let project = |position: Vec4| -> Result<Vec4, String> {
        if batch.space != BatchSpace::World {
            return Ok(position);
        }
        let Some(matrix) = view_projection else {
            return Err("CPU world-space batch requires a view projection".to_string());
        };
        Ok(crate::view::project_point(
            matrix,
            Vec3 {
                x: position.x,
                y: position.y,
                z: position.z,
            },
        ))
    };
    let mut vertices = batch_vertices(batch);
    for vertex in &mut vertices {
        vertex.position = project(vertex.position)?;
    }
    let texturing = match &batch.texturing {
        BatchTexturing::Single { .. } => BatchTexturing::Single { vertices },
        BatchTexturing::Pair {
            vertices: originals,
            second,
        } => BatchTexturing::Pair {
            vertices: originals
                .iter()
                .zip(&vertices)
                .map(
                    |(original, projected)| crate::submissions::MultitextureVertex {
                        base: *projected,
                        tex_coord2: original.tex_coord2,
                    },
                )
                .collect(),
            second: second.clone(),
        },
    };
    Ok(DrawBatch {
        indices: batch.indices.clone(),
        texture: batch.texture.clone(),
        texturing,
        ..batch.clone()
    })
}

/// `indexedVertex` in `render/cpu/rasterizer.ts`.
pub fn indexed_vertex(batch: &DrawBatch, offset: usize) -> Result<CpuVertex, String> {
    let Some(index) = batch.indices.get(offset) else {
        return Err(range_error("Missing triangle index"));
    };
    let (world_position, world_normal) = world_attributes(&batch.lighting, *index as usize)?;
    let vertices = batch_vertices(batch);
    let Some(vertex) = vertices.get(*index as usize) else {
        return Err(range_error("Missing triangle vertex"));
    };
    let tex_coord2 = match &batch.texturing {
        BatchTexturing::Pair { vertices, .. } => vertices
            .get(*index as usize)
            .map(|vertex| vertex.tex_coord2)
            .unwrap_or(quake_contracts::math::Vec2 { x: 0.0, y: 0.0 }),
        BatchTexturing::Single { .. } => quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
    };
    Ok(CpuVertex {
        position: vertex.position,
        tex_coord: vertex.tex_coord,
        color: vertex.color,
        tex_coord2,
        world_position,
        world_normal,
    })
}

/// Prepare-time batch validation (`prepareBatch`, memoization skipped).
pub fn validate_batch(batch: &DrawBatch) -> Result<(), String> {
    if !matches!(
        batch.lighting,
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. }
    ) {
        let lights = match &batch.lighting {
            BatchLighting::Q2World { lights, .. } => lights.len(),
            BatchLighting::Q2ModelShadow { lights, .. } => lights.len(),
            BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => 0,
        };
        if lights > 8 {
            return Err(range_error(
                "Q2 fragment lighting accepts at most eight selected lights per draw",
            ));
        }
        for index in &batch.indices {
            let (position, normal) = world_attributes(&batch.lighting, *index as usize)?;
            let finite = |v: quake_contracts::math::Vec3| {
                v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
            };
            if !finite(position) || !finite(normal) {
                return Err(range_error(
                    "CPU fragment lighting attributes must be finite",
                ));
            }
        }
    }
    let step = match &*batch.primitive {
        BatchPrimitive::Lines { .. } => 2,
        BatchPrimitive::Triangles => 3,
    };
    if !batch.indices.len().is_multiple_of(step) {
        return Err(range_error("Incomplete CPU primitive indices"));
    }
    if let BatchPrimitive::Lines { line_width } = &*batch.primitive {
        let valid = matches!(line_width, Some(width) if width.is_finite() && *width > 0.0);
        if !valid {
            return Err(range_error("CPU line width must be positive"));
        }
    }
    let vertices = batch_vertices(batch);
    for index in &batch.indices {
        if (*index as usize) >= vertices.len() {
            return Err(range_error("CPU vertex index is outside its array"));
        }
    }
    for vertex in &vertices {
        let finite_tex = vertex.tex_coord.x.is_finite() && vertex.tex_coord.y.is_finite();
        if !finite_vector(vertex.position) || !finite_vector(vertex.color) || !finite_tex {
            return Err(range_error("CPU vertex attributes must be finite"));
        }
    }
    if let BatchTexturing::Pair { vertices, .. } = &batch.texturing {
        for vertex in vertices {
            if !vertex.tex_coord2.x.is_finite() || !vertex.tex_coord2.y.is_finite() {
                return Err(range_error("CPU secondary coordinates must be finite"));
            }
        }
    }
    Ok(())
}

impl SoftwareRenderer {
    /// `drawTriangle` in `render/cpu/rasterizer.ts` (polygon-line mode
    /// staged out until the line pipeline lands).
    pub fn draw_triangle(
        &mut self,
        a: CpuVertex,
        b: CpuVertex,
        c: CpuVertex,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
        invariants: &BatchSetupConstants,
    ) -> Result<(), String> {
        self.assert_open()?;
        let original = [a, b, c];
        let mut magnitude = 0.0f64;
        if batch.fog.is_some() {
            for vertex in &original {
                let p = vertex.position;
                magnitude = magnitude
                    .max((p.x as f64).abs())
                    .max((p.y as f64).abs())
                    .max((p.z as f64).abs())
                    .max((p.w as f64).abs());
            }
        }
        let fog_scale = if magnitude > f64::MAX / 4.0 {
            magnitude
        } else {
            1.0
        };
        let clipped = clip_polygon_stack(&original, self.clip_plane);
        let polygon = clipped.as_slice();
        let Some(first) = polygon.first() else {
            return Ok(());
        };
        if self.polygon_mode == PolygonMode::Line {
            return self.draw_polygon_outline(polygon, batch, texture, secondary);
        }
        let mut interpolation: Option<[ScreenVertex; 3]> = None;
        if original.iter().all(|vertex| {
            let p = vertex.position;
            (p.w as f64) > 0.0 && (p.z as f64) >= -(p.w as f64) && (p.z as f64) <= (p.w as f64)
        }) && original.iter().any(|vertex| {
            let p = vertex.position;
            (p.x as f64).abs() > (p.w as f64) || (p.y as f64).abs() > (p.w as f64)
        }) {
            let scale = (original[0].position.w as f64)
                .min(original[1].position.w as f64)
                .min(original[2].position.w as f64);
            let projected = [
                project(&original[0], self.viewport, scale, self.subpixel_scale, 1.0),
                project(&original[1], self.viewport, scale, self.subpixel_scale, 1.0),
                project(&original[2], self.viewport, scale, self.subpixel_scale, 1.0),
            ];
            let area = edge(&projected[0], &projected[1], projected[2].x, projected[2].y);
            if area.is_finite() && area != 0.0 {
                interpolation = Some(projected);
            } else if area == 0.0 {
                return Ok(());
            }
        }
        for index in 1..polygon.len().saturating_sub(1) {
            let (second, third) = (polygon[index], polygon[index + 1]);
            let w_scale = (first.position.w as f64)
                .min(second.position.w as f64)
                .min(third.position.w as f64);
            let (projected_first, projected_second, projected_third) = (
                project(
                    first,
                    self.viewport,
                    w_scale,
                    self.subpixel_scale,
                    fog_scale,
                ),
                project(
                    &second,
                    self.viewport,
                    w_scale,
                    self.subpixel_scale,
                    fog_scale,
                ),
                project(
                    &third,
                    self.viewport,
                    w_scale,
                    self.subpixel_scale,
                    fog_scale,
                ),
            );
            self.triangle(
                projected_first,
                projected_second,
                projected_third,
                batch,
                texture,
                secondary,
                interpolation.as_ref(),
                invariants,
            )?;
        }
        Ok(())
    }

    /// `triangle` in `render/cpu/rasterizer.ts` (setup assembly).
    pub fn triangle(
        &mut self,
        a: ScreenVertex,
        b: ScreenVertex,
        c: ScreenVertex,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
        interpolation: Option<&[ScreenVertex; 3]>,
        invariants: &BatchSetupConstants,
    ) -> Result<(), String> {
        self.assert_open()?;
        // Assemble setup and rasterize immediately for single-triangle API callers.
        let mut setup = self.build_triangle_setup(
            a,
            b,
            c,
            batch,
            texture,
            secondary,
            interpolation,
            invariants,
        )?;
        if let Some(ref mut setup) = setup {
            run_triangle_rows(setup, &mut self.framebuffer, &mut self.sampled, None, None)?;
        }
        Ok(())
    }

    /// Pure setup assembly for one projected triangle (returns `None` when culled/degenerate).
    #[allow(clippy::too_many_arguments)]
    fn build_triangle_setup(
        &self,
        a: ScreenVertex,
        b: ScreenVertex,
        c: ScreenVertex,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
        interpolation: Option<&[ScreenVertex; 3]>,
        invariants: &BatchSetupConstants,
    ) -> Result<Option<TriangleSetup>, String> {
        let (mut b, mut c) = (b, c);
        let mut area = edge(&a, &b, c.x, c.y);
        if !area.is_finite() || area == 0.0 {
            return Ok(None);
        }
        if (batch.state.cull == CullMode::Back && area > 0.0)
            || (batch.state.cull == CullMode::Front && area < 0.0)
        {
            return Ok(None);
        }
        if area < 0.0 {
            std::mem::swap(&mut b, &mut c);
            area = -area;
        }
        let (vx, vy) = (self.viewport.x, self.viewport.y);
        let (vw, vh) = (self.viewport.width, self.viewport.height);
        let min_x = 0.0f64.max(vx).max((a.x.min(b.x).min(c.x) - 0.5).ceil()) as i64;
        let max_x = ((self.width as f64 - 1.0)
            .min(vx + vw - 1.0)
            .min((a.x.max(b.x).max(c.x) - 0.5).floor())) as i64;
        let min_y = 0.0f64.max(vy).max((a.y.min(b.y).min(c.y) - 0.5).ceil()) as i64;
        let max_y = ((self.height as f64 - 1.0)
            .min(vy + vh - 1.0)
            .min((a.y.max(b.y).max(c.y) - 0.5).floor())) as i64;
        if min_x > max_x || min_y > max_y {
            return Ok(None);
        }
        let edge_a_inclusive = lower_left(&b, &c);
        let edge_b_inclusive = lower_left(&c, &a);
        let edge_c_inclusive = lower_left(&a, &b);
        let attributes: [ScreenVertex; 3] = interpolation.map_or([a, b, c], |tri| *tri);
        let [ia, ib, ic] = attributes;
        let inverse_area = 1.0
            / (match interpolation {
                None => area,
                Some(_) => edge(&ia, &ib, ic.x, ic.y),
            });
        let state = batch.state;
        let (depth_near, depth_far) = (invariants.depth_near, invariants.depth_far);
        let white = [
            (ia.r, ia.inverse_w),
            (ia.g, ia.inverse_w),
            (ia.b, ia.inverse_w),
            (ia.a, ia.inverse_w),
            (ib.r, ib.inverse_w),
            (ib.g, ib.inverse_w),
            (ib.b, ib.inverse_w),
            (ib.a, ib.inverse_w),
            (ic.r, ic.inverse_w),
            (ic.g, ic.inverse_w),
            (ic.b, ic.inverse_w),
            (ic.a, ic.inverse_w),
        ]
        .iter()
        .all(|(color, inverse_w)| color == inverse_w);
        let (edge_ax, edge_ay, edge_ac) = (b.y - c.y, c.x - b.x, b.x * c.y - b.y * c.x);
        let (edge_bx, edge_by, edge_bc) = (c.y - a.y, a.x - c.x, c.x * a.y - c.y * a.x);
        let (edge_cx, edge_cy, edge_cc) = (a.y - b.y, b.x - a.x, a.x * b.y - a.y * b.x);
        let (attribute_ax, attribute_ay, attribute_ac) =
            (ib.y - ic.y, ic.x - ib.x, ib.x * ic.y - ib.y * ic.x);
        let (attribute_bx, attribute_by, attribute_bc) =
            (ic.y - ia.y, ia.x - ic.x, ic.x * ia.y - ic.y * ia.x);
        let (attribute_cx, attribute_cy, attribute_cc) =
            (ia.y - ib.y, ib.x - ia.x, ia.x * ib.y - ia.y * ib.x);
        let (az, bz, cz) = (ia.z, ib.z, ic.z);
        let constant_depth = az == bz && bz == cz;
        let fround = |value: f64| (value as f32) as f64;
        let polygon_depth_offset = match state.polygon_offset {
            None => 0.0,
            Some((factor, units)) => {
                let gradient = (az * attribute_ax + bz * attribute_bx + cz * attribute_cx)
                    .abs()
                    .max((az * attribute_ay + bz * attribute_by + cz * attribute_cy).abs());
                gradient
                    * inverse_area.abs()
                    * 0.5
                    * (depth_far - depth_near).abs()
                    * fround(factor)
                    + 2f64.powi(-(CPU_OFFSET_DEPTH_BITS as i32)) * fround(units)
            }
        };
        let plane_depth = clamp(
            clamp(az * 0.5 + 0.5) * (depth_far - depth_near) + depth_near + polygon_depth_offset,
        );
        let (aiw, biw, ciw) = (ia.inverse_w, ib.inverse_w, ic.inverse_w);
        let u_anchor = ia.tex_coord.x as f64;
        let v_anchor = ia.tex_coord.y as f64;
        let (au, bu, cu) = (
            (ia.tex_coord.x as f64 - u_anchor) * aiw,
            (ib.tex_coord.x as f64 - u_anchor) * biw,
            (ic.tex_coord.x as f64 - u_anchor) * ciw,
        );
        let (av, bv, cv) = (
            (ia.tex_coord.y as f64 - v_anchor) * aiw,
            (ib.tex_coord.y as f64 - v_anchor) * biw,
            (ic.tex_coord.y as f64 - v_anchor) * ciw,
        );
        let u2_anchor = ia.tex_coord2.x as f64;
        let v2_anchor = ia.tex_coord2.y as f64;
        let (au2, bu2, cu2) = (
            (ia.tex_coord2.x as f64 - u2_anchor) * aiw,
            (ib.tex_coord2.x as f64 - u2_anchor) * biw,
            (ic.tex_coord2.x as f64 - u2_anchor) * ciw,
        );
        let (av2, bv2, cv2) = (
            (ia.tex_coord2.y as f64 - v2_anchor) * aiw,
            (ib.tex_coord2.y as f64 - v2_anchor) * biw,
            (ic.tex_coord2.y as f64 - v2_anchor) * ciw,
        );
        let q_dx = (aiw * attribute_ax + biw * attribute_bx + ciw * attribute_cx) * inverse_area;
        let q_dy = (aiw * attribute_ay + biw * attribute_by + ciw * attribute_cy) * inverse_area;
        let derivative = TexturePlaneDerivative {
            u_anchor,
            v_anchor,
            u_dx: (au * attribute_ax + bu * attribute_bx + cu * attribute_cx) * inverse_area,
            v_dx: (av * attribute_ax + bv * attribute_bx + cv * attribute_cx) * inverse_area,
            q_dx,
            u_dy: (au * attribute_ay + bu * attribute_by + cu * attribute_cy) * inverse_area,
            v_dy: (av * attribute_ay + bv * attribute_by + cv * attribute_cy) * inverse_area,
            q_dy,
        };
        let secondary_derivative = TexturePlaneDerivative {
            u_anchor: u2_anchor,
            v_anchor: v2_anchor,
            u_dx: (au2 * attribute_ax + bu2 * attribute_bx + cu2 * attribute_cx) * inverse_area,
            v_dx: (av2 * attribute_ax + bv2 * attribute_bx + cv2 * attribute_cx) * inverse_area,
            q_dx,
            u_dy: (au2 * attribute_ay + bu2 * attribute_by + cu2 * attribute_cy) * inverse_area,
            v_dy: (av2 * attribute_ay + bv2 * attribute_by + cv2 * attribute_cy) * inverse_area,
            q_dy,
        };
        let lighting = match &invariants.vertex_lighting {
            Some(lighting) => lighting.clone(),
            None => {
                let positions = [ia.world_position, ib.world_position, ic.world_position];
                let normals = [ia.world_normal, ib.world_normal, ic.world_normal];
                let culled = cull_triangle_lights(&self.fragment_lighting(batch), &positions)?;
                crate::cpu_lighting::CpuTriangleLighting {
                    parameters: culled.parameters,
                    depth: culled.depth,
                    positions,
                    normals,
                }
            }
        };
        Ok(Some(TriangleSetup {
            fog_depth_scale: if batch.fog.is_some() {
                ia.fog_depth_scale
            } else {
                1.0
            },
            fog: batch.fog.clone(),
            luminance_alpha: batch.texture_effect.is_some(),
            lighting,
            min_x,
            max_x,
            min_y,
            max_y,
            inverse_area,
            depth_near,
            depth_far,
            edge_ax,
            edge_ay,
            edge_ac,
            edge_bx,
            edge_by,
            edge_bc,
            edge_cx,
            edge_cy,
            edge_cc,
            attribute_ax,
            attribute_ay,
            attribute_ac,
            attribute_bx,
            attribute_by,
            attribute_bc,
            attribute_cx,
            attribute_cy,
            attribute_cc,
            az,
            bz,
            cz,
            polygon_depth_offset,
            plane_depth,
            aiw,
            biw,
            ciw,
            au,
            bu,
            cu,
            av,
            bv,
            cv,
            au2,
            bu2,
            cu2,
            av2,
            bv2,
            cv2,
            ar: ia.r,
            br: ib.r,
            cr: ic.r,
            ag: ia.g,
            bg: ib.g,
            cg: ic.g,
            ab: ia.b,
            bb: ib.b,
            cb: ic.b,
            aa: ia.a,
            ba: ib.a,
            ca: ic.a,
            edge_a_inclusive,
            edge_b_inclusive,
            edge_c_inclusive,
            white,
            depth_write: state.depth_write,
            stencil_enabled: self.stencil_enabled,
            color_write: self.color_write,
            texture_consumed: invariants.texture_consumed,
            primary_alpha: invariants.primary_alpha,
            secondary_alpha: invariants.secondary_alpha,
            constant_depth,
            width: self.width as i64,
            height: self.height as i64,
            blend_source: state.blend_source,
            blend_destination: state.blend_destination,
            alpha_bits: self.alpha_bits,
            blending: invariants.blending,
            depth_test: state.depth_test,
            alpha_test: state.alpha_test,
            secondary_environment: invariants.secondary_environment,
            texture: texture.clone(),
            secondary_texture: secondary.clone(),
            derivative,
            secondary_derivative,
            stencil_function: match self.stencil_function {
                StencilFunction::Always => crate::triangle_kernel::StencilFunction::Always,
                StencilFunction::Nonzero => crate::triangle_kernel::StencilFunction::Nonzero,
            },
            stencil_compare_mask: self.stencil_compare_mask,
            stencil_write_mask: self.stencil_write_mask,
            stencil_maximum: self.stencil_maximum as u32,
            stencil_depth_fail: match self.stencil_depth_fail {
                StencilOperation::Keep => crate::triangle_kernel::StencilOperation::Keep,
                StencilOperation::Increment => crate::triangle_kernel::StencilOperation::Increment,
                StencilOperation::Decrement => crate::triangle_kernel::StencilOperation::Decrement,
            },
            stencil_depth_pass: match self.stencil_depth_pass {
                StencilOperation::Keep => crate::triangle_kernel::StencilOperation::Keep,
                StencilOperation::Increment => crate::triangle_kernel::StencilOperation::Increment,
                StencilOperation::Decrement => crate::triangle_kernel::StencilOperation::Decrement,
            },
        }))
    }

    /// Clip, project, and push triangle setups into `out` without rasterizing yet
    /// (for zero-serialization multi-threaded batch dispatch).
    #[allow(clippy::too_many_arguments)]
    fn collect_triangle_setups(
        &mut self,
        a: CpuVertex,
        b: CpuVertex,
        c: CpuVertex,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
        invariants: &BatchSetupConstants,
    ) -> Result<(), String> {
        let original = [a, b, c];
        let mut magnitude = 0.0f64;
        if batch.fog.is_some() {
            for vertex in &original {
                let p = vertex.position;
                magnitude = magnitude
                    .max((p.x as f64).abs())
                    .max((p.y as f64).abs())
                    .max((p.z as f64).abs())
                    .max((p.w as f64).abs());
            }
        }
        let fog_scale = if magnitude > f64::MAX / 4.0 {
            magnitude
        } else {
            1.0
        };
        let clipped = clip_polygon_stack(&original, self.clip_plane);
        let polygon = clipped.as_slice();
        let Some(first) = polygon.first() else {
            return Ok(());
        };
        if self.polygon_mode == PolygonMode::Line {
            return self.draw_polygon_outline(polygon, batch, texture, secondary);
        }
        let mut interpolation: Option<[ScreenVertex; 3]> = None;
        if original.iter().all(|vertex| {
            let p = vertex.position;
            (p.w as f64) > 0.0 && (p.z as f64) >= -(p.w as f64) && (p.z as f64) <= (p.w as f64)
        }) && original.iter().any(|vertex| {
            let p = vertex.position;
            (p.x as f64).abs() > (p.w as f64) || (p.y as f64).abs() > (p.w as f64)
        }) {
            let scale = (original[0].position.w as f64)
                .min(original[1].position.w as f64)
                .min(original[2].position.w as f64);
            let projected = [
                project(&original[0], self.viewport, scale, self.subpixel_scale, 1.0),
                project(&original[1], self.viewport, scale, self.subpixel_scale, 1.0),
                project(&original[2], self.viewport, scale, self.subpixel_scale, 1.0),
            ];
            let area = edge(&projected[0], &projected[1], projected[2].x, projected[2].y);
            if area.is_finite() && area != 0.0 {
                interpolation = Some(projected);
            } else if area == 0.0 {
                return Ok(());
            }
        }
        for index in 1..polygon.len().saturating_sub(1) {
            let (second, third) = (polygon[index], polygon[index + 1]);
            let w_scale = (first.position.w as f64)
                .min(second.position.w as f64)
                .min(third.position.w as f64);
            let (pf, ps, pt) = (
                project(
                    first,
                    self.viewport,
                    w_scale,
                    self.subpixel_scale,
                    fog_scale,
                ),
                project(
                    &second,
                    self.viewport,
                    w_scale,
                    self.subpixel_scale,
                    fog_scale,
                ),
                project(
                    &third,
                    self.viewport,
                    w_scale,
                    self.subpixel_scale,
                    fog_scale,
                ),
            );
            if let Some(setup) = self.build_triangle_setup(
                pf,
                ps,
                pt,
                batch,
                texture,
                secondary,
                interpolation.as_ref(),
                invariants,
            )? {
                self.batch_setups.push(setup);
            }
        }
        Ok(())
    }

    /// `drawBatch`: collects triangle setups into reusable `self.batch_setups`
    /// and dispatches zero-serialization multi-threaded band rasterization across CPU cores (Items 7–9).
    pub fn draw_batch(
        &mut self,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
    ) -> Result<(), String> {
        self.assert_open()?;
        if batch.indices.is_empty() {
            return Ok(());
        }
        if let BatchPrimitive::Lines { line_width } = &*batch.primitive {
            // `validate_batch` gates the width; 1.0 mirrors TS's field.
            let width = line_width.unwrap_or(1.0);
            let mut offset = 0;
            while offset + 2 <= batch.indices.len() {
                let (a, b) = (
                    indexed_vertex(batch, offset)?,
                    indexed_vertex(batch, offset + 1)?,
                );
                self.draw_line(a, b, width, batch, texture, secondary)?;
                offset += 2;
            }
            return Ok(());
        }
        let invariants = self.batch_setup_constants(batch, texture, secondary);
        self.batch_setups.clear();
        let mut offset = 0;
        while offset + 3 <= batch.indices.len() {
            let (a, b, c) = (
                indexed_vertex(batch, offset)?,
                indexed_vertex(batch, offset + 1)?,
                indexed_vertex(batch, offset + 2)?,
            );
            self.collect_triangle_setups(a, b, c, batch, texture, secondary, &invariants)?;
            offset += 3;
        }
        if !self.batch_setups.is_empty() {
            run_triangle_batch_parallel(
                &self.batch_setups,
                &mut self.framebuffer,
                &mut self.sampled,
            )?;
        }
        Ok(())
    }

    /// `drawLine` in `render/cpu/rasterizer.ts` (portal-plane clip).
    pub fn draw_line(
        &mut self,
        a: CpuVertex,
        b: CpuVertex,
        width: f64,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
    ) -> Result<(), String> {
        self.assert_open()?;
        let (mut a, mut b) = (a, b);
        if let Some(plane_vec) = self.clip_plane {
            let plane = ClipPlane::Custom(plane_vec);
            let (da, db) = (plane_distance(&a, plane), plane_distance(&b, plane));
            if da < 0.0 && db < 0.0 {
                return Ok(());
            }
            if da < 0.0 {
                a = intersect(&a, &b, da, db, plane);
            } else if db < 0.0 {
                b = intersect(&b, &a, db, da, plane);
            }
        }
        self.rasterize_line(a, b, width, batch, texture, secondary)
    }

    /// `rasterizeLine` in `render/cpu/rasterizer.ts`.
    pub fn rasterize_line(
        &mut self,
        a: CpuVertex,
        b: CpuVertex,
        width: f64,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
    ) -> Result<(), String> {
        self.assert_open()?;
        let (vx, vy) = (self.viewport.x, self.viewport.y);
        let (vw, vh) = (self.viewport.width, self.viewport.height);
        let scissor = crate::cpu_lines::LineScissor {
            min_x: (0.0f64.max(-vx)) as i32,
            min_y: (0.0f64.max(-vy)) as i32,
            max_x: ((vw - 1.0).min(self.width as f64 - 1.0 - vx)) as i32,
            max_y: ((vh - 1.0).min(self.height as f64 - 1.0 - vy)) as i32,
        };
        let mut error: Option<String> = None;
        let mut emit = |mut fragment: crate::cpu_lines::LineFragment| {
            if error.is_some() {
                return;
            }
            fragment.x += vx as i32;
            fragment.y += vy as i32;
            if fragment.x < 0
                || fragment.x >= self.width as i32
                || fragment.y < 0
                || fragment.y >= self.height as i32
            {
                return;
            }
            if let Err(e) = self.line_fragment(fragment, batch, texture, secondary) {
                error = Some(e);
            }
        };
        crate::cpu_lines::rasterize_aliased_line(
            &a, &b, vw as i32, vh as i32, width, &scissor, &mut emit,
        );
        if let Some(error) = error {
            return Err(error);
        }
        Ok(())
    }

    /// `lineFragment` in `render/cpu/rasterizer.ts`.
    pub fn line_fragment(
        &mut self,
        fragment: crate::cpu_lines::LineFragment,
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
    ) -> Result<(), String> {
        self.assert_open()?;
        let state = batch.state;
        let index = (fragment.y as usize) * self.width + fragment.x as usize;
        let Some(previous_depth) = self.framebuffer.depth.get(index).copied() else {
            return Err(range_error("Line fragment outside framebuffer"));
        };
        let (near, far) = (clamp(state.depth_range[0]), clamp(state.depth_range[1]));
        let depth = (clamp(fragment.depth) * (far - near) + near) as f32;
        let depth_passed = !((state.depth_test == crate::submissions::DepthTest::LessEqual
            && depth > previous_depth)
            || (state.depth_test == crate::submissions::DepthTest::Equal
                && depth != previous_depth));
        if !depth_passed && !self.stencil_enabled {
            return Ok(());
        }
        let texture_consumed =
            self.color_write || state.alpha_test != crate::submissions::AlphaTest::None;
        let (mut r, mut g, mut b, mut alpha) = (
            clamp(fragment.color.x as f64),
            clamp(fragment.color.y as f64),
            clamp(fragment.color.z as f64),
            clamp(fragment.color.w as f64),
        );
        let vertex_color = Vec4 {
            x: r as f32,
            y: g as f32,
            z: b as f32,
            w: alpha as f32,
        };
        let has_alpha = |texture: &BoundTexture| match texture {
            BoundTexture::Uploaded(uploaded) => texture_has_alpha(uploaded.internal_format),
            BoundTexture::Constant(constant) => texture_has_alpha(constant.internal_format),
            BoundTexture::Incomplete => false,
        };
        let mut texel = Sample {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        if texture_consumed && !matches!(texture, BoundTexture::Incomplete) {
            crate::triangle_kernel::sample_line_bound(
                texture,
                fragment.tex_coord,
                &fragment.tex_coord_derivative,
                &mut self.sampled,
            )?;
            texel.a = if has_alpha(texture) {
                self.sampled.a
            } else {
                1.0
            };
            if batch.texture_effect.is_some() {
                let modulation = ((self.sampled.r + self.sampled.g + self.sampled.b) / 3.0) * alpha;
                self.sampled.r *= modulation;
                self.sampled.g *= modulation;
                self.sampled.b *= modulation;
                texel.r = self.sampled.r;
                texel.g = self.sampled.g;
                texel.b = self.sampled.b;
            }
            r *= self.sampled.r;
            g *= self.sampled.g;
            b *= self.sampled.b;
            if has_alpha(texture) {
                alpha *= self.sampled.a;
            }
        }
        if texture_consumed && !matches!(batch.lighting, BatchLighting::Vertex) {
            let result = crate::cpu_lighting::shade_q2_fragment(
                &self.fragment_lighting(batch),
                fragment.world_position,
                fragment.world_normal,
                vertex_color,
                &texel,
            )?;
            r = result.r;
            g = result.g;
            b = result.b;
            alpha = result.a;
        }
        if texture_consumed
            && matches!(batch.texturing, BatchTexturing::Pair { .. })
            && !matches!(secondary, BoundTexture::Incomplete)
        {
            crate::triangle_kernel::sample_line_bound(
                secondary,
                fragment.tex_coord2,
                &fragment.tex_coord2_derivative,
                &mut self.sampled,
            )?;
            let BatchTexturing::Pair { second, .. } = &batch.texturing else {
                unreachable!("pair checked above");
            };
            let environment = match second.environment {
                BlendEnvironment::Modulate => crate::triangle_kernel::TextureEnvironment::Modulate,
                BlendEnvironment::Add => crate::triangle_kernel::TextureEnvironment::Add,
                BlendEnvironment::Replace => crate::triangle_kernel::TextureEnvironment::Replace,
            };
            r = crate::triangle_kernel::texture_color(r, self.sampled.r, environment);
            g = crate::triangle_kernel::texture_color(g, self.sampled.g, environment);
            b = crate::triangle_kernel::texture_color(b, self.sampled.b, environment);
            if has_alpha(secondary) {
                alpha = if environment == crate::triangle_kernel::TextureEnvironment::Replace {
                    self.sampled.a
                } else {
                    alpha * self.sampled.a
                };
            }
        }
        if let Some(fog) = &batch.fog {
            let (amount, effect, color) = match fog {
                crate::submissions::BatchFog::Constant { color, amount } => {
                    (*amount, crate::submissions::FogEffect::Color, *color)
                }
                crate::submissions::BatchFog::Exp2 {
                    effect,
                    color,
                    density,
                } => {
                    let d = (density * fragment.eye_depth) / 64.0;
                    (
                        1.0 - (-(d * d)).exp(),
                        effect.unwrap_or(crate::submissions::FogEffect::Color),
                        *color,
                    )
                }
            };
            if effect != crate::submissions::FogEffect::None {
                r = clamp(r);
                g = clamp(g);
                b = clamp(b);
            }
            if effect == crate::submissions::FogEffect::Color {
                r += (color.x as f64 - r) * amount;
                g += (color.y as f64 - g) * amount;
                b += (color.z as f64 - b) * amount;
            }
            if matches!(
                effect,
                crate::submissions::FogEffect::Rgb | crate::submissions::FogEffect::Rgba
            ) {
                r *= 1.0 - amount;
                g *= 1.0 - amount;
                b *= 1.0 - amount;
            }
            if matches!(
                effect,
                crate::submissions::FogEffect::Alpha | crate::submissions::FogEffect::Rgba
            ) {
                alpha *= 1.0 - amount;
            }
            if effect == crate::submissions::FogEffect::Overlay {
                r = color.x as f64;
                g = color.y as f64;
                b = color.z as f64;
                alpha *= amount;
            }
        }
        if !crate::triangle_kernel::passes_alpha(alpha, state.alpha_test) {
            return Ok(());
        }
        if self.stencil_enabled {
            let passed = crate::triangle_kernel::stencil_fragment(
                &mut self.framebuffer.stencil,
                index,
                depth_passed,
                match self.stencil_function {
                    StencilFunction::Always => crate::triangle_kernel::StencilFunction::Always,
                    StencilFunction::Nonzero => crate::triangle_kernel::StencilFunction::Nonzero,
                },
                self.stencil_compare_mask,
                self.stencil_write_mask,
                self.stencil_maximum as u32,
                match self.stencil_depth_fail {
                    StencilOperation::Keep => crate::triangle_kernel::StencilOperation::Keep,
                    StencilOperation::Increment => {
                        crate::triangle_kernel::StencilOperation::Increment
                    }
                    StencilOperation::Decrement => {
                        crate::triangle_kernel::StencilOperation::Decrement
                    }
                },
                match self.stencil_depth_pass {
                    StencilOperation::Keep => crate::triangle_kernel::StencilOperation::Keep,
                    StencilOperation::Increment => {
                        crate::triangle_kernel::StencilOperation::Increment
                    }
                    StencilOperation::Decrement => {
                        crate::triangle_kernel::StencilOperation::Decrement
                    }
                },
            )?;
            if !passed {
                return Ok(());
            }
        }
        if !self.color_write {
            return Ok(());
        }
        let Some(destination) = self.framebuffer.color_words.get(index).copied() else {
            return Err(range_error("Line fragment outside color buffer"));
        };
        let words = destination as u32;
        let (dr, dg, db) = (
            (words & 0xff) as f64 / 255.0,
            ((words >> 8) & 0xff) as f64 / 255.0,
            ((words >> 16) & 0xff) as f64 / 255.0,
        );
        let da = if self.alpha_bits == 0 {
            1.0
        } else {
            ((words >> 24) & 0xff) as f64 / 255.0
        };
        let (r, g, b, alpha) = (clamp(r), clamp(g), clamp(b), clamp(alpha));
        let offset = index * 4;
        let blend = |source: f64, destination: f64, alpha_channel: bool| {
            crate::triangle_kernel::blend(
                source,
                destination,
                alpha,
                da,
                state.blend_source,
                state.blend_destination,
                alpha_channel,
            ) as u8
        };
        self.framebuffer.pixels[offset] = blend(r, dr, false);
        self.framebuffer.pixels[offset + 1] = blend(g, dg, false);
        self.framebuffer.pixels[offset + 2] = blend(b, db, false);
        self.framebuffer.pixels[offset + 3] = if self.alpha_bits == 0 {
            255
        } else {
            blend(alpha, da, true)
        };
        self.framebuffer.sync_words_to_pixels();
        if state.depth_write {
            self.framebuffer.depth[index] = depth;
        }
        Ok(())
    }

    /// `drawPolygonOutline` in `render/cpu/rasterizer.ts`.
    pub fn draw_polygon_outline(
        &mut self,
        polygon: &[CpuVertex],
        batch: &DrawBatch,
        texture: &BoundTexture,
        secondary: &BoundTexture,
    ) -> Result<(), String> {
        self.assert_open()?;
        let Some(first) = polygon.first().copied() else {
            return Ok(());
        };
        let projected: Vec<ScreenVertex> = polygon
            .iter()
            .map(|vertex| project(vertex, self.viewport, 1.0, self.subpixel_scale, 1.0))
            .collect();
        let Some(mut previous) = projected.last().copied() else {
            return Ok(());
        };
        let mut area = 0.0;
        for current in &projected {
            area += previous.x * current.y - previous.y * current.x;
            previous = *current;
        }
        if !area.is_finite()
            || (batch.state.cull == CullMode::Back && area >= 0.0)
            || (batch.state.cull == CullMode::Front && area < 0.0)
        {
            return Ok(());
        }
        let mut edge_start = first;
        for index in 1..=polygon.len() {
            let edge_end = if index == polygon.len() {
                first
            } else {
                polygon[index]
            };
            self.rasterize_line(
                edge_start,
                edge_end,
                self.line_width,
                batch,
                texture,
                secondary,
            )?;
            edge_start = edge_end;
        }
        Ok(())
    }

    /// `bandCount` in `render/cpu/row-worker.ts` (`Math.ceil(height /
    /// bandRows)` with `bandRows` floored at one).
    pub fn row_band_count(height: usize, band_rows: usize) -> usize {
        let band_rows = band_rows.max(1);
        height.div_ceil(band_rows)
    }

    /// Row-parallel job dispatch in `render/cpu/row-worker.ts` (serial
    /// band loop): each setup is rasterized once per disjoint row band.
    /// `run_triangle_rows` with `Some` bounds is the kernel's
    /// `runWorkerTriangleRows`; the union of bands equals the serial
    /// call, so output matches the serial path pixel for pixel.
    pub fn run_row_bands(
        setups: &mut [TriangleSetup],
        framebuffer: &mut Framebuffer,
        sampled: &mut Sample,
        height: usize,
        band_rows: usize,
    ) -> Result<(), String> {
        let band_rows = band_rows.max(1);
        let band_count = Self::row_band_count(height, band_rows);
        for band in 0..band_count {
            let first_y = (band * band_rows) as i64;
            let last_y = ((band * band_rows + band_rows - 1).min(height.saturating_sub(1))) as i64;
            for setup in setups.iter_mut() {
                run_triangle_rows(setup, framebuffer, sampled, Some(first_y), Some(last_y))?;
            }
        }
        Ok(())
    }

    /// `draw` in `render/cpu/rasterizer.ts` (triangle path; texture-unit
    /// state machine simplified to one pass — phase ordering is only
    /// observable through external prepares, which do not exist yet).
    pub fn draw(&mut self, batch: &DrawBatch) -> Result<(), String> {
        self.assert_open()?;
        let batch = snapshot_batch(batch, self.view_projection.as_ref())?;
        validate_batch(&batch)?;
        self.retained_state = batch.state;
        self.polygon_mode = PolygonMode::Fill;
        self.images.bind(0, &batch.texture)?;
        let secondary = match &batch.texturing {
            BatchTexturing::Pair { second, .. } => {
                self.images.bind(1, &second.binding)?;
                self.images.bound(1)
            }
            BatchTexturing::Single { .. } => BoundTexture::Incomplete,
        };
        let texture = self.images.bound(0);
        self.draw_batch(&batch, &texture, &secondary)?;
        Ok(())
    }
}

impl crate::cpu_commands::CpuBackend for SoftwareRenderer {
    fn owner(&self) -> &RendererResourceOwner {
        &self.owner
    }

    fn width(&self) -> u32 {
        self.width as u32
    }

    fn height(&self) -> u32 {
        self.height as u32
    }

    fn draw(&mut self, batch: &DrawBatch) -> Result<(), String> {
        self.draw(batch)
    }

    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn crate::cpu_commands::CpuBackend) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut inner = |renderer: &mut SoftwareRenderer| -> Result<(), String> {
            draw(renderer as &mut dyn crate::cpu_commands::CpuBackend)
        };
        self.with_object_opacity(opacity, &mut inner)
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) -> Result<(), String> {
        self.draw_immediate(operation)
    }

    fn apply_image_resource(
        &mut self,
        operation: &crate::resources::ImageResourceOperation,
    ) -> Result<(), String> {
        self.apply_image_resource(operation)
    }

    fn select_draw_buffer(
        &mut self,
        buffer: RendererDrawBuffer,
        clear: bool,
    ) -> Result<(), String> {
        self.select_draw_buffer(buffer, clear)
    }

    fn draw_stretch_pic(
        &mut self,
        image: &crate::submissions::RendererImage,
        rect: &Rect,
        uv: (f64, f64, f64, f64),
        color: Vec4,
    ) -> Result<(), String> {
        self.draw_stretch_pic(image, rect, uv, color)
    }

    fn begin_view(&mut self, view: &crate::execution::RenderViewState) -> Result<(), String> {
        self.begin_view(view)
    }

    fn finish(&mut self) -> Result<(), String> {
        self.finish()
    }

    fn close(&mut self) {
        self.close()
    }

    fn pixels(&self) -> &Framebuffer {
        &self.framebuffer
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;
    use crate::resources::{
        rgba_image, ImageLevel, MediaClock, SceneImageRegistry, TextureFilter, TextureSampling,
    };
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn cpu_resize_preserves_uploaded_textures_and_gamma() {
        let owner = Rc::new(RendererResourceOwner {
            session: create_identity_owner("cpu-resize-test").session().clone(),
            generation: 0,
        });
        let registry = SceneImageRegistry::new(owner.clone(), MediaClock::system());
        let img = registry
            .register(
                "*test-tex",
                rgba_image(ImageLevel {
                    width: 2,
                    height: 2,
                    pixels: vec![255; 16],
                }),
                TextureSampling {
                    filter: TextureFilter::Nearest,
                    wrap_repeat: false,
                },
                None,
            )
            .expect("register test texture");
        let mut cpu = SoftwareRenderer::new(64, 48, owner, 8, 8, 0).expect("cpu renderer");
        cpu.set_output_gamma(1.25).expect("set gamma");
        for op in registry.drain_operations().expect("drain ops") {
            cpu.apply_image_resource(&op).expect("upload op");
        }
        assert_eq!(cpu.image_dimensions(img.ordinal as u32), Some((2, 2)));

        // Resize must keep all uploaded textures intact and update output dimensions.
        cpu.resize(128, 96).expect("resize cpu renderer");
        assert_eq!(cpu.image_dimensions(img.ordinal as u32), Some((2, 2)));
        assert_eq!(cpu.pixels().len(), 128 * 96 * 4);
        assert_eq!(cpu.viewport().width, 128.0);
        assert_eq!(cpu.viewport().height, 96.0);
        cpu.finish().expect("finish after resize");
    }
}
