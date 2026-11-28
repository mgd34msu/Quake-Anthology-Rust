// SPDX-License-Identifier: GPL-2.0-or-later
//! Vorbis stream identification and host decode seam.
//! Port of `src/platform/vorbis.ts` (`VorbisDecoder` metadata and
//! validation half) and the Vorbis lane of `src/audio/streams.ts`.
//!
//! What this module does without native code:
//! - Parses the first Ogg page, verifies its CRC-32 checksum, and
//!   reconstructs the first logical packet.
//! - Parses the Vorbis identification header out of that packet:
//!   channels, sample rate, nominal bitrates, and block sizes, with
//!   the same structural checks the TS `streamFormat` applies to
//!   `ov_info` (mono or stereo; sample rate in 8000..=192000 Hz; the
//!   framing bit set).
//!
//! What stays host-side (documented remainder):
//! - PCM decode itself (`ov_read`), seeking (`ov_pcm_seek`), and
//!   total-frame counts (`ov_pcm_total`) need libvorbisfile's
//!   `OggVorbis_File` (944-byte LP64 ABI, 2048-byte storage with
//!   8-byte alignment) and its `ov_fopen`/`ov_read`/`ov_info`/
//!   `ov_streams`/`ov_pcm_total`/`ov_pcm_tell`/`ov_pcm_seek`/
//!   `ov_clear` bindings behind Bun FFI in the TS. Rust has no
//!   equivalent FFI here, so [`VorbisHost`] is the trait seam: a
//!   provider implements the calls, and this module supplies the
//!   metadata shape plus the validation the host must enforce
//!   (chained streams must not change rate/channels, `OV_HOLE` is a
//!   recoverable gap up to 1024 holes, a zero-byte `ov_read` is EOF).
//!
//! Platform exclusion evidence: `src/platform/vorbis.ts` loads the
//! system `vorbisfile` library through Bun FFI (`openNativeLibrary`,
//! `dlopen`) and qualification of the LP64 ABI; there is no pure
//! Rust equivalent to port beyond the ID-header/device seam above.

/// Audio format carried by a Vorbis stream (`VorbisHeader` in the
/// earlier stub; here only the identification fields matter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VorbisHeader {
    /// Channel count (1 = mono, 2 = stereo).
    pub channels: u8,
    /// Sample rate in Hz.
    pub sample_rate: u32,
}

/// Full Vorbis identification header (`ID header` in the Vorbis I
/// specification), decoded from the first Ogg packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VorbisIdHeader {
    /// Vorbis version (always 0).
    pub vorbis_version: u32,
    /// Channel count.
    pub channels: u8,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Maximum bitrate in bits per second (0 = unconstrained).
    pub bitrate_max: i32,
    /// Nominal bitrate in bits per second (0 = unconstrained).
    pub bitrate_nominal: i32,
    /// Minimum bitrate in bits per second (0 = unconstrained).
    pub bitrate_min: i32,
    /// Short block size (2^exponent, 64..=8192).
    pub blocksize_0: u16,
    /// Long block size (2^exponent, 64..=8192).
    pub blocksize_1: u16,
}

/// Stream metadata assembled from the ID header plus host-reported
/// counts (`VorbisMetadata` in `platform/vorbis.ts`). Total frames
/// and logical-stream counts come from the host (`ov_pcm_total`,
/// `ov_streams`) and are `None` until the host supplies them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VorbisMetadata {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count (1 or 2).
    pub channels: u8,
    /// Total PCM frames, when the host has reported it.
    pub total_frames: Option<i64>,
    /// Logical (chained) stream count, when the host has reported it.
    pub logical_streams: Option<u64>,
}

impl VorbisMetadata {
    /// Duration in seconds, when total frames are known.
    pub fn duration_seconds(&self) -> Option<f64> {
        self.total_frames
            .map(|frames| frames as f64 / self.sample_rate as f64)
    }
}

/// One PCM chunk returned by a host read (`VorbisPcmChunk`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VorbisPcmChunk {
    /// Interleaved little-endian samples owned by the caller; they
    /// survive decoder reads, seeks, and close.
    pub samples: Vec<i16>,
    /// Frame count (`samples.len() / channels`).
    pub frames: usize,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count (1 or 2).
    pub channels: u8,
}

/// A libvorbisfile operation failure (`VorbisError` in
/// `platform/vorbis.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VorbisError {
    /// The `ov_*` operation that failed (e.g. `"ov_read"`).
    pub operation: String,
    /// The negative library error code.
    pub code: i64,
}

impl std::fmt::Display for VorbisError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} failed with Vorbis error {}",
            self.operation, self.code
        )
    }
}

impl std::error::Error for VorbisError {}

/// PCM decode provider over libvorbisfile-shaped calls
/// (`VorbisDecoder` in `platform/vorbis.ts`). Implementors enforce
/// the TS contract: `read` returns `Ok(None)` only at EOF, corrupt
/// packets fail with [`VorbisError`], and `OV_HOLE` gaps are
/// skipped (never surfaced as data).
pub trait VorbisHost {
    /// Opens the stream at `path` and reports its metadata.
    fn open(&mut self, path: &str) -> Result<VorbisMetadata, VorbisError>;
    /// Current PCM position in frames (`ov_pcm_tell`).
    fn position_frames(&self) -> Result<i64, VorbisError>;
    /// Seeks to a PCM frame (`ov_pcm_seek`); `frame` must lie in
    /// `0..=total_frames`.
    fn seek(&mut self, frame: i64) -> Result<(), VorbisError>;
    /// Reads up to `max_frames`, returning `Ok(None)` only at EOF.
    fn read(&mut self, max_frames: usize) -> Result<Option<VorbisPcmChunk>, VorbisError>;
    /// Closes the stream (`ov_clear`); idempotent.
    fn close(&mut self) -> Result<(), VorbisError>;
}

fn ogg_checksum_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = (index as u32) << 24;
        for _ in 0..8 {
            value = if value & 0x80000000 != 0 {
                (value << 1) ^ 0x04c11db7
            } else {
                value << 1
            };
        }
        *entry = value;
    }
    table
}

fn ogg_checksum(page: &[u8], table: &[u32; 256]) -> u32 {
    let mut crc = 0u32;
    for &byte in page {
        let index = (((crc >> 24) ^ byte as u32) & 0xff) as usize;
        crc = (crc << 8) ^ table[index];
    }
    crc
}

/// Reconstructs the first logical packet from the bytes' first Ogg
/// page. Returns the packet payload; the Ogg layer (page framing,
/// CRC, lacing) is validated here so callers never see bare bytes.
fn first_ogg_packet(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 30 || bytes.get(0..4) != Some(b"OggS".as_slice()) {
        return Err("Not an Ogg stream".to_string());
    }
    if bytes[4] != 0 {
        return Err("Invalid Ogg page version".to_string());
    }
    let segments = bytes[26] as usize;
    let header_end = 27usize
        .checked_add(segments)
        .ok_or("Truncated Ogg page".to_string())?;
    if header_end > bytes.len() {
        return Err("Truncated Ogg page".to_string());
    }
    let lacing = &bytes[27..header_end];
    let payload_bytes: usize = lacing.iter().map(|len| *len as usize).sum();
    let payload_end = header_end
        .checked_add(payload_bytes)
        .ok_or("Truncated Ogg page payload".to_string())?;
    if payload_end > bytes.len() {
        return Err("Truncated Ogg page payload".to_string());
    }
    let page = &bytes[..payload_end];
    let mut zeroed = page.to_vec();
    // The checksum field itself is zeroed for the CRC computation.
    zeroed[22..26].fill(0);
    let table = ogg_checksum_table();
    let stored = u32::from_le_bytes([page[22], page[23], page[24], page[25]]);
    if ogg_checksum(&zeroed, &table) != stored {
        return Err("Ogg page checksum mismatch".to_string());
    }
    // The first packet ends at the first short (< 255) lacing entry.
    let mut packet = Vec::new();
    let mut offset = header_end;
    for &length in lacing {
        let length = length as usize;
        packet.extend_from_slice(&bytes[offset..offset + length]);
        offset += length;
        if length < 255 {
            return Ok(packet);
        }
    }
    Err("Truncated Ogg packet".to_string())
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn le_i32(bytes: &[u8], offset: usize) -> i32 {
    le_u32(bytes, offset) as i32
}

/// Parses the Vorbis identification header from Ogg-wrapped bytes:
/// page CRC, first-packet framing, and the fixed ID-header fields.
pub fn parse_vorbis_id_header(bytes: &[u8]) -> Result<VorbisIdHeader, String> {
    let packet = first_ogg_packet(bytes)?;
    if packet.len() < 30 {
        return Err("Truncated Vorbis identification header".to_string());
    }
    if packet.get(1..7) != Some(b"vorbis".as_slice()) || packet[0] != 0x01 {
        return Err("Not a Vorbis stream".to_string());
    }
    let vorbis_version = le_u32(&packet, 7);
    if vorbis_version != 0 {
        return Err(format!("Unsupported Vorbis version {vorbis_version}"));
    }
    let channels = packet[11];
    let sample_rate = le_u32(&packet, 12);
    let blocksizes = packet[28];
    let blocksize_0 = 1u16 << (blocksizes & 0x0f);
    let blocksize_1 = 1u16 << (blocksizes >> 4);
    if packet[29] & 0x01 == 0 {
        return Err("Vorbis identification header lacks the framing bit".to_string());
    }
    Ok(VorbisIdHeader {
        vorbis_version,
        channels,
        sample_rate,
        bitrate_max: le_i32(&packet, 16),
        bitrate_nominal: le_i32(&packet, 20),
        bitrate_min: le_i32(&packet, 24),
        blocksize_0,
        blocksize_1,
    })
}

/// Parses the Vorbis identification header and applies the TS
/// `streamFormat` gate: mono or stereo, 8000..=192000 Hz.
pub fn parse_vorbis_header(bytes: &[u8]) -> Result<VorbisHeader, String> {
    let header = parse_vorbis_id_header(bytes)?;
    if header.channels != 1 && header.channels != 2 {
        return Err("Vorbis output must be mono or stereo".to_string());
    }
    if !(8000..=192000).contains(&header.sample_rate) {
        return Err("Vorbis sample rate must be in 8000..192000 Hz".to_string());
    }
    Ok(VorbisHeader {
        channels: header.channels,
        sample_rate: header.sample_rate,
    })
}

// ---------------------------------------------------------------------------
// Real `dlopen`-backed `libvorbisfile` host (LP64 Unix).

/// Concrete [`VorbisHost`] loading `libvorbisfile.so.3` / `libvorbisfile.so`
/// via `dlopen` (matching `src/platform/vorbis.ts`).
#[cfg(unix)]
pub struct DlopenVorbisHost {
    handle: *mut libc::c_void,
    ov_fopen: unsafe extern "C" fn(*const libc::c_char, *mut libc::c_void) -> libc::c_int,
    ov_read: unsafe extern "C" fn(
        *mut libc::c_void,
        *mut libc::c_char,
        libc::c_int,
        libc::c_int,
        libc::c_int,
        libc::c_int,
        *mut libc::c_int,
    ) -> libc::c_long,
    ov_info: unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> *const libc::c_void,
    ov_streams: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_long,
    ov_pcm_total: unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> i64,
    ov_pcm_tell: unsafe extern "C" fn(*mut libc::c_void) -> i64,
    ov_pcm_seek: unsafe extern "C" fn(*mut libc::c_void, i64) -> libc::c_int,
    ov_clear: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int,
    /// 8-byte aligned 2048-byte storage for LP64 `OggVorbis_File`.
    storage: Option<Box<[u64; 256]>>,
    metadata: Option<VorbisMetadata>,
}

#[cfg(unix)]
impl DlopenVorbisHost {
    /// Load `libvorbisfile` from `QUAKE_VORBISFILE_LIBRARY` or system sonames.
    pub fn load() -> Result<Self, String> {
        let mut candidates: Vec<String> = Vec::new();
        if let Ok(override_path) = std::env::var("QUAKE_VORBISFILE_LIBRARY") {
            if !override_path.is_empty() {
                candidates.push(override_path);
            }
        } else {
            #[cfg(target_os = "macos")]
            {
                candidates.push("libvorbisfile.3.dylib".to_string());
                candidates.push("libvorbisfile.dylib".to_string());
            }
            candidates.push("libvorbisfile.so.3".to_string());
            candidates.push("libvorbisfile.so".to_string());
        }
        let mut last_err = String::from("no candidates");
        for candidate in &candidates {
            let Ok(c_path) = std::ffi::CString::new(candidate.as_str()) else {
                continue;
            };
            let handle =
                unsafe { libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if handle.is_null() {
                let err_ptr = unsafe { libc::dlerror() };
                last_err = if err_ptr.is_null() {
                    "dlopen failed".to_string()
                } else {
                    unsafe { std::ffi::CStr::from_ptr(err_ptr) }
                        .to_string_lossy()
                        .into_owned()
                };
                continue;
            }
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let c_name = std::ffi::CString::new($name).unwrap();
                    let ptr = unsafe { libc::dlsym(handle, c_name.as_ptr()) };
                    if ptr.is_null() {
                        unsafe { libc::dlclose(handle) };
                        return Err(format!("missing libvorbisfile symbol {}", $name));
                    }
                    unsafe { std::mem::transmute::<*mut libc::c_void, $ty>(ptr) }
                }};
            }
            return Ok(Self {
                handle,
                ov_fopen: sym!(
                    "ov_fopen",
                    unsafe extern "C" fn(*const libc::c_char, *mut libc::c_void) -> libc::c_int
                ),
                ov_read: sym!(
                    "ov_read",
                    unsafe extern "C" fn(
                        *mut libc::c_void,
                        *mut libc::c_char,
                        libc::c_int,
                        libc::c_int,
                        libc::c_int,
                        libc::c_int,
                        *mut libc::c_int,
                    ) -> libc::c_long
                ),
                ov_info: sym!(
                    "ov_info",
                    unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> *const libc::c_void
                ),
                ov_streams: sym!(
                    "ov_streams",
                    unsafe extern "C" fn(*mut libc::c_void) -> libc::c_long
                ),
                ov_pcm_total: sym!(
                    "ov_pcm_total",
                    unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> i64
                ),
                ov_pcm_tell: sym!(
                    "ov_pcm_tell",
                    unsafe extern "C" fn(*mut libc::c_void) -> i64
                ),
                ov_pcm_seek: sym!(
                    "ov_pcm_seek",
                    unsafe extern "C" fn(*mut libc::c_void, i64) -> libc::c_int
                ),
                ov_clear: sym!(
                    "ov_clear",
                    unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int
                ),
                storage: None,
                metadata: None,
            });
        }
        Err(format!("Failed to load libvorbisfile: {last_err}"))
    }

    fn stream_format(
        &self,
        storage: *mut libc::c_void,
        stream: i32,
    ) -> Result<(u32, u8), VorbisError> {
        let info = unsafe { (self.ov_info)(storage, stream as libc::c_int) };
        if info.is_null() {
            return Err(VorbisError {
                operation: "ov_info".to_string(),
                code: -1,
            });
        }
        #[repr(C)]
        struct VorbisInfoHead {
            version: libc::c_int,
            channels: libc::c_int,
            rate: libc::c_long,
        }
        let head = unsafe { &*(info as *const VorbisInfoHead) };
        let channels = head.channels;
        let rate = head.rate;
        if (channels != 1 && channels != 2) || !(8000..=192000).contains(&rate) {
            return Err(VorbisError {
                operation: "ov_info".to_string(),
                code: -1,
            });
        }
        Ok((rate as u32, channels as u8))
    }
}

#[cfg(unix)]
impl VorbisHost for DlopenVorbisHost {
    fn open(&mut self, path: &str) -> Result<VorbisMetadata, VorbisError> {
        let _ = self.close();
        let c_path = std::ffi::CString::new(path).map_err(|_| VorbisError {
            operation: "ov_fopen".to_string(),
            code: -1,
        })?;
        let mut storage = Box::new([0u64; 256]);
        let ptr = storage.as_mut_ptr() as *mut libc::c_void;
        let rc = unsafe { (self.ov_fopen)(c_path.as_ptr(), ptr) };
        if rc != 0 {
            return Err(VorbisError {
                operation: "ov_fopen".to_string(),
                code: i64::from(rc),
            });
        }
        let format = match self.stream_format(ptr, 0) {
            Ok(f) => f,
            Err(e) => {
                unsafe { (self.ov_clear)(ptr) };
                return Err(e);
            }
        };
        let streams = unsafe { (self.ov_streams)(ptr) };
        if streams <= 0 || streams > 65536 {
            unsafe { (self.ov_clear)(ptr) };
            return Err(VorbisError {
                operation: "ov_streams".to_string(),
                code: streams,
            });
        }
        for i in 1..streams {
            match self.stream_format(ptr, i as i32) {
                Ok(next) if next == format => {}
                _ => {
                    unsafe { (self.ov_clear)(ptr) };
                    return Err(VorbisError {
                        operation: "ov_info".to_string(),
                        code: -1,
                    });
                }
            }
        }
        let total = unsafe { (self.ov_pcm_total)(ptr, -1) };
        let meta = VorbisMetadata {
            sample_rate: format.0,
            channels: format.1,
            total_frames: if total >= 0 { Some(total) } else { None },
            logical_streams: Some(streams as u64),
        };
        self.storage = Some(storage);
        self.metadata = Some(meta);
        Ok(meta)
    }

    fn position_frames(&self) -> Result<i64, VorbisError> {
        let Some(storage) = self.storage.as_ref() else {
            return Err(VorbisError {
                operation: "ov_pcm_tell".to_string(),
                code: -1,
            });
        };
        let pos = unsafe { (self.ov_pcm_tell)(storage.as_ptr() as *mut libc::c_void) };
        if pos < 0 {
            Err(VorbisError {
                operation: "ov_pcm_tell".to_string(),
                code: pos,
            })
        } else {
            Ok(pos)
        }
    }

    fn seek(&mut self, frame: i64) -> Result<(), VorbisError> {
        let Some(storage) = self.storage.as_mut() else {
            return Err(VorbisError {
                operation: "ov_pcm_seek".to_string(),
                code: -1,
            });
        };
        let rc = unsafe { (self.ov_pcm_seek)(storage.as_mut_ptr() as *mut libc::c_void, frame) };
        if rc != 0 {
            Err(VorbisError {
                operation: "ov_pcm_seek".to_string(),
                code: i64::from(rc),
            })
        } else {
            Ok(())
        }
    }

    fn read(&mut self, max_frames: usize) -> Result<Option<VorbisPcmChunk>, VorbisError> {
        let (Some(storage), Some(meta)) = (self.storage.as_mut(), self.metadata) else {
            return Err(VorbisError {
                operation: "ov_read".to_string(),
                code: -1,
            });
        };
        let channels = usize::from(meta.channels);
        let byte_cap = max_frames
            .checked_mul(channels)
            .and_then(|s| s.checked_mul(2))
            .ok_or_else(|| VorbisError {
                operation: "ov_read".to_string(),
                code: -1,
            })?;
        let mut raw_bytes = vec![0u8; byte_cap];
        let mut filled_bytes = 0usize;
        let mut holes = 0usize;
        let big_endian = i32::from(cfg!(target_endian = "big"));
        let ptr = storage.as_mut_ptr() as *mut libc::c_void;
        while filled_bytes < raw_bytes.len() {
            let mut bitstream: libc::c_int = 0;
            let remaining_bytes = (raw_bytes.len() - filled_bytes).min(libc::c_int::MAX as usize);
            let out_ptr = unsafe { raw_bytes.as_mut_ptr().add(filled_bytes) as *mut libc::c_char };
            let count = unsafe {
                (self.ov_read)(
                    ptr,
                    out_ptr,
                    remaining_bytes as libc::c_int,
                    big_endian,
                    2,
                    1,
                    &mut bitstream,
                )
            };
            if count == -3 {
                holes += 1;
                if holes <= 1024 {
                    continue;
                }
            }
            if count < 0 {
                return Err(VorbisError {
                    operation: "ov_read".to_string(),
                    code: count as i64,
                });
            }
            if count == 0 {
                break;
            }
            filled_bytes += count as usize;
        }
        let frame_bytes = channels * 2;
        let usable_bytes = filled_bytes - (filled_bytes % frame_bytes);
        if usable_bytes == 0 {
            return Ok(None);
        }
        let mut samples = Vec::with_capacity(usable_bytes / 2);
        for pair in raw_bytes[..usable_bytes].as_chunks::<2>().0 {
            samples.push(i16::from_ne_bytes([pair[0], pair[1]]));
        }
        let filled = samples.len();
        Ok(Some(VorbisPcmChunk {
            frames: filled / channels,
            samples,
            sample_rate: meta.sample_rate,
            channels: meta.channels,
        }))
    }

    fn close(&mut self) -> Result<(), VorbisError> {
        self.metadata = None;
        if let Some(mut storage) = self.storage.take() {
            let rc = unsafe { (self.ov_clear)(storage.as_mut_ptr() as *mut libc::c_void) };
            if rc != 0 {
                return Err(VorbisError {
                    operation: "ov_clear".to_string(),
                    code: i64::from(rc),
                });
            }
        }
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for DlopenVorbisHost {
    fn drop(&mut self) {
        let _ = self.close();
        if !self.handle.is_null() {
            unsafe { libc::dlclose(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}
