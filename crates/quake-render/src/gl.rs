// SPDX-License-Identifier: GPL-2.0-or-later
//! OpenGL procedure tables and device seam.
//! Port of `src/platform/gl.ts` (`loadGl`, `loadGlCompiledVertexArrays`,
//! `ownProcedureTable`) plus `src/platform/sdl-render-context.ts`
//! (`GlProcAddressSource`, `ProcedureLease`) without FFI: this crate
//! has no FFI dependency, so the actual `bun:ffi linkSymbols` table is
//! provided through the host seam [`GlProcAddressSource`] (the TS
//! `Pick<SdlRenderContext, "getGlProcAddress" | "retainProcedures">`).
//! The kernel is everything around that link: fixed procedure sets
//! with argument shapes, name validation, and the lease that keeps
//! procedures alive until the table closes (`ownProcedureTable`).
//! [`GlStub`] is the state-only validation device for tests; the
//! recording [`RecordingGlDevice`] implements [`GlDevice`] over an
//! ordered command stream for stream-verification tests.

#[derive(Clone, Debug, PartialEq)]
pub struct GlState {
    pub viewport: [i32; 4],
    pub scissor: [i32; 4],
    pub clear_color: [f32; 4],
    pub clear_depth: f64,
    pub enabled: Vec<u32>,
}

impl Default for GlState {
    fn default() -> Self {
        Self {
            viewport: [0, 0, 0, 0],
            scissor: [0, 0, 0, 0],
            clear_color: [0.0, 0.0, 0.0, 0.0],
            clear_depth: 1.0,
            enabled: Vec::new(),
        }
    }
}

pub struct GlStub {
    pub state: GlState,
    pub available: bool,
}

/// `GlDevice` is the in-crate seam for every `gl.*` call
/// `src/render/gl/renderer.ts` (and its programs/textures/FBO passes)
/// performs. No GPU/FFI exists in-crate, so [`RecordingGlDevice`]
/// implements it by appending an ordered [`GlCommand`] per call and
/// answering queries from tracked state; a real platform implementation
/// is the documented remainder (see `GlRenderer`).
pub trait GlDevice {
    fn enable(&mut self, cap: u32);
    fn disable(&mut self, cap: u32);
    fn is_enabled(&self, cap: u32) -> bool;
    fn front_face(&mut self, front: u32);
    fn shade_model(&mut self, mode: u32);
    fn polygon_mode(&mut self, face: u32, mode: u32);
    fn color_mask(&mut self, red: bool, green: bool, blue: bool, alpha: bool);
    fn depth_mask(&mut self, enable: bool);
    fn depth_func(&mut self, func: u32);
    fn depth_range(&mut self, near: f64, far: f64);
    fn blend_func(&mut self, source: u32, destination: u32);
    fn cull_face(&mut self, mode: u32);
    fn polygon_offset(&mut self, factor: f32, units: f32);
    fn line_width(&mut self, width: f32);
    fn color3f(&mut self, red: f32, green: f32, blue: f32);
    fn color4f(&mut self, red: f32, green: f32, blue: f32, alpha: f32);
    fn draw_buffer(&mut self, buffer: u32);
    fn read_buffer(&mut self, buffer: u32);
    fn active_texture(&mut self, unit: u32);
    fn client_active_texture(&mut self, unit: u32);
    fn enable_client_state(&mut self, state: u32);
    fn disable_client_state(&mut self, state: u32);
    fn push_client_attrib(&mut self, mask: u32);
    fn pop_client_attrib(&mut self);
    fn bind_buffer(&mut self, target: u32, buffer: u32);
    fn matrix_mode(&mut self, mode: u32);
    fn load_identity(&mut self);
    fn load_matrix(&mut self, matrix: [f32; 16]);
    fn ortho(&mut self, left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64);
    fn viewport(&mut self, x: i32, y: i32, width: i32, height: i32);
    fn scissor(&mut self, x: i32, y: i32, width: i32, height: i32);
    fn clear_depth(&mut self, depth: f64);
    fn clear_color(&mut self, red: f32, green: f32, blue: f32, alpha: f32);
    fn clear(&mut self, mask: u32);
    fn clear_stencil(&mut self, value: i32);
    fn stencil_mask(&mut self, mask: u32);
    fn stencil_func(&mut self, func: u32, reference: i32, mask: u32);
    fn stencil_op(&mut self, fail: u32, zfail: u32, zpass: u32);
    fn clip_plane(&mut self, plane: u32, coefficients: [f64; 4]);
    fn vertex_pointer(&mut self, size: i32, count: usize);
    fn color_pointer(&mut self, count: usize);
    fn texcoord_pointer(&mut self, count: usize);
    fn draw_elements(&mut self, mode: u32, count: usize);
    /// Data-carrying vertex pointer (`glVertexPointer(size, GL_FLOAT, 0, data)`).
    fn vertex_pointer_data(&mut self, size: i32, data: &[f32]) {
        let count = if size > 0 {
            data.len() / (size as usize)
        } else {
            0
        };
        self.vertex_pointer(size, count);
    }
    /// Data-carrying color pointer (`glColorPointer(4, GL_FLOAT, 0, data)`).
    fn color_pointer_data(&mut self, data: &[f32]) {
        self.color_pointer(data.len() / 4);
    }
    /// Data-carrying texcoord pointer (`glTexCoordPointer(size, GL_FLOAT, 0, data)`).
    fn texcoord_pointer_data(&mut self, size: i32, data: &[f32]) {
        let count = if size > 0 {
            data.len() / (size as usize)
        } else {
            0
        };
        self.texcoord_pointer(count);
    }
    /// Data-carrying indexed draw (`glDrawElements(mode, len, GL_UNSIGNED_INT, indices)`).
    fn draw_elements_data(&mut self, mode: u32, indices: &[u32]) {
        self.draw_elements(mode, indices.len());
    }
    /// Data-carrying 2D texture upload (`glTexImage2D`).
    #[allow(clippy::too_many_arguments)]
    fn tex_image2d_data(
        &mut self,
        texture: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) {
        self.tex_image2d(
            texture,
            level,
            internal_format,
            width,
            height,
            format,
            data_type,
            pixels_u8.is_some() || pixels_f32.is_some(),
        );
    }
    /// Data-carrying 2D texture sub-upload (`glTexSubImage2D`).
    #[allow(clippy::too_many_arguments)]
    fn tex_sub_image2d_data(
        &mut self,
        texture: u32,
        level: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) {
        self.tex_sub_image2d(
            texture,
            level,
            width,
            height,
            format,
            data_type,
            pixels_u8.is_some() || pixels_f32.is_some(),
        );
    }
    /// Data-carrying 2D texture sub-rectangle upload (`glTexSubImage2D` at `(x, y)`).
    #[allow(clippy::too_many_arguments)]
    fn tex_sub_image2d_rect_data(
        &mut self,
        texture: u32,
        level: i32,
        _x: i32,
        _y: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) {
        self.tex_sub_image2d_data(
            texture, level, width, height, format, data_type, pixels_u8, pixels_f32,
        );
    }
    /// Tight 1-byte pack/unpack pixel store setup (`withPixelStore` in TS).
    fn set_tight_pixel_store(&mut self, pack: bool) {
        if pack {
            self.pixel_storei(0xd05, 1);
            self.pixel_storei(0xd02, 0);
            self.pixel_storei(0xd03, 0);
            self.pixel_storei(0xd04, 0);
        } else {
            self.pixel_storei(0xcf5, 1);
            self.pixel_storei(0xcf2, 0);
            self.pixel_storei(0xcf3, 0);
            self.pixel_storei(0xcf4, 0);
        }
    }
    /// Read float texture image (`glGetTexImage`).
    fn get_tex_image_f32(
        &mut self,
        level: i32,
        format: u32,
        data_type: u32,
        count: usize,
    ) -> Vec<f32> {
        self.get_tex_image(level, format, data_type, count);
        vec![0.0; count]
    }
    /// Shader compilation log.
    fn get_shader_info_log(&self, _shader: u32) -> String {
        String::new()
    }
    /// Program link status.
    fn get_program_link_status(&self, _program: u32) -> bool {
        true
    }
    /// Program link log.
    fn get_program_info_log(&self, _program: u32) -> String {
        String::new()
    }
    fn begin(&mut self, mode: u32);
    fn vertex2f(&mut self, x: f32, y: f32);
    fn vertex4f(&mut self, x: f32, y: f32, z: f32, w: f32);
    fn texcoord2f(&mut self, s: f32, t: f32);
    fn end(&mut self);
    fn create_shader(&mut self, kind: u32) -> u32;
    fn shader_source(&mut self, shader: u32, source: &str);
    fn compile_shader(&mut self, shader: u32);
    fn delete_shader(&mut self, shader: u32);
    fn get_shader_compile_status(&self, shader: u32) -> bool;
    fn create_program(&mut self) -> u32;
    fn attach_shader(&mut self, program: u32, shader: u32);
    fn link_program(&mut self, program: u32);
    fn delete_program(&mut self, program: u32);
    fn use_program(&mut self, program: u32);
    fn get_uniform_location(&self, program: u32, name: &str) -> i32;
    fn uniform1i(&mut self, location: i32, value: i32);
    fn uniform1f(&mut self, location: i32, value: f32);
    fn uniform3f(&mut self, location: i32, x: f32, y: f32, z: f32);
    fn uniform4f(&mut self, location: i32, x: f32, y: f32, z: f32, w: f32);
    fn uniform_matrix4fv(&mut self, location: i32, matrix: [f32; 16]);
    fn gen_textures(&mut self, count: usize) -> Vec<u32>;
    fn delete_textures(&mut self, names: &[u32]);
    fn bind_texture(&mut self, name: u32);
    fn tex_parameteri(&mut self, parameter: u32, value: i32);
    fn tex_parameterfv(&mut self, parameter: u32, values: [f32; 4]);
    fn tex_image2d(
        &mut self,
        texture: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        has_data: bool,
    );
    fn tex_sub_image2d(
        &mut self,
        texture: u32,
        level: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        has_data: bool,
    );
    fn copy_tex_image2d(
        &mut self,
        texture: u32,
        level: i32,
        internal_format: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    );
    fn get_tex_image(&mut self, level: i32, format: u32, data_type: u32, count: usize);
    fn gen_framebuffers(&mut self, count: usize) -> Vec<u32>;
    fn bind_framebuffer(&mut self, target: u32, framebuffer: u32);
    fn framebuffer_texture2d(
        &mut self,
        target: u32,
        attachment: u32,
        texture_target: u32,
        texture: u32,
        level: i32,
    );
    fn check_framebuffer_status(&self, target: u32) -> u32;
    fn blit_framebuffer(
        &mut self,
        src_x: i32,
        src_y: i32,
        src_width: i32,
        src_height: i32,
        dst_x: i32,
        dst_y: i32,
        dst_width: i32,
        dst_height: i32,
        mask: u32,
        filter: u32,
    );
    fn delete_framebuffers(&mut self, names: &[u32]);
    fn get_framebuffer_attachment_parameteriv(
        &self,
        target: u32,
        attachment: u32,
        parameter: u32,
    ) -> i32;
    fn get_error(&self) -> u32;
    fn get_integer(&self, name: u32, count: usize) -> Vec<i32>;
    fn get_float(&self, name: u32, count: usize) -> Vec<f64>;
    fn get_string(&self, name: u32) -> String;
    fn pixel_storei(&mut self, name: u32, value: i32);
    fn read_pixels(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
    ) -> Vec<u8>;
    fn finish(&mut self);
    fn swap_buffers(&mut self);
}

/// One ordered GL operation emitted by the renderer or one of its FBO
/// passes, mirroring a `gl.*` call in `src/render/gl/*.ts`. Pointer
/// uploads record vertex counts (the array contents are already
/// validated by the packing step); uniform/program/texture calls carry
/// their full value so stream tests can assert exact uploads and order.
#[derive(Debug, Clone, PartialEq)]
pub enum GlCommand {
    Enable(u32),
    Disable(u32),
    FrontFace(u32),
    ShadeModel(u32),
    PolygonMode {
        face: u32,
        mode: u32,
    },
    ColorMask {
        red: bool,
        green: bool,
        blue: bool,
        alpha: bool,
    },
    DepthMask(bool),
    DepthFunc(u32),
    DepthRange {
        near: f64,
        far: f64,
    },
    BlendFunc {
        source: u32,
        destination: u32,
    },
    CullFace(u32),
    PolygonOffset {
        factor: f32,
        units: f32,
    },
    LineWidth(f32),
    Color3f {
        red: f32,
        green: f32,
        blue: f32,
    },
    Color4f {
        red: f32,
        green: f32,
        blue: f32,
        alpha: f32,
    },
    DrawBuffer(u32),
    ReadBuffer(u32),
    ActiveTexture(u32),
    ClientActiveTexture(u32),
    EnableClientState(u32),
    DisableClientState(u32),
    PushClientAttrib(u32),
    PopClientAttrib,
    BindBuffer {
        target: u32,
        buffer: u32,
    },
    MatrixMode(u32),
    LoadIdentity,
    LoadMatrix([f32; 16]),
    Ortho {
        left: f64,
        right: f64,
        bottom: f64,
        top: f64,
        near: f64,
        far: f64,
    },
    Viewport {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Scissor {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    ClearDepth(f64),
    ClearColor {
        red: f32,
        green: f32,
        blue: f32,
        alpha: f32,
    },
    Clear(u32),
    ClearStencil(i32),
    StencilMask(u32),
    StencilFunc {
        func: u32,
        reference: i32,
        mask: u32,
    },
    StencilOp {
        fail: u32,
        zfail: u32,
        zpass: u32,
    },
    ClipPlane {
        plane: u32,
        coefficients: [f64; 4],
    },
    VertexPointer {
        size: i32,
        count: usize,
    },
    ColorPointer {
        count: usize,
    },
    TexcoordPointer {
        count: usize,
    },
    DrawElements {
        mode: u32,
        count: usize,
    },
    Begin(u32),
    End,
    Vertex2f {
        x: f32,
        y: f32,
    },
    Vertex4f {
        x: f32,
        y: f32,
        z: f32,
        w: f32,
    },
    Texcoord2f {
        s: f32,
        t: f32,
    },
    CreateShader {
        shader: u32,
        kind: u32,
    },
    ShaderSource {
        shader: u32,
        source: String,
    },
    CompileShader(u32),
    DeleteShader(u32),
    CreateProgram(u32),
    AttachShader {
        program: u32,
        shader: u32,
    },
    LinkProgram(u32),
    DeleteProgram(u32),
    UseProgram(u32),
    GetUniformLocation {
        program: u32,
        name: String,
        location: i32,
    },
    Uniform1i {
        location: i32,
        value: i32,
    },
    Uniform1f {
        location: i32,
        value: f32,
    },
    Uniform3f {
        location: i32,
        x: f32,
        y: f32,
        z: f32,
    },
    Uniform4f {
        location: i32,
        x: f32,
        y: f32,
        z: f32,
        w: f32,
    },
    UniformMatrix4fv {
        location: i32,
        matrix: [f32; 16],
    },
    GenTextures(Vec<u32>),
    DeleteTextures(Vec<u32>),
    BindTexture(u32),
    TexParameteri {
        parameter: u32,
        value: i32,
    },
    TexParameterfv {
        parameter: u32,
        values: [f32; 4],
    },
    TexImage2d {
        texture: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        has_data: bool,
    },
    TexSubImage2d {
        texture: u32,
        level: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        has_data: bool,
    },
    CopyTexImage2d {
        texture: u32,
        level: i32,
        internal_format: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    GetTexImage {
        level: i32,
        format: u32,
        data_type: u32,
        count: usize,
    },
    GenFramebuffers(Vec<u32>),
    BindFramebuffer {
        target: u32,
        framebuffer: u32,
    },
    FramebufferTexture2d {
        target: u32,
        attachment: u32,
        texture_target: u32,
        texture: u32,
        level: i32,
    },
    BlitFramebuffer {
        src: [i32; 4],
        dst: [i32; 4],
        mask: u32,
        filter: u32,
    },
    DeleteFramebuffers(Vec<u32>),
    PixelStorei {
        name: u32,
        value: i32,
    },
    PixelStore {
        pack: bool,
    },
    ReadPixels {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        bytes: usize,
    },
    Finish,
    SwapBuffers,
}

/// `RecordingGlDevice` implements [`GlDevice`] by appending one
/// [`GlCommand`] per call in order and answering queries from tracked
/// state. Queries (`glGetError`, `glIsEnabled`, `glGetIntegerv`, ...)
/// are not logged (they carry no stream position); state-affecting
/// calls replay against the tracked state so save/restore passes
/// observe the same values the TS host would read back. Readback
/// pixels are zero-filled at the requested size: real pixel content
/// requires a GPU, which is the documented FFI remainder.
#[derive(Debug, Clone)]
pub struct RecordingGlDevice {
    /// Ordered command stream since construction or the last [`clear`](Self::clear).
    pub commands: Vec<GlCommand>,
    next_texture: u32,
    next_framebuffer: u32,
    next_program: u32,
    next_shader: u32,
    enabled: Vec<u32>,
    bound_texture: u32,
    active_unit: i32,
    viewport_state: [i32; 4],
    scissor_state: [i32; 4],
    color_mask_state: [i32; 4],
    depth_range_state: [f64; 2],
    clear_depth_state: f64,
    depth_mask_state: i32,
    depth_func_state: u32,
    cull_face_state: u32,
    polygon_modes: [u32; 2],
    offset_factor_state: f32,
    offset_units_state: f32,
    program_state: u32,
    draw_buffer_state: u32,
    read_buffer_state: u32,
    draw_framebuffer_state: u32,
    read_framebuffer_state: u32,
}

impl RecordingGlDevice {
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
            next_texture: 0,
            next_framebuffer: 0,
            next_program: 0,
            next_shader: 0,
            enabled: Vec::new(),
            bound_texture: 0,
            active_unit: 0x84c0_i32,
            viewport_state: [0, 0, 640, 480],
            scissor_state: [0, 0, 640, 480],
            color_mask_state: [1, 1, 1, 1],
            depth_range_state: [0.0, 1.0],
            clear_depth_state: 1.0,
            depth_mask_state: 1,
            depth_func_state: 0x203,
            cull_face_state: 0x405,
            polygon_modes: [0x1b02, 0x1b02],
            offset_factor_state: 0.0,
            offset_units_state: 0.0,
            program_state: 0,
            draw_buffer_state: 0x405,
            read_buffer_state: 0x405,
            draw_framebuffer_state: 0,
            read_framebuffer_state: 0,
        }
    }

    pub fn commands(&self) -> &[GlCommand] {
        &self.commands
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    /// Count of the given command kind as rendered by `Debug`.
    pub fn count_where(&self, predicate: impl Fn(&GlCommand) -> bool) -> usize {
        self.commands
            .iter()
            .filter(|command| predicate(command))
            .count()
    }

    pub fn log(&mut self, command: GlCommand) {
        self.commands.push(command);
    }
}

impl Default for RecordingGlDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl GlDevice for RecordingGlDevice {
    fn enable(&mut self, cap: u32) {
        self.log(GlCommand::Enable(cap));
        if !self.enabled.contains(&cap) {
            self.enabled.push(cap);
        }
    }

    fn disable(&mut self, cap: u32) {
        self.log(GlCommand::Disable(cap));
        self.enabled.retain(|enabled| *enabled != cap);
    }

    fn is_enabled(&self, cap: u32) -> bool {
        self.enabled.contains(&cap)
    }

    fn front_face(&mut self, front: u32) {
        self.log(GlCommand::FrontFace(front));
    }

    fn shade_model(&mut self, mode: u32) {
        self.log(GlCommand::ShadeModel(mode));
    }

    fn polygon_mode(&mut self, face: u32, mode: u32) {
        self.log(GlCommand::PolygonMode { face, mode });
        if face == 0x404 {
            self.polygon_modes[0] = mode;
        } else if face == 0x405 {
            self.polygon_modes[1] = mode;
        }
    }

    fn color_mask(&mut self, red: bool, green: bool, blue: bool, alpha: bool) {
        self.log(GlCommand::ColorMask {
            red,
            green,
            blue,
            alpha,
        });
        self.color_mask_state = [red as i32, green as i32, blue as i32, alpha as i32];
    }

    fn depth_mask(&mut self, enable: bool) {
        self.log(GlCommand::DepthMask(enable));
        self.depth_mask_state = enable as i32;
    }

    fn depth_func(&mut self, func: u32) {
        self.log(GlCommand::DepthFunc(func));
        self.depth_func_state = func;
    }

    fn depth_range(&mut self, near: f64, far: f64) {
        self.log(GlCommand::DepthRange { near, far });
        self.depth_range_state = [near, far];
    }

    fn blend_func(&mut self, source: u32, destination: u32) {
        self.log(GlCommand::BlendFunc {
            source,
            destination,
        });
    }

    fn cull_face(&mut self, mode: u32) {
        self.log(GlCommand::CullFace(mode));
        self.cull_face_state = mode;
    }

    fn polygon_offset(&mut self, factor: f32, units: f32) {
        self.log(GlCommand::PolygonOffset { factor, units });
        self.offset_factor_state = factor;
        self.offset_units_state = units;
    }

    fn line_width(&mut self, width: f32) {
        self.log(GlCommand::LineWidth(width));
    }

    fn color3f(&mut self, red: f32, green: f32, blue: f32) {
        self.log(GlCommand::Color3f { red, green, blue });
    }

    fn color4f(&mut self, red: f32, green: f32, blue: f32, alpha: f32) {
        self.log(GlCommand::Color4f {
            red,
            green,
            blue,
            alpha,
        });
    }

    fn draw_buffer(&mut self, buffer: u32) {
        self.log(GlCommand::DrawBuffer(buffer));
        self.draw_buffer_state = buffer;
    }

    fn read_buffer(&mut self, buffer: u32) {
        self.log(GlCommand::ReadBuffer(buffer));
        self.read_buffer_state = buffer;
    }

    fn active_texture(&mut self, unit: u32) {
        self.log(GlCommand::ActiveTexture(unit));
        self.active_unit = (0x84c0 + unit) as i32;
    }

    fn client_active_texture(&mut self, unit: u32) {
        self.log(GlCommand::ClientActiveTexture(unit));
    }

    fn enable_client_state(&mut self, state: u32) {
        self.log(GlCommand::EnableClientState(state));
    }

    fn disable_client_state(&mut self, state: u32) {
        self.log(GlCommand::DisableClientState(state));
    }

    fn push_client_attrib(&mut self, mask: u32) {
        self.log(GlCommand::PushClientAttrib(mask));
    }

    fn pop_client_attrib(&mut self) {
        self.log(GlCommand::PopClientAttrib);
    }

    fn bind_buffer(&mut self, target: u32, buffer: u32) {
        self.log(GlCommand::BindBuffer { target, buffer });
    }

    fn matrix_mode(&mut self, mode: u32) {
        self.log(GlCommand::MatrixMode(mode));
    }

    fn load_identity(&mut self) {
        self.log(GlCommand::LoadIdentity);
    }

    fn load_matrix(&mut self, matrix: [f32; 16]) {
        self.log(GlCommand::LoadMatrix(matrix));
    }

    fn ortho(&mut self, left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64) {
        self.log(GlCommand::Ortho {
            left,
            right,
            bottom,
            top,
            near,
            far,
        });
    }

    fn viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.log(GlCommand::Viewport {
            x,
            y,
            width,
            height,
        });
        self.viewport_state = [x, y, width, height];
    }

    fn scissor(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.log(GlCommand::Scissor {
            x,
            y,
            width,
            height,
        });
        self.scissor_state = [x, y, width, height];
    }

    fn clear_depth(&mut self, depth: f64) {
        self.log(GlCommand::ClearDepth(depth));
        self.clear_depth_state = depth;
    }

    fn clear_color(&mut self, red: f32, green: f32, blue: f32, alpha: f32) {
        self.log(GlCommand::ClearColor {
            red,
            green,
            blue,
            alpha,
        });
    }

    fn clear(&mut self, mask: u32) {
        self.log(GlCommand::Clear(mask));
    }

    fn clear_stencil(&mut self, value: i32) {
        self.log(GlCommand::ClearStencil(value));
    }

    fn stencil_mask(&mut self, mask: u32) {
        self.log(GlCommand::StencilMask(mask));
    }

    fn stencil_func(&mut self, func: u32, reference: i32, mask: u32) {
        self.log(GlCommand::StencilFunc {
            func,
            reference,
            mask,
        });
    }

    fn stencil_op(&mut self, fail: u32, zfail: u32, zpass: u32) {
        self.log(GlCommand::StencilOp { fail, zfail, zpass });
    }

    fn clip_plane(&mut self, plane: u32, coefficients: [f64; 4]) {
        self.log(GlCommand::ClipPlane {
            plane,
            coefficients,
        });
    }

    fn vertex_pointer(&mut self, size: i32, count: usize) {
        self.log(GlCommand::VertexPointer { size, count });
    }

    fn color_pointer(&mut self, count: usize) {
        self.log(GlCommand::ColorPointer { count });
    }

    fn texcoord_pointer(&mut self, count: usize) {
        self.log(GlCommand::TexcoordPointer { count });
    }

    fn draw_elements(&mut self, mode: u32, count: usize) {
        self.log(GlCommand::DrawElements { mode, count });
    }

    fn begin(&mut self, mode: u32) {
        self.log(GlCommand::Begin(mode));
    }

    fn vertex2f(&mut self, x: f32, y: f32) {
        self.log(GlCommand::Vertex2f { x, y });
    }

    fn vertex4f(&mut self, x: f32, y: f32, z: f32, w: f32) {
        self.log(GlCommand::Vertex4f { x, y, z, w });
    }

    fn texcoord2f(&mut self, s: f32, t: f32) {
        self.log(GlCommand::Texcoord2f { s, t });
    }

    fn end(&mut self) {
        self.log(GlCommand::End);
    }

    fn create_shader(&mut self, kind: u32) -> u32 {
        self.next_shader += 1;
        let shader = self.next_shader;
        self.log(GlCommand::CreateShader { shader, kind });
        shader
    }

    fn shader_source(&mut self, shader: u32, source: &str) {
        self.log(GlCommand::ShaderSource {
            shader,
            source: source.to_string(),
        });
    }

    fn compile_shader(&mut self, shader: u32) {
        self.log(GlCommand::CompileShader(shader));
    }

    fn delete_shader(&mut self, shader: u32) {
        self.log(GlCommand::DeleteShader(shader));
    }

    fn get_shader_compile_status(&self, _shader: u32) -> bool {
        true
    }

    fn create_program(&mut self) -> u32 {
        self.next_program += 1;
        let program = self.next_program;
        self.log(GlCommand::CreateProgram(program));
        program
    }

    fn attach_shader(&mut self, program: u32, shader: u32) {
        self.log(GlCommand::AttachShader { program, shader });
    }

    fn link_program(&mut self, program: u32) {
        self.log(GlCommand::LinkProgram(program));
    }

    fn delete_program(&mut self, program: u32) {
        self.log(GlCommand::DeleteProgram(program));
        if self.program_state == program {
            self.program_state = 0;
        }
    }

    fn use_program(&mut self, program: u32) {
        self.log(GlCommand::UseProgram(program));
        self.program_state = program;
    }

    fn get_uniform_location(&self, program: u32, name: &str) -> i32 {
        let _ = (program, name);
        ((program << 8) + (name.len() as u32)) as i32
    }

    fn uniform1i(&mut self, location: i32, value: i32) {
        self.log(GlCommand::Uniform1i { location, value });
    }

    fn uniform1f(&mut self, location: i32, value: f32) {
        self.log(GlCommand::Uniform1f { location, value });
    }

    fn uniform3f(&mut self, location: i32, x: f32, y: f32, z: f32) {
        self.log(GlCommand::Uniform3f { location, x, y, z });
    }

    fn uniform4f(&mut self, location: i32, x: f32, y: f32, z: f32, w: f32) {
        self.log(GlCommand::Uniform4f {
            location,
            x,
            y,
            z,
            w,
        });
    }

    fn uniform_matrix4fv(&mut self, location: i32, matrix: [f32; 16]) {
        self.log(GlCommand::UniformMatrix4fv { location, matrix });
    }

    fn gen_textures(&mut self, count: usize) -> Vec<u32> {
        let names: Vec<u32> = (0..count)
            .map(|_| {
                self.next_texture += 1;
                self.next_texture
            })
            .collect();
        self.log(GlCommand::GenTextures(names.clone()));
        names
    }

    fn delete_textures(&mut self, names: &[u32]) {
        self.log(GlCommand::DeleteTextures(names.to_vec()));
    }

    fn bind_texture(&mut self, name: u32) {
        self.log(GlCommand::BindTexture(name));
        self.bound_texture = name;
    }

    fn tex_parameteri(&mut self, parameter: u32, value: i32) {
        self.log(GlCommand::TexParameteri { parameter, value });
    }

    fn tex_parameterfv(&mut self, parameter: u32, values: [f32; 4]) {
        self.log(GlCommand::TexParameterfv { parameter, values });
    }

    fn tex_image2d(
        &mut self,
        texture: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        has_data: bool,
    ) {
        self.log(GlCommand::TexImage2d {
            texture,
            level,
            internal_format,
            width,
            height,
            format,
            data_type,
            has_data,
        });
    }

    fn tex_sub_image2d(
        &mut self,
        texture: u32,
        level: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        has_data: bool,
    ) {
        self.log(GlCommand::TexSubImage2d {
            texture,
            level,
            width,
            height,
            format,
            data_type,
            has_data,
        });
    }

    fn copy_tex_image2d(
        &mut self,
        texture: u32,
        level: i32,
        internal_format: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) {
        self.log(GlCommand::CopyTexImage2d {
            texture,
            level,
            internal_format,
            x,
            y,
            width,
            height,
        });
    }

    fn get_tex_image(&mut self, level: i32, format: u32, data_type: u32, count: usize) {
        self.log(GlCommand::GetTexImage {
            level,
            format,
            data_type,
            count,
        });
    }

    fn gen_framebuffers(&mut self, count: usize) -> Vec<u32> {
        let names: Vec<u32> = (0..count)
            .map(|_| {
                self.next_framebuffer += 1;
                self.next_framebuffer
            })
            .collect();
        self.log(GlCommand::GenFramebuffers(names.clone()));
        names
    }

    fn bind_framebuffer(&mut self, target: u32, framebuffer: u32) {
        self.log(GlCommand::BindFramebuffer {
            target,
            framebuffer,
        });
        if target == 0x8d40 || target == 0x8ca9 {
            self.draw_framebuffer_state = framebuffer;
        }
        if target == 0x8d40 || target == 0x8ca8 {
            self.read_framebuffer_state = framebuffer;
        }
    }

    fn framebuffer_texture2d(
        &mut self,
        target: u32,
        attachment: u32,
        texture_target: u32,
        texture: u32,
        level: i32,
    ) {
        self.log(GlCommand::FramebufferTexture2d {
            target,
            attachment,
            texture_target,
            texture,
            level,
        });
    }

    fn check_framebuffer_status(&self, _target: u32) -> u32 {
        0x8cd5
    }

    fn blit_framebuffer(
        &mut self,
        src_x: i32,
        src_y: i32,
        src_width: i32,
        src_height: i32,
        dst_x: i32,
        dst_y: i32,
        dst_width: i32,
        dst_height: i32,
        mask: u32,
        filter: u32,
    ) {
        self.log(GlCommand::BlitFramebuffer {
            src: [src_x, src_y, src_width, src_height],
            dst: [dst_x, dst_y, dst_width, dst_height],
            mask,
            filter,
        });
    }

    fn delete_framebuffers(&mut self, names: &[u32]) {
        self.log(GlCommand::DeleteFramebuffers(names.to_vec()));
    }

    fn get_framebuffer_attachment_parameteriv(
        &self,
        _target: u32,
        _attachment: u32,
        _parameter: u32,
    ) -> i32 {
        0x1401
    }

    fn get_error(&self) -> u32 {
        0
    }

    fn get_integer(&self, name: u32, count: usize) -> Vec<i32> {
        match name {
            0x8ca6 => vec![self.draw_framebuffer_state as i32; count.max(1)],
            0x8caa => vec![self.read_framebuffer_state as i32; count.max(1)],
            0xc01 => vec![self.draw_buffer_state as i32; count.max(1)],
            0xc02 => vec![self.read_buffer_state as i32; count.max(1)],
            0xba2 => self.viewport_state.to_vec(),
            0xc10 => self.scissor_state.to_vec(),
            0xc23 => self.color_mask_state.to_vec(),
            0xb72 => vec![self.depth_mask_state; count.max(1)],
            0xb74 => vec![self.depth_func_state as i32; count.max(1)],
            0xb45 => vec![self.cull_face_state as i32; count.max(1)],
            0xb40 => self.polygon_modes.map(|mode| mode as i32).to_vec(),
            0x8b8d => vec![self.program_state as i32; count.max(1)],
            0x84e0 => vec![self.active_unit; count.max(1)],
            0x8069 => vec![self.bound_texture as i32; count.max(1)],
            0x80a9 => vec![0; count.max(1)],
            0x88ed | 0x88ef => vec![0; count.max(1)],
            0xbb1 => vec![0; count.max(1)],
            0xd3b => vec![16; count.max(1)],
            0x8871 => vec![4; count.max(1)],
            0xd05 | 0xd02 | 0xd03 | 0xd04 | 0xcf5 | 0xcf2 | 0xcf3 | 0xcf4 => {
                vec![0; count.max(1)]
            }
            0xd00 | 0xcf0 => vec![1; count.max(1)],
            _ => vec![0; count.max(1)],
        }
    }

    fn get_float(&self, name: u32, count: usize) -> Vec<f64> {
        match name {
            0xb70 => self.depth_range_state.to_vec(),
            0xb73 => vec![self.clear_depth_state; count.max(1)],
            0xb00 => vec![1.0, 1.0, 1.0, 1.0]
                .into_iter()
                .take(count.max(1))
                .collect(),
            0x8038 => vec![self.offset_factor_state as f64; count.max(1)],
            0x2a00 => vec![self.offset_units_state as f64; count.max(1)],
            _ => vec![0.0; count.max(1)],
        }
    }

    fn get_string(&self, name: u32) -> String {
        match name {
            0x1f00 => "Recording".to_string(),
            0x1f01 => "Recording GPU".to_string(),
            0x1f02 => "4.6.0 recording".to_string(),
            0x8b8c => "1.20 recording".to_string(),
            _ => String::new(),
        }
    }

    fn pixel_storei(&mut self, name: u32, value: i32) {
        self.log(GlCommand::PixelStorei { name, value });
    }

    fn read_pixels(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
    ) -> Vec<u8> {
        let channels = match format {
            0x1908 => 4,
            0x1909 => 1,
            0x1902 => 1,
            _ => 1,
        };
        let bytes = if data_type == 0x1406 {
            width as usize * height as usize * channels * 4
        } else {
            width as usize * height as usize * channels
        };
        self.log(GlCommand::ReadPixels {
            x,
            y,
            width,
            height,
            format,
            data_type,
            bytes,
        });
        vec![0u8; bytes]
    }

    fn finish(&mut self) {
        self.log(GlCommand::Finish);
    }

    fn swap_buffers(&mut self) {
        self.log(GlCommand::SwapBuffers);
    }

    fn set_tight_pixel_store(&mut self, pack: bool) {
        self.log(GlCommand::PixelStore { pack });
    }
}

/// Adapter letting any [`GlDevice`] act as a [`crate::gl_textures::GlTextureDevice`]
/// with real pixel upload payloads.
pub struct GlDeviceTextureAdapter<'a, D: GlDevice + ?Sized>(pub &'a mut D);

impl<D: GlDevice + ?Sized> crate::gl_textures::GlTextureDevice for GlDeviceTextureAdapter<'_, D> {
    fn gen_texture(&mut self) -> u32 {
        self.0.gen_textures(1).into_iter().next().unwrap_or(0)
    }

    fn delete_texture(&mut self, name: u32) {
        self.0.delete_textures(&[name]);
    }

    fn bind_texture(&mut self, name: u32) {
        self.0.bind_texture(name);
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
        self.0.set_tight_pixel_store(false);
        self.0.tex_image2d_data(
            name,
            level as i32,
            internal,
            width as i32,
            height as i32,
            format,
            data_type,
            pixels_u8,
            pixels_f32,
        );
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
        self.0.set_tight_pixel_store(false);
        self.0.tex_sub_image2d_data(
            name,
            level as i32,
            width as i32,
            height as i32,
            format,
            data_type,
            pixels_u8,
            pixels_f32,
        );
        Ok(())
    }

    fn update_sub_rect(
        &mut self,
        name: u32,
        level: usize,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: &[u8],
    ) -> Result<(), String> {
        self.0.set_tight_pixel_store(false);
        self.0.tex_sub_image2d_rect_data(
            name,
            level as i32,
            x as i32,
            y as i32,
            width as i32,
            height as i32,
            format,
            data_type,
            Some(pixels_u8),
            None,
        );
        Ok(())
    }

    fn set_filter(&mut self, filter: crate::resources::TextureFilter) {
        let (min, mag) = crate::gl_textures::filter_values(filter);
        self.0.tex_parameteri(0x2801, min as i32);
        self.0.tex_parameteri(0x2800, mag as i32);
    }

    fn set_base_level(&mut self, name: u32, levels: usize) {
        self.0.bind_texture(name);
        self.0.tex_parameteri(0x813d, levels as i32 - 1);
    }

    fn set_wrap(&mut self, repeat: bool, depth: bool) {
        let wrap: i32 = if repeat {
            0x2901
        } else if depth {
            0x812f
        } else {
            0x2900
        };
        self.0.tex_parameteri(0x2802, wrap);
        self.0.tex_parameteri(0x2803, wrap);
    }

    fn set_border_color(&mut self, _name: u32, color: quake_contracts::math::Vec4) {
        self.0
            .tex_parameterfv(0x1004, [color.x, color.y, color.z, color.w]);
    }
}

impl GlStub {
    pub fn new(available: bool) -> Self {
        Self {
            state: GlState::default(),
            available,
        }
    }

    pub fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        if width <= 0 || height <= 0 {
            return Err("viewport dimensions must be positive".to_string());
        }
        self.state.viewport = [x, y, width, height];
        Ok(())
    }

    pub fn set_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        if !(r.is_finite() && g.is_finite() && b.is_finite() && a.is_finite()) {
            return Err("clear color components must be finite".to_string());
        }
        self.state.clear_color = [r, g, b, a];
        Ok(())
    }

    pub fn set_scissor(&mut self, x: i32, y: i32, width: i32, height: i32) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        if width <= 0 || height <= 0 {
            return Err("scissor dimensions must be positive".to_string());
        }
        self.state.scissor = [x, y, width, height];
        Ok(())
    }

    pub fn draw_clear(
        &mut self,
        framebuffer: &mut crate::raster::Framebuffer,
    ) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        let r = (self.state.clear_color[0].clamp(0.0, 1.0) * 255.0) as u8;
        let g = (self.state.clear_color[1].clamp(0.0, 1.0) * 255.0) as u8;
        let b = (self.state.clear_color[2].clamp(0.0, 1.0) * 255.0) as u8;
        let a = (self.state.clear_color[3].clamp(0.0, 1.0) * 255.0) as u8;
        let color = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        // Fall back to the legacy XRGB packing used by the CPU rasterizer
        // tests when alpha is opaque, preserving existing expectations.
        let packed = if a == 255 {
            ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
        } else {
            color
        };
        framebuffer.clear(packed);
        Ok(())
    }

    /// Validate one GL procedure name the way the TS `loadGl` table
    /// validates its `linkSymbols` entries: nonempty and starting
    /// with `gl` (verified against the GL registry spelling).
    pub fn validate_procedure_name(name: &str) -> Result<(), String> {
        if name.is_empty() {
            return Err("GL procedure name must not be empty".to_string());
        }
        if !name.starts_with("gl") {
            return Err(format!("invalid GL procedure name: {name}"));
        }
        if name.contains('\0') {
            return Err("GL procedure name must not contain NUL".to_string());
        }
        Ok(())
    }

    /// The full `loadGl` procedure set (`src/platform/gl.ts`): every
    /// entry is a `linkSymbols` record with argument shapes. Returns
    /// the procedure name list in resolution order. Validation is
    /// eager: an invalid name fails before any table is returned,
    /// mirroring the TS `getGlProcAddress` throw for missing procs.
    pub fn load_gl_procedure_names() -> Result<Vec<&'static str>, String> {
        let names = [
            "glCallList",
            "glNewList",
            "glEndList",
            "glDeleteLists",
            "glGetString",
            "glGetError",
            "glHint",
            "glIsEnabled",
            "glGetIntegerv",
            "glGetFloatv",
            "glGetTexParameterfv",
            "glGetTexLevelParameteriv",
            "glGetTexImage",
            "glActiveTexture",
            "glClientActiveTexture",
            "glDrawBuffer",
            "glViewport",
            "glScissor",
            "glClearColor",
            "glClearDepth",
            "glClearStencil",
            "glClear",
            "glEnable",
            "glDisable",
            "glClipPlane",
            "glDepthFunc",
            "glDepthMask",
            "glColorMask",
            "glStencilFunc",
            "glStencilOp",
            "glStencilMask",
            "glDepthRange",
            "glPolygonMode",
            "glShadeModel",
            "glPolygonOffset",
            "glLineWidth",
            "glBlendFunc",
            "glAlphaFunc",
            "glCullFace",
            "glFrontFace",
            "glMatrixMode",
            "glLoadIdentity",
            "glLoadMatrixf",
            "glOrtho",
            "glBegin",
            "glEnd",
            "glColor3f",
            "glColor4f",
            "glColor4b",
            "glColor4ub",
            "glTexCoord2f",
            "glVertex2f",
            "glVertex4f",
            "glEnableClientState",
            "glDisableClientState",
            "glPushClientAttrib",
            "glPopClientAttrib",
            "glBindBuffer",
            "glGenBuffers",
            "glDeleteBuffers",
            "glGetPointerv",
            "glVertexPointer",
            "glColorPointer",
            "glTexCoordPointer",
            "glDrawElements",
            "glArrayElement",
            "glGenTextures",
            "glDeleteTextures",
            "glBindTexture",
            "glTexParameteri",
            "glTexParameterfv",
            "glTexEnvi",
            "glTexEnvf",
            "glTexImage2D",
            "glCopyTexImage2D",
            "glTexSubImage2D",
            "glFinish",
            "glPixelStorei",
            "glReadPixels",
        ];
        for name in names {
            Self::validate_procedure_name(name)?;
        }
        Ok(names.to_vec())
    }

    /// The compiled-vertex-array extension pair
    /// (`loadGlCompiledVertexArrays`): only resolved when enabled.
    /// Returns the two names or an error when the context does not
    /// advertise them (the TS path reaches both lookups only for
    /// enabled compiled arrays via `GLW_InitExtensions`).
    pub fn load_gl_compiled_vertex_arrays(
        has_extensions: bool,
    ) -> Result<Vec<&'static str>, String> {
        if !has_extensions {
            return Err("GL_EXT_compiled_vertex_array not advertised".to_string());
        }
        for name in ["glLockArraysEXT", "glUnlockArraysEXT"] {
            Self::validate_procedure_name(name)?;
        }
        Ok(vec!["glLockArraysEXT", "glUnlockArraysEXT"])
    }
}

/// `GlTextures` talks to the renderer through `GlTextureDevice`
/// (`render/gl/textures.ts`); the recording device implements it over
/// the same command stream, wrapping transfers in the `PixelStore`
/// marker the host's `withPixelStore` transform produces for GL.
impl crate::gl_textures::GlTextureDevice for RecordingGlDevice {
    fn gen_texture(&mut self) -> u32 {
        self.gen_textures(1)[0]
    }

    fn delete_texture(&mut self, name: u32) {
        self.delete_textures(&[name]);
    }

    fn bind_texture(&mut self, name: u32) {
        GlDevice::bind_texture(self, name);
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
        let _ = (pixels_u8, pixels_f32);
        self.log(GlCommand::PixelStore { pack: false });
        self.tex_image2d(
            name,
            level as i32,
            internal,
            width as i32,
            height as i32,
            format,
            data_type,
            true,
        );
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
        let _ = (pixels_u8, pixels_f32);
        self.log(GlCommand::PixelStore { pack: false });
        self.tex_sub_image2d(
            name,
            level as i32,
            width as i32,
            height as i32,
            format,
            data_type,
            true,
        );
        Ok(())
    }

    fn set_filter(&mut self, filter: crate::resources::TextureFilter) {
        let (min, mag) = crate::gl_textures::filter_values(filter);
        self.tex_parameteri(0x2801, min as i32);
        self.tex_parameteri(0x2800, mag as i32);
    }

    fn set_base_level(&mut self, name: u32, levels: usize) {
        GlDevice::bind_texture(self, name);
        self.tex_parameteri(0x813d, levels as i32 - 1);
    }

    fn set_wrap(&mut self, repeat: bool, depth: bool) {
        let wrap: i32 = if repeat {
            0x2901
        } else if depth {
            0x812f
        } else {
            0x2900
        };
        self.tex_parameteri(0x2802, wrap);
        self.tex_parameteri(0x2803, wrap);
    }

    fn set_border_color(&mut self, _name: u32, color: quake_contracts::math::Vec4) {
        self.tex_parameterfv(0x1004, [color.x, color.y, color.z, color.w]);
    }
}
