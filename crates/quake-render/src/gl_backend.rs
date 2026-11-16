// SPDX-License-Identifier: GPL-2.0-or-later
//! GL backend execution legs over the [`GlDevice`] trait.
//! Port of the device-facing submission layer of `src/render/gl/*.ts`
//! (`programs.ts`, `textures.ts`, `depth-atlas.ts`, `fog.ts`,
//! `object-opacity.ts`, `output-gamma.ts`, and the framebuffer wiring
//! in `renderer.ts`).
//!
//! Until now those legs existed only against the concrete
//! [`RecordingGlDevice`](crate::gl::RecordingGlDevice): `GlRenderer`
//! hardcodes it, and `GlTextureDevice` was implemented only for it in
//! `gl.rs`. This module supplies the same submissions generically over
//! `dyn GlDevice`, so a real platform device (the `loadGl` procedure
//! table behind the host seam in `gl.rs`) can execute them unchanged:
//!
//! - [`GlDeviceTextures`] adapts any `dyn GlDevice` to
//!   [`GlTextureDevice`], including the `withPixelStore` unpack
//!   save/restore around `glTexImage2D`/`glTexSubImage2D` transfers
//!   (`textures.ts` keeps that state handling inside the device).
//! - [`submit_program`] / [`GlBackend::use_stage_program`] cover the
//!   program legs: `compileProgram` creation plus `StageProgram.use`,
//!   `useDepth`, `restore` and `close` (`programs.ts`).
//! - The `framebuffer_*` free functions cover the framebuffer legs
//!   (`glGenFramebuffers`, bind, texture attachment, completeness
//!   check, blit, delete, and save/restore binding) that the FBO
//!   passes in `renderer.ts` perform inline.
//! - [`GlBackend`] owns the device together with the lazily created
//!   passes (`StageProgram`, `GlTextures`, `DepthAtlasTarget`,
//!   `Q2FogPass`, `GlObjectOpacity`, `GlOutputGamma`) and submits each
//!   leg on demand, mirroring the lazy construction and reverse-order
//!   teardown in `renderer.ts` but over any `GlDevice`.

use crate::gl::GlDevice;
use crate::gl_depth_atlas::DepthAtlasTarget;
use crate::gl_fog::Q2FogPass;
use crate::gl_object_opacity::{GlObjectOpacity, Precision};
use crate::gl_output_gamma::GlOutputGamma;
use crate::gl_programs::{compile_program, StageProgram};
use crate::gl_textures::{filter_values, GlTextureDevice, GlTextures};
use crate::resources::{ImageResourceOperation, RendererResourceOwner, TextureFilter};
use crate::submissions::{
    AlphaTest, BatchFog, BatchLighting, BlendEnvironment, DepthAtlasPass, SceneCamera, SceneQ2Fog,
    TextureBinding,
};
use quake_contracts::math::Vec4;
use std::rc::Rc;

/// `GL_FRAMEBUFFER`.
pub const FRAMEBUFFER: u32 = 0x8d40;
/// `GL_DRAW_FRAMEBUFFER`.
pub const DRAW_FRAMEBUFFER: u32 = 0x8ca9;
/// `GL_READ_FRAMEBUFFER`.
pub const READ_FRAMEBUFFER: u32 = 0x8ca8;
/// `GL_FRAMEBUFFER_COMPLETE`.
pub const FRAMEBUFFER_COMPLETE: u32 = 0x8cd5;
/// `GL_COLOR_ATTACHMENT0`.
pub const COLOR_ATTACHMENT0: u32 = 0x8ce0;
/// `GL_DEPTH_ATTACHMENT`.
pub const DEPTH_ATTACHMENT: u32 = 0x8d00;
/// `GL_STENCIL_ATTACHMENT`.
pub const STENCIL_ATTACHMENT: u32 = 0x8d20;
/// `GL_TEXTURE_2D`.
pub const TEXTURE_2D: u32 = 0x0de1;

/// `GL_DRAW_FRAMEBUFFER_BINDING`.
const DRAW_FRAMEBUFFER_BINDING: u32 = 0x8ca6;
/// `GL_READ_FRAMEBUFFER_BINDING`.
const READ_FRAMEBUFFER_BINDING: u32 = 0x8caa;
/// `GL_UNPACK_ALIGNMENT`.
const UNPACK_ALIGNMENT: u32 = 0x0cf5;
/// `GL_PACK_ALIGNMENT`.
const PACK_ALIGNMENT: u32 = 0x0d05;
/// `GL_TEXTURE_MIN_FILTER`.
const TEXTURE_MIN_FILTER: u32 = 0x2801;
/// `GL_TEXTURE_MAG_FILTER`.
const TEXTURE_MAG_FILTER: u32 = 0x2800;
/// `GL_TEXTURE_WRAP_S`.
const TEXTURE_WRAP_S: u32 = 0x2802;
/// `GL_TEXTURE_WRAP_T`.
const TEXTURE_WRAP_T: u32 = 0x2803;
/// `GL_TEXTURE_MAX_LEVEL`.
const TEXTURE_MAX_LEVEL: u32 = 0x813d;
/// `GL_TEXTURE_BORDER_COLOR`.
const TEXTURE_BORDER_COLOR: u32 = 0x1004;
/// `GL_REPEAT`.
const REPEAT: i32 = 0x2901;
/// `GL_CLAMP_TO_EDGE`.
const CLAMP_TO_EDGE: i32 = 0x812f;
/// `GL_CLAMP` (the non-repeat, non-depth wrap the registry applies).
const CLAMP: i32 = 0x2900;

/// Saved `glPixelStorei` alignment pair (`withPixelStore` in
/// `render/gl/textures.ts`): transfers run at alignment 1 and the
/// caller's pack/unpack alignments are restored afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelStoreState {
    pub unpack_alignment: i32,
    pub pack_alignment: i32,
}

/// Read back the current pixel-store alignments.
pub fn save_pixel_store(device: &dyn GlDevice) -> PixelStoreState {
    let alignment = |name: u32| {
        let value = device.get_integer(name, 1).first().copied().unwrap_or(4);
        if matches!(value, 1 | 2 | 4 | 8) {
            value
        } else {
            4
        }
    };
    PixelStoreState {
        unpack_alignment: alignment(UNPACK_ALIGNMENT),
        pack_alignment: alignment(PACK_ALIGNMENT),
    }
}

/// Restore alignments saved by [`save_pixel_store`].
pub fn restore_pixel_store(device: &mut dyn GlDevice, state: PixelStoreState) {
    device.pixel_storei(UNPACK_ALIGNMENT, state.unpack_alignment);
    device.pixel_storei(PACK_ALIGNMENT, state.pack_alignment);
}

/// Run `transfer` with unpack alignment forced to 1, restoring the
/// saved pixel-store state afterwards (`withPixelStore` for uploads).
pub fn with_unpack_pixel_store(
    device: &mut dyn GlDevice,
    transfer: impl FnOnce(&mut dyn GlDevice),
) {
    let saved = save_pixel_store(device);
    device.pixel_storei(UNPACK_ALIGNMENT, 1);
    transfer(device);
    restore_pixel_store(device, saved);
}

/// Run `transfer` with pack alignment forced to 1, restoring the
/// saved pixel-store state afterwards (`withPixelStore` for readback).
pub fn with_pack_pixel_store(device: &mut dyn GlDevice, transfer: impl FnOnce(&mut dyn GlDevice)) {
    let saved = save_pixel_store(device);
    device.pixel_storei(PACK_ALIGNMENT, 1);
    transfer(device);
    restore_pixel_store(device, saved);
}

/// Texture submission over any [`GlDevice`]: the generic counterpart
/// of the `RecordingGlDevice` impl in `gl.rs`, performing the
/// `withPixelStore` save/restore a real device needs around each
/// `glTexImage2D`/`glTexSubImage2D` transfer. `GlTextures` drives the
/// registry through this adapter (`render/gl/textures.ts`).
pub struct GlDeviceTextures<'a> {
    device: &'a mut dyn GlDevice,
}

impl<'a> GlDeviceTextures<'a> {
    pub fn new(device: &'a mut dyn GlDevice) -> Self {
        Self { device }
    }

    /// The wrapped device, for calls outside the texture facet.
    pub fn device(&mut self) -> &mut dyn GlDevice {
        self.device
    }

    /// Unwrap back to the borrowed device.
    pub fn into_inner(self) -> &'a mut dyn GlDevice {
        self.device
    }
}

impl GlTextureDevice for GlDeviceTextures<'_> {
    fn gen_texture(&mut self) -> u32 {
        self.device.gen_textures(1).first().copied().unwrap_or(0)
    }

    fn delete_texture(&mut self, name: u32) {
        self.device.delete_textures(&[name]);
    }

    fn bind_texture(&mut self, name: u32) {
        self.device.bind_texture(name);
    }

    fn upload_level(
        &mut self,
        name: u32,
        level: usize,
        internal: u32,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) -> Result<(), String> {
        let has_data = pixels_u8.is_some() || pixels_f32.is_some();
        with_unpack_pixel_store(self.device, |device| {
            device.tex_image2d(
                name,
                level as i32,
                internal,
                width as i32,
                height as i32,
                format,
                data_type,
                has_data,
            );
        });
        Ok(())
    }

    fn update_level(
        &mut self,
        name: u32,
        level: usize,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) -> Result<(), String> {
        let has_data = pixels_u8.is_some() || pixels_f32.is_some();
        with_unpack_pixel_store(self.device, |device| {
            device.tex_sub_image2d(
                name,
                level as i32,
                width as i32,
                height as i32,
                format,
                data_type,
                has_data,
            );
        });
        Ok(())
    }

    fn set_filter(&mut self, filter: TextureFilter) {
        let (min, mag) = filter_values(filter);
        self.device.tex_parameteri(TEXTURE_MIN_FILTER, min as i32);
        self.device.tex_parameteri(TEXTURE_MAG_FILTER, mag as i32);
    }

    fn set_base_level(&mut self, name: u32, levels: usize) {
        self.device.bind_texture(name);
        self.device
            .tex_parameteri(TEXTURE_MAX_LEVEL, levels.saturating_sub(1) as i32);
    }

    fn set_wrap(&mut self, repeat: bool, depth: bool) {
        let wrap = if repeat {
            REPEAT
        } else if depth {
            CLAMP_TO_EDGE
        } else {
            CLAMP
        };
        self.device.tex_parameteri(TEXTURE_WRAP_S, wrap);
        self.device.tex_parameteri(TEXTURE_WRAP_T, wrap);
    }

    fn set_border_color(&mut self, _name: u32, color: Vec4) {
        self.device
            .tex_parameterfv(TEXTURE_BORDER_COLOR, [color.x, color.y, color.z, color.w]);
    }
}

/// Select `unit` for both server and client texture state and submit
/// `binding` through the registry (the texture-unit leg of a prepared
/// draw in `render/gl/renderer.ts`).
pub fn submit_texture_binding(
    device: &mut dyn GlDevice,
    textures: &mut GlTextures,
    unit: u32,
    binding: &TextureBinding,
) -> Result<(), String> {
    device.active_texture(unit);
    device.client_active_texture(unit);
    let mut submission = GlDeviceTextures::new(device);
    textures.bind(&mut submission, binding)
}

/// Apply one image-resource operation through the registry over any
/// device (`applyImageResource` texture leg in `render/gl/renderer.ts`).
pub fn submit_image_resource(
    device: &mut dyn GlDevice,
    textures: &mut GlTextures,
    operation: &ImageResourceOperation,
) -> Result<(), String> {
    let mut submission = GlDeviceTextures::new(device);
    textures.apply(&mut submission, operation)
}

/// Compile and link one vertex/fragment program over any device
/// (`compileProgram` in `render/gl/programs.ts`): creation, per-shader
/// compile checks, attach/link, and shader cleanup on every path.
pub fn submit_program(
    device: &mut dyn GlDevice,
    vertex: &str,
    fragment: &str,
) -> Result<u32, String> {
    compile_program(device, vertex, fragment)
}

/// Build the stage + depth program pair and prime its sampler
/// uniforms (`new StageProgram(context)` in `render/gl/programs.ts`).
pub fn submit_stage_program(device: &mut dyn GlDevice) -> Result<StageProgram, String> {
    StageProgram::new(device)
}

/// Currently bound program (`glGetIntegerv(CURRENT_PROGRAM)`), the
/// save value the FBO passes restore through `StageProgram.restore`.
pub fn current_program(device: &dyn GlDevice) -> u32 {
    device.get_integer(0x8b8d, 1).first().copied().unwrap_or(0) as u32
}

/// Allocate one framebuffer, failing on a zero name (the allocation
/// leg the FBO targets in `render/gl/*.ts` repeat).
pub fn create_framebuffer(device: &mut dyn GlDevice) -> Result<u32, String> {
    let framebuffer = device.gen_framebuffers(1).first().copied().unwrap_or(0);
    if framebuffer == 0 {
        return Err("OpenGL could not allocate a framebuffer".to_string());
    }
    Ok(framebuffer)
}

/// Delete one framebuffer (`glDeleteFramebuffers`).
pub fn delete_framebuffer(device: &mut dyn GlDevice, framebuffer: u32) {
    device.delete_framebuffers(&[framebuffer]);
}

/// Saved draw/read framebuffer bindings (the save/restore pair every
/// FBO pass in `render/gl/*.ts` takes around its target switch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramebufferBindings {
    pub draw: u32,
    pub read: u32,
}

/// Read back the current draw/read framebuffer bindings.
pub fn save_framebuffer_bindings(device: &dyn GlDevice) -> FramebufferBindings {
    FramebufferBindings {
        draw: device
            .get_integer(DRAW_FRAMEBUFFER_BINDING, 1)
            .first()
            .copied()
            .unwrap_or(0) as u32,
        read: device
            .get_integer(READ_FRAMEBUFFER_BINDING, 1)
            .first()
            .copied()
            .unwrap_or(0) as u32,
    }
}

/// Restore bindings saved by [`save_framebuffer_bindings`].
pub fn restore_framebuffer_bindings(device: &mut dyn GlDevice, bindings: FramebufferBindings) {
    device.bind_framebuffer(DRAW_FRAMEBUFFER, bindings.draw);
    device.bind_framebuffer(READ_FRAMEBUFFER, bindings.read);
}

/// Bind `framebuffer` for drawing, run `draw`, then restore the
/// previous draw/read bindings even when `draw` fails.
pub fn with_draw_framebuffer<T>(
    device: &mut dyn GlDevice,
    framebuffer: u32,
    draw: impl FnOnce(&mut dyn GlDevice) -> Result<T, String>,
) -> Result<T, String> {
    let saved = save_framebuffer_bindings(device);
    device.bind_framebuffer(FRAMEBUFFER, framebuffer);
    let result = draw(device);
    restore_framebuffer_bindings(device, saved);
    result
}

/// Attach `texture` at `attachment` on the currently bound target
/// (`glFramebufferTexture2D`).
pub fn attach_framebuffer_texture(
    device: &mut dyn GlDevice,
    target: u32,
    attachment: u32,
    texture: u32,
    level: i32,
) {
    device.framebuffer_texture2d(target, attachment, TEXTURE_2D, texture, level);
}

/// Fail unless the bound target reports `GL_FRAMEBUFFER_COMPLETE`
/// (`glCheckFramebufferStatus` gate after FBO wiring).
pub fn check_framebuffer_complete(device: &dyn GlDevice, target: u32) -> Result<(), String> {
    let status = device.check_framebuffer_status(target);
    if status != FRAMEBUFFER_COMPLETE {
        return Err(format!(
            "OpenGL framebuffer is incomplete: status 0x{status:x}"
        ));
    }
    Ok(())
}

/// Create a framebuffer, attach one color texture (and an optional
/// depth texture), verify completeness, and restore the previous
/// bindings — the target-construction leg shared by the FBO passes.
pub fn create_texture_framebuffer(
    device: &mut dyn GlDevice,
    color_texture: u32,
    depth_texture: Option<u32>,
) -> Result<u32, String> {
    let framebuffer = create_framebuffer(device)?;
    let result = with_draw_framebuffer(device, framebuffer, |device| {
        attach_framebuffer_texture(device, FRAMEBUFFER, COLOR_ATTACHMENT0, color_texture, 0);
        if let Some(depth) = depth_texture {
            attach_framebuffer_texture(device, FRAMEBUFFER, DEPTH_ATTACHMENT, depth, 0);
        }
        check_framebuffer_complete(device, FRAMEBUFFER)
    });
    match result {
        Ok(()) => Ok(framebuffer),
        Err(error) => {
            delete_framebuffer(device, framebuffer);
            Err(error)
        }
    }
}

/// Blit between the bound read/draw framebuffers
/// (`glBlitFramebuffer` over `[x, y, width, height]` rectangles).
pub fn blit_framebuffer(
    device: &mut dyn GlDevice,
    source: [i32; 4],
    destination: [i32; 4],
    mask: u32,
    filter: u32,
) {
    device.blit_framebuffer(
        source[0],
        source[1],
        source[2],
        source[3],
        destination[0],
        destination[1],
        destination[2],
        destination[3],
        mask,
        filter,
    );
}

/// Bind `source` for reading and `destination` for drawing, blit the
/// given rectangles, then restore the previous bindings.
pub fn blit_between_framebuffers(
    device: &mut dyn GlDevice,
    source: u32,
    destination: u32,
    source_rect: [i32; 4],
    destination_rect: [i32; 4],
    mask: u32,
    filter: u32,
) {
    let saved = save_framebuffer_bindings(device);
    device.bind_framebuffer(READ_FRAMEBUFFER, source);
    device.bind_framebuffer(DRAW_FRAMEBUFFER, destination);
    blit_framebuffer(device, source_rect, destination_rect, mask, filter);
    restore_framebuffer_bindings(device, saved);
}

/// The GL backend execution state over any [`GlDevice`]: the stage
/// program and texture registry are built eagerly (as in
/// `new GlRenderer(...)` in `render/gl/renderer.ts`), while the FBO
/// passes (depth atlas, fog, object opacity, output gamma) are
/// created on first use and torn down in reverse order by
/// [`close`](Self::close).
pub struct GlBackend {
    device: Box<dyn GlDevice>,
    program: StageProgram,
    textures: GlTextures,
    depth_atlas: Option<DepthAtlasTarget>,
    fog: Option<Q2FogPass>,
    object_opacity: Option<GlObjectOpacity>,
    output_gamma: Option<GlOutputGamma>,
    precision: Precision,
    width: u32,
    height: u32,
    closed: bool,
}

impl GlBackend {
    /// Build the backend over `device`: compile the stage/depth
    /// programs and create the texture registry for `owner`
    /// (textures limited to `maximum` per side).
    pub fn new(
        mut device: Box<dyn GlDevice>,
        owner: Rc<RendererResourceOwner>,
        maximum: usize,
        precision: Precision,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let program = submit_stage_program(&mut *device)?;
        Ok(Self {
            device,
            program,
            textures: GlTextures::new(owner, maximum),
            depth_atlas: None,
            fog: None,
            object_opacity: None,
            output_gamma: None,
            precision,
            width,
            height,
            closed: false,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Update the tracked default-framebuffer size (resize leg; the
    /// FBO passes reallocate against it on their next bind).
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    /// The underlying device, for legs outside this facet.
    pub fn device(&mut self) -> &mut dyn GlDevice {
        &mut *self.device
    }

    /// The texture registry (registration queries).
    pub fn textures(&self) -> &GlTextures {
        &self.textures
    }

    /// Compiled stage program id.
    pub fn program_id(&self) -> u32 {
        self.program.program_id()
    }

    /// Compiled depth-only program id.
    pub fn depth_program_id(&self) -> u32 {
        self.program.depth_program_id()
    }

    fn opened(&self) -> Result<(), String> {
        if self.closed {
            return Err("OpenGL backend is closed".to_string());
        }
        Ok(())
    }

    fn precision(&self) -> Precision {
        Precision {
            depth_bits: self.precision.depth_bits,
            stencil_bits: self.precision.stencil_bits,
            color_bits: self.precision.color_bits,
            alpha_bits: self.precision.alpha_bits,
        }
    }

    /// Texture leg: apply one image-resource operation (register,
    /// update, mode change, release) through the registry.
    pub fn apply_image_resource(
        &mut self,
        operation: &ImageResourceOperation,
    ) -> Result<(), String> {
        self.opened()?;
        submit_image_resource(&mut *self.device, &mut self.textures, operation)
    }

    /// Texture leg: select `unit` and bind `binding` on it.
    pub fn bind_texture(&mut self, unit: u32, binding: &TextureBinding) -> Result<(), String> {
        self.opened()?;
        submit_texture_binding(&mut *self.device, &mut self.textures, unit, binding)
    }

    /// Program leg: bind the stage program and upload the batch's
    /// changed uniforms (`StageProgram.use`).
    pub fn use_stage_program(
        &mut self,
        environment: Option<BlendEnvironment>,
        alpha_test: AlphaTest,
        lighting: &BatchLighting,
        luminance_alpha: bool,
        fog: &Option<BatchFog>,
    ) -> Result<(), String> {
        self.opened()?;
        self.program.use_stage(
            &mut *self.device,
            environment,
            alpha_test,
            lighting,
            luminance_alpha,
            fog,
        )
    }

    /// Program leg: bind the depth-only program (`StageProgram.useDepth`).
    pub fn use_depth_program(&mut self) -> Result<(), String> {
        self.opened()?;
        self.program.use_depth(&mut *self.device);
        Ok(())
    }

    /// Program leg: restore a program saved before an FBO pass
    /// (`StageProgram.restore`).
    pub fn restore_program(&mut self, program: u32) -> Result<(), String> {
        self.opened()?;
        self.program.restore(&mut *self.device, program);
        Ok(())
    }

    /// Framebuffer leg: render the shadow depth-atlas passes into
    /// `texture`, creating the atlas target on first use
    /// (`DepthAtlasTarget.draw` in `render/gl/depth-atlas.ts`).
    pub fn draw_depth_atlas(
        &mut self,
        texture: u32,
        width: u32,
        height: u32,
        passes: &[DepthAtlasPass],
    ) -> Result<(), String> {
        self.opened()?;
        if self.depth_atlas.is_none() {
            self.depth_atlas = Some(DepthAtlasTarget::new(&mut *self.device)?);
        }
        let atlas = self
            .depth_atlas
            .as_mut()
            .expect("depth atlas target just created");
        atlas.draw(
            &mut *self.device,
            &mut self.program,
            texture,
            width,
            height,
            passes,
        )
    }

    /// Framebuffer-adjacent leg: snapshot depth and blend the Q2 fog
    /// passes, creating the fog pass on first use (`Q2FogPass.draw`
    /// in `render/gl/fog.ts`).
    pub fn draw_fog(
        &mut self,
        camera: &SceneCamera,
        fog: &SceneQ2Fog,
        far_depth: f64,
        sky_drawn: bool,
    ) -> Result<(), String> {
        self.opened()?;
        if self.fog.is_none() {
            self.fog = Some(Q2FogPass::new(&mut *self.device)?);
        }
        let target = (self.width, self.height);
        let pass = self.fog.as_mut().expect("fog pass just created");
        pass.draw(&mut *self.device, camera, fog, far_depth, sky_drawn, target)
    }

    /// Framebuffer leg: ensure the object-opacity targets exist and
    /// are allocated at the current size (`GlObjectOpacity` in
    /// `render/gl/object-opacity.ts`).
    pub fn ensure_object_opacity(&mut self) -> Result<&mut GlObjectOpacity, String> {
        self.opened()?;
        if self.object_opacity.is_none() {
            let precision = self.precision();
            self.object_opacity = Some(GlObjectOpacity::new(&mut *self.device, precision)?);
        }
        let (width, height) = (self.width, self.height);
        let opacity = self
            .object_opacity
            .as_mut()
            .expect("object opacity pass just created");
        opacity.allocate(&mut *self.device, width, height);
        Ok(opacity)
    }

    /// Framebuffer leg: begin capturing child draws at reduced
    /// opacity (allocate, copy backdrops, bind the child target).
    pub fn begin_object_opacity(&mut self) -> Result<bool, String> {
        let (width, height) = (self.width, self.height);
        self.ensure_object_opacity()?;
        let opacity = self
            .object_opacity
            .as_mut()
            .expect("object opacity pass just created");
        opacity.copy_backdrops(&mut *self.device, width, height)?;
        Ok(opacity.bind(&mut *self.device))
    }

    /// Framebuffer leg: composite the captured child result over the
    /// backdrop at `opacity` and end the capture.
    pub fn composite_object_opacity(
        &mut self,
        opacity: f32,
        viewport: [i32; 4],
        scissor: [i32; 4],
        clipped: bool,
    ) -> Result<(), String> {
        self.opened()?;
        let (width, height) = (self.width, self.height);
        let pass = self
            .object_opacity
            .as_mut()
            .ok_or_else(|| "OpenGL object opacity pass is not active".to_string())?;
        pass.composite(
            &mut *self.device,
            opacity,
            width,
            height,
            viewport,
            scissor,
            clipped,
        );
        pass.end_child();
        Ok(())
    }

    /// Framebuffer leg: bind the output-gamma target for `buffer`,
    /// creating the pass (with its gamma `table`) on first use
    /// (`GlOutputGamma.bind` in `render/gl/output-gamma.ts`).
    /// Returns whether the target storage changed.
    pub fn bind_output_gamma(&mut self, buffer: u32, table: &[u8]) -> Result<bool, String> {
        self.opened()?;
        if self.output_gamma.is_none() {
            let precision = self.precision();
            self.output_gamma = Some(GlOutputGamma::new(&mut *self.device, precision, table)?);
        } else if let Some(pass) = self.output_gamma.as_ref() {
            pass.update(&mut *self.device, table);
        }
        let (width, height) = (self.width, self.height);
        let pass = self
            .output_gamma
            .as_mut()
            .expect("output gamma pass just created");
        pass.bind(&mut *self.device, buffer, width, height)
    }

    /// Framebuffer leg: select the default framebuffer for `buffer`
    /// through the gamma pass (`GlOutputGamma.selectDefault`).
    pub fn select_default_framebuffer(&mut self, buffer: u32) -> Result<(), String> {
        self.opened()?;
        if let Some(pass) = self.output_gamma.as_ref() {
            pass.select_default(&mut *self.device, buffer);
        } else {
            self.device.bind_framebuffer(FRAMEBUFFER, 0);
            self.device.draw_buffer(buffer);
        }
        Ok(())
    }

    /// Framebuffer leg: finish the gamma pass for `buffer` (blit the
    /// corrected target to the default framebuffer).
    pub fn finish_output_gamma(&mut self, buffer: u32) -> Result<(), String> {
        self.opened()?;
        if let Some(pass) = self.output_gamma.as_mut() {
            pass.finish(&mut *self.device, buffer);
        }
        Ok(())
    }

    /// Read back the current frame as RGBA bytes at the tracked size
    /// (`readPixels` with the pack pixel-store leg).
    pub fn read_rgba(&mut self) -> Vec<u8> {
        let (width, height) = (self.width as i32, self.height as i32);
        let mut pixels = Vec::new();
        with_pack_pixel_store(&mut *self.device, |device| {
            pixels = device.read_pixels(0, 0, width, height, 0x1908, 0x1401);
        });
        pixels
    }

    /// Flush all submitted work (`glFinish`).
    pub fn finish(&mut self) {
        self.device.finish();
    }

    /// Present the finished frame (buffer swap leg).
    pub fn present(&mut self) {
        self.device.swap_buffers();
    }

    /// Tear down every pass in reverse creation order, then the
    /// stage programs and the texture registry. Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        if let Some(mut pass) = self.output_gamma.take() {
            pass.close(&mut *self.device);
        }
        if let Some(mut pass) = self.object_opacity.take() {
            pass.destroy(&mut *self.device);
        }
        if let Some(mut atlas) = self.depth_atlas.take() {
            atlas.close(&mut *self.device);
        }
        if let Some(mut pass) = self.fog.take() {
            pass.close(&mut *self.device);
        }
        self.program.close(&mut *self.device);
        let mut submission = GlDeviceTextures::new(&mut *self.device);
        self.textures.close(&mut submission);
    }
}
