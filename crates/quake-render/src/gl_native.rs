// SPDX-License-Identifier: GPL-2.0-or-later
//! Concrete OpenGL 2.1 + GLSL + FBO [`GlDevice`] backed by real GL procedures
//! resolved through `SDL_GL_GetProcAddress` (or any compatible loader).

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use crate::gl::GlDevice;
use crate::gl_renderer::GlCapabilities;

type GlEnableFn = unsafe extern "C" fn(u32);
type GlDisableFn = unsafe extern "C" fn(u32);
type GlIsEnabledFn = unsafe extern "C" fn(u32) -> u8;
type GlFrontFaceFn = unsafe extern "C" fn(u32);
type GlShadeModelFn = unsafe extern "C" fn(u32);
type GlPolygonModeFn = unsafe extern "C" fn(u32, u32);
type GlColorMaskFn = unsafe extern "C" fn(u8, u8, u8, u8);
type GlDepthMaskFn = unsafe extern "C" fn(u8);
type GlDepthFuncFn = unsafe extern "C" fn(u32);
type GlDepthRangeFn = unsafe extern "C" fn(f64, f64);
type GlBlendFuncFn = unsafe extern "C" fn(u32, u32);
type GlCullFaceFn = unsafe extern "C" fn(u32);
type GlPolygonOffsetFn = unsafe extern "C" fn(f32, f32);
type GlLineWidthFn = unsafe extern "C" fn(f32);
type GlColor3fFn = unsafe extern "C" fn(f32, f32, f32);
type GlColor4fFn = unsafe extern "C" fn(f32, f32, f32, f32);
type GlDrawBufferFn = unsafe extern "C" fn(u32);
type GlReadBufferFn = unsafe extern "C" fn(u32);
type GlActiveTextureFn = unsafe extern "C" fn(u32);
type GlClientActiveTextureFn = unsafe extern "C" fn(u32);
type GlEnableClientStateFn = unsafe extern "C" fn(u32);
type GlDisableClientStateFn = unsafe extern "C" fn(u32);
type GlPushClientAttribFn = unsafe extern "C" fn(u32);
type GlPopClientAttribFn = unsafe extern "C" fn();
type GlBindBufferFn = unsafe extern "C" fn(u32, u32);
type GlGenBuffersFn = unsafe extern "C" fn(i32, *mut u32);
type GlDeleteBuffersFn = unsafe extern "C" fn(i32, *const u32);
type GlBufferDataFn = unsafe extern "C" fn(u32, isize, *const c_void, u32);
type GlBufferSubDataFn = unsafe extern "C" fn(u32, isize, isize, *const c_void);
type GlTexParameterfFn = unsafe extern "C" fn(u32, u32, f32);
type GlMatrixModeFn = unsafe extern "C" fn(u32);
type GlLoadIdentityFn = unsafe extern "C" fn();
type GlLoadMatrixfFn = unsafe extern "C" fn(*const f32);
type GlOrthoFn = unsafe extern "C" fn(f64, f64, f64, f64, f64, f64);
type GlViewportFn = unsafe extern "C" fn(i32, i32, i32, i32);
type GlScissorFn = unsafe extern "C" fn(i32, i32, i32, i32);
type GlClearDepthFn = unsafe extern "C" fn(f64);
type GlClearColorFn = unsafe extern "C" fn(f32, f32, f32, f32);
type GlClearFn = unsafe extern "C" fn(u32);
type GlClearStencilFn = unsafe extern "C" fn(i32);
type GlStencilMaskFn = unsafe extern "C" fn(u32);
type GlStencilFuncFn = unsafe extern "C" fn(u32, i32, u32);
type GlStencilOpFn = unsafe extern "C" fn(u32, u32, u32);
type GlClipPlaneFn = unsafe extern "C" fn(u32, *const f64);
type GlVertexPointerFn = unsafe extern "C" fn(i32, u32, i32, *const c_void);
type GlColorPointerFn = unsafe extern "C" fn(i32, u32, i32, *const c_void);
type GlTexCoordPointerFn = unsafe extern "C" fn(i32, u32, i32, *const c_void);
type GlDrawElementsFn = unsafe extern "C" fn(u32, i32, u32, *const c_void);
type GlBeginFn = unsafe extern "C" fn(u32);
type GlVertex2fFn = unsafe extern "C" fn(f32, f32);
type GlVertex4fFn = unsafe extern "C" fn(f32, f32, f32, f32);
type GlTexCoord2fFn = unsafe extern "C" fn(f32, f32);
type GlEndFn = unsafe extern "C" fn();
type GlCreateShaderFn = unsafe extern "C" fn(u32) -> u32;
type GlShaderSourceFn = unsafe extern "C" fn(u32, i32, *const *const c_char, *const i32);
type GlCompileShaderFn = unsafe extern "C" fn(u32);
type GlDeleteShaderFn = unsafe extern "C" fn(u32);
type GlGetShaderivFn = unsafe extern "C" fn(u32, u32, *mut i32);
type GlGetShaderInfoLogFn = unsafe extern "C" fn(u32, i32, *mut i32, *mut c_char);
type GlCreateProgramFn = unsafe extern "C" fn() -> u32;
type GlAttachShaderFn = unsafe extern "C" fn(u32, u32);
type GlLinkProgramFn = unsafe extern "C" fn(u32);
type GlDeleteProgramFn = unsafe extern "C" fn(u32);
type GlGetProgramivFn = unsafe extern "C" fn(u32, u32, *mut i32);
type GlGetProgramInfoLogFn = unsafe extern "C" fn(u32, i32, *mut i32, *mut c_char);
type GlUseProgramFn = unsafe extern "C" fn(u32);
type GlGetUniformLocationFn = unsafe extern "C" fn(u32, *const c_char) -> i32;
type GlUniform1iFn = unsafe extern "C" fn(i32, i32);
type GlUniform1fFn = unsafe extern "C" fn(i32, f32);
type GlUniform3fFn = unsafe extern "C" fn(i32, f32, f32, f32);
type GlUniform4fFn = unsafe extern "C" fn(i32, f32, f32, f32, f32);
type GlUniformMatrix4fvFn = unsafe extern "C" fn(i32, i32, u8, *const f32);
type GlGenTexturesFn = unsafe extern "C" fn(i32, *mut u32);
type GlDeleteTexturesFn = unsafe extern "C" fn(i32, *const u32);
type GlBindTextureFn = unsafe extern "C" fn(u32, u32);
type GlTexParameteriFn = unsafe extern "C" fn(u32, u32, i32);
type GlTexParameterfvFn = unsafe extern "C" fn(u32, u32, *const f32);
type GlTexImage2dFn = unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
type GlTexSubImage2dFn =
    unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
type GlCopyTexImage2dFn = unsafe extern "C" fn(u32, i32, u32, i32, i32, i32, i32, i32);
type GlGetTexImageFn = unsafe extern "C" fn(u32, i32, u32, u32, *mut c_void);
type GlGenFramebuffersFn = unsafe extern "C" fn(i32, *mut u32);
type GlBindFramebufferFn = unsafe extern "C" fn(u32, u32);
type GlFramebufferTexture2dFn = unsafe extern "C" fn(u32, u32, u32, u32, i32);
type GlCheckFramebufferStatusFn = unsafe extern "C" fn(u32) -> u32;
type GlBlitFramebufferFn = unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
type GlDeleteFramebuffersFn = unsafe extern "C" fn(i32, *const u32);
type GlGetFramebufferAttachmentParameterivFn = unsafe extern "C" fn(u32, u32, u32, *mut i32);
type GlGetErrorFn = unsafe extern "C" fn() -> u32;
type GlGetIntegervFn = unsafe extern "C" fn(u32, *mut i32);
type GlGetFloatvFn = unsafe extern "C" fn(u32, *mut f32);
type GlGetStringFn = unsafe extern "C" fn(u32) -> *const c_char;
type GlPixelStoreiFn = unsafe extern "C" fn(u32, i32);
type GlReadPixelsFn = unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void);
type GlFinishFn = unsafe extern "C" fn();

macro_rules! load_gl_proc {
    ($loader:expr, $name:literal, $ty:ty) => {{
        let addr = ($loader)($name)?;
        if addr == 0 {
            return Err(format!("OpenGL procedure {} resolved to null", $name));
        }
        unsafe { std::mem::transmute::<usize, $ty>(addr) }
    }};
}

macro_rules! load_gl_proc_opt {
    ($loader:expr, $name:literal, $ty:ty) => {{
        match ($loader)($name) {
            Ok(addr) if addr != 0 => Some(unsafe { std::mem::transmute::<usize, $ty>(addr) }),
            _ => None,
        }
    }};
}

/// Real hardware OpenGL 2.1 compatibility-profile [`GlDevice`].
pub struct NativeGlDevice {
    gl_enable: GlEnableFn,
    gl_disable: GlDisableFn,
    gl_is_enabled: GlIsEnabledFn,
    gl_front_face: GlFrontFaceFn,
    gl_shade_model: GlShadeModelFn,
    gl_polygon_mode: GlPolygonModeFn,
    gl_color_mask: GlColorMaskFn,
    gl_depth_mask: GlDepthMaskFn,
    gl_depth_func: GlDepthFuncFn,
    gl_depth_range: GlDepthRangeFn,
    gl_blend_func: GlBlendFuncFn,
    gl_cull_face: GlCullFaceFn,
    gl_polygon_offset: GlPolygonOffsetFn,
    gl_line_width: GlLineWidthFn,
    gl_color3f: GlColor3fFn,
    gl_color4f: GlColor4fFn,
    gl_draw_buffer: GlDrawBufferFn,
    gl_read_buffer: GlReadBufferFn,
    gl_active_texture: GlActiveTextureFn,
    gl_client_active_texture: GlClientActiveTextureFn,
    gl_enable_client_state: GlEnableClientStateFn,
    gl_disable_client_state: GlDisableClientStateFn,
    gl_push_client_attrib: GlPushClientAttribFn,
    gl_pop_client_attrib: GlPopClientAttribFn,
    gl_bind_buffer: Option<GlBindBufferFn>,
    gl_gen_buffers: Option<GlGenBuffersFn>,
    gl_delete_buffers: Option<GlDeleteBuffersFn>,
    gl_buffer_data: Option<GlBufferDataFn>,
    gl_buffer_sub_data: Option<GlBufferSubDataFn>,
    gl_tex_parameterf: Option<GlTexParameterfFn>,
    /// Persistent streaming GPU VBOs/IBO for modern batched vertex upload (Item 10).
    stream_vbo_pos: u32,
    stream_vbo_col: u32,
    stream_vbo_uv: [u32; 4],
    stream_ibo: u32,
    /// Per-buffer ring capacities and write offsets `[pos, col, uv0, uv1, uv2, uv3, ibo]`.
    stream_cap: [isize; 7],
    stream_offset: [isize; 7],
    active_client_tmu: usize,
    anisotropy_level: f32,
    max_anisotropy: f32,
    bound_texture: u32,
    mipmapped_textures: std::collections::HashSet<u32>,
    gl_matrix_mode: GlMatrixModeFn,
    gl_load_identity: GlLoadIdentityFn,
    gl_load_matrixf: GlLoadMatrixfFn,
    gl_ortho: GlOrthoFn,
    gl_viewport: GlViewportFn,
    gl_scissor: GlScissorFn,
    gl_clear_depth: GlClearDepthFn,
    gl_clear_color: GlClearColorFn,
    gl_clear: GlClearFn,
    gl_clear_stencil: GlClearStencilFn,
    gl_stencil_mask: GlStencilMaskFn,
    gl_stencil_func: GlStencilFuncFn,
    gl_stencil_op: GlStencilOpFn,
    gl_clip_plane: GlClipPlaneFn,
    gl_vertex_pointer: GlVertexPointerFn,
    gl_color_pointer: GlColorPointerFn,
    gl_tex_coord_pointer: GlTexCoordPointerFn,
    gl_draw_elements: GlDrawElementsFn,
    gl_begin: GlBeginFn,
    gl_vertex2f: GlVertex2fFn,
    gl_vertex4f: GlVertex4fFn,
    gl_tex_coord2f: GlTexCoord2fFn,
    gl_end: GlEndFn,
    gl_create_shader: GlCreateShaderFn,
    gl_shader_source: GlShaderSourceFn,
    gl_compile_shader: GlCompileShaderFn,
    gl_delete_shader: GlDeleteShaderFn,
    gl_get_shaderiv: GlGetShaderivFn,
    gl_get_shader_info_log: GlGetShaderInfoLogFn,
    gl_create_program: GlCreateProgramFn,
    gl_attach_shader: GlAttachShaderFn,
    gl_link_program: GlLinkProgramFn,
    gl_delete_program: GlDeleteProgramFn,
    gl_get_programiv: GlGetProgramivFn,
    gl_get_program_info_log: GlGetProgramInfoLogFn,
    gl_use_program: GlUseProgramFn,
    gl_get_uniform_location: GlGetUniformLocationFn,
    gl_uniform1i: GlUniform1iFn,
    gl_uniform1f: GlUniform1fFn,
    gl_uniform3f: GlUniform3fFn,
    gl_uniform4f: GlUniform4fFn,
    gl_uniform_matrix4fv: GlUniformMatrix4fvFn,
    gl_gen_textures: GlGenTexturesFn,
    gl_delete_textures: GlDeleteTexturesFn,
    gl_bind_texture: GlBindTextureFn,
    gl_tex_parameteri: GlTexParameteriFn,
    gl_tex_parameterfv: GlTexParameterfvFn,
    gl_tex_image2d: GlTexImage2dFn,
    gl_tex_sub_image2d: GlTexSubImage2dFn,
    gl_copy_tex_image2d: GlCopyTexImage2dFn,
    gl_get_tex_image: GlGetTexImageFn,
    gl_gen_framebuffers: Option<GlGenFramebuffersFn>,
    gl_bind_framebuffer: Option<GlBindFramebufferFn>,
    gl_framebuffer_texture2d: Option<GlFramebufferTexture2dFn>,
    gl_check_framebuffer_status: Option<GlCheckFramebufferStatusFn>,
    gl_blit_framebuffer: Option<GlBlitFramebufferFn>,
    gl_delete_framebuffers: Option<GlDeleteFramebuffersFn>,
    gl_get_framebuffer_attachment_parameteriv: Option<GlGetFramebufferAttachmentParameterivFn>,
    gl_get_error: GlGetErrorFn,
    gl_get_integerv: GlGetIntegervFn,
    gl_get_floatv: GlGetFloatvFn,
    gl_get_string: GlGetStringFn,
    gl_pixel_storei: GlPixelStoreiFn,
    gl_read_pixels: GlReadPixelsFn,
    gl_finish: GlFinishFn,
    swap_fn: Box<dyn FnMut()>,
}

impl NativeGlDevice {
    /// Resolve all required OpenGL 2.1 + GLSL + FBO procedures through `loader`.
    pub fn load<F>(mut loader: F, swap_fn: Box<dyn FnMut()>) -> Result<Self, String>
    where
        F: FnMut(&str) -> Result<usize, String>,
    {
        let mut dev: Result<Self, String> = Ok(Self {
            gl_enable: load_gl_proc!(loader, "glEnable", GlEnableFn),
            gl_disable: load_gl_proc!(loader, "glDisable", GlDisableFn),
            gl_is_enabled: load_gl_proc!(loader, "glIsEnabled", GlIsEnabledFn),
            gl_front_face: load_gl_proc!(loader, "glFrontFace", GlFrontFaceFn),
            gl_shade_model: load_gl_proc!(loader, "glShadeModel", GlShadeModelFn),
            gl_polygon_mode: load_gl_proc!(loader, "glPolygonMode", GlPolygonModeFn),
            gl_color_mask: load_gl_proc!(loader, "glColorMask", GlColorMaskFn),
            gl_depth_mask: load_gl_proc!(loader, "glDepthMask", GlDepthMaskFn),
            gl_depth_func: load_gl_proc!(loader, "glDepthFunc", GlDepthFuncFn),
            gl_depth_range: load_gl_proc!(loader, "glDepthRange", GlDepthRangeFn),
            gl_blend_func: load_gl_proc!(loader, "glBlendFunc", GlBlendFuncFn),
            gl_cull_face: load_gl_proc!(loader, "glCullFace", GlCullFaceFn),
            gl_polygon_offset: load_gl_proc!(loader, "glPolygonOffset", GlPolygonOffsetFn),
            gl_line_width: load_gl_proc!(loader, "glLineWidth", GlLineWidthFn),
            gl_color3f: load_gl_proc!(loader, "glColor3f", GlColor3fFn),
            gl_color4f: load_gl_proc!(loader, "glColor4f", GlColor4fFn),
            gl_draw_buffer: load_gl_proc!(loader, "glDrawBuffer", GlDrawBufferFn),
            gl_read_buffer: load_gl_proc!(loader, "glReadBuffer", GlReadBufferFn),
            gl_active_texture: load_gl_proc!(loader, "glActiveTexture", GlActiveTextureFn),
            gl_client_active_texture: load_gl_proc!(
                loader,
                "glClientActiveTexture",
                GlClientActiveTextureFn
            ),
            gl_enable_client_state: load_gl_proc!(
                loader,
                "glEnableClientState",
                GlEnableClientStateFn
            ),
            gl_disable_client_state: load_gl_proc!(
                loader,
                "glDisableClientState",
                GlDisableClientStateFn
            ),
            gl_push_client_attrib: load_gl_proc!(
                loader,
                "glPushClientAttrib",
                GlPushClientAttribFn
            ),
            gl_pop_client_attrib: load_gl_proc!(loader, "glPopClientAttrib", GlPopClientAttribFn),
            gl_bind_buffer: load_gl_proc_opt!(loader, "glBindBuffer", GlBindBufferFn),
            gl_gen_buffers: load_gl_proc_opt!(loader, "glGenBuffers", GlGenBuffersFn),
            gl_delete_buffers: load_gl_proc_opt!(loader, "glDeleteBuffers", GlDeleteBuffersFn),
            gl_buffer_data: load_gl_proc_opt!(loader, "glBufferData", GlBufferDataFn),
            gl_buffer_sub_data: load_gl_proc_opt!(loader, "glBufferSubData", GlBufferSubDataFn),
            gl_tex_parameterf: load_gl_proc_opt!(loader, "glTexParameterf", GlTexParameterfFn),
            stream_vbo_pos: 0,
            stream_vbo_col: 0,
            stream_vbo_uv: [0; 4],
            stream_ibo: 0,
            stream_cap: [0; 7],
            stream_offset: [0; 7],
            active_client_tmu: 0,
            anisotropy_level: 1.0,
            max_anisotropy: 1.0,
            bound_texture: 0,
            mipmapped_textures: std::collections::HashSet::new(),
            gl_matrix_mode: load_gl_proc!(loader, "glMatrixMode", GlMatrixModeFn),
            gl_load_identity: load_gl_proc!(loader, "glLoadIdentity", GlLoadIdentityFn),
            gl_load_matrixf: load_gl_proc!(loader, "glLoadMatrixf", GlLoadMatrixfFn),
            gl_ortho: load_gl_proc!(loader, "glOrtho", GlOrthoFn),
            gl_viewport: load_gl_proc!(loader, "glViewport", GlViewportFn),
            gl_scissor: load_gl_proc!(loader, "glScissor", GlScissorFn),
            gl_clear_depth: load_gl_proc!(loader, "glClearDepth", GlClearDepthFn),
            gl_clear_color: load_gl_proc!(loader, "glClearColor", GlClearColorFn),
            gl_clear: load_gl_proc!(loader, "glClear", GlClearFn),
            gl_clear_stencil: load_gl_proc!(loader, "glClearStencil", GlClearStencilFn),
            gl_stencil_mask: load_gl_proc!(loader, "glStencilMask", GlStencilMaskFn),
            gl_stencil_func: load_gl_proc!(loader, "glStencilFunc", GlStencilFuncFn),
            gl_stencil_op: load_gl_proc!(loader, "glStencilOp", GlStencilOpFn),
            gl_clip_plane: load_gl_proc!(loader, "glClipPlane", GlClipPlaneFn),
            gl_vertex_pointer: load_gl_proc!(loader, "glVertexPointer", GlVertexPointerFn),
            gl_color_pointer: load_gl_proc!(loader, "glColorPointer", GlColorPointerFn),
            gl_tex_coord_pointer: load_gl_proc!(loader, "glTexCoordPointer", GlTexCoordPointerFn),
            gl_draw_elements: load_gl_proc!(loader, "glDrawElements", GlDrawElementsFn),
            gl_begin: load_gl_proc!(loader, "glBegin", GlBeginFn),
            gl_vertex2f: load_gl_proc!(loader, "glVertex2f", GlVertex2fFn),
            gl_vertex4f: load_gl_proc!(loader, "glVertex4f", GlVertex4fFn),
            gl_tex_coord2f: load_gl_proc!(loader, "glTexCoord2f", GlTexCoord2fFn),
            gl_end: load_gl_proc!(loader, "glEnd", GlEndFn),
            gl_create_shader: load_gl_proc!(loader, "glCreateShader", GlCreateShaderFn),
            gl_shader_source: load_gl_proc!(loader, "glShaderSource", GlShaderSourceFn),
            gl_compile_shader: load_gl_proc!(loader, "glCompileShader", GlCompileShaderFn),
            gl_delete_shader: load_gl_proc!(loader, "glDeleteShader", GlDeleteShaderFn),
            gl_get_shaderiv: load_gl_proc!(loader, "glGetShaderiv", GlGetShaderivFn),
            gl_get_shader_info_log: load_gl_proc!(
                loader,
                "glGetShaderInfoLog",
                GlGetShaderInfoLogFn
            ),
            gl_create_program: load_gl_proc!(loader, "glCreateProgram", GlCreateProgramFn),
            gl_attach_shader: load_gl_proc!(loader, "glAttachShader", GlAttachShaderFn),
            gl_link_program: load_gl_proc!(loader, "glLinkProgram", GlLinkProgramFn),
            gl_delete_program: load_gl_proc!(loader, "glDeleteProgram", GlDeleteProgramFn),
            gl_get_programiv: load_gl_proc!(loader, "glGetProgramiv", GlGetProgramivFn),
            gl_get_program_info_log: load_gl_proc!(
                loader,
                "glGetProgramInfoLog",
                GlGetProgramInfoLogFn
            ),
            gl_use_program: load_gl_proc!(loader, "glUseProgram", GlUseProgramFn),
            gl_get_uniform_location: load_gl_proc!(
                loader,
                "glGetUniformLocation",
                GlGetUniformLocationFn
            ),
            gl_uniform1i: load_gl_proc!(loader, "glUniform1i", GlUniform1iFn),
            gl_uniform1f: load_gl_proc!(loader, "glUniform1f", GlUniform1fFn),
            gl_uniform3f: load_gl_proc!(loader, "glUniform3f", GlUniform3fFn),
            gl_uniform4f: load_gl_proc!(loader, "glUniform4f", GlUniform4fFn),
            gl_uniform_matrix4fv: load_gl_proc!(loader, "glUniformMatrix4fv", GlUniformMatrix4fvFn),
            gl_gen_textures: load_gl_proc!(loader, "glGenTextures", GlGenTexturesFn),
            gl_delete_textures: load_gl_proc!(loader, "glDeleteTextures", GlDeleteTexturesFn),
            gl_bind_texture: load_gl_proc!(loader, "glBindTexture", GlBindTextureFn),
            gl_tex_parameteri: load_gl_proc!(loader, "glTexParameteri", GlTexParameteriFn),
            gl_tex_parameterfv: load_gl_proc!(loader, "glTexParameterfv", GlTexParameterfvFn),
            gl_tex_image2d: load_gl_proc!(loader, "glTexImage2D", GlTexImage2dFn),
            gl_tex_sub_image2d: load_gl_proc!(loader, "glTexSubImage2D", GlTexSubImage2dFn),
            gl_copy_tex_image2d: load_gl_proc!(loader, "glCopyTexImage2D", GlCopyTexImage2dFn),
            gl_get_tex_image: load_gl_proc!(loader, "glGetTexImage", GlGetTexImageFn),
            gl_gen_framebuffers: load_gl_proc_opt!(
                loader,
                "glGenFramebuffers",
                GlGenFramebuffersFn
            ),
            gl_bind_framebuffer: load_gl_proc_opt!(
                loader,
                "glBindFramebuffer",
                GlBindFramebufferFn
            ),
            gl_framebuffer_texture2d: load_gl_proc_opt!(
                loader,
                "glFramebufferTexture2D",
                GlFramebufferTexture2dFn
            ),
            gl_check_framebuffer_status: load_gl_proc_opt!(
                loader,
                "glCheckFramebufferStatus",
                GlCheckFramebufferStatusFn
            ),
            gl_blit_framebuffer: load_gl_proc_opt!(
                loader,
                "glBlitFramebuffer",
                GlBlitFramebufferFn
            ),
            gl_delete_framebuffers: load_gl_proc_opt!(
                loader,
                "glDeleteFramebuffers",
                GlDeleteFramebuffersFn
            ),
            gl_get_framebuffer_attachment_parameteriv: load_gl_proc_opt!(
                loader,
                "glGetFramebufferAttachmentParameteriv",
                GlGetFramebufferAttachmentParameterivFn
            ),
            gl_get_error: load_gl_proc!(loader, "glGetError", GlGetErrorFn),
            gl_get_integerv: load_gl_proc!(loader, "glGetIntegerv", GlGetIntegervFn),
            gl_get_floatv: load_gl_proc!(loader, "glGetFloatv", GlGetFloatvFn),
            gl_get_string: load_gl_proc!(loader, "glGetString", GlGetStringFn),
            gl_pixel_storei: load_gl_proc!(loader, "glPixelStorei", GlPixelStoreiFn),
            gl_read_pixels: load_gl_proc!(loader, "glReadPixels", GlReadPixelsFn),
            gl_finish: load_gl_proc!(loader, "glFinish", GlFinishFn),
            swap_fn,
        });
        if let Ok(ref mut dev) = dev {
            dev.init_modern_gpu_buffers();
            // Ensure Classic default starts with GL_MULTISAMPLE disabled on FBO 0.
            dev.set_msaa(false);
        }
        dev
    }

    fn init_modern_gpu_buffers(&mut self) {
        if let Some(gen_bufs) = self.gl_gen_buffers {
            let mut ids = [0u32; 7];
            unsafe { gen_bufs(7, ids.as_mut_ptr()) };
            self.stream_vbo_pos = ids[0];
            self.stream_vbo_col = ids[1];
            self.stream_vbo_uv = [ids[2], ids[3], ids[4], ids[5]];
            self.stream_ibo = ids[6];
        }
        // Query GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT (0x84FF).
        let mut max_af = 1.0f32;
        unsafe { (self.gl_get_floatv)(0x84ff, &mut max_af) };
        if max_af.is_finite() && (1.0..=16.0).contains(&max_af) {
            self.max_anisotropy = max_af;
        }
    }

    /// Release streaming GPU VBOs/IBO while the OpenGL context is still current.
    pub fn delete_stream_buffers(&mut self) {
        if let Some(del) = self.gl_delete_buffers {
            let ids = [
                self.stream_vbo_pos,
                self.stream_vbo_col,
                self.stream_vbo_uv[0],
                self.stream_vbo_uv[1],
                self.stream_vbo_uv[2],
                self.stream_vbo_uv[3],
                self.stream_ibo,
            ];
            let valid: Vec<u32> = ids.into_iter().filter(|&id| id != 0).collect();
            if !valid.is_empty() {
                unsafe { del(valid.len() as i32, valid.as_ptr()) };
            }
        }
        self.stream_vbo_pos = 0;
        self.stream_vbo_col = 0;
        self.stream_vbo_uv = [0; 4];
        self.stream_ibo = 0;
        self.stream_cap = [0; 7];
        self.stream_offset = [0; 7];
    }

    /// Set hardware anisotropic filtering level (1.0 = Classic Accurate, up to 16.0 = Modern)
    /// and immediately re-apply it across all resident mipmapped textures (including `16x -> 1x` reset).
    pub fn set_anisotropy(&mut self, level: f32) {
        let target = level.clamp(1.0, self.max_anisotropy.max(1.0)).max(1.0);
        self.anisotropy_level = target;
        if let Some(f) = self.gl_tex_parameterf {
            let prev = self.bound_texture;
            let ids: Vec<u32> = self.mipmapped_textures.iter().copied().collect();
            for tex_id in ids {
                unsafe {
                    (self.gl_bind_texture)(0xde1, tex_id);
                    f(0xde1, 0x84fe, target);
                }
            }
            unsafe { (self.gl_bind_texture)(0xde1, prev) };
        }
    }

    /// Maximum supported hardware anisotropy on this GL context.
    pub fn max_anisotropy(&self) -> f32 {
        self.max_anisotropy
    }

    /// Toggle hardware MSAA (`GL_MULTISAMPLE`).
    pub fn set_msaa(&mut self, enabled: bool) {
        if enabled {
            unsafe { (self.gl_enable)(0x809d) };
        } else {
            unsafe { (self.gl_disable)(0x809d) };
        }
    }

    /// Upload into a ring-buffered streaming VBO/IBO (`target` = `0x8892` or `0x8893`),
    /// returning the byte offset for `gl*Pointer` / `glDrawElements`. Orphans the GPU
    /// storage only when wrapping around the ring buffer instead of on every draw call.
    fn upload_stream_ring(
        &mut self,
        target: u32,
        slot: usize,
        vbo: u32,
        bytes: *const c_void,
        byte_len: isize,
    ) -> Option<isize> {
        if vbo == 0 || byte_len <= 0 {
            return None;
        }
        let (Some(bind), Some(buf_data)) = (self.gl_bind_buffer, self.gl_buffer_data) else {
            return None;
        };
        unsafe {
            bind(target, vbo);
            if let Some(sub_data) = self.gl_buffer_sub_data {
                const INITIAL_RING_BYTES: isize = 2 * 1024 * 1024;
                let aligned_offset = (self.stream_offset[slot] + 15) & !15;
                if aligned_offset + byte_len > self.stream_cap[slot] {
                    let new_cap = self.stream_cap[slot]
                        .max(INITIAL_RING_BYTES)
                        .max((byte_len + 4095) & !4095);
                    buf_data(target, new_cap, std::ptr::null(), 0x88e0);
                    self.stream_cap[slot] = new_cap;
                    self.stream_offset[slot] = byte_len;
                    sub_data(target, 0, byte_len, bytes);
                    Some(0)
                } else {
                    sub_data(target, aligned_offset, byte_len, bytes);
                    self.stream_offset[slot] = aligned_offset + byte_len;
                    Some(aligned_offset)
                }
            } else {
                buf_data(target, byte_len, bytes, 0x88e0);
                Some(0)
            }
        }
    }

    /// Query hardware limits from the active OpenGL context.
    pub fn query_capabilities(&self) -> GlCapabilities {
        let texture_units = self.get_integer(0x8871, 1)[0].max(0) as u32;
        let max_texture_size = self.get_integer(0x0d33, 1)[0].max(64) as u32;
        let depth_bits = self.get_integer(0x0d56, 1)[0].max(16) as u32;
        let stencil_bits = self.get_integer(0x0d57, 1)[0].max(0) as u32;
        let red = self.get_integer(0x0d52, 1)[0].max(0) as u32;
        let green = self.get_integer(0x0d53, 1)[0].max(0) as u32;
        let blue = self.get_integer(0x0d54, 1)[0].max(0) as u32;
        let alpha = self.get_integer(0x0d55, 1)[0].max(0) as u32;
        let stereo = self.get_integer(0x0c33, 1)[0] != 0;
        GlCapabilities {
            texture_units: texture_units.max(4),
            max_texture_size,
            depth_bits,
            stencil_bits,
            color_bits: (red + green + blue).max(24),
            alpha_bits: alpha,
            stereo,
        }
    }
}

impl GlDevice for NativeGlDevice {
    fn enable(&mut self, cap: u32) {
        unsafe { (self.gl_enable)(cap) };
    }

    fn disable(&mut self, cap: u32) {
        unsafe { (self.gl_disable)(cap) };
    }

    fn is_enabled(&self, cap: u32) -> bool {
        unsafe { (self.gl_is_enabled)(cap) != 0 }
    }

    fn front_face(&mut self, front: u32) {
        unsafe { (self.gl_front_face)(front) };
    }

    fn shade_model(&mut self, mode: u32) {
        unsafe { (self.gl_shade_model)(mode) };
    }

    fn polygon_mode(&mut self, face: u32, mode: u32) {
        unsafe { (self.gl_polygon_mode)(face, mode) };
    }

    fn color_mask(&mut self, red: bool, green: bool, blue: bool, alpha: bool) {
        unsafe {
            (self.gl_color_mask)(
                u8::from(red),
                u8::from(green),
                u8::from(blue),
                u8::from(alpha),
            )
        };
    }

    fn depth_mask(&mut self, enable: bool) {
        unsafe { (self.gl_depth_mask)(u8::from(enable)) };
    }

    fn depth_func(&mut self, func: u32) {
        unsafe { (self.gl_depth_func)(func) };
    }

    fn depth_range(&mut self, near: f64, far: f64) {
        unsafe { (self.gl_depth_range)(near, far) };
    }

    fn blend_func(&mut self, source: u32, destination: u32) {
        unsafe { (self.gl_blend_func)(source, destination) };
    }

    fn cull_face(&mut self, mode: u32) {
        unsafe { (self.gl_cull_face)(mode) };
    }

    fn polygon_offset(&mut self, factor: f32, units: f32) {
        unsafe { (self.gl_polygon_offset)(factor, units) };
    }

    fn line_width(&mut self, width: f32) {
        unsafe { (self.gl_line_width)(width) };
    }

    fn color3f(&mut self, red: f32, green: f32, blue: f32) {
        unsafe { (self.gl_color3f)(red, green, blue) };
    }

    fn color4f(&mut self, red: f32, green: f32, blue: f32, alpha: f32) {
        unsafe { (self.gl_color4f)(red, green, blue, alpha) };
    }

    fn draw_buffer(&mut self, buffer: u32) {
        unsafe { (self.gl_draw_buffer)(buffer) };
    }

    fn read_buffer(&mut self, buffer: u32) {
        unsafe { (self.gl_read_buffer)(buffer) };
    }

    fn active_texture(&mut self, unit: u32) {
        unsafe { (self.gl_active_texture)(0x84c0 + unit) };
    }

    fn client_active_texture(&mut self, unit: u32) {
        self.active_client_tmu = (unit as usize).min(3);
        unsafe { (self.gl_client_active_texture)(0x84c0 + unit) };
    }

    fn enable_client_state(&mut self, state: u32) {
        unsafe { (self.gl_enable_client_state)(state) };
    }

    fn disable_client_state(&mut self, state: u32) {
        unsafe { (self.gl_disable_client_state)(state) };
    }

    fn push_client_attrib(&mut self, mask: u32) {
        unsafe { (self.gl_push_client_attrib)(mask) };
    }

    fn pop_client_attrib(&mut self) {
        unsafe { (self.gl_pop_client_attrib)() };
    }

    fn bind_buffer(&mut self, target: u32, buffer: u32) {
        if let Some(f) = self.gl_bind_buffer {
            unsafe { f(target, buffer) };
        }
    }

    fn matrix_mode(&mut self, mode: u32) {
        unsafe { (self.gl_matrix_mode)(mode) };
    }

    fn load_identity(&mut self) {
        unsafe { (self.gl_load_identity)() };
    }

    fn load_matrix(&mut self, matrix: [f32; 16]) {
        unsafe { (self.gl_load_matrixf)(matrix.as_ptr()) };
    }

    fn ortho(&mut self, left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64) {
        unsafe { (self.gl_ortho)(left, right, bottom, top, near, far) };
    }

    fn viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        unsafe { (self.gl_viewport)(x, y, width, height) };
    }

    fn scissor(&mut self, x: i32, y: i32, width: i32, height: i32) {
        unsafe { (self.gl_scissor)(x, y, width, height) };
    }

    fn clear_depth(&mut self, depth: f64) {
        unsafe { (self.gl_clear_depth)(depth) };
    }

    fn clear_color(&mut self, red: f32, green: f32, blue: f32, alpha: f32) {
        unsafe { (self.gl_clear_color)(red, green, blue, alpha) };
    }

    fn clear(&mut self, mask: u32) {
        unsafe { (self.gl_clear)(mask) };
    }

    fn clear_stencil(&mut self, value: i32) {
        unsafe { (self.gl_clear_stencil)(value) };
    }

    fn stencil_mask(&mut self, mask: u32) {
        unsafe { (self.gl_stencil_mask)(mask) };
    }

    fn stencil_func(&mut self, func: u32, reference: i32, mask: u32) {
        unsafe { (self.gl_stencil_func)(func, reference, mask) };
    }

    fn stencil_op(&mut self, fail: u32, zfail: u32, zpass: u32) {
        unsafe { (self.gl_stencil_op)(fail, zfail, zpass) };
    }

    fn clip_plane(&mut self, plane: u32, coefficients: [f64; 4]) {
        unsafe { (self.gl_clip_plane)(plane, coefficients.as_ptr()) };
    }

    fn vertex_pointer(&mut self, _size: i32, _count: usize) {}

    fn color_pointer(&mut self, _count: usize) {}

    fn texcoord_pointer(&mut self, _count: usize) {}

    fn draw_elements(&mut self, _mode: u32, _count: usize) {}

    fn vertex_pointer_data(&mut self, size: i32, data: &[f32]) {
        let bytes = std::mem::size_of_val(data) as isize;
        let vbo = self.stream_vbo_pos;
        if let Some(offset) =
            self.upload_stream_ring(0x8892, 0, vbo, data.as_ptr() as *const c_void, bytes)
        {
            unsafe { (self.gl_vertex_pointer)(size, 0x1406, 0, offset as *const c_void) };
        } else {
            if let Some(f) = self.gl_bind_buffer {
                unsafe { f(0x8892, 0) };
            }
            unsafe { (self.gl_vertex_pointer)(size, 0x1406, 0, data.as_ptr() as *const c_void) };
        }
    }

    fn color_pointer_data(&mut self, data: &[f32]) {
        let bytes = std::mem::size_of_val(data) as isize;
        let vbo = self.stream_vbo_col;
        if let Some(offset) =
            self.upload_stream_ring(0x8892, 1, vbo, data.as_ptr() as *const c_void, bytes)
        {
            unsafe { (self.gl_color_pointer)(4, 0x1406, 0, offset as *const c_void) };
        } else {
            if let Some(f) = self.gl_bind_buffer {
                unsafe { f(0x8892, 0) };
            }
            unsafe { (self.gl_color_pointer)(4, 0x1406, 0, data.as_ptr() as *const c_void) };
        }
    }

    fn texcoord_pointer_data(&mut self, size: i32, data: &[f32]) {
        let tmu = self.active_client_tmu.min(3);
        let vbo = self.stream_vbo_uv[tmu];
        let bytes = std::mem::size_of_val(data) as isize;
        if let Some(offset) =
            self.upload_stream_ring(0x8892, 2 + tmu, vbo, data.as_ptr() as *const c_void, bytes)
        {
            unsafe { (self.gl_tex_coord_pointer)(size, 0x1406, 0, offset as *const c_void) };
        } else {
            if let Some(f) = self.gl_bind_buffer {
                unsafe { f(0x8892, 0) };
            }
            unsafe { (self.gl_tex_coord_pointer)(size, 0x1406, 0, data.as_ptr() as *const c_void) };
        }
    }

    fn draw_elements_data(&mut self, mode: u32, indices: &[u32]) {
        let ibo = self.stream_ibo;
        let bytes = std::mem::size_of_val(indices) as isize;
        if let Some(offset) =
            self.upload_stream_ring(0x8893, 6, ibo, indices.as_ptr() as *const c_void, bytes)
        {
            unsafe {
                (self.gl_draw_elements)(
                    mode,
                    indices.len() as i32,
                    0x1405,
                    offset as *const c_void,
                );
                if let Some(bind) = self.gl_bind_buffer {
                    bind(0x8893, 0);
                    bind(0x8892, 0);
                }
            }
            return;
        }
        if let Some(f) = self.gl_bind_buffer {
            unsafe { f(0x8893, 0) };
        }
        unsafe {
            (self.gl_draw_elements)(
                mode,
                indices.len() as i32,
                0x1405,
                indices.as_ptr() as *const c_void,
            )
        };
    }

    fn begin(&mut self, mode: u32) {
        unsafe { (self.gl_begin)(mode) };
    }

    fn vertex2f(&mut self, x: f32, y: f32) {
        unsafe { (self.gl_vertex2f)(x, y) };
    }

    fn vertex4f(&mut self, x: f32, y: f32, z: f32, w: f32) {
        unsafe { (self.gl_vertex4f)(x, y, z, w) };
    }

    fn texcoord2f(&mut self, s: f32, t: f32) {
        unsafe { (self.gl_tex_coord2f)(s, t) };
    }

    fn end(&mut self) {
        unsafe { (self.gl_end)() };
    }

    fn create_shader(&mut self, kind: u32) -> u32 {
        unsafe { (self.gl_create_shader)(kind) }
    }

    fn shader_source(&mut self, shader: u32, source: &str) {
        let len = source.len() as i32;
        let ptr = source.as_ptr() as *const c_char;
        unsafe { (self.gl_shader_source)(shader, 1, &ptr, &len) };
    }

    fn compile_shader(&mut self, shader: u32) {
        unsafe { (self.gl_compile_shader)(shader) };
    }

    fn delete_shader(&mut self, shader: u32) {
        unsafe { (self.gl_delete_shader)(shader) };
    }

    fn get_shader_compile_status(&self, shader: u32) -> bool {
        let mut status: i32 = 0;
        unsafe { (self.gl_get_shaderiv)(shader, 0x8b81, &mut status) };
        status != 0
    }

    fn get_shader_info_log(&self, shader: u32) -> String {
        let mut len: i32 = 0;
        unsafe { (self.gl_get_shaderiv)(shader, 0x8b84, &mut len) };
        if len <= 1 {
            return String::new();
        }
        let mut buf = vec![0u8; len as usize];
        let mut written: i32 = 0;
        unsafe {
            (self.gl_get_shader_info_log)(
                shader,
                len,
                &mut written,
                buf.as_mut_ptr() as *mut c_char,
            )
        };
        String::from_utf8_lossy(&buf[..written.max(0) as usize]).into_owned()
    }

    fn create_program(&mut self) -> u32 {
        unsafe { (self.gl_create_program)() }
    }

    fn attach_shader(&mut self, program: u32, shader: u32) {
        unsafe { (self.gl_attach_shader)(program, shader) };
    }

    fn link_program(&mut self, program: u32) {
        unsafe { (self.gl_link_program)(program) };
    }

    fn get_program_link_status(&self, program: u32) -> bool {
        let mut status: i32 = 0;
        unsafe { (self.gl_get_programiv)(program, 0x8b82, &mut status) };
        status != 0
    }

    fn get_program_info_log(&self, program: u32) -> String {
        let mut len: i32 = 0;
        unsafe { (self.gl_get_programiv)(program, 0x8b84, &mut len) };
        if len <= 1 {
            return String::new();
        }
        let mut buf = vec![0u8; len as usize];
        let mut written: i32 = 0;
        unsafe {
            (self.gl_get_program_info_log)(
                program,
                len,
                &mut written,
                buf.as_mut_ptr() as *mut c_char,
            )
        };
        String::from_utf8_lossy(&buf[..written.max(0) as usize]).into_owned()
    }

    fn delete_program(&mut self, program: u32) {
        unsafe { (self.gl_delete_program)(program) };
    }

    fn use_program(&mut self, program: u32) {
        unsafe { (self.gl_use_program)(program) };
    }

    fn get_uniform_location(&self, program: u32, name: &str) -> i32 {
        let Ok(c_name) = CString::new(name) else {
            return -1;
        };
        unsafe { (self.gl_get_uniform_location)(program, c_name.as_ptr()) }
    }

    fn uniform1i(&mut self, location: i32, value: i32) {
        if location >= 0 {
            unsafe { (self.gl_uniform1i)(location, value) };
        }
    }

    fn uniform1f(&mut self, location: i32, value: f32) {
        if location >= 0 {
            unsafe { (self.gl_uniform1f)(location, value) };
        }
    }

    fn uniform3f(&mut self, location: i32, x: f32, y: f32, z: f32) {
        if location >= 0 {
            unsafe { (self.gl_uniform3f)(location, x, y, z) };
        }
    }

    fn uniform4f(&mut self, location: i32, x: f32, y: f32, z: f32, w: f32) {
        if location >= 0 {
            unsafe { (self.gl_uniform4f)(location, x, y, z, w) };
        }
    }

    fn uniform_matrix4fv(&mut self, location: i32, matrix: [f32; 16]) {
        if location >= 0 {
            unsafe { (self.gl_uniform_matrix4fv)(location, 1, 0, matrix.as_ptr()) };
        }
    }

    fn gen_textures(&mut self, count: usize) -> Vec<u32> {
        let mut names = vec![0u32; count];
        unsafe { (self.gl_gen_textures)(count as i32, names.as_mut_ptr()) };
        names
    }

    fn delete_textures(&mut self, names: &[u32]) {
        if !names.is_empty() {
            for &name in names {
                self.mipmapped_textures.remove(&name);
                if self.bound_texture == name {
                    self.bound_texture = 0;
                }
            }
            unsafe { (self.gl_delete_textures)(names.len() as i32, names.as_ptr()) };
        }
    }

    fn bind_texture(&mut self, name: u32) {
        self.bound_texture = name;
        unsafe { (self.gl_bind_texture)(0xde1, name) };
    }

    fn tex_parameteri(&mut self, parameter: u32, value: i32) {
        unsafe { (self.gl_tex_parameteri)(0xde1, parameter, value) };
        // Track resident mipmapped textures and always apply anisotropy (`level.max(1.0)`),
        // including `1.0` so switching `16x -> 1x` resets GL_TEXTURE_MAX_ANISOTROPY_EXT cleanly.
        if parameter == 0x2801 {
            if (0x2700..=0x2703).contains(&value) {
                if self.bound_texture != 0 {
                    self.mipmapped_textures.insert(self.bound_texture);
                }
                if let Some(f) = self.gl_tex_parameterf {
                    unsafe { f(0xde1, 0x84fe, self.anisotropy_level.max(1.0)) };
                }
            } else if self.bound_texture != 0 {
                self.mipmapped_textures.remove(&self.bound_texture);
            }
        }
    }

    fn tex_parameterfv(&mut self, parameter: u32, values: [f32; 4]) {
        unsafe { (self.gl_tex_parameterfv)(0xde1, parameter, values.as_ptr()) };
    }

    fn tex_image2d(
        &mut self,
        _texture: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        _has_data: bool,
    ) {
        unsafe {
            (self.gl_tex_image2d)(
                0xde1,
                level,
                internal_format as i32,
                width,
                height,
                0,
                format,
                data_type,
                std::ptr::null(),
            )
        };
    }

    fn tex_image2d_data(
        &mut self,
        _texture: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) {
        let ptr = if let Some(bytes) = pixels_u8 {
            bytes.as_ptr() as *const c_void
        } else if let Some(floats) = pixels_f32 {
            floats.as_ptr() as *const c_void
        } else {
            std::ptr::null()
        };
        unsafe {
            (self.gl_tex_image2d)(
                0xde1,
                level,
                internal_format as i32,
                width,
                height,
                0,
                format,
                data_type,
                ptr,
            )
        };
    }

    fn tex_sub_image2d(
        &mut self,
        _texture: u32,
        _level: i32,
        _width: i32,
        _height: i32,
        _format: u32,
        _data_type: u32,
        _has_data: bool,
    ) {
    }

    fn tex_sub_image2d_data(
        &mut self,
        _texture: u32,
        level: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) {
        let ptr = if let Some(bytes) = pixels_u8 {
            bytes.as_ptr() as *const c_void
        } else if let Some(floats) = pixels_f32 {
            floats.as_ptr() as *const c_void
        } else {
            return;
        };
        unsafe {
            (self.gl_tex_sub_image2d)(0xde1, level, 0, 0, width, height, format, data_type, ptr)
        };
    }

    fn tex_sub_image2d_rect_data(
        &mut self,
        _texture: u32,
        level: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) {
        let ptr = if let Some(bytes) = pixels_u8 {
            bytes.as_ptr() as *const c_void
        } else if let Some(floats) = pixels_f32 {
            floats.as_ptr() as *const c_void
        } else {
            return;
        };
        unsafe {
            (self.gl_tex_sub_image2d)(0xde1, level, x, y, width, height, format, data_type, ptr)
        };
    }

    fn copy_tex_image2d(
        &mut self,
        _texture: u32,
        level: i32,
        internal_format: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) {
        unsafe {
            (self.gl_copy_tex_image2d)(0xde1, level, internal_format, x, y, width, height, 0)
        };
    }

    fn get_tex_image(&mut self, _level: i32, _format: u32, _data_type: u32, _count: usize) {}

    fn get_tex_image_f32(
        &mut self,
        level: i32,
        format: u32,
        data_type: u32,
        count: usize,
    ) -> Vec<f32> {
        let mut out = vec![0.0f32; count];
        unsafe {
            (self.gl_get_tex_image)(
                0xde1,
                level,
                format,
                data_type,
                out.as_mut_ptr() as *mut c_void,
            )
        };
        out
    }

    fn gen_framebuffers(&mut self, count: usize) -> Vec<u32> {
        let mut names = vec![0u32; count];
        if let Some(f) = self.gl_gen_framebuffers {
            unsafe { f(count as i32, names.as_mut_ptr()) };
        }
        names
    }

    fn bind_framebuffer(&mut self, target: u32, framebuffer: u32) {
        if let Some(f) = self.gl_bind_framebuffer {
            unsafe { f(target, framebuffer) };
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
        if let Some(f) = self.gl_framebuffer_texture2d {
            unsafe { f(target, attachment, texture_target, texture, level) };
        }
    }

    fn check_framebuffer_status(&self, target: u32) -> u32 {
        if let Some(f) = self.gl_check_framebuffer_status {
            unsafe { f(target) }
        } else {
            0
        }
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
        if let Some(f) = self.gl_blit_framebuffer {
            unsafe {
                f(
                    src_x, src_y, src_width, src_height, dst_x, dst_y, dst_width, dst_height, mask,
                    filter,
                )
            };
        }
    }

    fn delete_framebuffers(&mut self, names: &[u32]) {
        if !names.is_empty() {
            if let Some(f) = self.gl_delete_framebuffers {
                unsafe { f(names.len() as i32, names.as_ptr()) };
            }
        }
    }

    fn get_framebuffer_attachment_parameteriv(
        &self,
        target: u32,
        attachment: u32,
        parameter: u32,
    ) -> i32 {
        let mut out: i32 = 0;
        if let Some(f) = self.gl_get_framebuffer_attachment_parameteriv {
            unsafe { f(target, attachment, parameter, &mut out) };
        }
        out
    }

    fn get_error(&self) -> u32 {
        unsafe { (self.gl_get_error)() }
    }

    fn get_integer(&self, name: u32, count: usize) -> Vec<i32> {
        let mut out = vec![0i32; count.max(1)];
        unsafe { (self.gl_get_integerv)(name, out.as_mut_ptr()) };
        out
    }

    fn get_float(&self, name: u32, count: usize) -> Vec<f64> {
        let mut raw = vec![0.0f32; count.max(1)];
        unsafe { (self.gl_get_floatv)(name, raw.as_mut_ptr()) };
        raw.into_iter().map(f64::from).collect()
    }

    fn get_string(&self, name: u32) -> String {
        let ptr = unsafe { (self.gl_get_string)(name) };
        if ptr.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
        }
    }

    fn pixel_storei(&mut self, name: u32, value: i32) {
        unsafe { (self.gl_pixel_storei)(name, value as c_int) };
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
            0x1907 => 3,
            _ => 1,
        };
        let elem = if data_type == 0x1406 { 4 } else { 1 };
        let bytes = (width.max(0) as usize) * (height.max(0) as usize) * channels * elem;
        let mut out = vec![0u8; bytes];
        unsafe {
            (self.gl_read_pixels)(
                x,
                y,
                width,
                height,
                format,
                data_type,
                out.as_mut_ptr() as *mut c_void,
            )
        };
        out
    }

    fn finish(&mut self) {
        unsafe { (self.gl_finish)() };
    }

    fn swap_buffers(&mut self) {
        (self.swap_fn)();
    }
}
