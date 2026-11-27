// SPDX-License-Identifier: GPL-2.0-or-later
//! Theora packet framing + YCbCr conversion (pure core of `src/platform/theora.ts`;
//! the native `libtheoradec` FFI calls go through the [`TheoraHost`] seam, with
//! [`DlopenTheoraHost`] binding the real `dlopen` symbols).
//! All layout constants are LP64 (`linux`/`darwin` x64/arm64 only, per TS).

use std::ffi::{c_int, c_void};

use crate::sdl::{
    open_native_library, DlopenRemainder, NativeLibrary, NativeLibraryOptions, NativeLoadFailure,
};

/// One decoded output plane: bytes, width, height, stride.
#[derive(Clone, Debug, PartialEq)]
pub struct TheoraPlane {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

/// th_info metadata used by the constructor validation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TheoraInfo {
    pub frame_width: u32,
    pub frame_height: u32,
    pub width: u32,
    pub height: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub numerator: u32,
    pub denominator: u32,
    pub pixel_format: i32,
}

/// Validated constructor metadata + derived frame milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValidatedTheoraInfo {
    pub width: u32,
    pub height: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub pixel_format: i32,
    pub frame_milliseconds: f64,
}

/// Ogg logical packet as consumed by the decoder (TS `OggPacket` from
/// `src/media/ogg.ts`, contained here because `quake-platform` cannot depend
/// on `quake-formats`).
#[derive(Clone, Debug, PartialEq)]
pub struct OggPacket {
    pub data: Vec<u8>,
    pub first: bool,
    pub last: bool,
    pub granule: i64,
    pub index: i64,
}

/// One raw native output-plane record (the 24-byte `th_ycbcr_buffer` slice
/// read by `plane` in `theora.ts`): pointer, then width/height/stride.
/// The `repr(C)` layout matches `th_ycbcr_buffer` field for field, so an
/// array of these is a `th_ycbcr_buffer*` array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct TheoraNativePlane {
    pub pointer: u64,
    pub width: i32,
    pub height: i32,
    pub stride: i32,
}

/// Decoded RGBA picture (`TheoraPicture` in `theora.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TheoraPicture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The 48-byte native `ogg_packet`: pointer, three C longs, granulepos and
/// packetno, all eight-byte LP64 fields.
pub fn native_packet_bytes(
    data_len: u64,
    data_ptr: u64,
    first: bool,
    last: bool,
    granule: i64,
    index: i64,
) -> [u8; 48] {
    let mut out = [0u8; 48];
    let write = |offset: usize, value: u64, out: &mut [u8; 48]| {
        out[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    };
    write(0, if data_len == 0 { 0 } else { data_ptr }, &mut out);
    write(8, data_len, &mut out);
    write(16, u64::from(first), &mut out);
    write(24, u64::from(last), &mut out);
    write(32, granule as u64, &mut out);
    write(40, index as u64, &mut out);
    out
}

/// Constructor validation: dimensions, crop, rate, pixel format, frame rate.
pub fn validate_theora_info(info: &TheoraInfo) -> Result<ValidatedTheoraInfo, String> {
    if info.width < 1
        || info.height < 1
        || (info.frame_width as u64) * (info.frame_height as u64) > 0x100_0000
        || info.crop_x + info.width > info.frame_width
        || info.crop_y + info.height > info.frame_height
        || info.numerator == 0
        || info.denominator == 0
        || ![0, 2, 3].contains(&info.pixel_format)
    {
        return Err("Unsupported Theora dimensions, rate or pixel format".to_string());
    }
    let frame_milliseconds = (info.denominator as f64 * 1000.0) / info.numerator as f64;
    if !(1.0..=10000.0).contains(&frame_milliseconds) {
        return Err("Theora frame rate outside supported limits".to_string());
    }
    Ok(ValidatedTheoraInfo {
        width: info.width,
        height: info.height,
        crop_x: info.crop_x,
        crop_y: info.crop_y,
        pixel_format: info.pixel_format,
        frame_milliseconds,
    })
}

fn byte(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// Per-pixel YCbCr → RGBA conversion over the cropped region.
#[allow(clippy::too_many_arguments)]
pub fn convert_theora_planes(
    y_plane: &TheoraPlane,
    cb: &TheoraPlane,
    cr: &TheoraPlane,
    width: u32,
    height: u32,
    crop_x: u32,
    crop_y: u32,
    pixel_format: i32,
) -> Result<Vec<u8>, String> {
    let shift_x: u32 = if pixel_format == 3 { 0 } else { 1 };
    let shift_y: u32 = if pixel_format == 0 { 1 } else { 0 };
    if crop_x + width > y_plane.width
        || crop_y + height > y_plane.height
        || crop_x.wrapping_add(width).wrapping_sub(1) >> shift_x >= cb.width
        || crop_y.wrapping_add(height).wrapping_sub(1) >> shift_y >= cb.height
        || cb.width != cr.width
        || cb.height != cr.height
    {
        return Err("Theora crop exceeds decoded planes".to_string());
    }
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let source_x = crop_x + x;
            let source_y = crop_y + y;
            let luma = y_plane
                .bytes
                .get((source_y * y_plane.stride + source_x) as usize);
            let blue = cb
                .bytes
                .get(((source_y >> shift_y) * cb.stride + (source_x >> shift_x)) as usize);
            let red = cr
                .bytes
                .get(((source_y >> shift_y) * cr.stride + (source_x >> shift_x)) as usize);
            let (luma, blue, red) = match (luma, blue, red) {
                (Some(a), Some(b), Some(c)) => (a, b, c),
                _ => return Err("Missing Theora color sample".to_string()),
            };
            let yy = 1.1643835616438356 * (f64::from(*luma) - 16.0);
            let u = f64::from(*blue) - 128.0;
            let v = f64::from(*red) - 128.0;
            let offset = ((y * width + x) * 4) as usize;
            rgba[offset] = byte(yy + 1.5960267857142858 * v);
            rgba[offset + 1] = byte(yy - 0.39176229009491365 * u - 0.8129676472377708 * v);
            rgba[offset + 2] = byte(yy + 2.017232142857143 * u);
            rgba[offset + 3] = 255;
        }
    }
    Ok(rgba)
}

/// Host seam for the native `libtheoradec` / `libc` calls
/// (`loadTheora`/`th_*`/`memcpy` in `src/platform/theora.ts`).
/// [`DlopenTheoraHost`] is the real dynamic loader implementing this
/// trait; [`TheoraDecoder`] owns every other TS-side step (packet
/// framing, validation, plane checks, YCbCr conversion) around these
/// calls.
pub trait TheoraHost {
    /// `th_info_init`: initializes the 64-byte `th_info` buffer.
    fn th_info_init(&mut self, info: &mut [u8; 64]);
    /// `th_info_clear`.
    fn th_info_clear(&mut self, info: &mut [u8; 64]);
    /// `th_comment_init`: initializes the 32-byte `th_comment` buffer.
    fn th_comment_init(&mut self, comments: &mut [u8; 32]);
    /// `th_comment_clear`.
    fn th_comment_clear(&mut self, comments: &mut [u8; 32]);
    /// `th_decode_headerin`: consumes one header `packet`, updating
    /// `setup`; returns the native status (non-positive fails).
    fn th_decode_headerin(
        &mut self,
        info: &mut [u8; 64],
        comments: &mut [u8; 32],
        setup: &mut u64,
        packet: &[u8; 48],
    ) -> i32;
    /// `th_decode_alloc`: `None` when it returns null.
    fn th_decode_alloc(&mut self, info: &[u8; 64], setup: u64) -> Option<usize>;
    /// `th_setup_free`.
    fn th_setup_free(&mut self, setup: u64);
    /// `th_decode_free`.
    fn th_decode_free(&mut self, context: usize);
    /// `th_decode_packetin`: decodes one frame `packet` into the context,
    /// reporting its granule; returns the native status (negative fails).
    fn th_decode_packetin(&mut self, context: usize, packet: &[u8; 48], granule: &mut i64) -> i32;
    /// `th_decode_ycbcr_out`: fills the three plane records; returns the
    /// native status (non-zero fails).
    fn th_decode_ycbcr_out(&mut self, context: usize, planes: &mut [TheoraNativePlane; 3]) -> i32;
    /// `memcpy` out of native memory (`loadMemory` in TS).
    fn memcpy(&mut self, pointer: u64, len: usize) -> Vec<u8>;
}

// ---------------------------------------------------------------------------
// Real dlopen host. Port of the loader half of `src/platform/theora.ts`
// (`loadTheora` + `loadMemory`): `libtheoradec` is opened through the TS
// candidate names (`NativeLibrary::TheoraDec` in `native-libraries.ts`),
// and the 10 `th_*` symbols of the `dlopen` table are bound eagerly with
// `dlsym` (`RTLD_NOW | RTLD_LOCAL`, closing the handle on any failure),
// exactly like the `dlopen(path, table)` calls. Each bound symbol is
// typed with its real C signature: `th_info` / `th_comment` /
// `th_dec_ctx` / `th_setup_info` are opaque `void*`, the 48-byte
// `ogg_packet` and 24-byte `th_ycbcr_buffer` records come from the pure
// core above, and `ogg_int64_t` is the 8-byte LP64 `i64`. The host owns
// the handle and `dlclose`s it on drop. The LP64 gate of `loadTheora`
// (linux/darwin x64/arm64) is enforced in [`open_theora_library`]; on
// non-unix there is no `dlopen` and the opener reports
// [`DlopenRemainder`], so [`DlopenTheoraHost`] can never exist there.
// The name strings bound in [`dlopen_theora`] must match
// [`THEORA_SYMBOLS`].

/// `th_info_init` / `th_info_clear`: `void (*)(th_info*)`.
type ThInfoInitFn = unsafe extern "C" fn(*mut c_void);
/// `th_comment_init` / `th_comment_clear`: `void (*)(th_comment*)`.
type ThCommentInitFn = unsafe extern "C" fn(*mut c_void);
/// `th_decode_headerin`: `int (*)(th_info*, th_comment*, th_setup_info**,
/// ogg_packet*)`.
type ThDecodeHeaderinFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const c_void) -> c_int;
/// `th_decode_alloc`: `th_dec_ctx* (*)(th_info*, th_setup_info*)`.
type ThDecodeAllocFn = unsafe extern "C" fn(*const c_void, *mut c_void) -> *mut c_void;
/// `th_setup_free`: `void (*)(th_setup_info*)`.
type ThSetupFreeFn = unsafe extern "C" fn(*mut c_void);
/// `th_decode_free`: `void (*)(th_dec_ctx*)`.
type ThDecodeFreeFn = unsafe extern "C" fn(*mut c_void);
/// `th_decode_packetin`: `int (*)(th_dec_ctx*, ogg_packet*, ogg_int64_t*)`.
type ThDecodePacketinFn = unsafe extern "C" fn(*mut c_void, *const c_void, *mut i64) -> c_int;
/// `th_decode_ycbcr_out`: `int (*)(th_dec_ctx*, th_ycbcr_buffer*)`.
type ThDecodeYcbcrOutFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;

/// The 10 symbols of the TS `dlopen` table (`loadTheora` in
/// `src/platform/theora.ts`): name plus argument/return shapes
/// (`args`/`returns` in the TS `dlopen` table). [`dlopen_theora`] binds
/// these eagerly from the opened `libtheoradec`.
pub const THEORA_SYMBOLS: &[crate::sdl::SdlSymbol] = &[
    crate::sdl::SdlSymbol {
        name: "th_info_init",
        args: &["buffer"],
        returns: "void",
    },
    crate::sdl::SdlSymbol {
        name: "th_info_clear",
        args: &["buffer"],
        returns: "void",
    },
    crate::sdl::SdlSymbol {
        name: "th_comment_init",
        args: &["buffer"],
        returns: "void",
    },
    crate::sdl::SdlSymbol {
        name: "th_comment_clear",
        args: &["buffer"],
        returns: "void",
    },
    crate::sdl::SdlSymbol {
        name: "th_decode_headerin",
        args: &["buffer", "buffer", "buffer", "buffer"],
        returns: "i32",
    },
    crate::sdl::SdlSymbol {
        name: "th_decode_alloc",
        args: &["buffer", "u64"],
        returns: "ptr",
    },
    crate::sdl::SdlSymbol {
        name: "th_setup_free",
        args: &["u64"],
        returns: "void",
    },
    crate::sdl::SdlSymbol {
        name: "th_decode_free",
        args: &["ptr"],
        returns: "void",
    },
    crate::sdl::SdlSymbol {
        name: "th_decode_packetin",
        args: &["ptr", "buffer", "buffer"],
        returns: "i32",
    },
    crate::sdl::SdlSymbol {
        name: "th_decode_ycbcr_out",
        args: &["ptr", "buffer"],
        returns: "i32",
    },
];

/// An opened `libtheoradec` plus its bound symbols. The `dlclose` runs
/// on drop (unix); do not `dlclose` the handle yourself. On non-unix
/// there is no loader, so this is never constructed (see
/// [`DlopenRemainder`]).
pub struct TheoraLibraryHandle {
    #[cfg(unix)]
    dl: *mut libc::c_void,
    th_info_init: ThInfoInitFn,
    th_info_clear: ThInfoInitFn,
    th_comment_init: ThCommentInitFn,
    th_comment_clear: ThCommentInitFn,
    th_decode_headerin: ThDecodeHeaderinFn,
    th_decode_alloc: ThDecodeAllocFn,
    th_setup_free: ThSetupFreeFn,
    th_decode_free: ThDecodeFreeFn,
    th_decode_packetin: ThDecodePacketinFn,
    th_decode_ycbcr_out: ThDecodeYcbcrOutFn,
}

#[cfg(unix)]
unsafe impl Send for TheoraLibraryHandle {}

#[cfg(unix)]
unsafe impl Sync for TheoraLibraryHandle {}

#[cfg(unix)]
impl Drop for TheoraLibraryHandle {
    fn drop(&mut self) {
        // `unsafe`: `dl` came straight from `dlopen` in `dlopen_theora`
        // and is only ever closed here.
        unsafe {
            if !self.dl.is_null() {
                let _ = libc::dlclose(self.dl);
                self.dl = std::ptr::null_mut();
            }
        }
    }
}

/// Text of the last `dlerror` (unix helper).
#[cfg(unix)]
fn theora_dlerror_text() -> String {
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

/// One `dlsym` bind (unix): the address is cleared and checked through
/// `dlerror` before it counts as failure, because `dlsym` may return
/// NULL for a genuinely null symbol too.
///
/// # Safety
///
/// `handle` must be a live `dlopen` result for the duration of the
/// call; the bound symbol must have the ABI of `T`.
#[cfg(unix)]
unsafe fn theora_bind<T>(handle: *mut libc::c_void, name: &str) -> Result<T, String> {
    let c_name = std::ffi::CString::new(name).expect("symbol table names contain no NUL");
    // `unsafe`: raw `dlsym` FFI; `handle` is live for this call.
    let pointer = unsafe {
        let _ = libc::dlerror();
        libc::dlsym(handle, c_name.as_ptr())
    };
    if pointer.is_null() {
        let message = theora_dlerror_text();
        if message == "unknown dlopen error" {
            return Err(format!("undefined symbol: {name}"));
        }
        return Err(format!("undefined symbol: {name}: {message}"));
    }
    Ok(unsafe { std::mem::transmute_copy::<*mut std::ffi::c_void, T>(&pointer) })
}

/// `dlopen(path)` (unix): open `path` and bind the 10
/// [`THEORA_SYMBOLS`] eagerly, like the TS `dlopen` table. Any
/// failure closes the handle and returns the `dlerror` text.
#[cfg(unix)]
fn dlopen_theora(path: &str) -> Result<TheoraLibraryHandle, String> {
    if path.contains('\0') {
        return Err("invalid library path".to_string());
    }
    let c_path = std::ffi::CString::new(path).map_err(|_| "invalid library path".to_string())?;
    let flags = libc::RTLD_NOW | libc::RTLD_LOCAL;
    // `unsafe`: raw `dlopen` FFI; `c_path` outlives the call.
    let handle = unsafe { libc::dlopen(c_path.as_ptr(), flags) };
    if handle.is_null() {
        return Err(theora_dlerror_text());
    }
    let bound = (|| -> Result<TheoraLibraryHandle, String> {
        Ok(TheoraLibraryHandle {
            dl: handle,
            th_info_init: unsafe { theora_bind(handle, "th_info_init")? },
            th_info_clear: unsafe { theora_bind(handle, "th_info_clear")? },
            th_comment_init: unsafe { theora_bind(handle, "th_comment_init")? },
            th_comment_clear: unsafe { theora_bind(handle, "th_comment_clear")? },
            th_decode_headerin: unsafe { theora_bind(handle, "th_decode_headerin")? },
            th_decode_alloc: unsafe { theora_bind(handle, "th_decode_alloc")? },
            th_setup_free: unsafe { theora_bind(handle, "th_setup_free")? },
            th_decode_free: unsafe { theora_bind(handle, "th_decode_free")? },
            th_decode_packetin: unsafe { theora_bind(handle, "th_decode_packetin")? },
            th_decode_ycbcr_out: unsafe { theora_bind(handle, "th_decode_ycbcr_out")? },
        })
    })();
    match bound {
        Ok(library) => Ok(library),
        Err(message) => {
            // `unsafe`: closing the just-opened handle on failure.
            unsafe {
                let _ = libc::dlclose(handle);
            }
            Err(message)
        }
    }
}

/// Non-unix stub of [`dlopen_theora`]: no `dlopen` exists, so every
/// candidate fails with the existing unavailable error.
#[cfg(not(unix))]
fn dlopen_theora(path: &str) -> Result<TheoraLibraryHandle, String> {
    let _ = path;
    Err(DlopenRemainder.to_string())
}

/// `loadTheora` in `src/platform/theora.ts`: the `libtheoradec`
/// candidate names (`NativeLibrary::TheoraDec`), the LP64 gate
/// (linux/darwin x64/arm64), then the real (unix) or stub (non-unix)
/// `dlopen` opener over the session. One [`NativeLoadFailure`] per
/// failed candidate is returned exactly like `open_native_library`.
pub fn open_theora_library(
    options: &NativeLibraryOptions,
) -> Result<TheoraLibraryHandle, Vec<NativeLoadFailure>> {
    if !cfg!(unix) {
        let _ = options;
        return Err(vec![NativeLoadFailure {
            candidate: String::new(),
            message: DlopenRemainder.to_string(),
        }]);
    }
    if !cfg!(target_pointer_width = "64") {
        let _ = options;
        return Err(vec![NativeLoadFailure {
            candidate: String::new(),
            message: "Theora decoding requires the qualified 64-bit LP64 ABI".to_string(),
        }]);
    }
    let mut opener = |path: &str| dlopen_theora(path);
    open_native_library(NativeLibrary::TheoraDec, options, &mut opener)
}

/// A concrete [`TheoraHost`] over the real `dlopen` symbols. The TS
/// module-level `library ??= loadTheora()` singleton becomes one
/// [`DlopenTheoraHost`] per opened library; [`open_theora_host`] is
/// the checked constructor.
pub struct DlopenTheoraHost {
    library: TheoraLibraryHandle,
}

impl DlopenTheoraHost {
    /// Wraps an opened [`TheoraLibraryHandle`] as the host.
    pub fn from_library(library: TheoraLibraryHandle) -> Self {
        Self { library }
    }
}

/// `loadTheora` + `theora()` in `src/platform/theora.ts`: open
/// `libtheoradec` and bind it as the [`TheoraHost`].
pub fn open_theora_host(
    options: &NativeLibraryOptions,
) -> Result<DlopenTheoraHost, Vec<NativeLoadFailure>> {
    open_theora_library(options).map(DlopenTheoraHost::from_library)
}

impl TheoraHost for DlopenTheoraHost {
    fn th_info_init(&mut self, info: &mut [u8; 64]) {
        // `unsafe`: `info` outlives the call; `th_info` is an opaque
        // libtheoradec struct the library initializes in place.
        unsafe {
            (self.library.th_info_init)(info.as_mut_ptr() as *mut c_void);
        }
    }

    fn th_info_clear(&mut self, info: &mut [u8; 64]) {
        // `unsafe`: `info` was initialized by `th_info_init` and
        // outlives the call.
        unsafe {
            (self.library.th_info_clear)(info.as_mut_ptr() as *mut c_void);
        }
    }

    fn th_comment_init(&mut self, comments: &mut [u8; 32]) {
        // `unsafe`: `comments` outlives the call; `th_comment` is an
        // opaque libtheoradec struct the library initializes in place.
        unsafe {
            (self.library.th_comment_init)(comments.as_mut_ptr() as *mut c_void);
        }
    }

    fn th_comment_clear(&mut self, comments: &mut [u8; 32]) {
        // `unsafe`: `comments` was initialized by `th_comment_init`
        // and outlives the call.
        unsafe {
            (self.library.th_comment_clear)(comments.as_mut_ptr() as *mut c_void);
        }
    }

    fn th_decode_headerin(
        &mut self,
        info: &mut [u8; 64],
        comments: &mut [u8; 32],
        setup: &mut u64,
        packet: &[u8; 48],
    ) -> i32 {
        // `unsafe`: the 64/32/48-byte buffers are the opaque
        // `th_info` / `th_comment` / `ogg_packet` records; `setup` is
        // the `th_setup_info*` slot out of `BigUint64Array(1)` in TS,
        // filled in place by the header parse.
        unsafe {
            (self.library.th_decode_headerin)(
                info.as_mut_ptr() as *mut c_void,
                comments.as_mut_ptr() as *mut c_void,
                setup as *mut u64 as *mut c_void,
                packet.as_ptr() as *const c_void,
            )
        }
    }

    fn th_decode_alloc(&mut self, info: &[u8; 64], setup: u64) -> Option<usize> {
        // `unsafe`: `info` outlives the call; a null return means the
        // allocation failed (TS `context === null` check).
        let pointer = unsafe {
            (self.library.th_decode_alloc)(info.as_ptr() as *const c_void, setup as *mut c_void)
        };
        if pointer.is_null() {
            None
        } else {
            Some(pointer as usize)
        }
    }

    fn th_setup_free(&mut self, setup: u64) {
        // `unsafe`: `setup` is a live `th_setup_info*` handed out by
        // `th_decode_headerin`.
        unsafe {
            (self.library.th_setup_free)(setup as *mut c_void);
        }
    }

    fn th_decode_free(&mut self, context: usize) {
        // `unsafe`: `context` is a live `th_dec_ctx*` from
        // `th_decode_alloc`.
        unsafe {
            (self.library.th_decode_free)(context as *mut c_void);
        }
    }

    fn th_decode_packetin(&mut self, context: usize, packet: &[u8; 48], granule: &mut i64) -> i32 {
        // `unsafe`: `context` is a live `th_dec_ctx*`; `packet` is the
        // 48-byte `ogg_packet`; `granule` is the `ogg_int64_t*` sink
        // (`BigInt64Array(1)` in TS), both 8-byte LP64.
        unsafe {
            (self.library.th_decode_packetin)(
                context as *mut c_void,
                packet.as_ptr() as *const c_void,
                granule as *mut i64,
            )
        }
    }

    fn th_decode_ycbcr_out(&mut self, context: usize, planes: &mut [TheoraNativePlane; 3]) -> i32 {
        // `unsafe`: `context` is a live `th_dec_ctx*`; the `repr(C)`
        // plane array is the three `th_ycbcr_buffer` records the
        // library fills in place.
        unsafe {
            (self.library.th_decode_ycbcr_out)(
                context as *mut c_void,
                planes.as_mut_ptr() as *mut c_void,
            )
        }
    }

    fn memcpy(&mut self, pointer: u64, len: usize) -> Vec<u8> {
        if len == 0 {
            return Vec::new();
        }
        let mut out = vec![0u8; len];
        if pointer == 0 {
            return out;
        }
        // `unsafe`: `pointer` is native plane memory handed out by
        // `th_decode_ycbcr_out`; copying `len` bytes out is exactly
        // the `memcpy` of `loadMemory` in `theora.ts`.
        unsafe {
            std::ptr::copy_nonoverlapping(pointer as *const u8, out.as_mut_ptr(), len);
        }
        out
    }
}

/// Builds the 48-byte native `ogg_packet` for `packet` (TS `nativePacket`).
pub fn theora_native_packet(packet: &OggPacket) -> [u8; 48] {
    let data_ptr = if packet.data.is_empty() {
        0
    } else {
        packet.data.as_ptr() as u64
    };
    native_packet_bytes(
        packet.data.len() as u64,
        data_ptr,
        packet.first,
        packet.last,
        packet.granule,
        packet.index,
    )
}

/// Parses the 64-byte `th_info` buffer (the TS `DataView` reads in the
/// constructor).
pub fn parse_theora_info(bytes: &[u8; 64]) -> TheoraInfo {
    let u32_at = |offset: usize| -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    TheoraInfo {
        frame_width: u32_at(4),
        frame_height: u32_at(8),
        width: u32_at(12),
        height: u32_at(16),
        crop_x: u32_at(20),
        crop_y: u32_at(24),
        numerator: u32_at(28),
        denominator: u32_at(32),
        pixel_format: i32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]),
    }
}

/// Materializes one native plane (TS `plane`): validates the record and
/// copies `stride * height` bytes out of native memory.
pub fn materialize_theora_plane<H: TheoraHost>(
    host: &mut H,
    record: &TheoraNativePlane,
) -> Result<TheoraPlane, String> {
    if record.pointer == 0
        || record.width < 1
        || record.height < 1
        || record.stride < record.width
        || record.stride as i64 * record.height as i64 > 128 * 1024 * 1024
    {
        return Err("Invalid Theora output plane".to_string());
    }
    let len = record.stride as usize * record.height as usize;
    let bytes = host.memcpy(record.pointer, len);
    Ok(TheoraPlane {
        bytes,
        width: record.width as u32,
        height: record.height as u32,
        stride: record.stride as u32,
    })
}

/// Live Theora decoder (`TheoraDecoder` in `theora.ts`).
///
/// The native calls go through the [`TheoraHost`] seam; everything else
/// (header handling, validation, plane checks, conversion, lifecycle)
/// matches the TS class step for step.
#[derive(Debug)]
pub struct TheoraDecoder {
    context: Option<usize>,
    pub width: u32,
    pub height: u32,
    pub frame_milliseconds: f64,
    crop_x: u32,
    crop_y: u32,
    pixel_format: i32,
}

impl TheoraDecoder {
    /// `new TheoraDecoder(headers)`: requires exactly three header packets,
    /// and always frees the setup handle and clears info/comments after.
    pub fn new<H: TheoraHost>(host: &mut H, headers: &[OggPacket]) -> Result<Self, String> {
        let mut info = [0u8; 64];
        let mut comments = [0u8; 32];
        host.th_info_init(&mut info);
        host.th_comment_init(&mut comments);
        let mut setup: u64 = 0;
        let result = (|| -> Result<(ValidatedTheoraInfo, usize), String> {
            if headers.len() != 3 {
                return Err("Theora requires three header packets".to_string());
            }
            for packet in headers {
                let bytes = theora_native_packet(packet);
                let result = host.th_decode_headerin(&mut info, &mut comments, &mut setup, &bytes);
                if result <= 0 {
                    return Err(format!("Invalid Theora header: {result}"));
                }
            }
            let parsed = parse_theora_info(&info);
            let validated = validate_theora_info(&parsed)?;
            if setup == 0 {
                return Err("Theora setup allocation failed".to_string());
            }
            match host.th_decode_alloc(&info, setup) {
                None => Err("Theora decoder allocation failed".to_string()),
                Some(context) => Ok((validated, context)),
            }
        })();
        if setup != 0 {
            host.th_setup_free(setup);
        }
        host.th_comment_clear(&mut comments);
        host.th_info_clear(&mut info);
        let (validated, context) = result?;
        Ok(Self {
            context: Some(context),
            width: validated.width,
            height: validated.height,
            frame_milliseconds: validated.frame_milliseconds,
            crop_x: validated.crop_x,
            crop_y: validated.crop_y,
            pixel_format: validated.pixel_format,
        })
    }

    /// `decode(packet)`: decodes one frame and converts the cropped YCbCr
    /// planes to RGBA.
    pub fn decode<H: TheoraHost>(
        &self,
        host: &mut H,
        packet: &OggPacket,
    ) -> Result<TheoraPicture, String> {
        let context = match self.context {
            Some(context) => context,
            None => return Err("Theora decoder is closed".to_string()),
        };
        let bytes = theora_native_packet(packet);
        let mut granule: i64 = 0;
        let result = host.th_decode_packetin(context, &bytes, &mut granule);
        if result < 0 {
            return Err(format!("Invalid Theora frame: {result}"));
        }
        let mut records = [
            TheoraNativePlane {
                pointer: 0,
                width: 0,
                height: 0,
                stride: 0,
            },
            TheoraNativePlane {
                pointer: 0,
                width: 0,
                height: 0,
                stride: 0,
            },
            TheoraNativePlane {
                pointer: 0,
                width: 0,
                height: 0,
                stride: 0,
            },
        ];
        if host.th_decode_ycbcr_out(context, &mut records) != 0 {
            return Err("Theora frame planes unavailable".to_string());
        }
        let y_plane = materialize_theora_plane(host, &records[0])?;
        let cb = materialize_theora_plane(host, &records[1])?;
        let cr = materialize_theora_plane(host, &records[2])?;
        let rgba = convert_theora_planes(
            &y_plane,
            &cb,
            &cr,
            self.width,
            self.height,
            self.crop_x,
            self.crop_y,
            self.pixel_format,
        )?;
        Ok(TheoraPicture {
            width: self.width,
            height: self.height,
            rgba,
        })
    }

    /// `close()`: frees the decoder context once (idempotent).
    pub fn close<H: TheoraHost>(&mut self, host: &mut H) {
        if let Some(context) = self.context.take() {
            host.th_decode_free(context);
        }
    }
}
