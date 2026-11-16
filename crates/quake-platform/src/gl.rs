// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod gl;` to crates/quake-platform/src/lib.rs (orchestrator step).
//! OpenGL procedure tables.
//! Port of `src/platform/gl.ts` (`loadGl`, `loadGlCompiledVertexArrays`).
//!
//! Like the framebuffer table ([`crate::gl_framebuffers`]), this crate has
//! no FFI dependency, so the actual `bun:ffi linkSymbols` table is the
//! named remainder: [`crate::gl_framebuffers::GlProcAddressSource`] is the
//! host seam (the TS `Pick<SdlRenderContext, "getGlProcAddress" |
//! "retainProcedures">`) through which a real GL loader resolves each
//! procedure and retains the context. The kernel here is everything
//! around that link: the fixed procedure sets with argument shapes, name
//! validation, and the lease that keeps the procedures alive until the
//! table closes (`ownProcedureTable` in the TS).

use crate::gl_framebuffers::{valid_gl_procedure_name, GlProcAddressSource, ProcedureLease};

/// One OpenGL procedure (`linkSymbols` entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlProcedure {
    /// GL procedure name.
    pub name: &'static str,
    /// FFI argument kinds (documentation of the linked signature).
    pub args: &'static [&'static str],
    /// FFI return kind.
    pub returns: &'static str,
}

const fn gl(
    name: &'static str,
    args: &'static [&'static str],
    returns: &'static str,
) -> GlProcedure {
    GlProcedure {
        name,
        args,
        returns,
    }
}

/// The core OpenGL procedure set (`loadGl` in `src/platform/gl.ts`).
pub const GL_PROCEDURES: &[GlProcedure] = &[
    gl("glCallList", &["u32"], "void"),
    gl("glNewList", &["u32", "u32"], "void"),
    gl("glEndList", &[], "void"),
    gl("glDeleteLists", &["u32", "i32"], "void"),
    gl("glGetString", &["u32"], "cstring"),
    gl("glGetError", &[], "u32"),
    gl("glHint", &["u32", "u32"], "void"),
    gl("glIsEnabled", &["u32"], "u8"),
    gl("glGetIntegerv", &["u32", "buffer"], "void"),
    gl("glGetFloatv", &["u32", "buffer"], "void"),
    gl("glGetTexParameterfv", &["u32", "u32", "buffer"], "void"),
    gl(
        "glGetTexLevelParameteriv",
        &["u32", "i32", "u32", "buffer"],
        "void",
    ),
    gl(
        "glGetTexImage",
        &["u32", "i32", "u32", "u32", "buffer"],
        "void",
    ),
    gl("glActiveTexture", &["u32"], "void"),
    gl("glClientActiveTexture", &["u32"], "void"),
    gl("glDrawBuffer", &["u32"], "void"),
    gl("glViewport", &["i32", "i32", "i32", "i32"], "void"),
    gl("glScissor", &["i32", "i32", "i32", "i32"], "void"),
    gl("glClearColor", &["f32", "f32", "f32", "f32"], "void"),
    gl("glClearDepth", &["f64"], "void"),
    gl("glClearStencil", &["i32"], "void"),
    gl("glClear", &["u32"], "void"),
    gl("glEnable", &["u32"], "void"),
    gl("glDisable", &["u32"], "void"),
    gl("glClipPlane", &["u32", "buffer"], "void"),
    gl("glDepthFunc", &["u32"], "void"),
    gl("glDepthMask", &["u8"], "void"),
    gl("glColorMask", &["u8", "u8", "u8", "u8"], "void"),
    gl("glStencilFunc", &["u32", "i32", "u32"], "void"),
    gl("glStencilOp", &["u32", "u32", "u32"], "void"),
    gl("glStencilMask", &["u32"], "void"),
    gl("glDepthRange", &["f64", "f64"], "void"),
    gl("glPolygonMode", &["u32", "u32"], "void"),
    gl("glShadeModel", &["u32"], "void"),
    gl("glPolygonOffset", &["f32", "f32"], "void"),
    gl("glLineWidth", &["f32"], "void"),
    gl("glBlendFunc", &["u32", "u32"], "void"),
    gl("glAlphaFunc", &["u32", "f32"], "void"),
    gl("glCullFace", &["u32"], "void"),
    gl("glFrontFace", &["u32"], "void"),
    gl("glMatrixMode", &["u32"], "void"),
    gl("glLoadIdentity", &[], "void"),
    gl("glLoadMatrixf", &["buffer"], "void"),
    gl(
        "glOrtho",
        &["f64", "f64", "f64", "f64", "f64", "f64"],
        "void",
    ),
    gl("glBegin", &["u32"], "void"),
    gl("glEnd", &[], "void"),
    gl("glColor3f", &["f32", "f32", "f32"], "void"),
    gl("glColor4f", &["f32", "f32", "f32", "f32"], "void"),
    gl("glColor4b", &["i8", "i8", "i8", "i8"], "void"),
    gl("glColor4ub", &["u8", "u8", "u8", "u8"], "void"),
    gl("glTexCoord2f", &["f32", "f32"], "void"),
    gl("glVertex2f", &["f32", "f32"], "void"),
    gl("glVertex4f", &["f32", "f32", "f32", "f32"], "void"),
    gl("glEnableClientState", &["u32"], "void"),
    gl("glDisableClientState", &["u32"], "void"),
    gl("glPushClientAttrib", &["u32"], "void"),
    gl("glPopClientAttrib", &[], "void"),
    gl("glBindBuffer", &["u32", "u32"], "void"),
    gl("glGenBuffers", &["i32", "buffer"], "void"),
    gl("glDeleteBuffers", &["i32", "buffer"], "void"),
    gl("glGetPointerv", &["u32", "buffer"], "void"),
    gl("glVertexPointer", &["i32", "u32", "i32", "buffer"], "void"),
    gl("glColorPointer", &["i32", "u32", "i32", "buffer"], "void"),
    gl(
        "glTexCoordPointer",
        &["i32", "u32", "i32", "buffer"],
        "void",
    ),
    gl("glDrawElements", &["u32", "i32", "u32", "buffer"], "void"),
    gl("glArrayElement", &["i32"], "void"),
    gl("glGenTextures", &["i32", "buffer"], "void"),
    gl("glDeleteTextures", &["i32", "buffer"], "void"),
    gl("glBindTexture", &["u32", "u32"], "void"),
    gl("glTexParameteri", &["u32", "u32", "i32"], "void"),
    gl("glTexParameterfv", &["u32", "u32", "buffer"], "void"),
    gl("glTexEnvi", &["u32", "u32", "i32"], "void"),
    gl("glTexEnvf", &["u32", "u32", "f32"], "void"),
    gl(
        "glTexImage2D",
        &[
            "u32", "i32", "i32", "i32", "i32", "i32", "u32", "u32", "buffer",
        ],
        "void",
    ),
    gl(
        "glCopyTexImage2D",
        &["u32", "i32", "u32", "i32", "i32", "i32", "i32", "i32"],
        "void",
    ),
    gl(
        "glTexSubImage2D",
        &[
            "u32", "i32", "i32", "i32", "i32", "i32", "u32", "u32", "buffer",
        ],
        "void",
    ),
    gl("glFinish", &[], "void"),
    gl("glPixelStorei", &["u32", "i32"], "void"),
    gl(
        "glReadPixels",
        &["i32", "i32", "i32", "i32", "u32", "u32", "buffer"],
        "void",
    ),
];

/// The compiled-vertex-array procedure set (`loadGlCompiledVertexArrays`).
pub const GL_COMPILED_VERTEX_ARRAYS_PROCEDURES: &[GlProcedure] = &[
    gl("glLockArraysEXT", &["i32", "i32"], "void"),
    gl("glUnlockArraysEXT", &[], "void"),
];

/// Core procedure names in resolution order.
pub fn gl_procedure_names() -> Vec<&'static str> {
    GL_PROCEDURES.iter().map(|p| p.name).collect()
}

/// Compiled-vertex-array procedure names in resolution order.
pub fn gl_compiled_vertex_arrays_procedure_names() -> Vec<&'static str> {
    GL_COMPILED_VERTEX_ARRAYS_PROCEDURES
        .iter()
        .map(|p| p.name)
        .collect()
}

/// Checks `name` against the core set.
pub fn is_gl_procedure(name: &str) -> bool {
    GL_PROCEDURES.iter().any(|p| p.name == name)
}

/// Checks `name` against the compiled-vertex-array set.
pub fn is_compiled_vertex_arrays_procedure(name: &str) -> bool {
    GL_COMPILED_VERTEX_ARRAYS_PROCEDURES
        .iter()
        .any(|p| p.name == name)
}

/// A loaded procedure table: the resolved symbols plus the lease that
/// keeps the render context's procedures valid (`ownProcedureTable`).
pub struct LoadedGlTable {
    symbols: Vec<(String, usize)>,
    lease: Option<Box<dyn ProcedureLease>>,
    closed: bool,
}

impl LoadedGlTable {
    /// Resolved (name, address) pairs in procedure order.
    pub fn symbols(&self) -> &[(String, usize)] {
        &self.symbols
    }

    /// Whether the table was closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Closes the table (idempotent): drops the symbols and releases
    /// the context retention, exactly like the TS `close`.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.symbols.clear();
        if let Some(mut lease) = self.lease.take() {
            lease.release();
        }
    }
}

impl Drop for LoadedGlTable {
    fn drop(&mut self) {
        self.close();
    }
}

/// A loaded core table (`loadGl`).
pub type LoadedGl = LoadedGlTable;

/// A loaded compiled-vertex-array table (`loadGlCompiledVertexArrays`).
pub type LoadedGlCompiledVertexArrays = LoadedGlTable;

fn load_table(
    procedures: &[GlProcedure],
    context: &impl GlProcAddressSource,
) -> Result<LoadedGlTable, String> {
    let mut symbols = Vec::with_capacity(procedures.len());
    for procedure in procedures {
        if !valid_gl_procedure_name(procedure.name) {
            return Err(format!("Invalid GL procedure name {:?}", procedure.name));
        }
        let address = context
            .gl_proc_address(procedure.name)
            .map_err(|e| format!("{}: {}", procedure.name, e))?;
        if address == 0 {
            return Err(format!(
                "{}: SDL_GL_GetProcAddress returned null",
                procedure.name
            ));
        }
        symbols.push((procedure.name.to_string(), address));
    }
    let lease = context.retain_procedures()?;
    Ok(LoadedGlTable {
        symbols,
        lease: Some(lease),
        closed: false,
    })
}

/// Loads the core table through `context`.
///
/// Every procedure name is validated and resolved; the first failure
/// reports which procedure failed (no lease is retained yet).
pub fn load_gl(context: &impl GlProcAddressSource) -> Result<LoadedGl, String> {
    load_table(GL_PROCEDURES, context)
}

/// Loads the compiled-vertex-array table through `context`.
pub fn load_gl_compiled_vertex_arrays(
    context: &impl GlProcAddressSource,
) -> Result<LoadedGlCompiledVertexArrays, String> {
    load_table(GL_COMPILED_VERTEX_ARRAYS_PROCEDURES, context)
}
