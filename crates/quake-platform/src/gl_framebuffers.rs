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
    let lease = match context.retain_procedures() {
        Ok(lease) => lease,
        Err(error) => return Err(error),
    };
    Ok(LoadedGlFramebuffers {
        symbols,
        lease: Some(lease),
        closed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct FakeContext {
        released: Arc<Mutex<bool>>,
        bases: usize,
    }

    struct FakeLease {
        released: Arc<Mutex<bool>>,
    }

    impl ProcedureLease for FakeLease {
        fn release(&mut self) {
            *self.released.lock().unwrap() = true;
        }
    }

    impl GlProcAddressSource for FakeContext {
        fn gl_proc_address(&self, name: &str) -> Result<usize, String> {
            if !valid_gl_procedure_name(name) {
                return Err("Invalid GL procedure name".to_string());
            }
            if !is_framebuffer_procedure(name) {
                return Err(format!("SDL_GL_GetProcAddress {name}: not loaded"));
            }
            Ok(0x1000 + self.bases * 0x10 + name.len())
        }

        fn retain_procedures(&self) -> Result<Box<dyn ProcedureLease>, String> {
            Ok(Box::new(FakeLease {
                released: Arc::clone(&self.released),
            }))
        }
    }

    #[test]
    fn procedure_set_matches_ts() {
        let names = gl_framebuffer_procedure_names();
        assert_eq!(names.len(), 9);
        assert_eq!(names[0], "glGenFramebuffers");
        assert_eq!(names[4], "glCheckFramebufferStatus");
        assert_eq!(names[8], "glReadBuffer");
        assert!(is_framebuffer_procedure("glBlitFramebuffer"));
        assert!(!is_framebuffer_procedure("glClear"));
        assert!(!valid_gl_procedure_name(""));
        assert!(!valid_gl_procedure_name("glClear\0"));
        assert!(valid_gl_procedure_name("glClear"));
    }

    #[test]
    fn loads_and_releases() {
        let released = Arc::new(Mutex::new(false));
        let context = FakeContext {
            released: Arc::clone(&released),
            bases: 0,
        };
        let mut table = load_gl_framebuffers(&context).unwrap();
        assert_eq!(table.symbols().len(), 9);
        assert!(!table.is_closed());
        table.close();
        assert!(table.is_closed());
        assert!(table.symbols().is_empty());
        assert!(*released.lock().unwrap());
        // Idempotent.
        table.close();
    }

    struct FailingContext;

    impl GlProcAddressSource for FailingContext {
        fn gl_proc_address(&self, _name: &str) -> Result<usize, String> {
            Err("no context".to_string())
        }

        fn retain_procedures(&self) -> Result<Box<dyn ProcedureLease>, String> {
            unreachable!()
        }
    }

    #[test]
    fn resolution_failure_names_the_procedure() {
        let error = load_gl_framebuffers(&FailingContext).err().expect("failing context");
        assert!(error.contains("glGenFramebuffers"));
        assert!(error.contains("no context"));
    }
}
