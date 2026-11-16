// NEEDS-LIB-REGISTRATION: pub mod app_qvm_display; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM display syscall host (live class).
//!
//! Port of `src/app/bootstrap/q3-client/qvm-display.ts`
//! (`qvmDisplaySyscall`, `QvmDisplayOptions`). The scalar input leg
//! lives in `qvm_scalars.rs`; the `UI_GETCLIENTSTATE` / font record
//! layouts live in `scores.rs` (reused here, not re-declared). The
//! QVM guest memory / word-tuple transport and the async shader
//! registration stay behind the [`QvmDisplayHost`] seam; the
//! gl-config record fill, the legacy/modern ABI layouts, and the
//! font-glyph-table writes are real.

use crate::scores::{
    FONT_ENTRIES, FONT_HANDLE_OFF, FONT_PATH_OFF, FONT_SPAN_BYTES, FONT_STRIDE, GL_BYTES_LEGACY,
    GL_BYTES_MODERN, GL_COLOR_BITS_DEFAULT, GL_DEPTH_BITS_DEFAULT, GL_OFF_ASPECT, GL_OFF_COLOR_BITS,
    GL_OFF_DEPTH_BITS, GL_OFF_HEIGHT, GL_OFF_HARDWARE, GL_OFF_MAX_TEX, GL_OFF_STENCIL,
    GL_OFF_STEREO, GL_OFF_TEX_UNITS, GL_OFF_WIDTH, gl_layout,
};

/// QVM host role (`call.role` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmDisplayRole {
    Ui,
    Cgame,
}

/// Display-leg call classification (symbolic form of the
/// `UI_GETGLCONFIG`/`CG_GETGLCONFIG` and
/// `UI_R_REGISTERFONT`/`CG_R_REGISTERFONT` import branches).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmDisplayCall {
    GetGlConfig,
    RegisterFont,
    Other,
}

/// Classify a syscall for the display leg. `is_getglconfig` /
/// `is_registerfont` resolve the role-dependent import numbers in
/// the host (`QvmUiImport` vs `QvmCgameImport` in `compat/qvm/abi.ts`).
pub fn classify_qvm_display(
    role: QvmDisplayRole,
    is_getglconfig: bool,
    is_registerfont: bool,
) -> QvmDisplayCall {
    let _ = role;
    if is_getglconfig {
        QvmDisplayCall::GetGlConfig
    } else if is_registerfont {
        QvmDisplayCall::RegisterFont
    } else {
        QvmDisplayCall::Other
    }
}

/// Q3 hardware number for a renderer name (`q3Hardware` +
/// `q3HardwareNumber` in `render/q3-hardware.ts`, composed the way
/// `qvm-display.ts` composes them). Re-implemented locally because
/// `quake-render` is not a dependency of this crate.
pub fn q3_hardware_number_for_renderer(renderer: &str) -> i32 {
    let name = renderer.to_lowercase();
    if name.contains("banshee") || name.contains("voodoo_graphics") {
        1
    } else if name.contains("rage pro") || name.contains("ragepro") {
        3
    } else if name.contains("permedia2") {
        4
    } else if name.contains("riva 128") {
        2
    } else {
        0
    }
}

/// Renderer surface the gl-config record reads (`o.renderer` in TS).
#[derive(Clone, Debug, Default)]
pub struct QvmRendererState {
    pub backend_stencil_bits: i32,
    pub driver_renderer: Option<String>,
    pub driver_vendor: Option<String>,
    pub driver_version: Option<String>,
    pub max_texture_size: Option<i32>,
    pub texture_units: Option<i32>,
    pub color_bits: Option<i32>,
    pub depth_bits: Option<i32>,
    pub stereo_enabled: bool,
}

/// Viewport the gl-config record reads (`o.viewport()` in TS).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct QvmViewport {
    pub width: i32,
    pub height: i32,
}

/// Host seam for `QvmDisplayOptions` in TS. `write_guest` writes a
/// byte span into guest memory; the host owns the guest mapping.
pub trait QvmDisplayHost {
    fn assert_current(&mut self) -> Result<(), String>;
    fn renderer(&self) -> QvmRendererState;
    fn viewport(&self) -> QvmViewport;
    fn register_font(
        &mut self,
        name: Option<&str>,
        size: i64,
    ) -> Result<Option<FontRegistration>, String>;
    fn write_guest(&mut self, offset: usize, bytes: &[u8]) -> Result<(), String>;
}

/// One registered font glyph (`CG_R_REGISTERFONT` leg): the shader
/// path read from the guest table and its registered handle.
#[derive(Clone, Debug, PartialEq)]
pub struct FontRegistration {
    /// Ordered `(path, handle)` pairs for glyphs `0..255`.
    pub glyphs: Vec<(String, i32)>,
}

/// Fill the `GETGLCONFIG` record (`qvmDisplaySyscall` gl-config leg).
///
/// `record` is the guest span of `GL_BYTES_MODERN` (or
/// `GL_BYTES_LEGACY` when `legacy`); the TS span fill zeroes the
/// whole span, writes the three 1024-byte driver strings, then the
/// integer/float fields at the shifted offsets. Returns the span
/// length written.
pub fn fill_gl_config(
    record: &mut [u8],
    renderer: &QvmRendererState,
    viewport: QvmViewport,
    legacy: bool,
) -> Result<usize, String> {
    let (bytes, shift) = gl_layout(legacy);
    if record.len() < bytes {
        return Err(format!(
            "gl-config span too small: {} < {bytes}",
            record.len()
        ));
    }
    if viewport.height == 0 {
        return Err("gl-config viewport height must be non-zero".to_string());
    }
    let record = &mut record[..bytes];
    for byte in record.iter_mut() {
        *byte = 0;
    }
    let mut write_string = |offset: usize, value: &str| {
        let escaped: Vec<u8> = value.bytes().take(1023).collect();
        record[offset..offset + escaped.len()].copy_from_slice(&escaped);
    };
    write_string(
        0,
        renderer
            .driver_renderer
            .as_deref()
            .unwrap_or("Quake Anthology software renderer"),
    );
    write_string(1024, renderer.driver_vendor.as_deref().unwrap_or("Quake Anthology"));
    write_string(2048, renderer.driver_version.as_deref().unwrap_or("software"));

    let at = |offset: usize| offset - shift;
    let put_i32 = |record: &mut [u8], offset: usize, value: i32| {
        record[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    let put_f32 = |record: &mut [u8], offset: usize, value: f32| {
        record[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    put_i32(record, at(GL_OFF_MAX_TEX), renderer.max_texture_size.unwrap_or(0));
    put_i32(record, at(GL_OFF_TEX_UNITS), renderer.texture_units.unwrap_or(0));
    put_i32(record, at(GL_OFF_COLOR_BITS), renderer.color_bits.unwrap_or(GL_COLOR_BITS_DEFAULT as i32));
    put_i32(record, at(GL_OFF_DEPTH_BITS), renderer.depth_bits.unwrap_or(GL_DEPTH_BITS_DEFAULT as i32));
    put_i32(record, at(GL_OFF_STENCIL), renderer.backend_stencil_bits);
    put_i32(
        record,
        at(GL_OFF_HARDWARE),
        q3_hardware_number_for_renderer(renderer.driver_renderer.as_deref().unwrap_or("")),
    );
    put_i32(record, at(GL_OFF_WIDTH), viewport.width);
    put_i32(record, at(GL_OFF_HEIGHT), viewport.height);
    put_f32(
        record,
        at(GL_OFF_ASPECT),
        viewport.width as f32 / viewport.height as f32,
    );
    put_i32(record, at(GL_OFF_STEREO), i32::from(renderer.stereo_enabled));
    Ok(bytes)
}

/// Span length the `GETGLCONFIG` leg needs for the ABI profile.
pub fn gl_config_bytes(legacy: bool) -> usize {
    let (bytes, _) = gl_layout(legacy);
    bytes
}

/// Modern `GETGLCONFIG` span (11332 bytes; legacy is 4164).
pub fn gl_config_span_modern() -> usize {
    GL_BYTES_MODERN
}

/// Legacy `GETGLCONFIG` span (4164 bytes).
pub fn gl_config_span_legacy() -> usize {
    GL_BYTES_LEGACY
}

/// Byte offset of glyph `index`'s handle within the 20548-byte font
/// span (`pointer + index * 80 + 44` in TS).
pub fn font_glyph_handle_offset(index: usize) -> Option<usize> {
    if index >= FONT_ENTRIES {
        return None;
    }
    Some(index * FONT_STRIDE + FONT_HANDLE_OFF)
}

/// Byte offset of glyph `index`'s shader path within the font span
/// (`pointer + index * 80 + 48` in TS, 32 bytes reserved per glyph).
pub fn font_glyph_path_offset(index: usize) -> Option<usize> {
    if index >= FONT_ENTRIES {
        return None;
    }
    Some(index * FONT_STRIDE + FONT_PATH_OFF)
}

/// Font span total (255 entries; 20548 bytes).
pub fn font_span_bytes() -> usize {
    FONT_SPAN_BYTES
}

/// Write registered glyph handles into the font record (`RegisterFont`
/// leg): each handle lands at `index * 80 + 44` as i32-LE. Extra
/// glyphs past 255 are rejected.
pub fn write_font_handles(
    record: &mut [u8],
    registration: &FontRegistration,
) -> Result<(), String> {
    if registration.glyphs.len() > FONT_ENTRIES {
        return Err(format!(
            "font glyph count {} exceeds {FONT_ENTRIES}",
            registration.glyphs.len()
        ));
    }
    if record.len() < FONT_SPAN_BYTES {
        return Err(format!(
            "font span too small: {} < {FONT_SPAN_BYTES}",
            record.len()
        ));
    }
    for (index, (_, handle)) in registration.glyphs.iter().enumerate() {
        let offset = font_glyph_handle_offset(index).expect("count checked");
        record[offset..offset + 4].copy_from_slice(&handle.to_le_bytes());
    }
    Ok(())
}
