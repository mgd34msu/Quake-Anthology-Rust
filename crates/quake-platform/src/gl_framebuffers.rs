// SPDX-License-Identifier: GPL-2.0-or-later
//! OpenGL framebuffer procedure table.
//! Port of `src/platform/gl-framebuffers.ts` (`loadGlFramebuffers`) plus the
//! record/validation half of its `SdlRenderContext` parameter.
//!
//! This crate has no FFI dependency, so the actual `bun:ffi linkSymbols`
//! table is the named remainder: [`GlProcAddressSource`] is the host seam
//! (the TS `Pick<SdlRenderContext, "getGlProcAddress" | "retainProcedures">`)
//! through which a real GL loader resolves each procedure and retains the
//! context. The kernel below is everything around that link: the fixed
//! procedure set with argument shapes, name validation, and the lease that
//! keeps the procedures alive until the table closes.

/// One framebuffer procedure (`linkSymbols` entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlFramebufferProcedure {
    /// GL procedure name.
    pub name: &'static str,
    /// FFI argument kinds (documentation of the linked signature).
    pub args: &'static [&'static str],
    /// FFI return kind.
    pub returns: &'static str,
}

/// The framebuffer procedure set resolved through the owning SDL GL context.
pub const GL_FRAMEBUFFER_PROCEDURES: &[GlFramebufferProcedure] = &[
    GlFramebufferProcedure {
        name: "glGenFramebuffers",
        args: &["i32", "buffer"],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glDeleteFramebuffers",
        args: &["i32", "buffer"],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glBindFramebuffer",
        args: &["u32", "u32"],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glFramebufferTexture2D",
        args: &["u32", "u32", "u32", "u32", "i32"],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glCheckFramebufferStatus",
        args: &["u32"],
        returns: "u32",
    },
    GlFramebufferProcedure {
        name: "glTexImage2D",
        args: &[
            "u32", "i32", "i32", "i32", "i32", "i32", "u32", "u32", "ptr",
        ],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glBlitFramebuffer",
        args: &[
            "i32", "i32", "i32", "i32", "i32", "i32", "i32", "i32", "u32", "u32",
        ],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glGetFramebufferAttachmentParameteriv",
        args: &["u32", "u32", "u32", "buffer"],
        returns: "void",
    },
    GlFramebufferProcedure {
        name: "glReadBuffer",
        args: &["u32"],
        returns: "void",
    },
];

/// Procedure names in resolution order.
pub fn gl_framebuffer_procedure_names() -> Vec<&'static str> {
    GL_FRAMEBUFFER_PROCEDURES.iter().map(|p| p.name).collect()
}

/// Validates a procedure name (same rule as `SDL_GL_GetProcAddress` callers:
/// non-empty, no NUL).
pub fn valid_gl_procedure_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('\0')
}

/// Checks `name` against the framebuffer set.
pub fn is_framebuffer_procedure(name: &str) -> bool {
    GL_FRAMEBUFFER_PROCEDURES.iter().any(|p| p.name == name)
}

/// Host seam: resolves GL procedures through the owning render context and
/// retains them (`getGlProcAddress` + `retainProcedures`).
///
/// Implementations link the real GL procedures; [`load_gl_framebuffers`]
/// validates every resolution through this trait.
pub trait GlProcAddressSource {
    /// Resolves one procedure (errors like the TS `SDL_GL_GetProcAddress` throw).
    fn gl_proc_address(&self, name: &str) -> Result<usize, String>;

    /// Retains the resolved procedures; the returned lease must stay alive
    /// until the table closes and its release flips the keep-alive off.
    fn retain_procedures(&self) -> Result<Box<dyn ProcedureLease>, String>;
}

/// Keep-alive for a resolved procedure table.
pub trait ProcedureLease {
    /// Releases the retention (idempotent).
    fn release(&mut self);
}

/// A loaded framebuffer table: the resolved symbols plus the lease that
/// keeps the render context's procedures valid.
pub struct LoadedGlFramebuffers {
    symbols: Vec<(String, usize)>,
    lease: Option<Box<dyn ProcedureLease>>,
    closed: bool,
}

impl LoadedGlFramebuffers {
    /// Resolved (name, address) pairs in procedure order.
    pub fn symbols(&self) -> &[(String, usize)] {
        &self.symbols
    }

    /// Whether the table was closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Closes the table (idempotent): drops the symbols and releases the
    /// context retention, exactly like the TS `close` / `Symbol.dispose`.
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

impl Drop for LoadedGlFramebuffers {
    fn drop(&mut self) {
        self.close();
    }
}

/// Loads the framebuffer table through `context`.
///
/// Every procedure name is validated and resolved; the first failure closes
/// nothing (no lease is retained yet) and reports which procedure failed.
pub fn load_gl_framebuffers(
    context: &impl GlProcAddressSource,
) -> Result<LoadedGlFramebuffers, String> {
    let mut symbols = Vec::with_capacity(GL_FRAMEBUFFER_PROCEDURES.len());
    for procedure in GL_FRAMEBUFFER_PROCEDURES {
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
    Ok(LoadedGlFramebuffers {
        symbols,
        lease: Some(lease),
        closed: false,
    })
}
