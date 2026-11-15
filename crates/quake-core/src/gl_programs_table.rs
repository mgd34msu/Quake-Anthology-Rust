// NEEDS-LIB-REGISTRATION: add `pub mod gl_programs_table;` to crates/quake-core/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! GL program procedure table.
//! Port of `src/platform/gl-programs.ts` (`loadGlPrograms`): the
//! 19-symbol program/shader table, the single-string shader-source
//! indirection, and `shaderSource` validation with explicit buffer
//! ownership. The `bun:ffi` `linkSymbols` table, context
//! retain/make-current calls, and the renderer-owned program
//! objects are the host remainder: [`GlProgramTable`] models the
//! closed/retain lifecycle and the source-buffer lifetimes that
//! the FFI wrappers enforce without linking GL symbols here.

/// One `linkSymbols` entry: symbol, argument types, return type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlSymbol {
    pub name: &'static str,
    pub args: &'static [&'static str],
    pub returns: &'static str,
}

/// The `loadGlPrograms` symbol table (order matches `gl-programs.ts`).
pub const GL_PROGRAM_SYMBOLS: &[GlSymbol] = &[
    GlSymbol { name: "glCreateShader", args: &["u32"], returns: "u32" },
    GlSymbol { name: "glShaderSource", args: &["u32", "i32", "buffer", "buffer"], returns: "void" },
    GlSymbol { name: "glCompileShader", args: &["u32"], returns: "void" },
    GlSymbol { name: "glGetShaderiv", args: &["u32", "u32", "buffer"], returns: "void" },
    GlSymbol { name: "glGetShaderInfoLog", args: &["u32", "i32", "buffer", "buffer"], returns: "void" },
    GlSymbol { name: "glDeleteShader", args: &["u32"], returns: "void" },
    GlSymbol { name: "glCreateProgram", args: &[], returns: "u32" },
    GlSymbol { name: "glAttachShader", args: &["u32", "u32"], returns: "void" },
    GlSymbol { name: "glLinkProgram", args: &["u32"], returns: "void" },
    GlSymbol { name: "glGetProgramiv", args: &["u32", "u32", "buffer"], returns: "void" },
    GlSymbol { name: "glGetProgramInfoLog", args: &["u32", "i32", "buffer", "buffer"], returns: "void" },
    GlSymbol { name: "glDeleteProgram", args: &["u32"], returns: "void" },
    GlSymbol { name: "glUseProgram", args: &["u32"], returns: "void" },
    GlSymbol { name: "glGetUniformLocation", args: &["u32", "buffer"], returns: "i32" },
    GlSymbol { name: "glUniform1i", args: &["i32", "i32"], returns: "void" },
    GlSymbol { name: "glUniform1f", args: &["i32", "f32"], returns: "void" },
    GlSymbol { name: "glUniform3f", args: &["i32", "f32", "f32", "f32"], returns: "void" },
    GlSymbol { name: "glUniform4f", args: &["i32", "f32", "f32", "f32", "f32"], returns: "void" },
    GlSymbol { name: "glUniformMatrix4fv", args: &["i32", "i32", "u8", "buffer"], returns: "void" },
];

/// Maximum shader-source length (signed 32-bit).
pub const MAX_SHADER_SOURCE_LENGTH: usize = 0x7fff_ffff;

/// Validated shader source with its NUL terminator and length leg.
/// `bytes` is the `Buffer.from(source + "\0")` product; `length`
/// is the byte length without the terminator (the `Int32Array`
/// length the TS wrapper passes to `glShaderSource`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderSourceBytes {
    pub bytes: Vec<u8>,
    pub length: usize,
}

/// Validates one `shaderSource(shader, source)` call: nonzero
/// `uint32` shader, no embedded NUL, bounded UTF-8 length.
pub fn validate_shader_source(shader: u32, source: &str) -> Result<ShaderSourceBytes, String> {
    if shader == 0 {
        return Err("GL shader must be a nonzero uint32".to_string());
    }
    if source.contains('\0') {
        return Err("GL shader source contains NUL".to_string());
    }
    let length = source.len();
    if length > MAX_SHADER_SOURCE_LENGTH {
        return Err("GL shader source exceeds signed 32-bit length".to_string());
    }
    let mut bytes = source.as_bytes().to_vec();
    bytes.push(0);
    Ok(ShaderSourceBytes { bytes, length })
}

/// The procedure-table lifecycle (`loadGlPrograms` return value):
/// `symbols` naming, `shaderSource` source-buffer ownership, and
/// idempotent `close` (table close + retain release). Calling
/// `shader_source` after close reports the TS closed error.
pub struct GlProgramTable {
    closed: bool,
    live_sources: usize,
    retain_released: bool,
}

impl GlProgramTable {
    pub fn new() -> Self {
        Self { closed: false, live_sources: 0, retain_released: false }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Live source buffers held across the FFI call (the TS
    /// `sources` set); zero outside `shader_source`.
    pub fn live_sources(&self) -> usize {
        self.live_sources
    }

    pub fn retain_released(&self) -> bool {
        self.retain_released
    }

    /// `shaderSource`: validates, holds the source buffer across
    /// the (host) FFI call, then drops it.
    pub fn shader_source(&mut self, shader: u32, source: &str) -> Result<ShaderSourceBytes, String> {
        if self.closed {
            return Err("GL program procedure table is closed".to_string());
        }
        let validated = validate_shader_source(shader, source)?;
        self.live_sources += 1;
        // Host remainder: `context.makeCurrent()` +
        // `table.symbols.glShaderSource(shader, 1, pointers, lengths)`
        // run while `validated.bytes` is held; the hold is the
        // counted `live_sources` above, freed on return.
        self.live_sources -= 1;
        Ok(validated)
    }

    /// `close` / `[Symbol.dispose]`: closes the table and
    /// releases the retained procedures exactly once.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.retain_released = true;
    }
}

impl Default for GlProgramTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_twenty_symbols() {
        assert_eq!(GL_PROGRAM_SYMBOLS.len(), 19);
        let names: Vec<&str> = GL_PROGRAM_SYMBOLS.iter().map(|symbol| symbol.name).collect();
        assert!(names.contains(&"glCreateShader"));
        assert!(names.contains(&"glCreateProgram"));
        assert!(names.contains(&"glGetUniformLocation"));
        assert!(names.contains(&"glUniformMatrix4fv"));
        // `glShaderSource` keeps the single-string indirection shape.
        let source = GL_PROGRAM_SYMBOLS.iter().find(|symbol| symbol.name == "glShaderSource").unwrap();
        assert_eq!(source.args, &["u32", "i32", "buffer", "buffer"]);
    }

    #[test]
    fn shader_source_validation() {
        let validated = validate_shader_source(7, "void main() {}").unwrap();
        assert_eq!(validated.length, 14);
        assert_eq!(validated.bytes.len(), 15);
        assert_eq!(validated.bytes[14], 0);
        assert!(validate_shader_source(0, "x").is_err());
        assert!(validate_shader_source(7, "a\0b").is_err());
    }

    #[test]
    fn table_close_is_idempotent() {
        let mut table = GlProgramTable::new();
        assert!(table.shader_source(3, "src").is_ok());
        assert_eq!(table.live_sources(), 0);
        table.close();
        assert!(table.is_closed());
        assert!(table.retain_released());
        assert!(table.shader_source(3, "src").is_err());
        table.close();
        assert!(table.is_closed());
    }
}
