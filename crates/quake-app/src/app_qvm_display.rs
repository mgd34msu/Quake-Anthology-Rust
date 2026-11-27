// NEEDS-LIB-REGISTRATION: pub mod app_qvm_display; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM display syscall host (live class).
//!
//! Port of `src/app/bootstrap/q3-client/qvm-display.ts`
//! (`qvmDisplaySyscall`, `QvmDisplayOptions`). The scalar input leg
//! lives in `qvm_scalars.rs`; the `UI_GETCLIENTSTATE` / font record
//! layouts live in `scores.rs` (reused here, not re-declared). The
//! QVM guest memory / word-tuple transport stays behind the
//! [`QvmDisplayGuest`] seam, the font registry and shader
//! registration behind [`QvmFontSource`] / [`QvmShaderSource`];
//! the dispatch gate and sequencing in [`qvm_display_syscall`],
//! the gl-config record fill, the legacy/modern ABI layouts, and
//! the font-glyph-table writes are real.

use crate::scores::{
    gl_layout, FONT_ENTRIES, FONT_HANDLE_OFF, FONT_PATH_OFF, FONT_SPAN_BYTES, FONT_STRIDE,
    GL_BYTES_LEGACY, GL_BYTES_MODERN, GL_COLOR_BITS_DEFAULT, GL_DEPTH_BITS_DEFAULT, GL_OFF_ASPECT,
    GL_OFF_COLOR_BITS, GL_OFF_DEPTH_BITS, GL_OFF_HARDWARE, GL_OFF_HEIGHT, GL_OFF_MAX_TEX,
    GL_OFF_STENCIL, GL_OFF_STEREO, GL_OFF_TEX_UNITS, GL_OFF_WIDTH,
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
    let record = &mut record[..bytes];
    for byte in record.iter_mut() {
        *byte = 0;
    }
    // `guest.writeString(.., 1024)` is `Q_strncpyz`: at most 1023
    // bytes, stopping at the first NUL; the zeroed span supplies
    // the padding.
    let mut write_string = |offset: usize, value: &str| {
        let escaped: Vec<u8> = value
            .bytes()
            .take_while(|byte| *byte != 0)
            .take(1023)
            .collect();
        record[offset..offset + escaped.len()].copy_from_slice(&escaped);
    };
    write_string(
        0,
        renderer
            .driver_renderer
            .as_deref()
            .unwrap_or("Quake Anthology software renderer"),
    );
    write_string(
        1024,
        renderer
            .driver_vendor
            .as_deref()
            .unwrap_or("Quake Anthology"),
    );
    write_string(
        2048,
        renderer.driver_version.as_deref().unwrap_or("software"),
    );

    let at = |offset: usize| offset - shift;
    let put_i32 = |record: &mut [u8], offset: usize, value: i32| {
        record[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    let put_f32 = |record: &mut [u8], offset: usize, value: f32| {
        record[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    put_i32(
        record,
        at(GL_OFF_MAX_TEX),
        renderer.max_texture_size.unwrap_or(0),
    );
    put_i32(
        record,
        at(GL_OFF_TEX_UNITS),
        renderer.texture_units.unwrap_or(0),
    );
    put_i32(
        record,
        at(GL_OFF_COLOR_BITS),
        renderer.color_bits.unwrap_or(GL_COLOR_BITS_DEFAULT as i32),
    );
    put_i32(
        record,
        at(GL_OFF_DEPTH_BITS),
        renderer.depth_bits.unwrap_or(GL_DEPTH_BITS_DEFAULT as i32),
    );
    put_i32(record, at(GL_OFF_STENCIL), renderer.backend_stencil_bits);
    put_i32(
        record,
        at(GL_OFF_HARDWARE),
        q3_hardware_number_for_renderer(renderer.driver_renderer.as_deref().unwrap_or("")),
    );
    put_i32(record, at(GL_OFF_WIDTH), viewport.width);
    put_i32(record, at(GL_OFF_HEIGHT), viewport.height);
    // JS divides in f64 before `setFloat32`; height 0 yields
    // Infinity/NaN and is written as-is.
    put_f32(
        record,
        at(GL_OFF_ASPECT),
        (viewport.width as f64 / viewport.height as f64) as f32,
    );
    put_i32(
        record,
        at(GL_OFF_STEREO),
        i32::from(renderer.stereo_enabled),
    );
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

// ---------------------------------------------------------------------------
// Live dispatch (`qvmDisplaySyscall` in TS). The record fills above
// are the two legs' payloads; this section owns the call gate, the
// word-tuple decoding, the guest-span traffic, and the
// font-then-shaders sequence. Guest memory, the font registry, and
// shader registration stay behind seams; `Err` mirrors a TS throw
// (or a rejected font promise), `Ok(None)` mirrors the TS `null`
// "not mine" result, and `Ok(Some(0))` is the handled trap result.

/// `QvmUiImport.UI_GETGLCONFIG` (`compat/qvm/abi.ts`).
pub const QVM_UI_GETGLCONFIG: i32 = 43;
/// `QvmUiImport.UI_R_REGISTERFONT` (`compat/qvm/abi.ts`).
pub const QVM_UI_R_REGISTERFONT: i32 = 55;
/// `QvmCgameImport.CG_GETGLCONFIG` (`compat/qvm/abi.ts`).
pub const QVM_CG_GETGLCONFIG: i32 = 49;
/// `QvmCgameImport.CG_R_REGISTERFONT` (`compat/qvm/abi.ts`).
pub const QVM_CG_R_REGISTERFONT: i32 = 59;

/// QVM call kind (`call.kind` in TS): only engine traps reach the
/// display legs; extension traps fall through as `null`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmDisplayKind {
    Engine,
    Extension,
}

/// Full host-call role (`call.role` in TS). `QaGame` exists so the
/// dispatch gate can reject it the way the TS role check does;
/// [`QvmDisplayRole`] remains the display-leg role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmDisplayCallRole {
    QaGame,
    Cgame,
    Ui,
}

impl QvmDisplayCallRole {
    /// Display-leg role, or `None` for `qagame` (TS returns `null`).
    pub fn display_role(self) -> Option<QvmDisplayRole> {
        match self {
            QvmDisplayCallRole::QaGame => None,
            QvmDisplayCallRole::Cgame => Some(QvmDisplayRole::Cgame),
            QvmDisplayCallRole::Ui => Some(QvmDisplayRole::Ui),
        }
    }
}

/// One host call as the display dispatcher sees it (`QvmHostCall`
/// in `compat/qvm/syscalls.ts`, reduced to the fields
/// `qvm-display.ts` reads). `code` is the already-decoded import
/// number; the legacy UI word remapping lives in the syscall
/// classifier, not in `qvm-display.ts`. `words` is the raw
/// little-endian word tuple: word 0 at byte 0 is the trap number,
/// arguments follow at bytes 4, 8, 12, ...
#[derive(Clone, Copy, Debug)]
pub struct QvmDisplayCallInput<'a> {
    pub kind: QvmDisplayKind,
    pub role: QvmDisplayCallRole,
    pub code: i32,
    pub words: &'a [u8],
    /// `call.abiProfile` in TS (`None` reads as `"q3-modern"`).
    pub abi_profile: Option<&'a str>,
}

/// Classify a decoded import number for the display leg
/// (`code === (ui ? UI_* : CG_*)` in TS).
pub fn classify_qvm_display_code(role: QvmDisplayRole, code: i32) -> QvmDisplayCall {
    let (get_gl_config, register_font) = match role {
        QvmDisplayRole::Ui => (QVM_UI_GETGLCONFIG, QVM_UI_R_REGISTERFONT),
        QvmDisplayRole::Cgame => (QVM_CG_GETGLCONFIG, QVM_CG_R_REGISTERFONT),
    };
    if code == get_gl_config {
        QvmDisplayCall::GetGlConfig
    } else if code == register_font {
        QvmDisplayCall::RegisterFont
    } else {
        QvmDisplayCall::Other
    }
}

/// Legacy gl-config layout flag (`(abiProfile ?? "q3-modern") !==
/// "q3-modern"` in TS).
pub fn gl_config_legacy(abi_profile: Option<&str>) -> bool {
    matches!(abi_profile, Some(profile) if profile != "q3-modern")
}

/// Read one argument word (`words.getInt32(offset, true)` in TS);
/// `Err` mirrors the `DataView` range throw on a short tuple.
pub fn qvm_word_i32(words: &[u8], offset: usize) -> Result<i32, String> {
    let bytes = words
        .get(offset..offset + 4)
        .ok_or_else(|| format!("QVM word tuple too short for offset {offset}"))?;
    Ok(i32::from_le_bytes(bytes.try_into().expect("4-byte window")))
}

/// Guest-memory seam (`call.guest` in TS, `QvmMemory` in
/// `compat/qvm/memory.ts`). Words are raw guest pointer words;
/// the host owns masking and bounds: word 0 is the null pointer
/// and must fail, as must spans or strings that run past the
/// allocation.
pub trait QvmDisplayGuest {
    /// `guest.readString(word)`: bytes up to the first NUL, one
    /// `char` per byte; `Err` on a null or unterminated string.
    fn read_string(&self, word: i32) -> Result<String, String>;
    /// `guest.span(word, length)` as a writable span (the
    /// `guest.view` writes land in the same span).
    fn span_mut(&mut self, word: i32, length: usize) -> Result<&mut [u8], String>;
}

/// Font-registry seam (`o.media.fonts.registerFont` in TS,
/// `RendererFontRegistry` in `text/q3-font-registry.ts`). The TS
/// registry writes the 20548-byte `fontInfo_t` record into the
/// guest destination itself; here it returns the record and the
/// dispatcher publishes it, so a bad font pointer surfaces after
/// the registry leg instead of inside it. `Ok(None)` is the TS
/// `null` font (too many fonts, no FreeType, unreadable file).
/// Size normalization (`trunc`, `<= 0` reads as 12) and the
/// `o.media.print` diagnostics stay inside the seam.
pub trait QvmFontSource {
    fn register_font_record(
        &mut self,
        name: Option<&str>,
        size: i32,
    ) -> Result<Option<Vec<u8>>, String>;
}

/// Shader-resource seam (`o.services.resources` in TS):
/// `registerShaderNoMip` resolves a shader, `shaderHandle` maps
/// it to the guest handle word.
pub trait QvmShaderSource {
    fn register_shader_no_mip(&mut self, path: &str) -> Result<i32, String>;
    fn shader_handle(&self, shader: i32) -> i32;
}

/// Guest word for a font-table field (`pointer + index * 80 +
/// offset` in TS). `Err` when the sum leaves the signed 32-bit
/// word range the TS guest pointer check admits.
pub fn font_glyph_word(pointer: i32, index: usize, offset: usize) -> Result<i32, String> {
    if index >= FONT_ENTRIES {
        return Err(format!("font glyph index {index} exceeds {FONT_ENTRIES}"));
    }
    let word = pointer as i64 + index as i64 * FONT_STRIDE as i64 + offset as i64;
    i32::try_from(word).map_err(|_| "QVM pointer must be a signed 32-bit word".to_string())
}

/// The display syscall dispatcher (`qvmDisplaySyscall` in TS).
/// Asserts currency before the kind/role gate, exactly as TS
/// does, then runs the gl-config or register-font leg. The TS
/// font leg returns a promise; the sync port runs the registry
/// and shader sequence inline, keeping the per-step
/// `assertCurrent` checks (the destination-span assert is hoisted
/// to just before the registry call).
pub fn qvm_display_syscall<H, G, F, S>(
    call: &QvmDisplayCallInput<'_>,
    host: &mut H,
    guest: &mut G,
    fonts: &mut F,
    shaders: &mut S,
) -> Result<Option<i32>, String>
where
    H: QvmDisplayHost,
    G: QvmDisplayGuest,
    F: QvmFontSource,
    S: QvmShaderSource,
{
    host.assert_current()?;
    if call.kind != QvmDisplayKind::Engine {
        return Ok(None);
    }
    let Some(role) = call.role.display_role() else {
        return Ok(None);
    };
    match classify_qvm_display_code(role, call.code) {
        QvmDisplayCall::GetGlConfig => display_get_gl_config(call, host, guest),
        QvmDisplayCall::RegisterFont => display_register_font(call, host, guest, fonts, shaders),
        QvmDisplayCall::Other => Ok(None),
    }
}

/// `UI_GETGLCONFIG` / `CG_GETGLCONFIG` leg: zero and fill the
/// record span in guest memory, then return 0.
fn display_get_gl_config<H: QvmDisplayHost, G: QvmDisplayGuest>(
    call: &QvmDisplayCallInput<'_>,
    host: &mut H,
    guest: &mut G,
) -> Result<Option<i32>, String> {
    let legacy = gl_config_legacy(call.abi_profile);
    let pointer = qvm_word_i32(call.words, 4)?;
    let span = guest.span_mut(pointer, gl_config_bytes(legacy))?;
    let renderer = host.renderer();
    let viewport = host.viewport();
    fill_gl_config(span, &renderer, viewport, legacy)?;
    Ok(Some(0))
}

/// `UI_R_REGISTERFONT` / `CG_R_REGISTERFONT` leg: register the
/// font into the guest table, then resolve all 255 glyph shader
/// paths back out of guest memory and patch their handles in.
/// A `null` font writes nothing and still returns 0.
fn display_register_font<H, G, F, S>(
    call: &QvmDisplayCallInput<'_>,
    host: &mut H,
    guest: &mut G,
    fonts: &mut F,
    shaders: &mut S,
) -> Result<Option<i32>, String>
where
    H: QvmDisplayHost,
    G: QvmDisplayGuest,
    F: QvmFontSource,
    S: QvmShaderSource,
{
    let name_word = qvm_word_i32(call.words, 4)?;
    let size = qvm_word_i32(call.words, 8)?;
    let pointer = qvm_word_i32(call.words, 12)?;
    let name = if name_word == 0 {
        None
    } else {
        Some(guest.read_string(name_word)?)
    };
    // TS asserts currency inside the destination closure the
    // registry calls while filling the record; the sync port
    // asserts at the same boundary, before the registry runs.
    host.assert_current()?;
    let font = fonts.register_font_record(name.as_deref(), size)?;
    host.assert_current()?;
    let Some(record) = font else {
        return Ok(Some(0));
    };
    if record.len() != FONT_SPAN_BYTES {
        return Err(format!(
            "fontInfo_t destination must contain exactly {FONT_SPAN_BYTES} bytes"
        ));
    }
    guest
        .span_mut(pointer, FONT_SPAN_BYTES)?
        .copy_from_slice(&record);
    for index in 0..FONT_ENTRIES {
        let path = guest.read_string(font_glyph_word(pointer, index, FONT_PATH_OFF)?)?;
        let shader = shaders.register_shader_no_mip(&path)?;
        host.assert_current()?;
        let handle = shaders.shader_handle(shader);
        guest
            .span_mut(font_glyph_word(pointer, index, FONT_HANDLE_OFF)?, 4)?
            .copy_from_slice(&handle.to_le_bytes());
    }
    Ok(Some(0))
}
