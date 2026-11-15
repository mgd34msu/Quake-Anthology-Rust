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
        write!(f, "{} failed with Vorbis error {}", self.operation, self.code)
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
    let header_end = 27usize.checked_add(segments).ok_or("Truncated Ogg page".to_string())?;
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
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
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

#[cfg(test)]
mod tests {
    use super::*;

    fn page_for(packet: &[u8]) -> Vec<u8> {
        // Single-segment page; segment length must fit under 255 here.
        assert!(packet.len() < 255);
        let mut page = Vec::new();
        page.extend_from_slice(b"OggS");
        page.push(0); // stream structure version
        page.push(0x02); // header type: BOS
        page.extend_from_slice(&0i64.to_le_bytes()); // granule position
        page.extend_from_slice(&42u32.to_le_bytes()); // serial
        page.extend_from_slice(&0u32.to_le_bytes()); // sequence
        page.extend_from_slice(&0u32.to_le_bytes()); // checksum (filled below)
        page.push(1); // page segment count
        page.push(packet.len() as u8);
        page.extend_from_slice(packet);
        let table = ogg_checksum_table();
        let crc = ogg_checksum(&page, &table);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        page
    }

    fn id_header(channels: u8, sample_rate: u32) -> Vec<u8> {
        let mut packet = vec![0x01u8];
        packet.extend_from_slice(b"vorbis");
        packet.extend_from_slice(&0u32.to_le_bytes()); // version
        packet.push(channels);
        packet.extend_from_slice(&sample_rate.to_le_bytes());
        packet.extend_from_slice(&0i32.to_le_bytes()); // bitrate max
        packet.extend_from_slice(&128000i32.to_le_bytes()); // nominal
        packet.extend_from_slice(&0i32.to_le_bytes()); // bitrate min
        packet.push(0xb8); // blocksize0 256, blocksize1 2048
        packet.push(0x01); // framing bit
        packet
    }

    #[test]
    fn rejects_non_vorbis() {
        assert!(parse_vorbis_header(b"junk").is_err());
        assert!(parse_vorbis_id_header(&page_for(b"not vorbis at all........")).is_err());
    }

    #[test]
    fn decodes_channels_and_rate() {
        let header = parse_vorbis_id_header(&page_for(&id_header(2, 44100))).unwrap();
        assert_eq!(header.channels, 2);
        assert_eq!(header.sample_rate, 44100);
        assert_eq!(header.blocksize_0, 256);
        assert_eq!(header.blocksize_1, 2048);
        assert_eq!(header.bitrate_nominal, 128000);
        let projected = parse_vorbis_header(&page_for(&id_header(1, 48000))).unwrap();
        assert_eq!(
            projected,
            VorbisHeader { channels: 1, sample_rate: 48000 }
        );
    }

    #[test]
    fn rejects_bad_channels_and_rates() {
        assert!(parse_vorbis_header(&page_for(&id_header(6, 44100))).is_err());
        assert!(parse_vorbis_header(&page_for(&id_header(2, 4000))).is_err());
        assert!(parse_vorbis_header(&page_for(&id_header(2, 200000))).is_err());
    }

    #[test]
    fn detects_crc_corruption() {
        let mut page = page_for(&id_header(2, 44100));
        page[27] ^= 0xff; // payload byte; CRC no longer matches
        assert!(parse_vorbis_header(&page).is_err());
    }

    #[test]
    fn metadata_duration() {
        let metadata = VorbisMetadata {
            sample_rate: 44100,
            channels: 2,
            total_frames: Some(44100),
            logical_streams: Some(1),
        };
        assert_eq!(metadata.duration_seconds(), Some(1.0));
        let open = VorbisMetadata {
            sample_rate: 8000,
            channels: 1,
            total_frames: None,
            logical_streams: None,
        };
        assert_eq!(open.duration_seconds(), None);
    }

    #[test]
    fn error_display() {
        assert_eq!(VorbisError { operation: "ov_read".to_string(), code: -3 }.to_string(), "ov_read failed with Vorbis error -3");
    }
}
