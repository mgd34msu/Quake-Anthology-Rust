// SPDX-License-Identifier: GPL-2.0-or-later
//! FreeType glyph validation + outline geometry + font library (port of
//! `src/platform/freetype.ts`; the native `libfreetype` FFI calls go
//! through the [`FreeTypeHost`] seam so the library runs end-to-end
//! against a host implementation). Outline raster metrics follow id
//! Software's `code/renderer/tr_font.c`.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::freetype_layout::{
    free_type_bitmap_length, free_type_layout, free_type_metric, normalize_free_type_bitmap_rows,
    FreeTypeLayout,
};
#[cfg(unix)]
use crate::sdl::{open_native_library, NativeLibrary, NativeLibraryOptions};

/// `FreeTypeError` in `platform/freetype.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreeTypeError {
    pub operation: String,
    pub code: i32,
}

impl std::fmt::Display for FreeTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} failed with FreeType error {}",
            self.operation, self.code
        )
    }
}

impl std::error::Error for FreeTypeError {}

/// `FontGlyphBitmap` geometry fields (pixels are native output).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineGeometry {
    pub left: i64,
    pub right: i64,
    pub top: i64,
    pub bottom: i64,
    pub width: i64,
    pub height: i64,
    pub pitch: i64,
    pub result_top: i64,
    pub result_bottom: i64,
    pub x_skip: i64,
}

/// `createFace` size validation in `platform/freetype.ts`.
pub fn validate_face_size(size: i64) -> Result<(), String> {
    if !(1..=0x1ff_ffff).contains(&size) {
        return Err("FreeType size must be a positive int32 26.6 pixel size".to_string());
    }
    Ok(())
}

/// `createFace` byte-length validation in `platform/freetype.ts`.
pub fn validate_face_length(byte_len: i64) -> Result<(), String> {
    if byte_len > 0x7fff_ffff {
        return Err("FreeType font exceeds signed long length".to_string());
    }
    Ok(())
}

/// `glyphIndex` code-point validation in `platform/freetype.ts`: a Unicode
/// scalar value (surrogates excluded).
pub fn validate_code_point(code: i64) -> Result<(), String> {
    if !(0..=0x10_ffff).contains(&code) || (0xd800..=0xdfff).contains(&code) {
        return Err("FreeType code point must be a Unicode scalar value".to_string());
    }
    Ok(())
}

/// `copy` native-memory range check in `platform/freetype.ts`.
pub fn validate_native_range(address: u64, length: usize) -> Result<(), String> {
    if address == 0 || address.checked_add(length as u64).is_none() {
        return Err("Invalid FreeType native memory range".to_string());
    }
    Ok(())
}

fn ceil_div(value: i128, divisor: i128) -> i128 {
    // Math.ceil(value / divisor) for positive divisor: i128 `/` truncates
    // toward zero, which is already ceil for negatives.
    if value >= 0 {
        (value + divisor - 1) / divisor
    } else {
        value / divisor
    }
}

fn floor_div(value: i128, divisor: i128) -> i128 {
    value.div_euclid(divisor)
}

/// Outline raster geometry from `renderGlyph` in `platform/freetype.ts`:
/// the padded pitch and the source `top`/`xSkip` of tr_font.c. Inputs are
/// 26.6 fixed-point metrics; `result_top`/`result_bottom`/`x_skip` are the
/// emitted bitmap fields (note `bottom` is the raw 26.6 value).
pub fn outline_geometry(
    width26: i64,
    height26: i64,
    bearing_x: i64,
    bearing_y: i64,
    advance_x26: i64,
) -> Result<OutlineGeometry, String> {
    let exceeds = || "FreeType outline translation exceeds source int32".to_string();
    // i128 intermediates: TS doubles never overflow here; i64 could.
    let bearing_x = i128::from(bearing_x);
    let bearing_y = i128::from(bearing_y);
    let left = floor_div(bearing_x, 64) * 64;
    let right = ceil_div(bearing_x + i128::from(width26), 64) * 64;
    let top = ceil_div(bearing_y, 64) * 64;
    let bottom = floor_div(bearing_y - i128::from(height26), 64) * 64;
    if width26 < 0
        || height26 < 0
        || !(-0x8000_0000..=0x7fff_ffff).contains(&(-left))
        || !(-0x8000_0000..=0x7fff_ffff).contains(&(-bottom))
    {
        return Err(exceeds());
    }
    let width = (right - left) / 64;
    let height = (top - bottom) / 64;
    let pitch = ceil_div(width, 4) * 4;
    let to_i64 = |value: i128| i64::try_from(value).map_err(|_| exceeds());
    Ok(OutlineGeometry {
        left: to_i64(left)?,
        right: to_i64(right)?,
        top: to_i64(top)?,
        bottom: to_i64(bottom)?,
        width: to_i64(width)?,
        height: to_i64(height)?,
        pitch: to_i64(pitch)?,
        result_top: to_i64(floor_div(bearing_y, 64) + 1)?,
        result_bottom: to_i64(bottom)?,
        x_skip: to_i64(floor_div(i128::from(advance_x26), 64) + 1)?,
    })
}

/// Advance-metric offsets from `renderBitmap`'s slot reads.
pub fn bitmap_advance_offset(layout: &FreeTypeLayout) -> usize {
    layout.slot_format - 2 * layout.long_bytes as usize
}

/// Bitmap field offsets from `renderBitmap`.
pub fn bitmap_field_offset(layout: &FreeTypeLayout) -> usize {
    layout.slot_bitmap
}

/// `FT_ENCODING_UNICODE`: the charmap `createFace` selects explicitly in
/// `platform/freetype.ts` so code points never use a symbol charmap.
pub const FT_ENCODING_UNICODE: u32 = 0x756e6963;

/// Identity of a native face (`FreeTypeFace`): the `kind` discriminant is
/// fixed, native addresses stay private, and the owning library tracks the
/// record by identity so forged or foreign faces cannot reach native
/// memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreeTypeFace {
    id: u64,
}

impl FreeTypeFace {
    /// The TS `FreeTypeFace.kind` discriminant.
    pub const KIND: &'static str = "freetype-face";
}

/// One owned face: the native address plus the font bytes that keep the
/// face's memory alive (TS `FaceRecord`).
struct FaceRecord {
    address: u64,
    bytes: Vec<u8>,
}

/// `FontGlyphBitmap`: pixels are native output, copied before slot reuse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontGlyphBitmap {
    pub width: i64,
    pub height: i64,
    pub pitch: i64,
    pub top: i64,
    pub bottom: i64,
    pub x_skip: i64,
    pub pixels: Vec<u8>,
}

/// `NativeFontGlyphBitmap`: owned pixels run top to bottom, with this
/// positive row stride (`pitch`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFontGlyphBitmap {
    pub width: i64,
    pub height: i64,
    pub pitch: i64,
    pub native_pitch: i64,
    pub pixel_mode: i64,
    pub num_grays: i64,
    pub left: i64,
    pub top: i64,
    pub advance_x26: i64,
    pub advance_y26: i64,
    pub pixels: Vec<u8>,
}

/// How the host failed to provide an initialized library: native libraries
/// could not be loaded, or `FT_Init_FreeType` returned an error code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostInitError {
    /// Native libraries could not be loaded (TS `openNativeLibrary`
    /// throw, mapped to `Unavailable`).
    Load(String),
    /// `FT_Init_FreeType` returned this error code (mapped to `Failed`).
    Init(i32),
}

/// The native `libfreetype` seam: one method per FFI symbol in
/// `platform/freetype.ts` (`FT_*`) plus the `memcpy` read behind `copy` /
/// `read`. The host owns native library loading and the symbol bindings;
/// every TS-side decision lives in [`FreeTypeFontLibrary`].
pub trait FreeTypeHost {
    /// Opens the native libraries and calls `FT_Init_FreeType`, returning
    /// the library handle. Load failures map to `Unavailable`; a nonzero
    /// `FT_Init_FreeType` code maps to `Failed`.
    fn ft_init_free_type(&mut self) -> Result<u64, HostInitError>;
    /// `FT_Done_FreeType`; returns its error code.
    fn ft_done_free_type(&mut self, library: u64) -> i32;
    /// `FT_New_Memory_Face` over `bytes` (the font bytes stay owned by the
    /// library record); `Ok(address)` or the nonzero `FT` error code.
    fn ft_new_memory_face(
        &mut self,
        library: u64,
        bytes: &[u8],
        face_index: i64,
    ) -> Result<u64, i32>;
    /// `FT_Done_Face`; returns its error code.
    fn ft_done_face(&mut self, face: u64) -> i32;
    /// `FT_Set_Char_Size`; returns its error code.
    fn ft_set_char_size(
        &mut self,
        face: u64,
        char_width: i64,
        char_height: i64,
        horz_res: u32,
        vert_res: u32,
    ) -> i32;
    /// `FT_Select_Charmap`; returns its error code.
    fn ft_select_charmap(&mut self, face: u64, encoding: u32) -> i32;
    /// `FT_Get_Char_Index`.
    fn ft_get_char_index(&mut self, face: u64, charcode: u64) -> u32;
    /// `FT_Load_Glyph`; returns its error code.
    fn ft_load_glyph(&mut self, face: u64, glyph_index: u32, load_flags: i32) -> i32;
    /// `FT_Render_Glyph`; returns its error code.
    fn ft_render_glyph(&mut self, slot: u64, render_mode: i32) -> i32;
    /// `FT_Outline_Translate` (void in TS).
    fn ft_outline_translate(&mut self, outline: u64, x: i64, y: i64);
    /// `FT_Outline_Get_Bitmap` for the bitmap the library encodes as
    /// `(width, height, pitch, pixels)`: 256 gray levels, pixel mode 2,
    /// `pitch`-strided rows. Fills `pixels`; returns the `FT` error code.
    fn ft_outline_get_bitmap(
        &mut self,
        library: u64,
        outline: u64,
        width: i64,
        height: i64,
        pitch: i64,
        pixels: &mut [u8],
    ) -> i32;
    /// The `memcpy` read behind `copy` / `read`: copies `bytes.len()`
    /// native bytes at `address` into `bytes`.
    fn read_memory(&mut self, address: u64, bytes: &mut [u8]) -> Result<(), String>;
}

// ---------------------------------------------------------------------------
// Real dlopen-backed host (unix only). Mirrors the Bun `dlopen` calls of
// `loadFreeType` (`src/platform/freetype.ts`: the eleven `FT_*` records)
// and `nativeLibraryCandidates("freetype")` (`native-libraries.ts`): open
// `libfreetype` with `RTLD_NOW | RTLD_LOCAL`, trying each candidate name
// in order, resolve every symbol eagerly, and close with `dlclose` on
// failure. The `memcpy` read behind `copy`/`read` uses `libc::memcpy`
// directly; the TS fallback to a `libc.so.6` dlopen is unnecessary
// because the libc symbols are already linked. On non-unix there is no
// `dlopen`; the host never initializes and reports the unavailable
// error.

/// Unavailable host message (non-unix): the crate's `dlopen`-backed
/// loaders have no loader at all here, so initialization always fails.
#[cfg(not(unix))]
const FT_UNAVAILABLE_MESSAGE: &str = "FreeType is unavailable on this platform";

/// `FT_Err_Invalid_Argument` (`freetype.h`, 0x10): host calls made
/// before `ft_init_free_type` fail with a nonzero code so every
/// TS-side `error !== 0` check treats the call as failed. The library
/// never does this (`open` initializes before any other call).
const FT_HOST_NOT_INITIALIZED: i32 = 0x10;

/// `FT_Init_FreeType(FT_Library*)`: writes the library through `out`.
#[cfg(unix)]
type FtInitFreeType = unsafe extern "C" fn(*mut *mut libc::c_void) -> libc::c_int;
/// `FT_Done_FreeType(FT_Library)`.
#[cfg(unix)]
type FtDoneFreeType = unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int;
/// `FT_New_Memory_Face(FT_Library, FT_Stream, FT_Long, FT_Long, FT_Face*)`.
#[cfg(unix)]
type FtNewMemoryFace = unsafe extern "C" fn(
    *mut libc::c_void,
    *const libc::c_void,
    libc::c_long,
    libc::c_long,
    *mut *mut libc::c_void,
) -> libc::c_int;
/// `FT_Done_Face(FT_Face)`.
#[cfg(unix)]
type FtDoneFace = unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int;
/// `FT_Set_Char_Size(FT_Face, FT_F26Dot6, FT_F26Dot6, FT_UInt, FT_UInt)`.
#[cfg(unix)]
type FtSetCharSize = unsafe extern "C" fn(
    *mut libc::c_void,
    libc::c_long,
    libc::c_long,
    libc::c_uint,
    libc::c_uint,
) -> libc::c_int;
/// `FT_Select_Charmap(FT_Face, FT_Encoding)`.
#[cfg(unix)]
type FtSelectCharmap = unsafe extern "C" fn(*mut libc::c_void, libc::c_uint) -> libc::c_int;
/// `FT_Get_Char_Index(FT_Face, FT_ULong)`.
#[cfg(unix)]
type FtGetCharIndex = unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong) -> libc::c_uint;
/// `FT_Load_Glyph(FT_Face, FT_UInt, FT_Int32)`.
#[cfg(unix)]
type FtLoadGlyph =
    unsafe extern "C" fn(*mut libc::c_void, libc::c_uint, libc::c_int) -> libc::c_int;
/// `FT_Render_Glyph(FT_GlyphSlot, FT_Render_Mode)`.
#[cfg(unix)]
type FtRenderGlyph = unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> libc::c_int;
/// `FT_Outline_Translate(const FT_Outline*, FT_Pos, FT_Pos)`.
#[cfg(unix)]
type FtOutlineTranslate = unsafe extern "C" fn(*mut libc::c_void, libc::c_long, libc::c_long);
/// `FT_Outline_Get_Bitmap(FT_Library, const FT_Outline*, const FT_Bitmap*)`.
#[cfg(unix)]
type FtOutlineGetBitmap =
    unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void, *mut libc::c_void) -> libc::c_int;

/// Resolved `FT_*` entry points of one dlopen'd `libfreetype`, in the
/// TS `loadFreeType` `dlopen` table order. Every pointer came from
/// `dlsym` on an `RTLD_NOW` open and is only called through its alias.
#[cfg(unix)]
#[derive(Clone, Copy)]
struct FtBindings {
    init_free_type: FtInitFreeType,
    done_free_type: FtDoneFreeType,
    new_memory_face: FtNewMemoryFace,
    done_face: FtDoneFace,
    set_char_size: FtSetCharSize,
    select_charmap: FtSelectCharmap,
    get_char_index: FtGetCharIndex,
    load_glyph: FtLoadGlyph,
    render_glyph: FtRenderGlyph,
    outline_translate: FtOutlineTranslate,
    outline_get_bitmap: FtOutlineGetBitmap,
}

/// The concrete [`FreeTypeHost`] over real `dlopen`: the first
/// `ft_init_free_type` call loads `libfreetype` and resolves the symbol
/// table, `ft_done_free_type` releases it, and the host `dlclose`s on
/// drop when it was never released explicitly. On non-unix the host
/// holds no loader and every call reports the unavailable error.
pub struct NativeFreeTypeHost {
    #[cfg(unix)]
    handle: *mut libc::c_void,
    #[cfg(unix)]
    library: u64,
    #[cfg(unix)]
    bindings: Option<FtBindings>,
}

/// One `dlopen`ed candidate: the handle plus its resolved symbols.
/// The host takes ownership; `Drop` closes the handle.
#[cfg(unix)]
struct LoadedFreetype {
    handle: *mut libc::c_void,
    bindings: FtBindings,
}

impl NativeFreeTypeHost {
    /// New host (unix: loads `libfreetype` on the first
    /// `ft_init_free_type` call).
    #[cfg(unix)]
    pub fn new() -> Self {
        Self {
            handle: std::ptr::null_mut(),
            library: 0,
            bindings: None,
        }
    }

    /// New host (non-unix: never loads; `ft_init_free_type` always
    /// reports the unavailable error).
    #[cfg(not(unix))]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for NativeFreeTypeHost {
    fn default() -> Self {
        Self::new()
    }
}

/// The host owns the `dlopen` handle and its only access is through
/// `&mut self`, so moving or sharing it between threads is safe.
#[cfg(unix)]
unsafe impl Send for NativeFreeTypeHost {}

/// The host owns the `dlopen` handle and its only access is through
/// `&mut self`, so moving or sharing it between threads is safe.
#[cfg(unix)]
unsafe impl Sync for NativeFreeTypeHost {}

#[cfg(unix)]
impl Drop for NativeFreeTypeHost {
    fn drop(&mut self) {
        // `unsafe`: `handle` came straight from `dlopen` in
        // `load_freetype_bindings` and is only ever closed here.
        unsafe {
            if !self.handle.is_null() {
                let _ = libc::dlclose(self.handle);
                self.handle = std::ptr::null_mut();
            }
        }
    }
}

/// Text of the last `dlerror` (unix helper, mirrors `crate::sdl`).
#[cfg(unix)]
fn freetype_dlerror_text() -> String {
    // `unsafe`: `dlerror` returns a caller-owned `char*` (or NULL).
    unsafe {
        let pointer = libc::dlerror();
        if pointer.is_null() {
            "unknown dlopen error".to_string()
        } else {
            std::ffi::CStr::from_ptr(pointer)
                .to_string_lossy()
                .into_owned()
        }
    }
}

/// One `dlsym` lookup (unix): resolve `name` on `handle`, with the
/// same null-symbol-via-`dlerror` discipline as `crate::sdl`.
#[cfg(unix)]
fn resolve_symbol(
    handle: *mut libc::c_void,
    name: &'static str,
) -> Result<*mut libc::c_void, String> {
    let c_name = std::ffi::CString::new(name).expect("FT symbol names contain no NUL");
    // `unsafe`: raw `dlsym` FFI; `handle` is live for this call.
    let pointer = unsafe {
        let _ = libc::dlerror();
        libc::dlsym(handle, c_name.as_ptr())
    };
    if pointer.is_null() {
        let message = freetype_dlerror_text();
        if message == "unknown dlopen error" {
            return Err(format!("undefined symbol: {name}"));
        }
        return Err(format!("undefined symbol: {name}: {message}"));
    }
    Ok(pointer)
}

/// Bind the eleven `FT_*` symbols of the TS `loadFreeType` table on a
/// just-`dlopen`ed handle (unix).
#[cfg(unix)]
fn bind_freetype_symbols(handle: *mut libc::c_void) -> Result<FtBindings, String> {
    // `unsafe`: every pointer came from `dlsym` on this `RTLD_NOW`
    // open and is transmuted to its declared `unsafe extern "C"`
    // signature.
    Ok(unsafe {
        FtBindings {
            init_free_type: std::mem::transmute::<*mut libc::c_void, FtInitFreeType>(
                resolve_symbol(handle, "FT_Init_FreeType")?,
            ),
            done_free_type: std::mem::transmute::<*mut libc::c_void, FtDoneFreeType>(
                resolve_symbol(handle, "FT_Done_FreeType")?,
            ),
            new_memory_face: std::mem::transmute::<*mut libc::c_void, FtNewMemoryFace>(
                resolve_symbol(handle, "FT_New_Memory_Face")?,
            ),
            done_face: std::mem::transmute::<*mut libc::c_void, FtDoneFace>(resolve_symbol(
                handle,
                "FT_Done_Face",
            )?),
            set_char_size: std::mem::transmute::<*mut libc::c_void, FtSetCharSize>(resolve_symbol(
                handle,
                "FT_Set_Char_Size",
            )?),
            select_charmap: std::mem::transmute::<*mut libc::c_void, FtSelectCharmap>(
                resolve_symbol(handle, "FT_Select_Charmap")?,
            ),
            get_char_index: std::mem::transmute::<*mut libc::c_void, FtGetCharIndex>(
                resolve_symbol(handle, "FT_Get_Char_Index")?,
            ),
            load_glyph: std::mem::transmute::<*mut libc::c_void, FtLoadGlyph>(resolve_symbol(
                handle,
                "FT_Load_Glyph",
            )?),
            render_glyph: std::mem::transmute::<*mut libc::c_void, FtRenderGlyph>(resolve_symbol(
                handle,
                "FT_Render_Glyph",
            )?),
            outline_translate: std::mem::transmute::<*mut libc::c_void, FtOutlineTranslate>(
                resolve_symbol(handle, "FT_Outline_Translate")?,
            ),
            outline_get_bitmap: std::mem::transmute::<*mut libc::c_void, FtOutlineGetBitmap>(
                resolve_symbol(handle, "FT_Outline_Get_Bitmap")?,
            ),
        }
    })
}

/// One `dlopen` candidate (unix): open `path` and resolve every `FT_*`
/// symbol eagerly, like the TS `dlopen(path, table)` calls. Any failure
/// closes the handle and returns the `dlerror` text.
#[cfg(unix)]
fn load_freetype_bindings(path: &str) -> Result<LoadedFreetype, String> {
    if path.contains('\0') {
        return Err("invalid library path".to_string());
    }
    let c_path = std::ffi::CString::new(path).map_err(|_| "invalid library path".to_string())?;
    let flags = libc::RTLD_NOW | libc::RTLD_LOCAL;
    // `unsafe`: raw `dlopen` FFI; `c_path` outlives the call.
    let handle = unsafe { libc::dlopen(c_path.as_ptr(), flags) };
    if handle.is_null() {
        return Err(freetype_dlerror_text());
    }
    match bind_freetype_symbols(handle) {
        Ok(bindings) => Ok(LoadedFreetype { handle, bindings }),
        Err(message) => {
            // `unsafe`: closing the just-opened handle on failure.
            unsafe {
                let _ = libc::dlclose(handle);
            }
            Err(message)
        }
    }
}

/// Process discovery options for the freetype candidates (unix):
/// `process.execPath`/`process.env` in `nativeLibraryCandidates`,
/// read from the current process.
#[cfg(unix)]
fn freetype_library_options() -> NativeLibraryOptions {
    let exec_path = std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| std::env::args().next().unwrap_or_default());
    let home_directory = std::env::home_dir()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/home/user".to_string());
    NativeLibraryOptions::from_process(&exec_path, &home_directory)
}

#[cfg(unix)]
impl FreeTypeHost for NativeFreeTypeHost {
    fn ft_init_free_type(&mut self) -> Result<u64, HostInitError> {
        if self.bindings.is_some() {
            return Ok(self.library);
        }
        let options = freetype_library_options();
        let mut opener = load_freetype_bindings;
        let loaded = match open_native_library(NativeLibrary::Freetype, &options, &mut opener) {
            Ok(loaded) => loaded,
            Err(failures) => {
                // The empty-candidate failure is the candidate-discovery
                // error (a bad `QUAKE_FREETYPE_LIBRARY`); every other
                // failure matches the TS `openNativeLibrary` aggregate
                // message exactly.
                if failures.len() == 1 && failures[0].candidate.is_empty() {
                    return Err(HostInitError::Load(failures[0].message.clone()));
                }
                let attempted = failures
                    .iter()
                    .map(|failure| failure.candidate.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(HostInitError::Load(format!(
                    "Could not load freetype; attempted {attempted}"
                )));
            }
        };
        let LoadedFreetype { handle, bindings } = loaded;
        let mut library_ptr: *mut libc::c_void = std::ptr::null_mut();
        // `unsafe`: `FT_Init_FreeType` writes the library through the
        // out pointer; `library_ptr` outlives the call. Mirrors the TS
        // `Uint8Array(8)` out buffer.
        let code = unsafe { (bindings.init_free_type)(&mut library_ptr) };
        if code != 0 {
            // `unsafe`: closing the just-opened handle on failure, as
            // the TS `open` does for both libraries on init failure.
            unsafe {
                let _ = libc::dlclose(handle);
            }
            return Err(HostInitError::Init(code));
        }
        self.handle = handle;
        self.library = library_ptr as u64;
        self.bindings = Some(bindings);
        Ok(self.library)
    }

    fn ft_done_free_type(&mut self, library: u64) -> i32 {
        let Some(bindings) = self.bindings.take() else {
            return 0;
        };
        // A null library mirrors the TS `close` early return on a null
        // handle; `FT_Done_FreeType` is never called with one.
        let code = if library == 0 {
            0
        } else {
            // `unsafe`: `library` is the handle `FT_Init_FreeType`
            // returned for this library.
            unsafe { (bindings.done_free_type)(library as *mut libc::c_void) }
        };
        // Mirrors the TS `close` order: `FT_Done_FreeType`, then
        // `library.close()`. Nulling the handle keeps `Drop` from
        // closing twice.
        let handle = std::mem::replace(&mut self.handle, std::ptr::null_mut());
        if !handle.is_null() {
            // `unsafe`: `handle` came from `libc::dlopen` in
            // `load_freetype_bindings` and is only ever closed here.
            unsafe {
                let _ = libc::dlclose(handle);
            }
        }
        self.library = 0;
        code
    }

    fn ft_new_memory_face(
        &mut self,
        library: u64,
        bytes: &[u8],
        face_index: i64,
    ) -> Result<u64, i32> {
        match self.bindings {
            None => Err(FT_HOST_NOT_INITIALIZED),
            Some(bindings) => {
                let mut face_ptr: *mut libc::c_void = std::ptr::null_mut();
                // `unsafe`: `bytes` outlives the call (the library owns
                // a copy); the out pointer receives the new face.
                let code = unsafe {
                    (bindings.new_memory_face)(
                        library as *mut libc::c_void,
                        bytes.as_ptr() as *const libc::c_void,
                        bytes.len() as libc::c_long,
                        face_index as libc::c_long,
                        &mut face_ptr,
                    )
                };
                if code != 0 {
                    Err(code)
                } else {
                    Ok(face_ptr as u64)
                }
            }
        }
    }

    fn ft_done_face(&mut self, face: u64) -> i32 {
        match self.bindings {
            None => FT_HOST_NOT_INITIALIZED,
            // `unsafe`: `face` came from `FT_New_Memory_Face` over this
            // library and has not been released yet.
            Some(bindings) => unsafe { (bindings.done_face)(face as *mut libc::c_void) },
        }
    }

    fn ft_set_char_size(
        &mut self,
        face: u64,
        char_width: i64,
        char_height: i64,
        horz_res: u32,
        vert_res: u32,
    ) -> i32 {
        match self.bindings {
            None => FT_HOST_NOT_INITIALIZED,
            // `unsafe`: `face` came from `FT_New_Memory_Face` over this
            // library.
            Some(bindings) => unsafe {
                (bindings.set_char_size)(
                    face as *mut libc::c_void,
                    char_width as libc::c_long,
                    char_height as libc::c_long,
                    horz_res,
                    vert_res,
                )
            },
        }
    }

    fn ft_select_charmap(&mut self, face: u64, encoding: u32) -> i32 {
        match self.bindings {
            None => FT_HOST_NOT_INITIALIZED,
            // `unsafe`: `face` came from `FT_New_Memory_Face` over this
            // library.
            Some(bindings) => unsafe {
                (bindings.select_charmap)(face as *mut libc::c_void, encoding)
            },
        }
    }

    fn ft_get_char_index(&mut self, face: u64, charcode: u64) -> u32 {
        match self.bindings {
            None => 0,
            // `unsafe`: `face` came from `FT_New_Memory_Face` over this
            // library.
            Some(bindings) => unsafe {
                (bindings.get_char_index)(face as *mut libc::c_void, charcode as libc::c_ulong)
            },
        }
    }

    fn ft_load_glyph(&mut self, face: u64, glyph_index: u32, load_flags: i32) -> i32 {
        match self.bindings {
            None => FT_HOST_NOT_INITIALIZED,
            // `unsafe`: `face` came from `FT_New_Memory_Face` over this
            // library.
            Some(bindings) => unsafe {
                (bindings.load_glyph)(face as *mut libc::c_void, glyph_index, load_flags)
            },
        }
    }

    fn ft_render_glyph(&mut self, slot: u64, render_mode: i32) -> i32 {
        match self.bindings {
            None => FT_HOST_NOT_INITIALIZED,
            // `unsafe`: `slot` is the live glyph slot of a face of this
            // library.
            Some(bindings) => unsafe {
                (bindings.render_glyph)(slot as *mut libc::c_void, render_mode)
            },
        }
    }

    fn ft_outline_translate(&mut self, outline: u64, x: i64, y: i64) {
        if let Some(bindings) = self.bindings {
            // `unsafe`: `outline` points into the glyph slot of this
            // library.
            unsafe {
                (bindings.outline_translate)(
                    outline as *mut libc::c_void,
                    x as libc::c_long,
                    y as libc::c_long,
                )
            }
        }
    }

    fn ft_outline_get_bitmap(
        &mut self,
        library: u64,
        outline: u64,
        width: i64,
        height: i64,
        pitch: i64,
        pixels: &mut [u8],
    ) -> i32 {
        match self.bindings {
            None => FT_HOST_NOT_INITIALIZED,
            Some(bindings) => {
                // The 40-byte `FT_Bitmap` (`freetype.h`) `renderGlyph`
                // built with a `Uint8Array(40)`: height, width, pitch,
                // buffer, 256 grays, pixel mode 2; palette fields stay
                // zero.
                let mut bitmap = [0u8; 40];
                bitmap[0..4].copy_from_slice(&(height as u32).to_le_bytes());
                bitmap[4..8].copy_from_slice(&(width as u32).to_le_bytes());
                bitmap[8..12].copy_from_slice(&(pitch as i32).to_le_bytes());
                bitmap[16..24].copy_from_slice(&(pixels.as_mut_ptr() as u64).to_le_bytes());
                bitmap[24..26].copy_from_slice(&256u16.to_le_bytes());
                bitmap[26] = 2;
                // `unsafe`: `outline` and the `pixels` backing are live
                // for the call.
                unsafe {
                    (bindings.outline_get_bitmap)(
                        library as *mut libc::c_void,
                        outline as *mut libc::c_void,
                        bitmap.as_mut_ptr() as *mut libc::c_void,
                    )
                }
            }
        }
    }

    fn read_memory(&mut self, address: u64, bytes: &mut [u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        if address == 0 {
            return Err("Invalid FreeType native memory range".to_string());
        }
        // `unsafe`: `address` passed the caller's `validate_native_range`;
        // `bytes` outlives the call. Mirrors the TS `memcpy` of
        // `loadMemory`.
        unsafe {
            let _ = libc::memcpy(
                bytes.as_mut_ptr() as *mut libc::c_void,
                address as *const libc::c_void,
                bytes.len(),
            );
        }
        Ok(())
    }
}

/// Non-unix stub of [`NativeFreeTypeHost`]: no `dlopen` exists, so the
/// host never initializes and reports the unavailable error.
#[cfg(not(unix))]
impl FreeTypeHost for NativeFreeTypeHost {
    fn ft_init_free_type(&mut self) -> Result<u64, HostInitError> {
        Err(HostInitError::Load(FT_UNAVAILABLE_MESSAGE.to_string()))
    }

    fn ft_done_free_type(&mut self, _library: u64) -> i32 {
        0
    }

    fn ft_new_memory_face(
        &mut self,
        _library: u64,
        _bytes: &[u8],
        _face_index: i64,
    ) -> Result<u64, i32> {
        Err(FT_HOST_NOT_INITIALIZED)
    }

    fn ft_done_face(&mut self, _face: u64) -> i32 {
        FT_HOST_NOT_INITIALIZED
    }

    fn ft_set_char_size(
        &mut self,
        _face: u64,
        _char_width: i64,
        _char_height: i64,
        _horz_res: u32,
        _vert_res: u32,
    ) -> i32 {
        FT_HOST_NOT_INITIALIZED
    }

    fn ft_select_charmap(&mut self, _face: u64, _encoding: u32) -> i32 {
        FT_HOST_NOT_INITIALIZED
    }

    fn ft_get_char_index(&mut self, _face: u64, _charcode: u64) -> u32 {
        0
    }

    fn ft_load_glyph(&mut self, _face: u64, _glyph_index: u32, _load_flags: i32) -> i32 {
        FT_HOST_NOT_INITIALIZED
    }

    fn ft_render_glyph(&mut self, _slot: u64, _render_mode: i32) -> i32 {
        FT_HOST_NOT_INITIALIZED
    }

    fn ft_outline_translate(&mut self, _outline: u64, _x: i64, _y: i64) {}

    fn ft_outline_get_bitmap(
        &mut self,
        _library: u64,
        _outline: u64,
        _width: i64,
        _height: i64,
        _pitch: i64,
        _pixels: &mut [u8],
    ) -> i32 {
        FT_HOST_NOT_INITIALIZED
    }

    fn read_memory(&mut self, _address: u64, _bytes: &mut [u8]) -> Result<(), String> {
        Err(FT_UNAVAILABLE_MESSAGE.to_string())
    }
}

/// `FreeTypeInitialization` in `platform/freetype.ts`.
pub enum FreeTypeInitialization<H: FreeTypeHost> {
    /// Native libraries or ABI unavailable; `cause` is the host load
    /// failure or the ABI message.
    Unavailable { cause: String },
    /// `FT_Init_FreeType` failed.
    Failed { error: FreeTypeError },
    /// The library is ready.
    Ready { library: FreeTypeFontLibrary<H> },
}

/// Aggregate cleanup failure (`AggregateError` in TS `close`): faces or
/// the library reported `FT` errors while tearing down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreeTypeCleanupError {
    pub errors: Vec<FreeTypeError>,
}

impl std::fmt::Display for FreeTypeCleanupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FreeType cleanup failed")
    }
}

impl std::error::Error for FreeTypeCleanupError {}

/// One freshly minted face identity per created face (TS object identity);
/// never reused, so released faces stay unknown to the library.
static NEXT_FACE_ID: AtomicU64 = AtomicU64::new(1);

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(buf)
}

fn le_i32(bytes: &[u8], offset: usize) -> i32 {
    le_u32(bytes, offset) as i32
}

fn le_u16(bytes: &[u8], offset: usize) -> u16 {
    let mut buf = [0u8; 2];
    buf.copy_from_slice(&bytes[offset..offset + 2]);
    u16::from_le_bytes(buf)
}

fn le_u64(bytes: &[u8], offset: usize) -> u64 {
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(buf)
}

/// The font library (`FreeTypeFontLibrary` in `platform/freetype.ts`).
/// Owns font bytes and native faces until release or close; the native
/// calls go through the [`FreeTypeHost`] seam. Call
/// [`close`](Self::close) to release faces and the library; there is no
/// implicit teardown.
pub struct FreeTypeFontLibrary<H: FreeTypeHost> {
    host: H,
    layout: FreeTypeLayout,
    handle: u64,
    faces: Vec<(FreeTypeFace, FaceRecord)>,
}

impl<H: FreeTypeHost> FreeTypeFontLibrary<H> {
    /// `FreeTypeFontLibrary.open`: resolves the ABI layout, loads native
    /// libraries and initializes FreeType through the host. `Err` is the
    /// TS `throw new Error(...)` for a null library handle.
    pub fn open(
        host: H,
        platform: &str,
        arch: &str,
        byte_order: &str,
        print: &mut dyn FnMut(&str),
    ) -> Result<FreeTypeInitialization<H>, String> {
        let layout = match free_type_layout(platform, arch, byte_order) {
            None => {
                return Ok(FreeTypeInitialization::Unavailable {
                    cause: "Unsupported FreeType ABI".to_string(),
                });
            }
            Some(layout) => layout,
        };
        let mut host = host;
        let handle = match host.ft_init_free_type() {
            Err(HostInitError::Load(cause)) => {
                return Ok(FreeTypeInitialization::Unavailable { cause });
            }
            Err(HostInitError::Init(code)) => {
                print("R_InitFreeType: Unable to initialize FreeType.\n");
                return Ok(FreeTypeInitialization::Failed {
                    error: FreeTypeError {
                        operation: "FT_Init_FreeType".to_string(),
                        code,
                    },
                });
            }
            Ok(handle) => handle,
        };
        if handle == 0 {
            return Err("FreeType initialized a null library".to_string());
        }
        Ok(FreeTypeInitialization::Ready {
            library: FreeTypeFontLibrary {
                host,
                layout,
                handle,
                faces: Vec::new(),
            },
        })
    }

    /// `faceCount`.
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }

    /// `createFace`: owns a copy of `bytes` until release or close.
    /// `None` is the TS `null` return after a diagnostic `print`.
    pub fn create_face(
        &mut self,
        bytes: &[u8],
        size: i64,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<FreeTypeFace>, String> {
        self.require_open()?;
        validate_face_size(size)?;
        validate_face_length(bytes.len() as i64)?;
        if bytes.is_empty() {
            print("RE_RegisterFont: FreeType2, unable to allocate new face.\n");
            return Ok(None);
        }
        let owned_bytes = bytes.to_vec();
        let address = match self.host.ft_new_memory_face(self.handle, &owned_bytes, 0) {
            Err(_) => {
                print("RE_RegisterFont: FreeType2, unable to allocate new face.\n");
                return Ok(None);
            }
            Ok(address) => address,
        };
        if address == 0 {
            return Err("FreeType created a null face".to_string());
        }
        let face = FreeTypeFace {
            id: NEXT_FACE_ID.fetch_add(1, Ordering::Relaxed),
        };
        self.faces.push((
            face,
            FaceRecord {
                address,
                bytes: owned_bytes,
            },
        ));
        // Unicode is selected explicitly so code points never use a symbol charmap.
        let charmap_error = self.host.ft_select_charmap(address, FT_ENCODING_UNICODE);
        let size_error = if charmap_error == 0 {
            self.host
                .ft_set_char_size(address, size * 64, size * 64, 72, 72)
        } else {
            0
        };
        if charmap_error != 0 || size_error != 0 {
            self.release_face(face)?;
            if charmap_error != 0 {
                print(&format!(
                    "FreeType Unicode charmap unavailable ({charmap_error}).\n"
                ));
            } else {
                print("RE_RegisterFont: FreeType2, Unable to set face char size.\n");
            }
            return Ok(None);
        }
        Ok(Some(face))
    }

    /// Size in bytes of the owned font buffer backing `face`, if loaded.
    pub fn face_byte_len(&self, face: FreeTypeFace) -> Option<usize> {
        self.faces
            .iter()
            .find(|(id, _)| *id == face)
            .map(|(_, record)| record.bytes.len())
    }

    /// `glyphIndex`.
    pub fn glyph_index(&mut self, face: FreeTypeFace, code: i64) -> Result<u32, String> {
        let address = self.require_face(face)?;
        validate_code_point(code)?;
        Ok(self.host.ft_get_char_index(address, code as u64))
    }

    /// `renderGlyph`: the Q3 outline raster contract, including padded
    /// pitch and source `top`/`xSkip`.
    pub fn render_glyph(
        &mut self,
        face: FreeTypeFace,
        code: i64,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<FontGlyphBitmap>, String> {
        let slot = match self.load_glyph(face, code, print)? {
            None => return Ok(None),
            Some(slot) => slot,
        };
        let glyph = self.read(slot, self.layout.slot_format + 4)?;
        if le_u32(&glyph, self.layout.slot_format) != 0x6f75746c {
            print("Non-outline fonts are not supported\n");
            return Ok(None);
        }
        let width26 = i64::from(self.metric(&glyph, 0)?);
        let height26 = i64::from(self.metric(&glyph, 1)?);
        let bearing_x = i64::from(self.metric(&glyph, 2)?);
        let bearing_y = i64::from(self.metric(&glyph, 3)?);
        let advance_x26 = i64::from(self.metric(&glyph, 4)?);
        let geometry = outline_geometry(width26, height26, bearing_x, bearing_y, advance_x26)?;
        let length = free_type_bitmap_length(geometry.width, geometry.height, geometry.pitch, 2)?;
        let mut pixels = vec![0u8; length.max(1)];
        let outline = slot.wrapping_add(self.layout.slot_outline as u64);
        self.host
            .ft_outline_translate(outline, -geometry.left, -geometry.bottom);
        let error = if length == 0 {
            0
        } else {
            self.host.ft_outline_get_bitmap(
                self.handle,
                outline,
                geometry.width,
                geometry.height,
                geometry.pitch,
                &mut pixels,
            )
        };
        if error != 0 {
            print(&format!("FT_Outline_Get_Bitmap failed ({error}).\n"));
            return Ok(None);
        }
        pixels.truncate(length);
        Ok(Some(FontGlyphBitmap {
            width: geometry.width,
            height: geometry.height,
            pitch: geometry.pitch,
            top: geometry.result_top,
            bottom: geometry.result_bottom,
            x_skip: geometry.x_skip,
            pixels,
        }))
    }

    /// `renderBitmap`: FreeType's normal renderer; copies rows before the
    /// reusable slot changes.
    pub fn render_bitmap(
        &mut self,
        face: FreeTypeFace,
        code: i64,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<NativeFontGlyphBitmap>, String> {
        let slot = match self.load_glyph(face, code, print)? {
            None => return Ok(None),
            Some(slot) => slot,
        };
        let error = self.host.ft_render_glyph(slot, 0);
        if error != 0 {
            print(&format!("FT_Render_Glyph failed ({error}).\n"));
            return Ok(None);
        }
        let record = self.read(slot, self.layout.slot_outline)?;
        let offset = bitmap_field_offset(&self.layout);
        let height = le_u32(&record, offset);
        let width = le_u32(&record, offset + 4);
        let native_pitch = le_i32(&record, offset + 8);
        let pixel_mode = record[offset + 26];
        let num_grays = le_u16(&record, offset + 24);
        let length = free_type_bitmap_length(
            i64::from(width),
            i64::from(height),
            i64::from(native_pitch),
            i64::from(pixel_mode),
        )?;
        let address = le_u64(&record, offset + 16);
        let mut pixels = vec![0u8; length];
        if length != 0 {
            let start = if native_pitch < 0 {
                address.wrapping_add(((i64::from(height) - 1) * i64::from(native_pitch)) as u64)
            } else {
                address
            };
            self.copy(&mut pixels, start)?;
            normalize_free_type_bitmap_rows(
                &mut pixels,
                i64::from(height),
                i64::from(native_pitch),
            )?;
        }
        let advance = bitmap_advance_offset(&self.layout);
        Ok(Some(NativeFontGlyphBitmap {
            width: i64::from(width),
            height: i64::from(height),
            pitch: i64::from(native_pitch).abs(),
            native_pitch: i64::from(native_pitch),
            pixel_mode: i64::from(pixel_mode),
            num_grays: i64::from(num_grays),
            left: i64::from(le_i32(&record, offset + 40)),
            top: i64::from(le_i32(&record, offset + 44)),
            advance_x26: i64::from(free_type_metric(&record, advance, &self.layout)?),
            advance_y26: i64::from(free_type_metric(
                &record,
                advance + self.layout.long_bytes as usize,
                &self.layout,
            )?),
            pixels,
        }))
    }

    /// `releaseFace`.
    pub fn release_face(&mut self, face: FreeTypeFace) -> Result<(), String> {
        let address = self.require_face(face)?;
        let error = self.host.ft_done_face(address);
        if let Some(position) = self.faces.iter().position(|(f, _)| *f == face) {
            self.faces.remove(position);
        }
        if error != 0 {
            return Err(FreeTypeError {
                operation: "FT_Done_Face".to_string(),
                code: error,
            }
            .to_string());
        }
        Ok(())
    }

    /// `close`: releases every outstanding face and the library, then
    /// reports any `FT` cleanup failures together.
    pub fn close(&mut self) -> Result<(), FreeTypeCleanupError> {
        if self.handle == 0 {
            return Ok(());
        }
        let mut errors = Vec::new();
        let addresses: Vec<u64> = self
            .faces
            .iter()
            .map(|(_, record)| record.address)
            .collect();
        for address in addresses {
            let code = self.host.ft_done_face(address);
            if code != 0 {
                errors.push(FreeTypeError {
                    operation: "FT_Done_Face".to_string(),
                    code,
                });
            }
        }
        let code = self.host.ft_done_free_type(self.handle);
        if code != 0 {
            errors.push(FreeTypeError {
                operation: "FT_Done_FreeType".to_string(),
                code,
            });
        }
        self.handle = 0;
        self.faces.clear();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(FreeTypeCleanupError { errors })
        }
    }

    fn require_open(&self) -> Result<(), String> {
        if self.handle == 0 {
            return Err("FreeType library is closed".to_string());
        }
        Ok(())
    }

    fn require_face(&self, face: FreeTypeFace) -> Result<u64, String> {
        self.require_open()?;
        self.faces
            .iter()
            .find(|(f, _)| *f == face)
            .map(|(_, record)| record.address)
            .ok_or_else(|| "FreeType face is not owned by this library or was released".to_string())
    }

    fn load_glyph(
        &mut self,
        face: FreeTypeFace,
        code: i64,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<u64>, String> {
        let index = self.glyph_index(face, code)?;
        let address = self.require_face(face)?;
        let error = self.host.ft_load_glyph(address, index, 0);
        if error != 0 {
            print(&format!("FT_Load_Glyph failed ({error}).\n"));
            return Ok(None);
        }
        let view = self.read(address, self.layout.face_glyph + 8)?;
        let slot = le_u64(&view, self.layout.face_glyph);
        if slot == 0 {
            return Err("FreeType face has no glyph slot".to_string());
        }
        Ok(Some(slot))
    }

    fn copy(&mut self, bytes: &mut [u8], address: u64) -> Result<(), String> {
        validate_native_range(address, bytes.len())?;
        if !bytes.is_empty() {
            self.host.read_memory(address, bytes)?;
        }
        Ok(())
    }

    fn read(&mut self, address: u64, length: usize) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0u8; length];
        self.copy(&mut bytes, address)?;
        Ok(bytes)
    }

    fn metric(&self, view: &[u8], index: usize) -> Result<i32, String> {
        free_type_metric(
            view,
            48 + index * self.layout.long_bytes as usize,
            &self.layout,
        )
    }
}
