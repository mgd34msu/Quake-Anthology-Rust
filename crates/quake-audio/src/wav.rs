// SPDX-License-Identifier: GPL-2.0-or-later
//! WAV decoding. Full port of `src/audio/wav.ts` (ported from id Software's
//! code/client/snd_mem.c GetWavinfo and ResampleSfx).
//!
//! Replaces the earlier PCM-16-only subset: the decoders now accept 8/16/24
//! bits, validate fmt fields, and carry cue/smpl loop anchors with the exact
//! source diagnostics.

use quake_foundation::reader::{BinaryError, BinaryReader};

/// `PcmSound` in `audio/wav.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PcmSound {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
    pub frame_count: usize,
    pub loop_start: Option<usize>,
}

/// `DecodedWav` in `audio/wav.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedWav {
    pub pcm: PcmSound,
    pub source_bytes_per_sample: usize,
}

impl DecodedWav {
    pub fn sample_rate(&self) -> u32 {
        self.pcm.sample_rate
    }
    pub fn channels(&self) -> u16 {
        self.pcm.channels
    }
    pub fn samples(&self) -> &[i16] {
        &self.pcm.samples
    }
    pub fn frame_count(&self) -> usize {
        self.pcm.frame_count
    }
    pub fn loop_start(&self) -> Option<usize> {
        self.pcm.loop_start
    }
}

/// `WavInfo` in `audio/wav.ts`: the GetWavinfo view over borrowed bytes.
pub struct WavInfo<'a> {
    pub sample_rate: u32,
    pub channels: u16,
    pub source_bytes_per_sample: usize,
    pub frame_count: usize,
    data: &'a [u8],
    data_offset: usize,
    source: String,
}

impl<'a> WavInfo<'a> {
    /// `WavInfo.sample` in `audio/wav.ts`.
    pub fn sample(&self, index: usize) -> Result<i16, BinaryError> {
        pcm_sample(
            self.source.as_str(),
            self.data,
            self.data_offset,
            self.source_bytes_per_sample,
            index,
        )
    }

    /// `WavInfo.decode` in `audio/wav.ts`.
    pub fn decode(&self) -> Result<PcmSound, BinaryError> {
        if self.channels != 1 {
            return Err(BinaryError::new(
                &self.source,
                self.data_offset,
                "source WAV sound decoding requires mono channels",
            ));
        }
        let samples = pcm_samples(
            self.source.as_str(),
            self.data,
            self.data_offset,
            self.source_bytes_per_sample,
            self.frame_count,
        )?;
        Ok(PcmSound {
            sample_rate: self.sample_rate,
            channels: self.channels,
            samples,
            frame_count: self.frame_count,
            loop_start: None,
        })
    }
}

fn reject<T>(source: &str, offset: usize, message: impl Into<String>) -> Result<T, BinaryError> {
    Err(BinaryError::new(source, offset, message))
}

fn four_cc(reader: &mut BinaryReader<'_>) -> Result<String, BinaryError> {
    let mut value = String::new();
    for _ in 0..4 {
        value.push(reader.u8()? as char);
    }
    Ok(value)
}

fn expect_four_cc(reader: &mut BinaryReader<'_>, expected: &str) -> Result<(), BinaryError> {
    let offset = reader.offset();
    let actual = four_cc(reader)?;
    if actual != expected {
        return Err(BinaryError::new(
            reader.source(),
            offset,
            format!(
                "expected {}, got {}",
                quake_foundation::reader::json_string(expected),
                quake_foundation::reader::json_string(&actual)
            ),
        ));
    }
    Ok(())
}

fn matches_four_cc(reader: &BinaryReader<'_>, offset: usize, expected: &str) -> bool {
    expected
        .bytes()
        .enumerate()
        .all(|(index, byte)| reader.data().get(offset + index) == Some(&byte))
}

struct ChunkRange {
    offset: usize,
    length: usize,
}

/// FindChunk resets last_chunk for each search (see the TS note).
fn find_chunk(
    reader: &mut BinaryReader<'_>,
    start: usize,
    length: usize,
    name: &str,
) -> Result<Option<ChunkRange>, BinaryError> {
    let mut offset = start;
    while offset < length {
        if offset + 8 > reader.length() {
            return reject(reader.source(), offset + 4, "truncated WAV chunk header");
        }
        reader.seek(offset + 4)?;
        let chunk_length = reader.i32()?;
        if chunk_length < 0 {
            return Ok(None);
        }
        if chunk_length == 0x7fffffff {
            return reject(
                reader.source(),
                offset + 4,
                "WAV chunk alignment overflows a signed int",
            );
        }
        reader.seek(offset)?;
        let mut matched = true;
        for index in 0..4 {
            if reader.u8()? != name.as_bytes()[index] {
                matched = false;
            }
        }
        if matched {
            return Ok(Some(ChunkRange {
                offset: offset + 8,
                length: chunk_length as usize,
            }));
        }
        offset += 8 + ((chunk_length as usize + 1) & !1);
    }
    Ok(None)
}

fn pcm_sample(
    source: &str,
    bytes: &[u8],
    data_offset: usize,
    bytes_per_sample: usize,
    index: usize,
) -> Result<i16, BinaryError> {
    if bytes_per_sample == 2 {
        let mut reader = BinaryReader::with_source(bytes, source);
        reader.seek(data_offset + index * 2)?;
        reader.i16()
    } else if bytes_per_sample == 1 {
        let mut reader = BinaryReader::with_source(bytes, source);
        reader.seek(data_offset + index)?;
        Ok(((reader.u8()? as i16) - 128) << 8)
    } else {
        // 24-bit and other widths read little-endian in GetWavinfo; the
        // 3-byte path reads at +1 for the upper 16 bits.
        let mut reader = BinaryReader::with_source(bytes, source);
        reader.seek(data_offset + index * bytes_per_sample + 1)?;
        reader.i16()
    }
}

fn pcm_samples(
    source: &str,
    bytes: &[u8],
    data_offset: usize,
    bytes_per_sample: usize,
    sample_count: usize,
) -> Result<Vec<i16>, BinaryError> {
    let mut samples = Vec::with_capacity(sample_count);
    for index in 0..sample_count {
        samples.push(pcm_sample(
            source,
            bytes,
            data_offset,
            bytes_per_sample,
            index,
        )?);
    }
    Ok(samples)
}

/// GetWavinfo returns zero or partial fields after its ordinary diagnostics.
pub fn read_wav_info<'a>(
    bytes: &'a [u8],
    length: usize,
    source: &str,
    print: &mut dyn FnMut(String),
) -> Result<WavInfo<'a>, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    if length > reader.length() {
        return reject(
            source,
            0,
            format!("WAV file length {length} exceeds its physical allocation"),
        );
    }
    let mut sample_rate = 0u32;
    let mut channels = 0i16;
    let mut source_bytes_per_sample = 0i16;
    let mut frame_count = 0usize;
    let mut data_offset = 0usize;
    let riff = find_chunk(&mut reader, 0, length, "RIFF")?;
    let info = WavInfo {
        sample_rate,
        channels: 0,
        source_bytes_per_sample: 0,
        frame_count,
        data: bytes,
        data_offset,
        source: source.to_string(),
    };
    let _ = info;
    let make_info = |sample_rate: u32,
                     channels: i16,
                     source_bytes_per_sample: i16,
                     frame_count: usize,
                     data_offset: usize| WavInfo {
        sample_rate,
        channels: channels as u16,
        source_bytes_per_sample: source_bytes_per_sample as usize,
        frame_count,
        data: bytes,
        data_offset,
        source: source.to_string(),
    };
    let Some(riff) = riff else {
        print("Missing RIFF/WAVE chunks\n".to_string());
        return Ok(make_info(
            sample_rate,
            channels,
            source_bytes_per_sample,
            frame_count,
            data_offset,
        ));
    };
    if !matches_four_cc(&reader, riff.offset, "WAVE") {
        print("Missing RIFF/WAVE chunks\n".to_string());
        return Ok(make_info(
            sample_rate,
            channels,
            source_bytes_per_sample,
            frame_count,
            data_offset,
        ));
    }
    let chunk_start = riff.offset + 4;
    let format = find_chunk(&mut reader, chunk_start, length, "fmt ")?;
    let Some(format) = format else {
        print("Missing fmt chunk\n".to_string());
        return Ok(make_info(
            sample_rate,
            channels,
            source_bytes_per_sample,
            frame_count,
            data_offset,
        ));
    };
    reader.seek(format.offset)?;
    let encoding = reader.i16()?;
    channels = reader.i16()?;
    sample_rate = reader.i32()? as u32;
    reader.skip(6)?;
    source_bytes_per_sample = (reader.i16()? as f64 / 8.0).trunc() as i16;
    if encoding != 1 {
        print("Microsoft PCM format only\n".to_string());
        return Ok(make_info(
            sample_rate,
            channels,
            source_bytes_per_sample,
            frame_count,
            data_offset,
        ));
    }
    let data = find_chunk(&mut reader, chunk_start, length, "data")?;
    let Some(data) = data else {
        print("Missing data chunk\n".to_string());
        return Ok(make_info(
            sample_rate,
            channels,
            source_bytes_per_sample,
            frame_count,
            data_offset,
        ));
    };
    if source_bytes_per_sample == 0 {
        return reject(
            source,
            data.offset - 4,
            "WAV sample count divides by zero source width",
        );
    }
    frame_count = (data.length as f64 / source_bytes_per_sample as f64).trunc() as usize;
    data_offset = data.offset;
    Ok(make_info(
        sample_rate,
        channels,
        source_bytes_per_sample,
        frame_count,
        data_offset,
    ))
}

struct WavFormat {
    sample_rate: u32,
    channels: u16,
    bytes_per_sample: usize,
    block_align: u16,
}

fn parse_format(
    reader: &mut BinaryReader<'_>,
    source: &str,
    chunk_offset: usize,
) -> Result<WavFormat, BinaryError> {
    if reader.length() < 16 {
        return reject(
            source,
            chunk_offset,
            format!(
                "fmt chunk is {} bytes, expected at least 16",
                reader.length()
            ),
        );
    }
    let encoding = reader.u16()?;
    if encoding != 1 {
        return reject(
            source,
            chunk_offset,
            format!("unsupported WAV encoding {encoding}; only PCM is supported"),
        );
    }
    let channels = reader.u16()?;
    if channels != 1 && channels != 2 {
        return reject(
            source,
            chunk_offset + 2,
            format!("unsupported WAV channel count {channels}"),
        );
    }
    let sample_rate = reader.u32()?;
    if sample_rate == 0 {
        return reject(source, chunk_offset + 4, "WAV sample rate must be positive");
    }
    let byte_rate = reader.u32()?;
    let block_align = reader.u16()?;
    let bits_per_sample = reader.u16()?;
    if bits_per_sample != 8 && bits_per_sample != 16 && bits_per_sample != 24 {
        return reject(
            source,
            chunk_offset + 14,
            format!("unsupported WAV sample width {bits_per_sample} bits"),
        );
    }
    let bytes_per_sample = if bits_per_sample == 8 {
        1
    } else if bits_per_sample == 16 {
        2
    } else {
        3
    };
    let expected_block_align = channels * bytes_per_sample as u16;
    if block_align != expected_block_align {
        return reject(
            source,
            chunk_offset + 12,
            format!("WAV block alignment {block_align} does not match {expected_block_align}"),
        );
    }
    let expected_byte_rate = sample_rate * block_align as u32;
    if byte_rate != expected_byte_rate {
        return reject(
            source,
            chunk_offset + 8,
            format!("WAV byte rate {byte_rate} does not match {expected_byte_rate}"),
        );
    }
    Ok(WavFormat {
        sample_rate,
        channels,
        bytes_per_sample,
        block_align,
    })
}

fn parse_cue_loop(
    reader: &mut BinaryReader<'_>,
    source: &str,
    chunk_offset: usize,
) -> Result<Option<usize>, BinaryError> {
    if reader.length() < 4 {
        return reject(source, chunk_offset, "truncated WAV cue chunk");
    }
    let cue_count = reader.u32()?;
    let required_length = 4 + cue_count as usize * 24;
    if required_length > reader.length() {
        return reject(source, chunk_offset, "truncated WAV cue-point records");
    }
    if cue_count == 0 {
        return Ok(None);
    }
    reader.skip(20)?;
    Ok(Some(reader.u32()? as usize))
}

fn parse_sampler_loop(
    reader: &mut BinaryReader<'_>,
    source: &str,
    chunk_offset: usize,
    source_sentinel: bool,
) -> Result<Option<usize>, BinaryError> {
    if reader.length() < 36 {
        return reject(source, chunk_offset, "truncated WAV sampler chunk");
    }
    reader.seek(28)?;
    let loop_count = reader.u32()?;
    let required_length = 36 + loop_count as usize * 24;
    if required_length > reader.length() {
        return reject(source, chunk_offset, "truncated WAV sampler-loop records");
    }
    if loop_count == 0 {
        return Ok(None);
    }
    reader.seek(40)?;
    let loop_type = reader.u32()?;
    let start = reader.u32()?;
    let end = reader.u32()?;
    if source_sentinel && loop_type == 255 && start == 0xffff_ffff && end == 0xffff_ffff {
        return Ok(None);
    }
    Ok(Some(start as usize))
}

fn decode_pcm(
    bytes: &[u8],
    source: &str,
    source_signed_chunks: bool,
    read_loops: bool,
) -> Result<DecodedWav, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    if reader.length() < 12 {
        return reject(source, 0, "truncated RIFF/WAVE header");
    }
    expect_four_cc(&mut reader, "RIFF")?;
    let riff_size = reader.u32()?;
    if riff_size < 4 {
        return reject(source, 4, format!("invalid RIFF size {riff_size}"));
    }
    // Source loaders search the loaded file bytes, not the declared RIFF
    // extent; retail rips understate or overstate it. Only the strict
    // inspection decoder holds chunks to the declared bounds.
    let riff_end = if source_signed_chunks {
        reader.length()
    } else {
        8 + riff_size as usize
    };
    if !source_signed_chunks && riff_end > reader.length() {
        return reject(
            source,
            4,
            format!(
                "RIFF size {riff_size} exceeds {}-byte input",
                reader.length()
            ),
        );
    }
    expect_four_cc(&mut reader, "WAVE")?;
    let mut format: Option<WavFormat> = None;
    let mut data: Option<ChunkRange> = None;
    let mut cue_loop_start: Option<usize> = None;
    let mut sampler_loop_start: Option<usize> = None;
    while reader.offset() < riff_end {
        let chunk_header_offset = reader.offset();
        if riff_end - chunk_header_offset < 8 {
            return reject(source, chunk_header_offset, "truncated WAV chunk header");
        }
        let chunk_id = four_cc(&mut reader)?;
        let chunk_length = reader.u32()?;
        // Quake FindNextChunk treats a negative signed length as the end of its search.
        if source_signed_chunks && chunk_length > 0x7fffffff {
            break;
        }
        let chunk_offset = reader.offset();
        if chunk_offset > riff_end - chunk_length as usize {
            // Retail Quake tools wrote incomplete trailing INFO lists. The source
            // searches fmt/cue/data independently and never consumes this metadata.
            if source_signed_chunks
                && format.is_some()
                && data.is_some()
                && chunk_id == "LIST"
                && riff_end - chunk_offset >= 4
                && matches_four_cc(&reader, chunk_offset, "INFO")
            {
                break;
            }
            return reject(
                source,
                chunk_header_offset + 4,
                format!("WAV chunk {chunk_id:?} exceeds RIFF bounds"),
            );
        }
        let chunk_end = chunk_offset + chunk_length as usize;
        // Several retail Quake III WAVs omit the otherwise required pad after an
        // odd final data chunk. GetWavinfo accepts them because it never advances
        // beyond that chunk. Padding remains mandatory when another chunk follows.
        let next_chunk_offset = if chunk_end < riff_end {
            chunk_end + (chunk_length as usize & 1)
        } else {
            chunk_end
        };
        if chunk_id == "fmt " && format.is_none() {
            format = Some(parse_format(
                &mut reader.section(chunk_offset, chunk_length as usize)?,
                source,
                chunk_offset,
            )?);
        } else if chunk_id == "data" && data.is_none() {
            data = Some(ChunkRange {
                offset: chunk_offset,
                length: chunk_length as usize,
            });
        } else if read_loops && chunk_id == "cue " && cue_loop_start.is_none() {
            cue_loop_start = parse_cue_loop(
                &mut reader.section(chunk_offset, chunk_length as usize)?,
                source,
                chunk_offset,
            )?;
        } else if read_loops && chunk_id == "smpl" && sampler_loop_start.is_none() {
            sampler_loop_start = parse_sampler_loop(
                &mut reader.section(chunk_offset, chunk_length as usize)?,
                source,
                chunk_offset,
                source_signed_chunks,
            )?;
        }
        reader.seek(next_chunk_offset)?;
    }
    let Some(format) = format else {
        return reject(source, 12, "missing WAV fmt chunk");
    };
    let Some(data) = data else {
        return reject(source, 12, "missing WAV data chunk");
    };
    if data.length % format.block_align as usize != 0 {
        return reject(
            source,
            data.offset,
            format!(
                "WAV data length {} is not a multiple of block alignment {}",
                data.length, format.block_align
            ),
        );
    }
    let frame_count = data.length / format.block_align as usize;
    let sample_count = frame_count * format.channels as usize;
    let loop_start = cue_loop_start.or(sampler_loop_start);
    let samples = if format.bytes_per_sample == 3 {
        let mut samples = Vec::with_capacity(sample_count);
        for index in 0..sample_count {
            let mut reader = BinaryReader::with_source(bytes, source);
            reader.seek(data.offset + index * 3 + 1)?;
            samples.push(reader.i16()?);
        }
        samples
    } else {
        pcm_samples(
            source,
            bytes,
            data.offset,
            format.bytes_per_sample,
            sample_count,
        )?
    };
    if let Some(loop_start) = loop_start {
        if loop_start >= frame_count {
            return reject(
                source,
                data.offset,
                format!("WAV loop start {loop_start} is outside {frame_count} frames"),
            );
        }
    }
    Ok(DecodedWav {
        pcm: PcmSound {
            sample_rate: format.sample_rate,
            channels: format.channels,
            samples,
            frame_count,
            loop_start,
        },
        source_bytes_per_sample: format.bytes_per_sample,
    })
}

/// `decodeWav` in `audio/wav.ts`.
pub fn decode_wav(bytes: &[u8]) -> Result<DecodedWav, BinaryError> {
    decode_pcm(bytes, "<buffer>", false, true)
}

/// `decodeWav` with an explicit source name (error diagnostics).
pub fn decode_wav_source(bytes: &[u8], source: &str) -> Result<DecodedWav, BinaryError> {
    decode_pcm(bytes, source, false, true)
}

/// `decodeQ3Wav` in `audio/wav.ts`: Q3 GetWavinfo reads fmt/data only.
pub fn decode_q3_wav(bytes: &[u8], source: &str) -> Result<DecodedWav, BinaryError> {
    decode_pcm(bytes, source, true, false)
}

/// `decodeQuakeWav` in `audio/wav.ts`: Quake/Q2 Sound Forge LIST mark
/// stores the audible loop end, before the data tail.
pub fn decode_quake_wav(bytes: &[u8], source: &str) -> Result<DecodedWav, BinaryError> {
    let pcm = decode_pcm(bytes, source, true, true)?;
    let Some(loop_start) = pcm.pcm.loop_start else {
        return Ok(pcm);
    };
    let mut reader = BinaryReader::with_source(bytes, source);
    let mut cue_seen = false;
    let mut loop_end: Option<usize> = None;
    reader.seek(4)?;
    let riff_end = (8 + reader.u32()? as usize).min(bytes.len());
    reader.seek(12)?;
    while reader.offset() + 8 <= riff_end {
        let name = four_cc(&mut reader)?;
        let length = reader.u32()? as usize;
        let start = reader.offset();
        if length > 0x7fffffff {
            break;
        }
        if start > riff_end - length
            && name == "LIST"
            && riff_end - start >= 4
            && matches_four_cc(&reader, start, "INFO")
        {
            break;
        }
        if name == "cue " {
            cue_seen = true;
        }
        if cue_seen && name == "LIST" && length >= 24 {
            let list = reader.section(start, length)?;
            let mut list = list;
            list.seek(20)?;
            if four_cc(&mut list)? == "mark" {
                list.seek(16)?;
                loop_end = Some(loop_start + list.u32()? as usize);
                break;
            }
        }
        reader.seek((start + length + (length & 1)).min(riff_end))?;
    }
    let Some(loop_end) = loop_end else {
        return Ok(pcm);
    };
    if loop_end <= loop_start || loop_end > pcm.pcm.frame_count {
        return reject(
            source,
            reader.offset(),
            "Sound Forge loop end outside WAV frames",
        );
    }
    Ok(DecodedWav {
        pcm: PcmSound {
            frame_count: loop_end,
            samples: pcm.pcm.samples[..loop_end * pcm.pcm.channels as usize].to_vec(),
            ..pcm.pcm
        },
        source_bytes_per_sample: pcm.source_bytes_per_sample,
    })
}

// Legacy subset API retained for existing callers.
