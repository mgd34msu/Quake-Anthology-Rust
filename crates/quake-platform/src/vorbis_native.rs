// SPDX-License-Identifier: GPL-2.0-or-later
//! Concrete `dlopen`-backed `libvorbisfile` OGG Vorbis decoder.
//!
//! Port of `src/platform/vorbis.ts` (`VorbisDecoder`), supporting both
//! filesystem paths (`ov_fopen`) and in-memory byte buffers (`ov_open_callbacks`)
//! so OGG music tracks work seamlessly from both loose files and PAK/PK3 archives.

use std::ffi::{c_char, c_int, c_long, c_void, CString};

use crate::sdl::{
    open_native_library_with_loader, NativeLibrary, NativeLibraryHandle, NativeLibraryOptions,
    SdlSymbol,
};

const fn vsym(name: &'static str) -> SdlSymbol {
    SdlSymbol {
        name,
        args: &[],
        returns: "void",
    }
}

const VORBISFILE_SYMBOLS: &[SdlSymbol] = &[
    vsym("ov_fopen"),
    vsym("ov_open_callbacks"),
    vsym("ov_read"),
    vsym("ov_info"),
    vsym("ov_streams"),
    vsym("ov_pcm_total"),
    vsym("ov_pcm_tell"),
    vsym("ov_pcm_seek"),
    vsym("ov_clear"),
];

const OV_HOLE: i64 = -3;
const MAXIMUM_HOLES: usize = 1024;

#[repr(C)]
struct OvCallbacks {
    read_func: unsafe extern "C" fn(*mut c_void, usize, usize, *mut c_void) -> usize,
    seek_func: unsafe extern "C" fn(*mut c_void, i64, c_int) -> c_int,
    close_func: unsafe extern "C" fn(*mut c_void) -> c_int,
    tell_func: unsafe extern "C" fn(*mut c_void) -> c_long,
}

#[repr(C)]
struct VorbisInfoC {
    version: c_int,
    channels: c_int,
    rate: c_long,
}

struct MemoryCursor {
    bytes: Vec<u8>,
    pos: usize,
}

unsafe extern "C" fn mem_read(
    ptr: *mut c_void,
    size: usize,
    nmemb: usize,
    datasource: *mut c_void,
) -> usize {
    if ptr.is_null() || datasource.is_null() || size == 0 || nmemb == 0 {
        return 0;
    }
    let cursor = &mut *(datasource as *mut MemoryCursor);
    let avail = cursor.bytes.len().saturating_sub(cursor.pos);
    let items = (avail / size).min(nmemb);
    let byte_count = items * size;
    if byte_count > 0 {
        std::ptr::copy_nonoverlapping(
            cursor.bytes.as_ptr().add(cursor.pos),
            ptr as *mut u8,
            byte_count,
        );
        cursor.pos += byte_count;
    }
    items
}

unsafe extern "C" fn mem_seek(datasource: *mut c_void, offset: i64, whence: c_int) -> c_int {
    if datasource.is_null() {
        return -1;
    }
    let cursor = &mut *(datasource as *mut MemoryCursor);
    let len = cursor.bytes.len() as i64;
    let target = match whence {
        0 => offset,                     // SEEK_SET
        1 => cursor.pos as i64 + offset, // SEEK_CUR
        2 => len + offset,               // SEEK_END
        _ => return -1,
    };
    if target < 0 || target > len {
        return -1;
    }
    cursor.pos = target as usize;
    0
}

unsafe extern "C" fn mem_close(_datasource: *mut c_void) -> c_int {
    0
}

unsafe extern "C" fn mem_tell(datasource: *mut c_void) -> c_long {
    if datasource.is_null() {
        return -1;
    }
    let cursor = &*(datasource as *const MemoryCursor);
    cursor.pos as c_long
}

#[cfg(unix)]
fn sym_addr(handle: &NativeLibraryHandle, name: &str) -> *mut c_void {
    handle
        .address(name)
        .unwrap_or_else(|| panic!("missing resolved libvorbisfile symbol {name}"))
}

fn open_vorbis_library() -> Result<NativeLibraryHandle, String> {
    let exec = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "/quake-anthology".to_string());
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    let options = NativeLibraryOptions::from_process(&exec, &home);
    open_native_library_with_loader(NativeLibrary::VorbisFile, &options, VORBISFILE_SYMBOLS)
        .map_err(|errs| {
            errs.into_iter()
                .map(|e| format!("{}: {}", e.candidate, e.message))
                .collect::<Vec<_>>()
                .join("; ")
        })
}

/// Live streaming OGG Vorbis decoder backed by `libvorbisfile`.
pub struct NativeVorbisDecoder {
    #[cfg(unix)]
    handle: NativeLibraryHandle,
    #[cfg(unix)]
    storage: Box<[u64; 256]>,
    #[cfg(unix)]
    _memory: Option<Box<MemoryCursor>>,
    #[cfg(unix)]
    opened: bool,
    pub sample_rate: u32,
    pub channels: u8,
    pub total_frames: i64,
    pub logical_streams: i64,
}

impl NativeVorbisDecoder {
    /// Open an OGG Vorbis stream from an in-memory buffer (works for both PAK/PK3 and loose files).
    pub fn open_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        #[cfg(unix)]
        {
            if bytes.is_empty() {
                return Err("Empty Vorbis buffer".to_string());
            }
            let handle = open_vorbis_library()?;
            let mut storage = Box::new([0u64; 256]);
            let mut memory = Box::new(MemoryCursor { bytes, pos: 0 });
            let f_open_cb: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *const c_char,
                c_long,
                OvCallbacks,
            ) -> c_int = unsafe { std::mem::transmute(sym_addr(&handle, "ov_open_callbacks")) };
            let callbacks = OvCallbacks {
                read_func: mem_read,
                seek_func: mem_seek,
                close_func: mem_close,
                tell_func: mem_tell,
            };
            let rc = unsafe {
                f_open_cb(
                    (&mut *memory as *mut MemoryCursor) as *mut c_void,
                    storage.as_mut_ptr() as *mut c_void,
                    std::ptr::null(),
                    0,
                    callbacks,
                )
            };
            if rc != 0 {
                return Err(format!("ov_open_callbacks failed with Vorbis error {rc}"));
            }
            Self::finish_open(handle, storage, Some(memory))
        }
        #[cfg(not(unix))]
        {
            let _ = bytes;
            Err("Native libvorbisfile decoder requires unix dlopen".to_string())
        }
    }

    /// Open an OGG Vorbis stream from a filesystem path.
    pub fn open_path(path: &str) -> Result<Self, String> {
        #[cfg(unix)]
        {
            let cpath = CString::new(path).map_err(|_| "Vorbis path contains NUL".to_string())?;
            let handle = open_vorbis_library()?;
            let mut storage = Box::new([0u64; 256]);
            let f_fopen: unsafe extern "C" fn(*const c_char, *mut c_void) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&handle, "ov_fopen")) };
            let rc = unsafe { f_fopen(cpath.as_ptr(), storage.as_mut_ptr() as *mut c_void) };
            if rc != 0 {
                return Err(format!("ov_fopen({path}) failed with Vorbis error {rc}"));
            }
            Self::finish_open(handle, storage, None)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Err("Native libvorbisfile decoder requires unix dlopen".to_string())
        }
    }

    #[cfg(unix)]
    fn finish_open(
        handle: NativeLibraryHandle,
        mut storage: Box<[u64; 256]>,
        memory: Option<Box<MemoryCursor>>,
    ) -> Result<Self, String> {
        let f_info: unsafe extern "C" fn(*mut c_void, c_int) -> *const VorbisInfoC =
            unsafe { std::mem::transmute(sym_addr(&handle, "ov_info")) };
        let f_streams: unsafe extern "C" fn(*mut c_void) -> c_long =
            unsafe { std::mem::transmute(sym_addr(&handle, "ov_streams")) };
        let f_total: unsafe extern "C" fn(*mut c_void, c_int) -> i64 =
            unsafe { std::mem::transmute(sym_addr(&handle, "ov_pcm_total")) };
        let f_clear: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&handle, "ov_clear")) };

        let clear_and_err = |storage: &mut Box<[u64; 256]>, msg: String| -> Result<Self, String> {
            unsafe {
                let _ = f_clear(storage.as_mut_ptr() as *mut c_void);
            }
            Err(msg)
        };

        let info0 = unsafe { f_info(storage.as_mut_ptr() as *mut c_void, 0) };
        if info0.is_null() {
            return clear_and_err(&mut storage, "ov_info returned null".to_string());
        }
        let (channels, sample_rate) = unsafe { ((*info0).channels, (*info0).rate) };
        if channels != 1 && channels != 2 {
            return clear_and_err(
                &mut storage,
                format!("Unsupported Vorbis channel count {channels}"),
            );
        }
        if !(8000..=192_000).contains(&sample_rate) {
            return clear_and_err(
                &mut storage,
                format!("Unsupported Vorbis sample rate {sample_rate}"),
            );
        }
        let logical_streams = unsafe { f_streams(storage.as_mut_ptr() as *mut c_void) } as i64;
        if !(1..=65536).contains(&logical_streams) {
            return clear_and_err(
                &mut storage,
                format!("Invalid Vorbis logical stream count {logical_streams}"),
            );
        }
        for idx in 1..logical_streams {
            let next = unsafe { f_info(storage.as_mut_ptr() as *mut c_void, idx as c_int) };
            if next.is_null() {
                return clear_and_err(
                    &mut storage,
                    "ov_info returned null for chained stream".to_string(),
                );
            }
            let (nc, nr) = unsafe { ((*next).channels, (*next).rate) };
            if nc != channels || nr != sample_rate {
                return clear_and_err(
                    &mut storage,
                    "Vorbis chained stream changed PCM format".to_string(),
                );
            }
        }
        let total_frames = unsafe { f_total(storage.as_mut_ptr() as *mut c_void, -1) };
        Ok(Self {
            handle,
            storage,
            _memory: memory,
            opened: true,
            sample_rate: sample_rate as u32,
            channels: channels as u8,
            total_frames: total_frames.max(0),
            logical_streams,
        })
    }

    pub fn position_frames(&mut self) -> i64 {
        #[cfg(unix)]
        {
            if !self.opened {
                return 0;
            }
            let f_tell: unsafe extern "C" fn(*mut c_void) -> i64 =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "ov_pcm_tell")) };
            unsafe { f_tell(self.storage.as_mut_ptr() as *mut c_void) }.max(0)
        }
        #[cfg(not(unix))]
        {
            0
        }
    }

    pub fn seek(&mut self, frame: i64) -> Result<(), String> {
        #[cfg(unix)]
        {
            if !self.opened {
                return Err("Vorbis decoder is closed".to_string());
            }
            let f_seek: unsafe extern "C" fn(*mut c_void, i64) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "ov_pcm_seek")) };
            let rc = unsafe { f_seek(self.storage.as_mut_ptr() as *mut c_void, frame.max(0)) };
            if rc != 0 {
                return Err(format!(
                    "ov_pcm_seek({frame}) failed with Vorbis error {rc}"
                ));
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = frame;
            Err("Vorbis unsupported".to_string())
        }
    }

    /// Decode up to `max_frames` interleaved little-endian i16 PCM frames (`None` on EOF).
    pub fn read(&mut self, max_frames: usize) -> Result<Option<Vec<i16>>, String> {
        #[cfg(unix)]
        {
            if !self.opened {
                return Ok(None);
            }
            let f_read: unsafe extern "C" fn(
                *mut c_void,
                *mut c_char,
                c_int,
                c_int,
                c_int,
                c_int,
                *mut c_int,
            ) -> c_long = unsafe { std::mem::transmute(sym_addr(&self.handle, "ov_read")) };
            let ch = self.channels as usize;
            let total_samples = max_frames.clamp(1, 65536) * ch;
            let mut out = vec![0i16; total_samples];
            let mut sample_count = 0usize;
            let mut holes = 0usize;
            let mut bitstream: c_int = 0;
            let big_endian: c_int = if cfg!(target_endian = "big") { 1 } else { 0 };
            while sample_count < total_samples {
                let remaining_bytes = (total_samples - sample_count) * 2;
                let dst = unsafe { (out.as_mut_ptr().add(sample_count)) as *mut c_char };
                let count = unsafe {
                    f_read(
                        self.storage.as_mut_ptr() as *mut c_void,
                        dst,
                        remaining_bytes as c_int,
                        big_endian,
                        2,
                        1,
                        &mut bitstream,
                    )
                } as i64;
                if count == OV_HOLE && holes < MAXIMUM_HOLES {
                    holes += 1;
                    continue;
                }
                if count < 0 {
                    return Err(format!("ov_read failed with Vorbis error {count}"));
                }
                if count == 0 {
                    break;
                }
                let bytes_read = count as usize;
                if bytes_read > remaining_bytes || !bytes_read.is_multiple_of(ch * 2) {
                    return Err(format!("Vorbis returned invalid byte count {bytes_read}"));
                }
                sample_count += bytes_read / 2;
            }
            if sample_count == 0 {
                return Ok(None);
            }
            out.truncate(sample_count);
            Ok(Some(out))
        }
        #[cfg(not(unix))]
        {
            let _ = max_frames;
            Ok(None)
        }
    }

    pub fn close(&mut self) {
        #[cfg(unix)]
        if self.opened {
            self.opened = false;
            let f_clear: unsafe extern "C" fn(*mut c_void) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "ov_clear")) };
            unsafe {
                let _ = f_clear(self.storage.as_mut_ptr() as *mut c_void);
            }
            self._memory = None;
        }
    }
}

impl Drop for NativeVorbisDecoder {
    fn drop(&mut self) {
        self.close();
    }
}
