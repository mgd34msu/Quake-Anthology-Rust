// SPDX-License-Identifier: GPL-2.0-or-later
//! OpenGL renderer translation surface.
//! Port of `src/render/gl/renderer.ts` (validation, opacity planning,
//! prepared-draw phase machine, immediate-op CPU gates and the
//! [`GlRenderer`] backend emitting an ordered [`GlCommand`] stream
//! through [`GlDevice`] from a scene submission).

use crate::execution::{PreparedBackendDraw, RenderViewState, RendererBackend, RendererDrawBuffer};
use crate::gl::{GlCommand, GlDevice, GlDeviceTextureAdapter, RecordingGlDevice};
use crate::gl_buffers::{GeometryArrays, GeometryBuffer};
use crate::gl_depth_atlas::DepthAtlasTarget;
use crate::gl_fog::Q2FogPass;
use crate::gl_object_opacity::{GlObjectOpacity, Precision};
use crate::gl_output_gamma::GlOutputGamma;
use crate::gl_programs::StageProgram;
use crate::gl_textures::GlTextures;
use crate::resources::{ImageResourceOperation, RendererResourceOwner};
use crate::submissions::{
    AlphaTest, BatchLighting, BatchSpace, BatchTexturing, BlendEnvironment, BlendFactor, CullMode,
    DepthTest, DrawBatch, Rect, RenderOperation, RenderState, ShadowVolume, SkyStripVertex,
};
use crate::submissions::{RendererImage as SubmissionImage, TextureBinding};
use quake_contracts::math::{Mat4, Vec4};
use std::cell::RefCell;
use std::rc::Rc;

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

fn is_int32(value: f64) -> bool {
    value.is_finite()
        && value == value.trunc()
        && (-2_147_483_648.0..=2_147_483_647.0).contains(&value)
}

/// `gl_finite32` from `render/gl/renderer.ts` (`finite32` — the float32
/// overflow midpoint test, finite and strictly below the midpoint).
pub fn finite32(v: f64) -> bool {
    v.is_finite() && (v as f32).is_finite() && v.abs() < 3.402_823_567_797_336_6e38
}

/// Validated viewport (`beginView` in `render/gl/renderer.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlViewport {
    pub x: i64,
    pub bottom: i64,
    pub width: u32,
    pub height: u32,
}

/// `beginView` validation from `render/gl/renderer.ts` (the GL calls
/// that follow are staged out).
pub fn begin_view_plan(view: &RenderViewState, height: u32) -> Result<GlViewport, String> {
    let (x, y, width, vv_height) = (
        view.viewport.x,
        view.viewport.y,
        view.viewport.width,
        view.viewport.height,
    );
    let bottom = height as f64 - y - vv_height;
    if !(is_int32(x) && is_int32(y) && is_int32(width) && is_int32(vv_height) && is_int32(bottom))
        || width < 1.0
        || vv_height < 1.0
    {
        return Err(range_error(
            "OpenGL viewport requires positive int32 dimensions",
        ));
    }
    if view
        .view_projection
        .is_some_and(|matrix| !matrix.iter().all(|v| v.is_finite()))
    {
        return Err(range_error("OpenGL view projection must be finite"));
    }
    if view.clip_plane.is_some_and(|plane| {
        !(plane.x.is_finite() && plane.y.is_finite() && plane.z.is_finite() && plane.w.is_finite())
    }) {
        return Err(range_error("OpenGL clip plane must be finite"));
    }
    if let Some(depth) = view.clear_depth {
        let color_ok = view.clear_color.is_none_or(|color| {
            color.x.is_finite()
                && color.y.is_finite()
                && color.z.is_finite()
                && color.w.is_finite()
                && finite32(color.x as f64)
                && finite32(color.y as f64)
                && finite32(color.z as f64)
                && finite32(color.w as f64)
        });
        if !depth.is_finite() || !color_ok {
            return Err(range_error("OpenGL clear values must be finite"));
        }
    }
    Ok(GlViewport {
        x: x as i64,
        bottom: bottom as i64,
        width: width as u32,
        height: vv_height as u32,
    })
}

/// `withObjectOpacity` argument validation from
/// `render/gl/renderer.ts` (the FBO wiring is staged out).
pub fn validate_object_opacity(opacity: f64, already_active: bool) -> Result<(), String> {
    if !opacity.is_finite() || opacity < 0.0 || opacity > 1.0 {
        return Err(range_error("Object opacity must be in 0..1"));
    }
    if already_active {
        return Err("Nested OpenGL object opacity is unsupported".to_string());
    }
    Ok(())
}

/// Composite scissor rectangle from `GlObjectOpacity.composite`
/// (`render/gl/object-opacity.ts` lines 228-233).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompositeRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

pub fn composite_rect(
    viewport: Rect,
    scissor: [i64; 4],
    width: u32,
    height: u32,
    clipped: bool,
) -> CompositeRect {
    let (width, height) = (width as f64, height as f64);
    let x = 0.0f64
        .max(viewport.x)
        .max(if clipped { scissor[0] as f64 } else { 0.0 });
    let y = 0.0f64
        .max(viewport.y)
        .max(if clipped { scissor[1] as f64 } else { 0.0 });
    let right = width.min(viewport.x + viewport.width).min(if clipped {
        scissor[0] as f64 + scissor[2] as f64
    } else {
        width
    });
    let top = height.min(viewport.y + viewport.height).min(if clipped {
        scissor[1] as f64 + scissor[3] as f64
    } else {
        height
    });
    CompositeRect {
        x: x as i64,
        y: y as i64,
        width: (right - x).max(0.0) as i64,
        height: (top - y).max(0.0) as i64,
    }
}

/// Prepared-draw phase (`prepareGeometry` in `render/gl/renderer.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreparePhase {
    Prepared,
    Active,
    Drawn,
    Cleaned,
}

/// `begin` phase transitions and their errors.
pub fn check_phase_begin(phase: PreparePhase, active_exists: bool) -> Result<(), String> {
    if phase != PreparePhase::Prepared || active_exists {
        return Err("OpenGL prepared draw is already active".to_string());
    }
    Ok(())
}

/// `applyTexture` phase transitions and their errors.
pub fn check_phase_apply(
    phase: PreparePhase,
    unit: usize,
    next_unit: usize,
    paired: bool,
) -> Result<(), String> {
    if phase != PreparePhase::Active || unit != next_unit || unit > 1 || (unit == 1 && !paired) {
        return Err("OpenGL prepared texture order is invalid".to_string());
    }
    Ok(())
}

/// `draw` phase transitions and their errors.
pub fn check_phase_draw(phase: PreparePhase, next_unit: usize, paired: bool) -> Result<(), String> {
    if phase != PreparePhase::Active || next_unit != if paired { 2 } else { 1 } {
        return Err("OpenGL prepared draw has unapplied texture slots".to_string());
    }
    Ok(())
}

/// `drawImmediate` fog/atlas interruption guards.
pub fn check_immediate_guard(op_kind: &str, active_exists: bool) -> Result<(), String> {
    if active_exists {
        return Err(match op_kind {
            "q2-fog" => "OpenGL fog cannot interrupt a prepared draw",
            "depth-atlas" => "OpenGL depth atlas cannot interrupt a prepared draw",
            _ => "OpenGL operation cannot interrupt a prepared draw",
        }
        .to_string());
    }
    Ok(())
}

/// `sky-side` strip validation from `drawImmediate`.
pub fn validate_sky_strip(strip: &[SkyStripVertex]) -> Result<(), String> {
    if strip.len() < 2 || !strip.len().is_multiple_of(2) {
        return Err(range_error("OpenGL sky strips require paired row vertices"));
    }
    for vertex in strip {
        let finite = vertex.position.x.is_finite()
            && vertex.position.y.is_finite()
            && vertex.position.z.is_finite()
            && vertex.position.w.is_finite()
            && vertex.tex_coord.x.is_finite()
            && vertex.tex_coord.y.is_finite();
        if !finite {
            return Err(range_error("OpenGL sky vertices must be finite"));
        }
    }
    Ok(())
}

/// `shadow-volume` argument validation from `drawImmediate`.
pub fn validate_shadow_volume(volume: &ShadowVolume) -> Result<(), String> {
    for position in &volume.positions {
        if !(finite32(position.x as f64)
            && finite32(position.y as f64)
            && finite32(position.z as f64)
            && finite32(position.w as f64))
        {
            return Err(range_error("OpenGL shadow positions must be finite"));
        }
    }
    for index in &volume.indices {
        if (*index as usize) >= volume.positions.len() || *index > 0x7fff_ffff {
            return Err(range_error("OpenGL shadow vertex index is invalid"));
        }
    }
    if !volume.indices.len().is_multiple_of(3) {
        return Err(range_error("OpenGL shadow triangles are incomplete"));
    }
    Ok(())
}

/// `shadow-finish` position validation from `drawImmediate`.
pub fn validate_shadow_finish(positions: &[Vec4]) -> Result<(), String> {
    for position in positions {
        if !(finite32(position.x as f64)
            && finite32(position.y as f64)
            && finite32(position.z as f64)
            && finite32(position.w as f64))
        {
            return Err(range_error("OpenGL shadow positions must be finite"));
        }
    }
    Ok(())
}

/// Stencil gate shared by both shadow arms (`stencilBits < 4` draws nothing).
pub fn shadow_draws(stencil_bits: u32) -> bool {
    stencil_bits >= 4
}

/// `readPixels` row flip (bottom-up GL readback → top-down pixels).
pub fn flip_read_pixels_rows(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut top_down = vec![0u8; pixels.len()];
    let row_bytes = width * 4;
    for row in 0..height {
        let source = row * row_bytes;
        let destination = (height - row - 1) * row_bytes;
        top_down[destination..destination + row_bytes]
            .copy_from_slice(&pixels[source..source + row_bytes]);
    }
    top_down
}

/// `drawShowImage` rectangle derivation (proportional 512-normed scale,
/// fround storage).
pub fn show_image_rect(
    rect: Rect,
    image: (u32, u32),
    proportional: bool,
) -> Result<(f64, f64, f64, f64), String> {
    let (width, height) = if proportional {
        (
            (rect.width * (image.0 as f64 / 512.0)) as f32,
            (rect.height * (image.1 as f64 / 512.0)) as f32,
        )
    } else {
        (rect.width as f32, rect.height as f32)
    };
    if !(finite32(rect.x)
        && finite32(rect.y)
        && finite32(width as f64)
        && finite32(height as f64)
        && finite32(rect.x + width as f64)
        && finite32(rect.y + height as f64))
    {
        return Err(range_error("OpenGL image grid rectangle must be finite"));
    }
    Ok((rect.x, rect.y, width as f64, height as f64))
}

/// `readStencilOverdraw` destination gate.
pub fn validate_stencil_destination(len: usize, width: u32, height: u32) -> Result<(), String> {
    if len < width as usize * height as usize {
        return Err(range_error("OpenGL stencil destination is too small"));
    }
    Ok(())
}

/// `readDepthPixel` coordinate gate.
pub fn validate_depth_coordinates(x: i64, y: i64, width: u32, height: u32) -> Result<(), String> {
    if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
        return Err(range_error(
            "OpenGL depth coordinates are outside the framebuffer",
        ));
    }
    Ok(())
}

/// `setOutputGamma` prepared-draw interruption guard.
pub fn validate_gamma_not_interrupting(active_exists: bool) -> Result<(), String> {
    if active_exists {
        return Err("OpenGL gamma cannot interrupt a prepared draw".to_string());
    }
    Ok(())
}

/// `state()` destination-blend gate.
pub fn validate_blend_destination(
    destination: crate::submissions::BlendFactor,
) -> Result<(), String> {
    if destination == crate::submissions::BlendFactor::SrcAlphaSaturate {
        return Err(range_error(
            "OpenGL destination blend cannot use source alpha saturate",
        ));
    }
    Ok(())
}

/// `depthRange()` finite gate.
pub fn validate_depth_range(range: [f64; 2]) -> Result<(), String> {
    if !range[0].is_finite() || !range[1].is_finite() {
        return Err(range_error("OpenGL depth range must be finite"));
    }
    Ok(())
}

/// `polygonOffset()` finite gate.
pub fn validate_polygon_offset(offset: (f64, f64)) -> Result<(), String> {
    if !finite32(offset.0) || !finite32(offset.1) {
        return Err(range_error("OpenGL polygon offset must be finite"));
    }
    Ok(())
}

/// `blendFactors` in `render/gl/renderer.ts`.
fn blend_factor_value(factor: BlendFactor) -> u32 {
    match factor {
        BlendFactor::Zero => 0,
        BlendFactor::One => 1,
        BlendFactor::SrcColor => 0x300,
        BlendFactor::OneMinusSrcColor => 0x301,
        BlendFactor::SrcAlpha => 0x302,
        BlendFactor::OneMinusSrcAlpha => 0x303,
        BlendFactor::DstAlpha => 0x304,
        BlendFactor::OneMinusDstAlpha => 0x305,
        BlendFactor::DstColor => 0x306,
        BlendFactor::OneMinusDstColor => 0x307,
        BlendFactor::SrcAlphaSaturate => 0x308,
    }
}

/// `drawBuffers` in `render/gl/renderer.ts`.
fn draw_buffer_value(buffer: RendererDrawBuffer) -> u32 {
    match buffer {
        RendererDrawBuffer::Front => 0x404,
        RendererDrawBuffer::Back => 0x405,
        RendererDrawBuffer::BackLeft => 0x402,
        RendererDrawBuffer::BackRight => 0x403,
    }
}

/// Renderer surface capabilities (`GlRenderer` constructor queries in
/// `render/gl/renderer.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlCapabilities {
    pub stencil_bits: u32,
    pub depth_bits: u32,
    pub color_bits: u32,
    pub alpha_bits: u32,
    pub max_texture_size: u32,
    pub texture_units: u32,
    pub stereo: bool,
}

impl GlCapabilities {
    /// Recording-device defaults: a 24-bit depth/8-bit stencil context
    /// with generous texture limits, no stereo.
    pub fn recording() -> Self {
        Self {
            stencil_bits: 8,
            depth_bits: 24,
            color_bits: 24,
            alpha_bits: 8,
            max_texture_size: 16384,
            texture_units: 8,
            stereo: false,
        }
    }
}

struct GlRendererInner<D: GlDevice = RecordingGlDevice> {
    device: D,
    textures: GlTextures,
    program: StageProgram,
    depth_atlas: Option<DepthAtlasTarget>,
    fog: Option<Q2FogPass>,
    object_opacity: Option<GlObjectOpacity>,
    output_gamma: Option<GlOutputGamma>,
    capabilities: GlCapabilities,
    dimensions: (u32, u32),
    geometry_pool: Option<GeometryBuffer>,
    active_arrays: bool,
    opacity_active: bool,
    draw_buffer: u32,
    alpha_test: AlphaTest,
    texture_unit: Option<u32>,
    matrices_identity: bool,
    view_projection: Option<Mat4>,
    current_cull: Option<CullMode>,
    range_near: Option<f64>,
    range_far: Option<f64>,
    offset_enabled: Option<bool>,
    offset_factor: Option<f64>,
    offset_units: Option<f64>,
    gamma: f64,
    gamma_finished: bool,
    underwater_warp: f32,
    underwater_time: f64,
    closed: bool,
}

impl<D: GlDevice> GlRendererInner<D> {
    fn width(&self) -> u32 {
        self.dimensions.0
    }

    fn height(&self) -> u32 {
        self.dimensions.1
    }

    fn precision(&self) -> Precision {
        Precision {
            depth_bits: self.capabilities.depth_bits,
            stencil_bits: self.capabilities.stencil_bits,
            color_bits: self.capabilities.color_bits,
            alpha_bits: self.capabilities.alpha_bits,
        }
    }

    fn opened(&self) -> Result<(), String> {
        if self.closed {
            return Err("OpenGL renderer is closed".to_string());
        }
        Ok(())
    }

    fn invalidate_state(&mut self) {
        self.texture_unit = None;
        self.matrices_identity = false;
        self.current_cull = None;
        self.range_near = None;
        self.range_far = None;
        self.offset_enabled = None;
        self.offset_factor = None;
        self.offset_units = None;
    }

    fn select_texture(&mut self, unit: u32) {
        if self.texture_unit == Some(unit) {
            return;
        }
        self.texture_unit = None;
        self.device.active_texture(unit);
        self.device.client_active_texture(unit);
        self.texture_unit = Some(unit);
    }

    fn identity_matrices(&mut self) {
        if self.matrices_identity {
            return;
        }
        self.device.matrix_mode(0x1700);
        self.device.load_identity();
        self.device.matrix_mode(0x1701);
        self.device.load_identity();
        self.matrices_identity = true;
    }

    fn world_matrices(&mut self) -> Result<(), String> {
        let projection = self
            .view_projection
            .ok_or_else(|| "OpenGL world-space batch requires a view projection".to_string())?;
        self.device.matrix_mode(0x1701);
        self.device.load_matrix(projection);
        self.device.matrix_mode(0x1700);
        self.device.load_identity();
        self.matrices_identity = false;
        Ok(())
    }

    fn cull(&mut self, cull: CullMode) {
        if self.current_cull == Some(cull) {
            return;
        }
        self.current_cull = None;
        match cull {
            CullMode::None => self.device.disable(0xb44),
            CullMode::Back => {
                self.device.enable(0xb44);
                self.device.cull_face(0x405);
            }
            CullMode::Front => {
                self.device.enable(0xb44);
                self.device.cull_face(0x404);
            }
        }
        self.current_cull = Some(cull);
    }

    fn polygon_offset(&mut self, offset: Option<(f64, f64)>) -> Result<(), String> {
        match offset {
            None => {
                if self.offset_enabled == Some(false) {
                    return Ok(());
                }
                self.offset_enabled = None;
                self.device.disable(0x8037);
                self.offset_enabled = Some(false);
            }
            Some(value) => {
                validate_polygon_offset(value)?;
                if self.offset_enabled == Some(true)
                    && self.offset_factor == Some(value.0)
                    && self.offset_units == Some(value.1)
                {
                    return Ok(());
                }
                self.offset_enabled = None;
                self.device.enable(0x8037);
                self.device.polygon_offset(value.0 as f32, value.1 as f32);
                self.offset_factor = Some(value.0);
                self.offset_units = Some(value.1);
                self.offset_enabled = Some(true);
            }
        }
        Ok(())
    }

    fn depth_range(&mut self, range: [f64; 2]) -> Result<(), String> {
        validate_depth_range(range)?;
        if self.range_near == Some(range[0]) && self.range_far == Some(range[1]) {
            return Ok(());
        }
        self.range_near = None;
        self.range_far = None;
        self.device.depth_range(range[0], range[1]);
        self.range_near = Some(range[0]);
        self.range_far = Some(range[1]);
        Ok(())
    }

    fn state(&mut self, state: &RenderState) -> Result<(), String> {
        validate_blend_destination(state.blend_destination)?;
        self.device.enable(0xb71);
        self.device.depth_func(match state.depth_test {
            DepthTest::LessEqual => 0x203,
            DepthTest::Equal => 0x202,
            DepthTest::Always => 0x207,
        });
        self.device.depth_mask(state.depth_write);
        if state.blend_source == BlendFactor::One && state.blend_destination == BlendFactor::Zero {
            self.device.disable(0xbe2);
        } else {
            self.device.enable(0xbe2);
            self.device.blend_func(
                blend_factor_value(state.blend_source),
                blend_factor_value(state.blend_destination),
            );
        }
        self.device.disable(0xbc0);
        self.alpha_test = state.alpha_test;
        self.cull(state.cull);
        self.depth_range(state.depth_range)?;
        self.polygon_offset(state.polygon_offset)?;
        Ok(())
    }

    fn draw_target(&mut self, rendering: bool) -> Result<(), String> {
        let opacity_bound = match &mut self.object_opacity {
            Some(opacity) if opacity.is_active() => {
                opacity.bind(&mut self.device);
                true
            }
            _ => false,
        };
        if opacity_bound {
            return Ok(());
        }
        let (width, height, max_texture_size) = (
            self.dimensions.0,
            self.dimensions.1,
            self.capabilities.max_texture_size,
        );
        if self.output_gamma.is_none() {
            return Ok(());
        }
        if width > max_texture_size || height > max_texture_size {
            return Err("OpenGL gamma target exceeds maximum texture size".to_string());
        }
        let draw_buffer = self.draw_buffer;
        let GlRendererInner {
            output_gamma,
            device,
            gamma_finished,
            ..
        } = self;
        if let Some(gamma) = output_gamma.as_mut() {
            let changed = gamma.bind(device, draw_buffer, width, height)?;
            if rendering || changed {
                *gamma_finished = false;
            }
        }
        Ok(())
    }

    fn disable_arrays(&mut self) {
        self.device.disable_client_state(0x8074);
        self.device.disable_client_state(0x8076);
        for unit in [3, 2, 1, 0] {
            self.select_texture(unit);
            self.device.disable_client_state(0x8078);
        }
        self.active_arrays = false;
    }

    fn bind_texture(&mut self, binding: &TextureBinding) -> Result<(), String> {
        let GlRendererInner {
            textures, device, ..
        } = self;
        let mut adapter = GlDeviceTextureAdapter(device);
        textures.bind(&mut adapter, binding)
    }

    fn resolve_output(&mut self) -> Result<(), String> {
        if self.output_gamma.is_none() {
            return Ok(());
        }
        validate_gamma_not_interrupting(self.active_arrays)?;
        self.draw_target(false)?;
        if !self.gamma_finished {
            self.invalidate_state();
            let draw_buffer = self.draw_buffer;
            let GlRendererInner {
                output_gamma,
                device,
                gamma_finished,
                ..
            } = self;
            if let Some(pass) = output_gamma.as_mut() {
                let _ = draw_buffer;
                pass.finish(device, draw_buffer);
            }
            *gamma_finished = true;
        } else {
            let draw_buffer = self.draw_buffer;
            let GlRendererInner {
                output_gamma,
                device,
                ..
            } = self;
            if let Some(pass) = output_gamma.as_ref() {
                pass.select_default(device, draw_buffer);
            }
        }
        Ok(())
    }

    fn close_resources(&mut self) {
        if self.closed {
            return;
        }
        self.invalidate_state();
        self.disable_arrays();
        self.geometry_pool = None;
        if let Some(mut pass) = self.output_gamma.take() {
            pass.close(&mut self.device);
        }
        if let Some(mut opacity) = self.object_opacity.take() {
            opacity.destroy(&mut self.device);
        }
        if let Some(mut atlas) = self.depth_atlas.take() {
            atlas.close(&mut self.device);
        }
        if let Some(mut fog) = self.fog.take() {
            fog.close(&mut self.device);
        }
        self.invalidate_state();
        {
            let GlRendererInner {
                textures, device, ..
            } = self;
            let mut adapter = GlDeviceTextureAdapter(device);
            textures.close(&mut adapter);
        }
        for unit in [3, 2, 1, 0] {
            self.select_texture(unit);
            self.device.bind_texture(0);
        }
        {
            let GlRendererInner {
                program, device, ..
            } = self;
            program.close(device);
        }
        self.closed = true;
    }
}

/// `GlRenderer` in `render/gl/renderer.ts`: the `RendererBackend` whose
/// calls drive a [`GlDevice`] (defaulting to [`RecordingGlDevice`], or
/// [`crate::gl_native::NativeGlDevice`] for hardware OpenGL 2.1 rendering).
pub struct GlRenderer<D: GlDevice = RecordingGlDevice> {
    inner: Rc<RefCell<GlRendererInner<D>>>,
}

impl<D: GlDevice> Drop for GlRenderer<D> {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            if !inner.closed {
                inner.close_resources();
            }
        }
    }
}

impl GlRenderer<RecordingGlDevice> {
    /// `new GlRenderer(window, owner)` over the recording device.
    pub fn new(
        owner: Rc<RendererResourceOwner>,
        width: u32,
        height: u32,
        capabilities: GlCapabilities,
    ) -> Result<Self, String> {
        Self::with_device(RecordingGlDevice::new(), owner, width, height, capabilities)
    }

    /// Ordered GL command stream since construction or the last
    /// [`clear_commands`](Self::clear_commands).
    pub fn commands(&self) -> Vec<GlCommand> {
        self.inner.borrow().device.commands().to_vec()
    }

    /// Drop the recorded commands (test harness convenience).
    pub fn clear_commands(&self) {
        self.inner.borrow_mut().device.clear();
    }
}

impl<D: GlDevice + 'static> GlRenderer<D> {
    /// Construct a `GlRenderer` over any [`GlDevice`] (e.g. [`crate::gl_native::NativeGlDevice`]).
    pub fn with_device(
        mut device: D,
        owner: Rc<RendererResourceOwner>,
        width: u32,
        height: u32,
        capabilities: GlCapabilities,
    ) -> Result<Self, String> {
        if capabilities.texture_units < 4
            || capabilities.max_texture_size < 1
            || capabilities.depth_bits < 1
        {
            return Err(
                "OpenGL renderer requires four texture coordinate units and a depth framebuffer"
                    .to_string(),
            );
        }
        let program = StageProgram::new(&mut device)?;
        let textures = GlTextures::new(owner, capabilities.max_texture_size as usize);
        device.front_face(0x901);
        device.shade_model(0x1d01);
        device.polygon_mode(0x408, 0x1b02);
        device.disable(0xb50);
        device.disable(0xb60);
        device.disable(0xbc0);
        device.disable(0xb90);
        device.disable(0x3000);
        device.disable(0x8037);
        device.color_mask(true, true, true, true);
        device.depth_mask(true);
        device.clear_stencil(0);
        device.stencil_mask(0xffff_ffff);
        device.color4f(1.0, 1.0, 1.0, 1.0);
        let mut inner = GlRendererInner {
            device,
            textures,
            program,
            depth_atlas: None,
            fog: None,
            object_opacity: None,
            output_gamma: None,
            capabilities,
            dimensions: (width, height),
            geometry_pool: None,
            active_arrays: false,
            opacity_active: false,
            draw_buffer: 0x405,
            alpha_test: AlphaTest::None,
            texture_unit: None,
            matrices_identity: false,
            view_projection: None,
            current_cull: None,
            range_near: None,
            range_far: None,
            offset_enabled: None,
            offset_factor: None,
            offset_units: None,
            gamma: 1.0,
            gamma_finished: false,
            underwater_warp: 0.0,
            underwater_time: 0.0,
            closed: false,
        };
        inner.disable_arrays();
        inner.identity_matrices();
        Ok(GlRenderer {
            inner: Rc::new(RefCell::new(inner)),
        })
    }

    /// Update drawable dimensions after a window resize.
    pub fn resize(&self, width: u32, height: u32) {
        let mut inner = self.inner.borrow_mut();
        inner.dimensions = (width.max(1), height.max(1));
        inner.invalidate_state();
    }

    /// Execute one draw batch directly without cloning `batch` or allocating fresh vertex arrays.
    pub fn draw_batch(&self, batch: &DrawBatch) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        if inner.active_arrays {
            return Err("OpenGL draw already has active vertex arrays".to_string());
        }
        let mut pool = inner.geometry_pool.take().unwrap_or_default();
        let draw_result = (|| -> Result<(), String> {
            let arrays = pool.pack_scratch(batch)?;
            let (environment, second_binding) = match &batch.texturing {
                BatchTexturing::Single { .. } => (None, None),
                BatchTexturing::Pair { second, .. } => {
                    (Some(second.environment), Some(&second.binding))
                }
            };
            let mode = match &*batch.primitive {
                crate::submissions::BatchPrimitive::Lines { .. } => 1,
                crate::submissions::BatchPrimitive::Triangles => 4,
            };
            let line_width = match &*batch.primitive {
                crate::submissions::BatchPrimitive::Lines { line_width } => {
                    line_width.unwrap_or(1.0)
                }
                crate::submissions::BatchPrimitive::Triangles => 1.0,
            };
            let atlas = match &batch.lighting {
                BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => None,
                BatchLighting::Q2World { atlas, .. } => atlas.as_ref().map(|atlas| atlas.id),
                BatchLighting::Q2ModelShadow { atlas, .. } => Some(atlas.id),
            };
            let atlas_name = match atlas {
                Some(id) => {
                    let record = inner.textures.record_for_ordinal(id as u64)?;
                    if !matches!(
                        record.content,
                        crate::resources::RenderImage::Depth32f { .. }
                    ) {
                        return Err("Q2 shadow atlas requires a depth32f image".to_string());
                    }
                    Some(record.name)
                }
                None => None,
            };
            inner.draw_target(true)?;
            inner.state(&batch.state)?;
            match batch.space {
                BatchSpace::World => inner.world_matrices()?,
                BatchSpace::Clip => inner.identity_matrices(),
            }
            let alpha_test = inner.alpha_test;
            let luminance = batch.texture_effect.is_some();
            {
                let GlRendererInner {
                    program, device, ..
                } = &mut *inner;
                program.use_stage(
                    device,
                    environment,
                    alpha_test,
                    &batch.lighting,
                    luminance,
                    &batch.fog,
                )?;
            }
            inner.active_arrays = true;
            inner.device.enable_client_state(0x8074);
            inner.device.enable_client_state(0x8076);
            if !arrays.positions.is_empty() {
                inner.device.vertex_pointer_data(4, &arrays.positions);
                inner.device.color_pointer_data(&arrays.colors);
            }
            for (unit, data) in [
                (2, arrays.world_positions.as_slice()),
                (3, arrays.normals.as_slice()),
            ] {
                inner.select_texture(unit);
                if !data.is_empty() {
                    inner.device.enable_client_state(0x8078);
                    inner.device.texcoord_pointer_data(3, data);
                } else {
                    inner.device.disable_client_state(0x8078);
                }
            }
            if let Some(name) = atlas_name {
                inner.select_texture(2);
                inner.device.bind_texture(name);
            }
            inner.device.line_width(line_width as f32);
            let outcome = (|| -> Result<(), String> {
                inner.select_texture(0);
                inner.bind_texture(&batch.texture)?;
                inner.device.enable_client_state(0x8078);
                if !arrays.coordinates.is_empty() {
                    inner.device.texcoord_pointer_data(2, &arrays.coordinates);
                }
                if let Some(second) = second_binding {
                    inner.select_texture(1);
                    inner.bind_texture(second)?;
                    inner.device.enable_client_state(0x8078);
                    if !arrays.coordinates2.is_empty() {
                        inner.device.texcoord_pointer_data(2, &arrays.coordinates2);
                    }
                }
                if !arrays.indices.is_empty() {
                    inner.device.draw_elements_data(mode, &arrays.indices);
                }
                Ok(())
            })();
            inner.disable_arrays();
            inner.device.line_width(1.0);
            outcome
        })();
        inner.geometry_pool = Some(pool);
        draw_result
    }

    fn begin_view_inner(&self, view: &RenderViewState) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.invalidate_state();
        inner.opened()?;
        inner.draw_target(true)?;
        let plan = begin_view_plan(view, inner.height())?;
        inner.view_projection = view.view_projection;
        inner.device.viewport(
            plan.x as i32,
            plan.bottom as i32,
            plan.width as i32,
            plan.height as i32,
        );
        inner.device.enable(0xc11);
        inner.device.scissor(
            plan.x as i32,
            plan.bottom as i32,
            plan.width as i32,
            plan.height as i32,
        );
        inner.identity_matrices();
        match view.clip_plane {
            None => inner.device.disable(0x3000),
            Some(plane) => {
                inner.device.clip_plane(
                    0x3000,
                    [
                        plane.x as f64,
                        plane.y as f64,
                        plane.z as f64,
                        plane.w as f64,
                    ],
                );
                inner.device.enable(0x3000);
            }
        }
        if let Some(depth) = view.clear_depth {
            inner.device.depth_mask(true);
            inner.device.clear_depth(depth);
            if let Some(color) = view.clear_color {
                inner.device.clear_color(color.x, color.y, color.z, color.w);
            }
            if view.clear_stencil {
                inner.device.stencil_mask(0xffff_ffff);
                inner.device.clear_stencil(0);
            }
            GlDevice::clear(
                &mut inner.device,
                0x100
                    | if view.clear_color.is_some() {
                        0x4000
                    } else {
                        0
                    }
                    | if view.clear_stencil { 0x400 } else { 0 },
            );
        }
        Ok(())
    }

    fn apply_image_inner(&self, operation: &ImageResourceOperation) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.select_texture(0);
        let previous = inner.device.get_integer(0x8069, 1)[0] as u32;
        let released = match operation {
            ImageResourceOperation::ReleaseImage { image } => {
                Some(inner.textures.name_for_ordinal(image.ordinal)?)
            }
            _ => None,
        };
        let GlRendererInner {
            textures, device, ..
        } = &mut *inner;
        {
            let mut adapter = GlDeviceTextureAdapter(device);
            textures.apply(&mut adapter, operation)?;
        }
        let restore = if released == Some(previous) {
            0
        } else {
            previous
        };
        device.bind_texture(restore);
        Ok(())
    }

    fn select_draw_buffer_inner(
        &self,
        buffer: RendererDrawBuffer,
        clear: bool,
    ) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        if buffer == RendererDrawBuffer::BackRight && !inner.capabilities.stereo {
            return Err("OpenGL stereo draw buffer requires a stereo context".to_string());
        }
        inner.draw_buffer = draw_buffer_value(buffer);
        if inner.output_gamma.is_none() {
            let draw_buffer = inner.draw_buffer;
            inner.device.draw_buffer(draw_buffer);
        } else {
            inner.draw_target(true)?;
        }
        if clear {
            inner.device.clear_color(1.0, 0.0, 0.5, 1.0);
            GlDevice::clear(&mut inner.device, 0x4000 | 0x100);
        }
        Ok(())
    }

    fn draw_immediate_inner(&self, operation: &RenderOperation) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.draw_target(true)?;
        match operation {
            RenderOperation::Q2Fog {
                camera,
                fog,
                far_depth,
                sky_drawn,
            } => {
                check_immediate_guard("q2-fog", inner.active_arrays)?;
                inner.invalidate_state();
                let target = inner.dimensions;
                if inner.fog.is_none() {
                    inner.fog = Some(Q2FogPass::new(&mut inner.device)?);
                }
                let GlRendererInner {
                    fog: fog_pass,
                    device,
                    ..
                } = &mut *inner;
                fog_pass
                    .as_mut()
                    .unwrap()
                    .draw(device, camera, fog, *far_depth, *sky_drawn, target)?;
            }
            RenderOperation::DepthAtlas { image, passes } => {
                check_immediate_guard("depth-atlas", inner.active_arrays)?;
                let record = inner.textures.record_for_ordinal(image.ordinal as u64)?;
                if !matches!(
                    record.content,
                    crate::resources::RenderImage::Depth32f { .. }
                ) {
                    return Err("OpenGL depth atlas target requires a depth32f image".to_string());
                }
                let name = record.name;
                let width = record.width as u32;
                let height = record.height as u32;
                inner.invalidate_state();
                if inner.depth_atlas.is_none() {
                    inner.depth_atlas = Some(DepthAtlasTarget::new(&mut inner.device)?);
                }
                let GlRendererInner {
                    depth_atlas,
                    device,
                    program,
                    ..
                } = &mut *inner;
                depth_atlas
                    .as_mut()
                    .unwrap()
                    .draw(device, program, name, width, height, passes)?;
            }
            RenderOperation::DepthRange { range } => inner.depth_range(*range)?,
            RenderOperation::Cull { cull } => inner.cull(*cull),
            RenderOperation::PolygonOffset { value } => inner.polygon_offset(*value)?,
            RenderOperation::DisablePortalClip => inner.device.disable(0x3000),
            RenderOperation::SkySide {
                image,
                color,
                strips,
            } => {
                for strip in strips {
                    validate_sky_strip(strip)?;
                }
                inner.identity_matrices();
                inner.device.disable(0xbe2);
                inner.alpha_test = AlphaTest::None;
                let alpha_test = inner.alpha_test;
                let GlRendererInner {
                    program, device, ..
                } = &mut *inner;
                program.use_stage(
                    device,
                    None,
                    alpha_test,
                    &BatchLighting::Vertex,
                    false,
                    &None,
                )?;
                inner.select_texture(0);
                inner.bind_texture(&TextureBinding::BindImage {
                    image: Rc::new(*image),
                })?;
                inner.device.color4f(color.x, color.y, color.z, color.w);
                for strip in strips {
                    inner.device.begin(5);
                    for vertex in strip {
                        inner
                            .device
                            .texcoord2f(vertex.tex_coord.x, vertex.tex_coord.y);
                        inner.device.vertex4f(
                            vertex.position.x,
                            vertex.position.y,
                            vertex.position.z,
                            vertex.position.w,
                        );
                    }
                    inner.device.end();
                }
            }
            RenderOperation::ShadowVolume(volume) => {
                if !shadow_draws(inner.capabilities.stencil_bits) {
                    return Ok(());
                }
                validate_shadow_volume(volume)?;
                let positions: Vec<Vec4> = volume
                    .indices
                    .iter()
                    .map(|index| volume.positions[*index as usize])
                    .collect();
                inner.select_texture(0);
                inner.bind_texture(&TextureBinding::BindImage {
                    image: Rc::new(volume.white_image),
                })?;
                inner.identity_matrices();
                let GlRendererInner {
                    program, device, ..
                } = &mut *inner;
                program.use_stage(
                    device,
                    None,
                    AlphaTest::None,
                    &BatchLighting::Vertex,
                    false,
                    &None,
                )?;
                inner.alpha_test = AlphaTest::None;
                inner.invalidate_state();
                inner.device.enable(0xb71);
                inner.device.depth_func(0x203);
                inner.device.enable(0xb90);
                inner.device.enable(0xb44);
                inner.device.disable(0xbe2);
                inner.device.depth_mask(false);
                inner.device.color3f(0.2, 0.2, 0.2);
                inner.device.color_mask(false, false, false, false);
                inner.device.stencil_func(0x207, 1, 255);
                inner
                    .device
                    .cull_face(if volume.mirror { 0x404 } else { 0x405 });
                inner.device.stencil_op(0x1e00, 0x1e00, 0x1e02);
                inner.device.begin(4);
                for position in &positions {
                    inner
                        .device
                        .vertex4f(position.x, position.y, position.z, position.w);
                }
                inner.device.end();
                inner
                    .device
                    .cull_face(if volume.mirror { 0x405 } else { 0x404 });
                inner.device.stencil_op(0x1e00, 0x1e00, 0x1e03);
                inner.device.begin(4);
                for position in &positions {
                    inner
                        .device
                        .vertex4f(position.x, position.y, position.z, position.w);
                }
                inner.device.end();
                inner.device.color_mask(true, true, true, true);
            }
            RenderOperation::ShadowFinish {
                positions,
                white_image,
            } => {
                if !shadow_draws(inner.capabilities.stencil_bits) {
                    return Ok(());
                }
                validate_shadow_finish(positions)?;
                inner.select_texture(0);
                inner.bind_texture(&TextureBinding::BindImage {
                    image: Rc::new(*white_image),
                })?;
                inner.identity_matrices();
                let GlRendererInner {
                    program, device, ..
                } = &mut *inner;
                program.use_stage(
                    device,
                    None,
                    AlphaTest::None,
                    &BatchLighting::Vertex,
                    false,
                    &None,
                )?;
                inner.alpha_test = AlphaTest::None;
                inner.invalidate_state();
                inner.device.enable(0xb71);
                inner.device.depth_func(0x203);
                inner.device.enable(0xb90);
                inner.device.stencil_func(0x205, 0, 255);
                inner.device.disable(0x3000);
                inner.device.disable(0xb44);
                inner.device.enable(0xbe2);
                inner.device.blend_func(0x306, 0);
                inner.device.depth_mask(true);
                inner.device.color3f(0.6, 0.6, 0.6);
                inner.device.begin(7);
                for position in positions {
                    inner
                        .device
                        .vertex4f(position.x, position.y, position.z, position.w);
                }
                inner.device.end();
                inner.device.color3f(1.0, 1.0, 1.0);
                inner.device.disable(0xb90);
            }
            RenderOperation::Draw { .. } | RenderOperation::ObjectOpacity { .. } => {
                return Err("OpenGL immediate operation cannot draw batches".to_string());
            }
        }
        Ok(())
    }

    fn show_image_inner(
        &self,
        image: &SubmissionImage,
        rect: &Rect,
        proportional: bool,
    ) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.draw_target(true)?;
        let record = inner.textures.record_for_ordinal(image.ordinal as u64)?;
        let (record_width, record_height) = (record.width as u32, record.height as u32);
        let (x, y, rect_width, rect_height) =
            show_image_rect(*rect, (record_width, record_height), proportional)?;
        let (width, height) = (inner.width(), inner.height());
        inner.matrices_identity = false;
        inner.device.matrix_mode(0x1701);
        inner.device.load_identity();
        inner
            .device
            .ortho(0.0, width as f64, height as f64, 0.0, 0.0, 1.0);
        inner.device.matrix_mode(0x1700);
        inner.device.load_identity();
        let alpha_test = inner.alpha_test;
        let GlRendererInner {
            program, device, ..
        } = &mut *inner;
        program.use_stage(
            device,
            None,
            alpha_test,
            &BatchLighting::Vertex,
            false,
            &None,
        )?;
        inner.select_texture(0);
        inner.bind_texture(&TextureBinding::BindImage {
            image: Rc::new(*image),
        })?;
        inner.device.color4f(1.0, 1.0, 1.0, 1.0);
        inner.device.begin(7);
        inner.device.texcoord2f(0.0, 0.0);
        inner.device.vertex2f(x as f32, y as f32);
        inner.device.texcoord2f(1.0, 0.0);
        inner.device.vertex2f((x + rect_width) as f32, y as f32);
        inner.device.texcoord2f(1.0, 1.0);
        inner
            .device
            .vertex2f((x + rect_width) as f32, (y + rect_height) as f32);
        inner.device.texcoord2f(0.0, 1.0);
        inner.device.vertex2f(x as f32, (y + rect_height) as f32);
        inner.device.end();
        Ok(())
    }

    fn set_output_gamma_inner(&self, gamma: f64) -> Result<(), String> {
        let table = crate::output_gamma::output_gamma_table(gamma)?;
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        if gamma == inner.gamma {
            return Ok(());
        }
        validate_gamma_not_interrupting(inner.active_arrays)?;
        inner.invalidate_state();
        match table {
            None => {
                if inner.underwater_warp > 0.0 {
                    let identity: Vec<u8> = (0u8..=255).collect();
                    let GlRendererInner {
                        output_gamma,
                        device,
                        ..
                    } = &mut *inner;
                    if let Some(pass) = output_gamma.as_mut() {
                        pass.update(device, &identity);
                    }
                } else if let Some(pass) = inner.output_gamma.take() {
                    let draw_buffer = inner.draw_buffer;
                    let mut pass = pass;
                    pass.restore(&mut inner.device, draw_buffer);
                    pass.close(&mut inner.device);
                }
            }
            Some(table) => {
                if inner.output_gamma.is_none() {
                    let (width, height) = inner.dimensions;
                    let precision = inner.precision();
                    let draw_buffer = inner.draw_buffer;
                    let mut pass = GlOutputGamma::new(&mut inner.device, precision, &table)?;
                    pass.set_underwater_warp(inner.underwater_warp, inner.underwater_time);
                    pass.bind(&mut inner.device, draw_buffer, width, height)?;
                    inner.output_gamma = Some(pass);
                } else {
                    let GlRendererInner {
                        output_gamma,
                        device,
                        ..
                    } = &mut *inner;
                    output_gamma
                        .as_mut()
                        .expect("gamma pass exists")
                        .update(device, &table);
                }
            }
        }
        inner.gamma = gamma;
        inner.gamma_finished = false;
        Ok(())
    }

    /// Configure opt-in underwater sinusoidal pixel warp post-processing.
    /// When `strength <= 0.0` and `gamma == 1.0`, the FBO post-pass is inactive
    /// so Classic non-underwater rendering stays 100% pixel-identical.
    pub fn set_underwater_warp(&self, strength: f32, time_seconds: f64) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        let next_strength = if strength.is_finite() && strength > 0.0 {
            strength.clamp(0.0, 8.0)
        } else {
            0.0
        };
        let next_time = if time_seconds.is_finite() {
            time_seconds
        } else {
            0.0
        };
        if next_strength == inner.underwater_warp && next_time == inner.underwater_time {
            return Ok(());
        }
        validate_gamma_not_interrupting(inner.active_arrays)?;
        inner.underwater_warp = next_strength;
        inner.underwater_time = next_time;
        if next_strength > 0.0 {
            if inner.output_gamma.is_none() {
                inner.invalidate_state();
                let table = crate::output_gamma::output_gamma_table(inner.gamma)?
                    .unwrap_or_else(|| (0u8..=255).collect());
                let (width, height) = inner.dimensions;
                let precision = inner.precision();
                let draw_buffer = inner.draw_buffer;
                let mut pass = GlOutputGamma::new(&mut inner.device, precision, &table)?;
                pass.set_underwater_warp(next_strength, next_time);
                pass.bind(&mut inner.device, draw_buffer, width, height)?;
                inner.output_gamma = Some(pass);
            } else if let Some(pass) = inner.output_gamma.as_mut() {
                pass.set_underwater_warp(next_strength, next_time);
            }
            inner.gamma_finished = false;
        } else if inner.gamma == 1.0 {
            inner.invalidate_state();
            if let Some(mut pass) = inner.output_gamma.take() {
                let draw_buffer = inner.draw_buffer;
                pass.restore(&mut inner.device, draw_buffer);
                pass.close(&mut inner.device);
            }
            inner.gamma_finished = false;
        } else if let Some(pass) = inner.output_gamma.as_mut() {
            pass.set_underwater_warp(0.0, 0.0);
            inner.gamma_finished = false;
        }
        Ok(())
    }

    fn set_overdraw_inner(&self, enabled: bool) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.draw_target(true)?;
        if !enabled {
            inner.device.disable(0xb90);
            return Ok(());
        }
        if inner.capabilities.stencil_bits == 0 {
            return Err("OpenGL overdraw measurement requires a stencil framebuffer".to_string());
        }
        inner.device.enable(0xb90);
        inner.device.stencil_mask(0xffff_ffff);
        inner.device.clear_stencil(0);
        inner.device.stencil_func(0x207, 0, 0xffff_ffff);
        inner.device.stencil_op(0x1e00, 0x1e02, 0x1e02);
        Ok(())
    }

    fn read_stencil_inner(&self, destination: &mut [u8]) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.draw_target(false)?;
        let (width, height) = inner.dimensions;
        validate_stencil_destination(destination.len(), width, height)?;
        inner.device.set_tight_pixel_store(true);
        let pixels = inner
            .device
            .read_pixels(0, 0, width as i32, height as i32, 0x1901, 0x1401);
        destination[..pixels.len()].copy_from_slice(&pixels);
        Ok(())
    }

    fn read_depth_inner(&self, window_x: f64, window_y: f64) -> Result<f64, String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.draw_target(false)?;
        let (width, height) = inner.dimensions;
        if window_x.fract() != 0.0
            || window_y.fract() != 0.0
            || window_x < 0.0
            || window_y < 0.0
            || window_x >= width as f64
            || window_y >= height as f64
        {
            return Err(range_error(
                "OpenGL depth coordinates are outside the framebuffer",
            ));
        }
        inner.device.set_tight_pixel_store(true);
        let bytes =
            inner
                .device
                .read_pixels(window_x as i32, window_y as i32, 1, 1, 0x1902, 0x1406);
        if bytes.len() >= 4 {
            let value = f32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            Ok(f64::from(value))
        } else {
            Ok(0.0)
        }
    }

    fn read_pixels_inner(&self) -> Result<Vec<u8>, String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.resolve_output()?;
        let (width, height) = inner.dimensions;
        inner.device.set_tight_pixel_store(true);
        let pixels = inner
            .device
            .read_pixels(0, 0, width as i32, height as i32, 0x1908, 0x1401);
        Ok(flip_read_pixels_rows(
            &pixels,
            width as usize,
            height as usize,
        ))
    }

    fn clear_color_inner(&self) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.draw_target(true)?;
        GlDevice::clear(&mut inner.device, 0x4000);
        Ok(())
    }

    fn finish_inner(&self) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.resolve_output()?;
        inner.device.finish();
        Ok(())
    }

    fn present_inner(&self) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        inner.resolve_output()?;
        inner.device.swap_buffers();
        inner.invalidate_state();
        Ok(())
    }

    /// `close` in `render/gl/renderer.ts`.
    pub fn close_inner(&self) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.close_resources();
        Ok(())
    }

    /// Borrow the underlying OpenGL device mutably for hardware feature configuration
    /// (anisotropic filtering, MSAA, etc.).
    pub fn with_device_mut<R>(&self, f: impl FnOnce(&mut D) -> R) -> R {
        let mut inner = self.inner.borrow_mut();
        f(&mut inner.device)
    }

    /// `present` in `render/gl/renderer.ts` (window swap; not part of
    /// the staged `RendererBackend` surface).
    pub fn present(&self) {
        self.present_inner()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    /// `readDepthImage` in `render/gl/renderer.ts` (not part of
    /// `RendererBackend`; the worker runtime calls it directly).
    pub fn read_depth_image(
        &self,
        image: &SubmissionImage,
    ) -> Result<(u32, u32, Vec<f32>), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        let record = inner.textures.record_for_ordinal(image.ordinal as u64)?;
        if !matches!(
            record.content,
            crate::resources::RenderImage::Depth32f { .. }
        ) {
            return Err("OpenGL depth readback requires a depth32f image".to_string());
        }
        let (name, width, height) = (record.name, record.width as u32, record.height as u32);
        inner.select_texture(2);
        let previous = inner.device.get_integer(0x8069, 1)[0] as u32;
        inner.device.bind_texture(name);
        inner.device.set_tight_pixel_store(true);
        let samples =
            inner
                .device
                .get_tex_image_f32(0, 0x1902, 0x1406, width as usize * height as usize);
        inner.device.bind_texture(previous);
        inner.select_texture(0);
        Ok((width, height, samples))
    }

    fn opacity_flow(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn RendererBackend),
    ) -> Result<(), String> {
        let snapshot = {
            let mut inner = self.inner.borrow_mut();
            inner.opened()?;
            validate_object_opacity(opacity, inner.opacity_active)?;
            if opacity == 0.0 {
                return Ok(());
            }
            if opacity == 1.0 {
                drop(inner);
                draw(&mut *self);
                return Ok(());
            }
            if inner.active_arrays {
                return Err("Object opacity cannot interrupt a prepared draw".to_string());
            }
            if inner.width() > inner.capabilities.max_texture_size
                || inner.height() > inner.capabilities.max_texture_size
            {
                return Err("OpenGL opacity target exceeds maximum texture size".to_string());
            }
            inner.draw_target(true)?;
            inner.invalidate_state();
            if inner.object_opacity.is_none() {
                let precision = inner.precision();
                inner.object_opacity = Some(GlObjectOpacity::new(&mut inner.device, precision)?);
            }
            let (width, height) = (inner.width(), inner.height());
            {
                let GlRendererInner {
                    object_opacity,
                    device,
                    ..
                } = &mut *inner;
                object_opacity
                    .as_mut()
                    .unwrap()
                    .copy_backdrops(device, width, height)?;
            }
            let pre_draw_buffer = inner.device.get_integer(0xc01, 1)[0] as u32;
            let pre_destination = inner.device.get_integer(0x8ca6, 1)[0] as u32;
            let viewport_vec = inner.device.get_integer(0xba2, 4);
            let viewport = [
                viewport_vec[0],
                viewport_vec[1],
                viewport_vec[2],
                viewport_vec[3],
            ];
            let scissor_vec = inner.device.get_integer(0xc10, 4);
            let scissor = [
                scissor_vec[0],
                scissor_vec[1],
                scissor_vec[2],
                scissor_vec[3],
            ];
            let clipped = inner.device.is_enabled(0xc11);
            inner.opacity_active = true;
            {
                let GlRendererInner {
                    object_opacity,
                    device,
                    ..
                } = &mut *inner;
                object_opacity.as_mut().unwrap().begin_child(device);
            }
            (pre_draw_buffer, pre_destination, viewport, scissor, clipped)
        };
        let (draw_buffer, destination, viewport, scissor, clipped) = snapshot;
        struct OpacityGuard<D: GlDevice>(Rc<RefCell<GlRendererInner<D>>>);
        impl<D: GlDevice> Drop for OpacityGuard<D> {
            fn drop(&mut self) {
                if let Ok(mut inner) = self.0.try_borrow_mut() {
                    if inner.opacity_active {
                        if let Some(oo) = inner.object_opacity.as_mut() {
                            oo.end_child();
                        }
                        inner.opacity_active = false;
                        inner.invalidate_state();
                    }
                }
            }
        }
        let _guard = OpacityGuard(Rc::clone(&self.inner));
        draw(&mut *self);
        let mut inner = self.inner.borrow_mut();
        inner.object_opacity.as_mut().unwrap().end_child();
        inner.device.bind_framebuffer(0x8ca9, destination);
        inner.device.draw_buffer(draw_buffer);
        let (width, height) = (inner.width(), inner.height());
        {
            let GlRendererInner {
                object_opacity,
                device,
                ..
            } = &mut *inner;
            object_opacity.as_mut().unwrap().composite(
                device,
                opacity as f32,
                width,
                height,
                viewport,
                scissor,
                clipped,
            );
        }
        inner.opacity_active = false;
        inner.invalidate_state();
        Ok(())
    }

    fn prepare_inner(&self, batch: &DrawBatch) -> Result<GlPreparedDraw<D>, String> {
        let arrays = {
            let mut inner = self.inner.borrow_mut();
            inner.opened()?;
            let mut buffer = inner.geometry_pool.take().unwrap_or_default();
            let arrays = match buffer.pack(batch) {
                Ok(arrays) => arrays,
                Err(error) => {
                    inner.geometry_pool = Some(buffer);
                    return Err(error);
                }
            };
            inner.geometry_pool = Some(buffer);
            arrays
        };
        let state = batch.state;
        let (environment, second_binding) = match &batch.texturing {
            BatchTexturing::Single { .. } => (None, None),
            BatchTexturing::Pair { second, .. } => {
                (Some(second.environment), Some(second.binding.clone()))
            }
        };
        let mode = match &*batch.primitive {
            crate::submissions::BatchPrimitive::Lines { .. } => 1,
            crate::submissions::BatchPrimitive::Triangles => 4,
        };
        let line_width = match &*batch.primitive {
            crate::submissions::BatchPrimitive::Lines { line_width } => line_width.unwrap_or(1.0),
            crate::submissions::BatchPrimitive::Triangles => 1.0,
        };
        Ok(GlPreparedDraw {
            inner: self.inner.clone(),
            batch: batch.clone(),
            arrays,
            state,
            paired: second_binding.is_some(),
            environment,
            mode,
            line_width,
            phase: PreparePhase::Prepared,
            next_unit: 0,
        })
    }
}

/// One live prepared draw (`prepareGeometry` in
/// `render/gl/renderer.ts`).
pub struct GlPreparedDraw<D: GlDevice = RecordingGlDevice> {
    inner: Rc<RefCell<GlRendererInner<D>>>,
    batch: DrawBatch,
    arrays: GeometryArrays,
    state: RenderState,
    paired: bool,
    environment: Option<BlendEnvironment>,
    mode: u32,
    line_width: f64,
    phase: PreparePhase,
    next_unit: u32,
}

impl<D: GlDevice> GlPreparedDraw<D> {
    fn begin_inner(&mut self) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        check_phase_begin(self.phase, inner.active_arrays)?;
        let atlas = match &self.batch.lighting {
            BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => None,
            BatchLighting::Q2World { atlas, .. } => atlas.as_ref().map(|atlas| atlas.id),
            BatchLighting::Q2ModelShadow { atlas, .. } => Some(atlas.id),
        };
        let atlas_name = match atlas {
            Some(id) => {
                let record = inner.textures.record_for_ordinal(id as u64)?;
                if !matches!(
                    record.content,
                    crate::resources::RenderImage::Depth32f { .. }
                ) {
                    return Err("Q2 shadow atlas requires a depth32f image".to_string());
                }
                Some(record.name)
            }
            None => None,
        };
        inner.draw_target(true)?;
        inner.state(&self.state)?;
        match self.batch.space {
            BatchSpace::World => inner.world_matrices()?,
            BatchSpace::Clip => inner.identity_matrices(),
        }
        let alpha_test = inner.alpha_test;
        let luminance = self.batch.texture_effect.is_some();
        let fog = self.batch.fog.clone();
        {
            let GlRendererInner {
                program, device, ..
            } = &mut *inner;
            program.use_stage(
                device,
                self.environment,
                alpha_test,
                &self.batch.lighting,
                luminance,
                &fog,
            )?;
        }
        inner.active_arrays = true;
        self.phase = PreparePhase::Active;
        inner.device.enable_client_state(0x8074);
        inner.device.enable_client_state(0x8076);
        if !self.arrays.positions.is_empty() {
            inner.device.vertex_pointer_data(4, &self.arrays.positions);
            inner.device.color_pointer_data(&self.arrays.colors);
        }
        for (unit, data) in [
            (2, self.arrays.world_positions.as_slice()),
            (3, self.arrays.normals.as_slice()),
        ] {
            inner.select_texture(unit);
            if !data.is_empty() {
                inner.device.enable_client_state(0x8078);
                inner.device.texcoord_pointer_data(3, data);
            } else {
                inner.device.disable_client_state(0x8078);
            }
        }
        if let Some(name) = atlas_name {
            inner.select_texture(2);
            inner.device.bind_texture(name);
        }
        inner.select_texture(0);
        inner.device.line_width(self.line_width as f32);
        Ok(())
    }

    fn apply_inner(&mut self, unit: u32, binding: &TextureBinding) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        check_phase_apply(
            self.phase,
            unit as usize,
            self.next_unit as usize,
            self.paired,
        )?;
        inner.select_texture(unit);
        inner.bind_texture(binding)?;
        let coords = if unit == 0 {
            self.arrays.coordinates.as_slice()
        } else {
            self.arrays.coordinates2.as_slice()
        };
        inner.device.enable_client_state(0x8078);
        if !coords.is_empty() {
            inner.device.texcoord_pointer_data(2, coords);
        }
        self.next_unit += 1;
        Ok(())
    }

    fn draw_inner(&mut self) -> Result<(), String> {
        let mut inner = self.inner.borrow_mut();
        inner.opened()?;
        check_phase_draw(self.phase, self.next_unit as usize, self.paired)?;
        if !self.arrays.indices.is_empty() {
            inner
                .device
                .draw_elements_data(self.mode, &self.arrays.indices);
        }
        self.phase = PreparePhase::Drawn;
        Ok(())
    }

    fn cleanup_inner(&mut self) -> Result<(), String> {
        if self.phase == PreparePhase::Cleaned {
            return Ok(());
        }
        let mut inner = self.inner.borrow_mut();
        if inner.closed {
            self.phase = PreparePhase::Cleaned;
            return Ok(());
        }
        inner.opened()?;
        if self.phase != PreparePhase::Prepared {
            inner.disable_arrays();
            inner.device.line_width(1.0);
        }
        self.phase = PreparePhase::Cleaned;
        Ok(())
    }
}

impl<D: GlDevice> PreparedBackendDraw for GlPreparedDraw<D> {
    fn begin(&mut self) {
        self.begin_inner().unwrap_or_else(|error| panic!("{error}"));
    }

    fn apply_texture(&mut self, unit: u32, binding: &TextureBinding) {
        self.apply_inner(unit, binding)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn draw(&mut self) {
        self.draw_inner().unwrap_or_else(|error| panic!("{error}"));
    }

    fn cleanup(&mut self) {
        self.cleanup_inner()
            .unwrap_or_else(|error| panic!("{error}"));
    }
}

impl<D: GlDevice + 'static> RendererBackend for GlRenderer<D> {
    fn width(&self) -> u32 {
        self.inner.borrow().width()
    }

    fn height(&self) -> u32 {
        self.inner.borrow().height()
    }

    fn stencil_bits(&self) -> u32 {
        self.inner.borrow().capabilities.stencil_bits
    }

    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) {
        self.apply_image_inner(operation)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn prepare_geometry(&mut self, batch: &DrawBatch) -> Box<dyn PreparedBackendDraw> {
        let prepared = self
            .prepare_inner(batch)
            .unwrap_or_else(|error| panic!("{error}"));
        Box::new(prepared)
    }

    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn RendererBackend),
    ) {
        self.opacity_flow(opacity, draw)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn begin_view(&mut self, view: &RenderViewState) {
        self.begin_view_inner(view)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) {
        self.draw_immediate_inner(operation)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool) {
        self.select_draw_buffer_inner(buffer, clear)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn read_stencil_overdraw(&mut self, destination: &mut [u8]) {
        self.read_stencil_inner(destination)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn read_depth_pixel(&mut self, window_x: f64, window_y: f64) -> f64 {
        self.read_depth_inner(window_x, window_y)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn draw_show_image(&mut self, image: &SubmissionImage, rect: &Rect, proportional: bool) {
        self.show_image_inner(image, rect, proportional)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn clear_color_buffer(&mut self) {
        self.clear_color_inner()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn finish(&mut self) {
        self.finish_inner()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn set_output_gamma(&mut self, gamma: f64) {
        self.set_output_gamma_inner(gamma)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn set_overdraw_measurement(&mut self, enabled: bool) {
        self.set_overdraw_inner(enabled)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn read_rgba_pixels(&mut self) -> Vec<u8> {
        self.read_pixels_inner()
            .unwrap_or_else(|error| panic!("{error}"))
    }
}
