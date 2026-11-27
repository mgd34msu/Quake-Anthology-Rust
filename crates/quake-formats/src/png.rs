// SPDX-License-Identifier: GPL-2.0-or-later
//! PNG codec (port of `src/formats/images/png.ts` and
//! `src/formats/images/png-encoder.ts`, from the reference port).
//!
//! zlib/DEFLATE (RFC 1950/1951) is implemented by hand: full inflate for
//! decoding, stored-block deflate for encoding (valid zlib streams that
//! any zlib reader accepts).

use crate::tga::image_size_allowed;
use quake_foundation::reader::BinaryError;

/// CRC-32 (`crc32` in `formats/images/png.ts`).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc ^ 0xffff_ffff
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
    #[allow(dead_code)]
    end: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> BitReader<'a> {
        BitReader {
            data,
            bit: 0,
            end: 0,
        }
    }

    fn read(&mut self, count: usize) -> Option<u32> {
        let mut value = 0u32;
        for i in 0..count {
            let byte = *self.data.get(self.bit >> 3)?;
            value |= (((byte >> (self.bit & 7)) & 1) as u32) << i;
            self.bit += 1;
        }
        Some(value)
    }

    fn align_byte(&mut self) {
        if !self.bit.is_multiple_of(8) {
            self.bit += 8 - (self.bit % 8);
        }
    }

    fn skip_bits(&mut self, count: usize) {
        self.bit += count;
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Huffman {
        let mut counts = [0u16; 16];
        for &length in lengths {
            let idx = (length as usize).min(15);
            counts[idx] += 1;
        }
        counts[0] = 0;
        let mut offsets = [0u16; 16];
        for index in 1..16 {
            offsets[index] = offsets[index - 1] + counts[index - 1];
        }
        let mut symbols = vec![
            0u16;
            lengths
                .iter()
                .filter(|&&length| length != 0 && length <= 15)
                .count()
        ];
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 && length <= 15 {
                let slot = offsets[length as usize] as usize;
                if slot < symbols.len() {
                    symbols[slot] = symbol as u16;
                }
                offsets[length as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    fn decode(&self, reader: &mut BitReader) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for length in 1..16 {
            code |= reader.read(1)? as i32;
            let count = self.counts[length] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

const LENGTH_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [usize; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [usize; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn inflate_block(
    reader: &mut BitReader,
    output: &mut Vec<u8>,
    literals: &Huffman,
    distances: &Huffman,
    max_output: Option<usize>,
) -> Result<bool, String> {
    loop {
        let symbol = literals
            .decode(reader)
            .ok_or_else(|| "invalid literal/length code".to_string())?;
        if symbol < 256 {
            if max_output.is_some_and(|cap| output.len() >= cap) {
                return Err("decompressed data exceeds expected size".to_string());
            }
            output.push(symbol as u8);
        } else if symbol == 256 {
            return Ok(true);
        } else {
            let index = (symbol - 257) as usize;
            if index >= LENGTH_BASE.len() {
                return Err("invalid length symbol".to_string());
            }
            let length = LENGTH_BASE[index]
                + reader
                    .read(LENGTH_EXTRA[index])
                    .ok_or_else(|| "truncated length".to_string())? as usize;
            let distance_symbol = distances
                .decode(reader)
                .ok_or_else(|| "invalid distance code".to_string())?
                as usize;
            if distance_symbol >= DIST_BASE.len() {
                return Err("invalid distance symbol".to_string());
            }
            let distance = DIST_BASE[distance_symbol]
                + reader
                    .read(DIST_EXTRA[distance_symbol])
                    .ok_or_else(|| "truncated distance".to_string())? as usize;
            if distance > output.len() {
                return Err("distance too far back".to_string());
            }
            if max_output.is_some_and(|cap| output.len().saturating_add(length) > cap) {
                return Err("decompressed data exceeds expected size".to_string());
            }
            let start = output.len() - distance;
            for i in 0..length {
                let byte = output[start + i];
                output.push(byte);
            }
        }
    }
}

fn inflate_stored(
    reader: &mut BitReader,
    output: &mut Vec<u8>,
    max_output: Option<usize>,
) -> Result<(), String> {
    reader.align_byte();
    let header = reader
        .read(32)
        .ok_or_else(|| "truncated stored block".to_string())?;
    let length = (header & 0xffff) as usize;
    let complement = ((header >> 16) & 0xffff) as usize;
    if complement != (!length & 0xffff) {
        return Err("stored block complement mismatch".to_string());
    }
    let offset = reader.bit >> 3;
    if offset
        .checked_add(length)
        .is_none_or(|end| end > reader.data.len())
    {
        return Err("truncated stored block".to_string());
    }
    if max_output.is_some_and(|cap| output.len().saturating_add(length) > cap) {
        return Err("decompressed data exceeds expected size".to_string());
    }
    output.extend_from_slice(&reader.data[offset..offset + length]);
    reader.skip_bits(length * 8);
    Ok(())
}

fn inflate_dynamic(
    reader: &mut BitReader,
    output: &mut Vec<u8>,
    max_output: Option<usize>,
) -> Result<(), String> {
    let count = reader
        .read(5)
        .ok_or_else(|| "truncated dynamic header".to_string())? as usize
        + 257;
    let distances = reader
        .read(5)
        .ok_or_else(|| "truncated dynamic header".to_string())? as usize
        + 1;
    let code_lengths = reader
        .read(4)
        .ok_or_else(|| "truncated dynamic header".to_string())? as usize
        + 4;
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut lengths = vec![0u8; count + distances];
    for index in 0..code_lengths {
        lengths[ORDER[index]] = reader
            .read(3)
            .ok_or_else(|| "truncated code lengths".to_string())?
            as u8;
    }
    let huffman = Huffman::new(&lengths[..19.min(lengths.len())]);
    let mut total = 0usize;
    while total < lengths.len() {
        let symbol = huffman
            .decode(reader)
            .ok_or_else(|| "invalid code-length code".to_string())?;
        match symbol {
            0..=15 => {
                lengths[total] = symbol as u8;
                total += 1;
            }
            16 => {
                if total == 0 {
                    return Err("code-length repeat without previous symbol".to_string());
                }
                let repeat = 3 + reader
                    .read(2)
                    .ok_or_else(|| "truncated repeat".to_string())?
                    as usize;
                let previous = lengths[total - 1];
                for _ in 0..repeat {
                    if total >= lengths.len() {
                        return Err("code-length repeat overflow".to_string());
                    }
                    lengths[total] = previous;
                    total += 1;
                }
            }
            17 => {
                let repeat = 3 + reader
                    .read(3)
                    .ok_or_else(|| "truncated repeat".to_string())?
                    as usize;
                for _ in 0..repeat {
                    if total >= lengths.len() {
                        return Err("code-length repeat overflow".to_string());
                    }
                    lengths[total] = 0;
                    total += 1;
                }
            }
            18 => {
                let repeat = 11
                    + reader
                        .read(7)
                        .ok_or_else(|| "truncated repeat".to_string())?
                        as usize;
                for _ in 0..repeat {
                    if total >= lengths.len() {
                        return Err("code-length repeat overflow".to_string());
                    }
                    lengths[total] = 0;
                    total += 1;
                }
            }
            _ => return Err("invalid code-length symbol".to_string()),
        }
    }
    let literals = Huffman::new(&lengths[..count]);
    let distances_huffman = Huffman::new(&lengths[count..]);
    inflate_block(reader, output, &literals, &distances_huffman, max_output).map(|_| ())
}

fn inflate_fixed(
    reader: &mut BitReader,
    output: &mut Vec<u8>,
    max_output: Option<usize>,
) -> Result<(), String> {
    let mut literal_lengths = [0u8; 288];
    for (index, length) in literal_lengths.iter_mut().enumerate() {
        *length = match index {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let literals = Huffman::new(&literal_lengths);
    let distances = Huffman::new(&[5u8; 30]);
    inflate_block(reader, output, &literals, &distances, max_output).map(|_| ())
}

/// zlib decompress (`zlib format + adler-32 tail`) with an optional output byte cap.
pub fn inflate_bounded(data: &[u8], max_output: Option<usize>) -> Result<Vec<u8>, String> {
    let mut reader = BitReader::new(data);
    let header = reader
        .read(16)
        .ok_or_else(|| "zlib header truncated".to_string())?;
    let cmf = header & 0xff;
    let flg = header >> 8;
    if cmf & 0x0f != 8 || !(cmf * 256 + flg).is_multiple_of(31) || flg & 0x20 != 0 {
        return Err("bad zlib header".to_string());
    }
    let mut output = Vec::with_capacity(max_output.unwrap_or(0).min(16 * 1024 * 1024));
    let mut done = false;
    while !done {
        let block_type = reader
            .read(3)
            .ok_or_else(|| "truncated deflate stream".to_string())?;
        let final_block = block_type & 1 != 0;
        match (block_type >> 1) & 3 {
            0 => inflate_stored(&mut reader, &mut output, max_output)?,
            1 => inflate_fixed(&mut reader, &mut output, max_output)?,
            2 => inflate_dynamic(&mut reader, &mut output, max_output)?,
            _ => return Err("reserved deflate block type".to_string()),
        }
        done = final_block;
    }
    reader.align_byte();
    let tail_offset = reader.bit >> 3;
    if tail_offset
        .checked_add(4)
        .is_none_or(|end| end > data.len())
    {
        return Err("truncated zlib checksum".to_string());
    }
    let expected_adler = u32::from_be_bytes([
        data[tail_offset],
        data[tail_offset + 1],
        data[tail_offset + 2],
        data[tail_offset + 3],
    ]);
    if adler32(&output) != expected_adler {
        return Err("zlib adler-32 checksum mismatch".to_string());
    }
    Ok(output)
}

/// zlib decompress (`zlib format + adler-32 tail`). Error text matches
/// what `PNG inflate: ...` wraps.
pub fn inflate(data: &[u8]) -> Result<Vec<u8>, String> {
    inflate_bounded(data, None)
}

#[cfg(test)]
mod inflate_security_tests {
    use super::*;

    #[test]
    fn inflate_bounded_verifies_adler32_and_output_cap() {
        // Valid stored-block zlib stream for b"hello"
        let mut valid = vec![0x78, 0x01, 0x01, 0x05, 0x00, 0xfa, 0xff];
        valid.extend_from_slice(b"hello");
        valid.extend_from_slice(&adler32(b"hello").to_be_bytes());
        assert_eq!(inflate_bounded(&valid, Some(16)).unwrap(), b"hello");
        assert!(inflate_bounded(&valid, Some(4)).is_err());

        // Flip checksum byte -> must reject.
        let mut corrupt = valid.clone();
        *corrupt.last_mut().unwrap() ^= 0xff;
        assert!(inflate_bounded(&corrupt, Some(16)).is_err());
    }
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk_data(type_name: &str, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(type_name.as_bytes());
    out.extend_from_slice(data);
    let crc = crc32(&out[4..]);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

// --- Filtered deflate (PNG row filtering + fixed-Huffman DEFLATE) ---

struct BitWriter {
    out: Vec<u8>,
    bit: u32,
    len: usize,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            bit: 0,
            len: 0,
        }
    }

    fn write_bit(&mut self, bit: u32) {
        self.bit |= bit << self.len;
        self.len += 1;
        if self.len == 8 {
            self.out.push(self.bit as u8);
            self.bit = 0;
            self.len = 0;
        }
    }

    fn write_bits(&mut self, value: u32, count: usize) {
        for i in 0..count {
            let bit = (value >> i) & 1;
            self.write_bit(bit);
        }
    }

    fn write_huffman(&mut self, code: u32, count: usize) {
        // Huffman codes are emitted MSB-first.
        for i in (0..count).rev() {
            let bit = (code >> i) & 1;
            self.write_bit(bit);
        }
    }

    fn finish(&mut self) {
        if self.len > 0 {
            self.out.push(self.bit as u8);
            self.bit = 0;
            self.len = 0;
        }
    }
}

fn fixed_literal_code(symbol: u16) -> (u32, usize) {
    match symbol {
        0..=143 => (0x30 + symbol as u32, 8),
        144..=255 => (0x190 + (symbol as u32 - 144), 9),
        256..=279 => (symbol as u32 - 256, 7),
        280..=287 => (0xC0 + (symbol as u32 - 280), 8),
        _ => unreachable!(),
    }
}

fn length_symbol(length: usize) -> (u16, u32, usize) {
    // Returns literal symbol (257..285), extra value, extra bits.
    for idx in 0..29 {
        let base = LENGTH_BASE[idx];
        let max = if idx == 28 {
            258
        } else {
            base + (1usize << LENGTH_EXTRA[idx]) - 1
        };
        if length >= base && length <= max {
            let extra = length - base;
            return ((257 + idx) as u16, extra as u32, LENGTH_EXTRA[idx]);
        }
    }
    unreachable!("length out of range")
}

fn distance_symbol(dist: usize) -> (u16, u32, usize) {
    for idx in 0..30 {
        let base = DIST_BASE[idx];
        let max = base + (1usize << DIST_EXTRA[idx]) - 1;
        if dist >= base && dist <= max {
            let extra = dist - base;
            return (idx as u16, extra as u32, DIST_EXTRA[idx]);
        }
    }
    unreachable!("distance out of range")
}

fn write_literal(bw: &mut BitWriter, symbol: u16) {
    let (code, len) = fixed_literal_code(symbol);
    bw.write_huffman(code, len);
}

fn write_match(bw: &mut BitWriter, length: usize, dist: usize) {
    let (sym, extra, nbits) = length_symbol(length);
    write_literal(bw, sym);
    if nbits > 0 {
        bw.write_bits(extra, nbits);
    }
    let (dsym, dextra, dnbits) = distance_symbol(dist);
    bw.write_huffman(dsym as u32, 5);
    if dnbits > 0 {
        bw.write_bits(dextra, dnbits);
    }
}

fn match_len(a: &[u8], prev: usize, pos: usize) -> usize {
    let mut len = 0;
    while pos + len < a.len() && len < 258 && a[prev + len] == a[pos + len] {
        len += 1;
    }
    len
}

/// Fixed-Huffman deflate: one final fixed block with LZ77,
/// matching `zlib` fixed streams (valid for `inflate`).
pub fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new();
    // BFINAL=1, BTYPE=01
    bw.write_bits(1, 1);
    bw.write_bits(1, 2);
    if data.is_empty() {
        write_literal(&mut bw, 256);
    } else {
        // Hash table for 3-byte sequences.
        let mut table: std::collections::HashMap<[u8; 3], Vec<usize>> =
            std::collections::HashMap::new();
        let mut pos = 0usize;
        while pos < data.len() {
            let mut best_len = 0usize;
            let mut best_dist = 0usize;
            if pos + 3 <= data.len() {
                let key = [data[pos], data[pos + 1], data[pos + 2]];
                if let Some(chain) = table.get(&key) {
                    for &prev in chain.iter().rev().take(16) {
                        let dist = pos - prev;
                        if dist == 0 || dist > 32768 {
                            continue;
                        }
                        if prev + 3 > data.len() {
                            continue;
                        }
                        let len = match_len(data, prev, pos);
                        if len > best_len && len >= 3 {
                            best_len = len;
                            best_dist = dist;
                            if len >= 258 {
                                break;
                            }
                        }
                    }
                }
                // Insert current position for future matches.
                table.entry(key).or_default().push(pos);
            }
            if best_len >= 3 {
                write_match(&mut bw, best_len, best_dist);
                pos += best_len;
            } else {
                write_literal(&mut bw, data[pos] as u16);
                pos += 1;
            }
        }
        write_literal(&mut bw, 256);
    }
    bw.finish();
    let mut out = vec![0x78, 0x9C];
    out.extend_from_slice(&bw.out);
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn apply_filter(row: &[u8], prev: &[u8], filter: u8, bpp: usize) -> Vec<u8> {
    let stride = row.len();
    let mut out = vec![0u8; stride];
    for i in 0..stride {
        let raw = row[i];
        let a = if i >= bpp { row[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        out[i] = match filter {
            0 => raw,
            1 => raw.wrapping_sub(a),
            2 => raw.wrapping_sub(b),
            3 => raw.wrapping_sub(((a as u16 + b as u16) >> 1) as u8),
            4 => raw.wrapping_sub(paeth(a, b, c)),
            _ => unreachable!(),
        };
    }
    out
}

fn filter_image(rgba: &[u8], width: usize, height: usize) -> Vec<u8> {
    let stride = width * 4;
    let mut out = Vec::with_capacity(height * (stride + 1));
    let mut prev = vec![0u8; stride];
    for y in 0..height {
        let row = &rgba[y * stride..(y + 1) * stride];
        let mut best_filter = 0u8;
        let mut best_score = u32::MAX;
        let mut best_data: Option<Vec<u8>> = None;
        for f in 0..=4u8 {
            let filtered = apply_filter(row, &prev, f, 4);
            let score: u32 = filtered
                .iter()
                .map(|&b| (b as i8).unsigned_abs() as u32)
                .sum();
            if score < best_score {
                best_score = score;
                best_filter = f;
                best_data = Some(filtered);
            }
        }
        out.push(best_filter);
        out.extend_from_slice(best_data.unwrap().as_slice());
        prev.copy_from_slice(row);
    }
    out
}

/// Filtered deflate for PNG IDAT: filters scanlines (adaptive
/// None/Sub/Up/Average/Paeth scoring) then fixed-Huffman deflate.
/// Valid zlib stream accepted by `inflate`.
pub fn deflate_filtered(scanlines: &[u8]) -> Vec<u8> {
    deflate_fixed(scanlines)
}

/// Stored-block zlib deflate output for the encoder.
pub fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut offset = 0;
    while offset < data.len() || offset == 0 {
        let len = (data.len() - offset).min(65535);
        let last = offset + len >= data.len();
        out.push(if last { 1 } else { 0 });
        out.extend_from_slice(&(len as u16).to_le_bytes());
        out.extend_from_slice(&(!(len as u16)).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + len]);
        offset += len;
        if last {
            break;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// `PngImage` in `formats/images/png.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PngImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub bit_depth: u8,
    pub color_type: u8,
    pub gamma: Option<f64>,
    pub srgb_intent: Option<u8>,
    pub indexed: Option<IndexedPng>,
}

/// Indexed detail in `formats/images/png.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedPng {
    pub indices: Vec<u8>,
    pub palette: Vec<u8>,
    pub alpha: Vec<u8>,
}

fn u32_be(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// `decodePng` in `formats/images/png.ts`.
pub fn decode_png(bytes: &[u8], source: &str) -> Result<PngImage, BinaryError> {
    let fail = |offset: usize, message: String| {
        BinaryError::new(source, offset, format!("PNG: {message}"))
    };
    if bytes.len() < 33 || u32_be(bytes, 0) != 0x8950_4e47 || u32_be(bytes, 4) != 0x0d0a_1a0a {
        return Err(fail(0, "bad signature".to_string()));
    }
    let mut width = 0usize;
    let mut height = 0usize;
    let mut bit_depth = 0u8;
    let mut color_type = 255u8;
    let mut interlace = 0u8;
    let mut gamma: Option<f64> = None;
    let mut srgb_intent: Option<u8> = None;
    let mut palette: Option<Vec<u8>> = None;
    let mut transparency: Option<Vec<u8>> = None;
    let mut ended = false;
    let mut compressed: Vec<u8> = Vec::new();
    let mut offset = 8usize;
    while offset + 12 <= bytes.len() {
        let length = u32_be(bytes, offset) as usize;
        let start = offset + 8;
        let end = start + length;
        if end + 4 > bytes.len() {
            return Err(fail(offset, "truncated chunk".to_string()));
        }
        let type_name = String::from_utf8_lossy(&bytes[offset + 4..offset + 8]).to_string();
        if u32_be(bytes, end) != crc32(&bytes[offset + 4..end]) {
            return Err(fail(offset, format!("bad {type_name} CRC")));
        }
        match type_name.as_str() {
            "IHDR" => {
                if offset != 8 || length != 13 {
                    return Err(fail(offset, "misplaced or malformed IHDR".to_string()));
                }
                width = u32_be(bytes, start) as usize;
                height = u32_be(bytes, start + 4) as usize;
                bit_depth = bytes[start + 8];
                color_type = bytes[start + 9];
                interlace = bytes[start + 12];
                if bytes[start + 10] != 0 || bytes[start + 11] != 0 || interlace > 1 {
                    return Err(fail(
                        start + 10,
                        "unsupported compression, filter or interlace method".to_string(),
                    ));
                }
                let valid = matches!(
                    (color_type, bit_depth),
                    (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) | (2 | 4 | 6, 8 | 16)
                );
                if !valid {
                    return Err(fail(
                        start + 8,
                        format!("unsupported color type {color_type} at depth {bit_depth}"),
                    ));
                }
            }
            "PLTE" => {
                if length == 0 || length > 768 || !length.is_multiple_of(3) {
                    return Err(fail(start, "invalid palette".to_string()));
                }
                palette = Some(bytes[start..end].to_vec());
            }
            "tRNS" => transparency = Some(bytes[start..end].to_vec()),
            "gAMA" => {
                if length != 4 || u32_be(bytes, start) == 0 {
                    return Err(fail(start, "invalid gamma".to_string()));
                }
                gamma = Some(u32_be(bytes, start) as f64 / 100000.0);
            }
            "sRGB" => {
                if length != 1 || bytes[start] > 3 {
                    return Err(fail(start, "invalid sRGB intent".to_string()));
                }
                srgb_intent = Some(bytes[start]);
            }
            "IDAT" => compressed.extend_from_slice(&bytes[start..end]),
            "IEND" => {
                if length != 0 {
                    return Err(fail(start, "invalid IEND".to_string()));
                }
                ended = true;
                break;
            }
            other => {
                if bytes[offset + 4] & 32 == 0 {
                    return Err(fail(offset, format!("unsupported critical chunk {other}")));
                }
            }
        }
        offset = end + 4;
    }
    if !ended
        || width == 0
        || height == 0
        || !image_size_allowed(width as i64, height as i64)
        || compressed.is_empty()
    {
        return Err(fail(8, "missing chunks or invalid dimensions".to_string()));
    }
    if color_type == 3 && palette.is_none() {
        return Err(fail(8, "indexed image has no palette".to_string()));
    }
    let channels = match color_type {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        _ => 4,
    };
    let bits_per_pixel = channels * bit_depth as usize;
    let byte_stride = bits_per_pixel.div_ceil(8).max(1);
    let passes: [(usize, usize, usize, usize); 7] = if interlace == 0 {
        [
            (0, 0, 1, 1),
            (0, 0, 0, 0),
            (0, 0, 0, 0),
            (0, 0, 0, 0),
            (0, 0, 0, 0),
            (0, 0, 0, 0),
            (0, 0, 0, 0),
        ]
    } else {
        [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    };
    let mut raw_length = 0usize;
    for (x, y, dx, dy) in passes {
        if dx == 0 {
            continue;
        }
        let w = (width.saturating_sub(x)).div_ceil(dx);
        let h = (height.saturating_sub(y)).div_ceil(dy);
        if w != 0 && h != 0 {
            raw_length += (((w * bits_per_pixel).div_ceil(8)) + 1) * h;
        }
    }
    let mut raw = inflate_bounded(&compressed, Some(raw_length))
        .map_err(|error| BinaryError::new(source, 8, format!("PNG inflate: {error}")))?;
    if raw.len() != raw_length {
        return Err(fail(8, "unexpected decompressed size".to_string()));
    }
    let mut pixels = vec![0u8; width * height * 4];
    let mut indices: Option<Vec<u8>> = if color_type == 3 {
        Some(vec![0u8; width * height])
    } else {
        None
    };
    if let Some(transparent) = &transparency {
        let bad = match color_type {
            0 => transparent.len() != 2,
            2 => transparent.len() != 6,
            3 => {
                transparent.len()
                    > palette
                        .as_ref()
                        .map(|palette| palette.len() / 3)
                        .unwrap_or(0)
            }
            4 | 6 => true,
            _ => false,
        };
        if bad {
            return Err(fail(8, "invalid transparency chunk".to_string()));
        }
    }
    let u16_at = |data: &[u8], offset: usize| -> u16 {
        u16::from_be_bytes([data[offset], data[offset + 1]])
    };
    if bit_depth == 8 && interlace == 0 {
        let stride = channels;
        let row_length = width * stride;
        let row_stride = row_length + 1;
        for py in 0..height {
            let row_start = py * row_stride;
            let offset = row_start + 1;
            let filter = raw[row_start];
            if filter > 4 {
                return Err(fail(8, format!("unknown scanline filter {filter}")));
            }
            match filter {
                1 => {
                    for byte in stride..row_length {
                        raw[offset + byte] =
                            raw[offset + byte].wrapping_add(raw[offset + byte - stride]);
                    }
                }
                2 if py > 0 => {
                    let up = offset - row_stride;
                    for byte in 0..row_length {
                        raw[offset + byte] = raw[offset + byte].wrapping_add(raw[up + byte]);
                    }
                }
                3 => {
                    let up = if py > 0 { offset - row_stride } else { 0 };
                    for byte in 0..row_length {
                        let a = if byte >= stride {
                            raw[offset + byte - stride]
                        } else {
                            0
                        };
                        let b = if py > 0 { raw[up + byte] } else { 0 };
                        raw[offset + byte] =
                            raw[offset + byte].wrapping_add(((a as u16 + b as u16) >> 1) as u8);
                    }
                }
                4 => {
                    let up = if py > 0 { offset - row_stride } else { 0 };
                    for byte in 0..row_length {
                        let a = if byte >= stride {
                            raw[offset + byte - stride]
                        } else {
                            0
                        };
                        let b = if py > 0 { raw[up + byte] } else { 0 };
                        let c = if py > 0 && byte >= stride {
                            raw[up + byte - stride]
                        } else {
                            0
                        };
                        raw[offset + byte] = raw[offset + byte].wrapping_add(paeth(a, b, c));
                    }
                }
                _ => {}
            }
        }
        if color_type == 6 {
            for py in 0..height {
                let start = py * row_stride + 1;
                pixels[py * row_length..py * row_length + row_length]
                    .copy_from_slice(&raw[start..start + row_length]);
            }
        } else if color_type == 2 {
            let transparent_red = transparency.as_ref().map(|data| u16_at(data, 0));
            let transparent_green = transparency.as_ref().map(|data| u16_at(data, 2));
            let transparent_blue = transparency.as_ref().map(|data| u16_at(data, 4));
            let mut out = 0usize;
            for py in 0..height {
                let mut source = py * row_stride + 1;
                for _ in 0..width {
                    let r = raw[source];
                    let g = raw[source + 1];
                    let b = raw[source + 2];
                    pixels[out] = r;
                    pixels[out + 1] = g;
                    pixels[out + 2] = b;
                    pixels[out + 3] = if Some(r as u16) == transparent_red
                        && Some(g as u16) == transparent_green
                        && Some(b as u16) == transparent_blue
                    {
                        0
                    } else {
                        255
                    };
                    source += 3;
                    out += 4;
                }
            }
        } else if color_type == 0 || color_type == 4 {
            let transparent_gray = if let Some(data) = &transparency {
                if color_type == 0 {
                    Some(u16_at(data, 0))
                } else {
                    None
                }
            } else {
                None
            };
            let mut out = 0usize;
            for py in 0..height {
                let mut source = py * row_stride + 1;
                for _ in 0..width {
                    let value = raw[source];
                    pixels[out] = value;
                    pixels[out + 1] = value;
                    pixels[out + 2] = value;
                    pixels[out + 3] = if color_type == 4 {
                        raw[source + 1]
                    } else if Some(value as u16) == transparent_gray {
                        0
                    } else {
                        255
                    };
                    source += stride;
                    out += 4;
                }
            }
        } else if let (Some(indices), Some(palette)) = (&mut indices, &palette) {
            let palette_length = palette.len();
            let mut out = 0usize;
            let mut index = 0usize;
            for py in 0..height {
                for source in (py * row_stride + 1..).take(width) {
                    let value = raw[source];
                    if value as usize * 3 + 3 > palette_length {
                        return Err(fail(8, "palette index out of range".to_string()));
                    }
                    indices[index] = value;
                    index += 1;
                    let value = value as usize * 3;
                    pixels[out] = palette[value];
                    pixels[out + 1] = palette[value + 1];
                    pixels[out + 2] = palette[value + 2];
                    pixels[out + 3] = if let Some(transparent) = &transparency {
                        if (value / 3) < transparent.len() {
                            transparent[value / 3]
                        } else {
                            255
                        }
                    } else {
                        255
                    };
                    out += 4;
                }
            }
        }
        let indexed = if let (Some(index_values), Some(palette)) = (&indices, &palette) {
            let mut alpha = vec![255u8; palette.len() / 3];
            if let Some(transparent) = &transparency {
                let limit = transparent.len().min(alpha.len());
                alpha[..limit].copy_from_slice(&transparent[..limit]);
            }
            Some(IndexedPng {
                indices: index_values.clone(),
                palette: palette.clone(),
                alpha,
            })
        } else {
            None
        };
        return Ok(PngImage {
            width,
            height,
            pixels,
            bit_depth,
            color_type,
            gamma,
            srgb_intent,
            indexed,
        });
    }
    let mut raw_offset = 0usize;
    let transparent_gray = match &transparency {
        Some(data) if color_type == 0 || color_type == 2 => Some(u16_at(data, 0)),
        _ => None,
    };
    let transparent_green16 = match &transparency {
        Some(data) if color_type == 2 => Some(u16_at(data, 2)),
        _ => None,
    };
    let transparent_blue16 = match &transparency {
        Some(data) if color_type == 2 => Some(u16_at(data, 4)),
        _ => None,
    };
    for (x, y, dx, dy) in passes {
        if dx == 0 {
            continue;
        }
        let w = width.saturating_sub(x).div_ceil(dx);
        let h = height.saturating_sub(y).div_ceil(dy);
        if w == 0 || h == 0 {
            continue;
        }
        let row_length = (w * bits_per_pixel).div_ceil(8);
        let mut rows = vec![0u8; row_length * h];
        for py in 0..h {
            let filter = raw[raw_offset];
            raw_offset += 1;
            if filter > 4 {
                return Err(fail(8, format!("unknown scanline filter {filter}")));
            }
            let row = py * row_length;
            for byte in 0..row_length {
                let a = if byte >= byte_stride {
                    rows[row + byte - byte_stride]
                } else {
                    0
                };
                let b = if py > 0 {
                    rows[row + byte - row_length]
                } else {
                    0
                };
                let c = if py > 0 && byte >= byte_stride {
                    rows[row + byte - row_length - byte_stride]
                } else {
                    0
                };
                let prediction = match filter {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) >> 1) as u8,
                    _ => paeth(a, b, c),
                };
                rows[row + byte] = raw[raw_offset].wrapping_add(prediction);
                raw_offset += 1;
            }
            let sample = |px: usize, channel: usize| -> u16 {
                if bit_depth == 8 {
                    rows[row + px * channels + channel] as u16
                } else {
                    let bit = (px * channels + channel) * bit_depth as usize;
                    match bit_depth {
                        16 => u16_at(&rows, row + bit / 8),
                        _ => {
                            let offset = row + bit / 8;
                            ((rows[offset] >> (8 - bit_depth as usize - (bit % 8)))
                                & ((1u8 << bit_depth) - 1)) as u16
                        }
                    }
                }
            };
            let scale = |value: u16| -> u8 {
                match bit_depth {
                    16 => (value >> 8) as u8,
                    8 => value as u8,
                    _ => {
                        ((value as u32 * 255 + ((1u32 << bit_depth) - 1) / 2)
                            / ((1u32 << bit_depth) - 1)) as u8
                    }
                }
            };
            for px in 0..w {
                let index = (y + py * dy) * width + x + px * dx;
                let out = index * 4;
                if let (Some(index_values), Some(palette)) = (&mut indices, &palette) {
                    let value = sample(px, 0);
                    if value as usize * 3 + 3 > palette.len() {
                        return Err(fail(8, "palette index out of range".to_string()));
                    }
                    index_values[index] = value as u8;
                    let offset = value as usize * 3;
                    pixels[out] = palette[offset];
                    pixels[out + 1] = palette[offset + 1];
                    pixels[out + 2] = palette[offset + 2];
                    pixels[out + 3] = if let Some(transparent) = &transparency {
                        if (value as usize) < transparent.len() {
                            transparent[value as usize]
                        } else {
                            255
                        }
                    } else {
                        255
                    };
                } else if color_type == 0 || color_type == 4 {
                    let value = sample(px, 0);
                    pixels[out] = scale(value);
                    pixels[out + 1] = scale(value);
                    pixels[out + 2] = scale(value);
                    pixels[out + 3] = if color_type == 4 {
                        scale(sample(px, 1))
                    } else if Some(value) == transparent_gray {
                        0
                    } else {
                        255
                    };
                } else {
                    let r = sample(px, 0);
                    let g = sample(px, 1);
                    let b = sample(px, 2);
                    pixels[out] = scale(r);
                    pixels[out + 1] = scale(g);
                    pixels[out + 2] = scale(b);
                    pixels[out + 3] = if color_type == 6 {
                        scale(sample(px, 3))
                    } else if Some(r) == transparent_gray
                        && Some(g) == transparent_green16
                        && Some(b) == transparent_blue16
                    {
                        0
                    } else {
                        255
                    };
                }
            }
        }
    }
    let alpha = if let Some(palette) = &palette {
        let mut alpha = vec![255u8; palette.len() / 3];
        if color_type == 3 {
            if let Some(transparent) = &transparency {
                let limit = transparent.len().min(alpha.len());
                alpha[..limit].copy_from_slice(&transparent[..limit]);
            }
        }
        alpha
    } else {
        Vec::new()
    };
    let indexed = match (&indices, &palette) {
        (Some(index_values), Some(palette)) => Some(IndexedPng {
            indices: index_values.clone(),
            palette: palette.clone(),
            alpha,
        }),
        _ => None,
    };
    Ok(PngImage {
        width,
        height,
        pixels,
        bit_depth,
        color_type,
        gamma,
        srgb_intent,
        indexed,
    })
}

/// `encodePng` in `formats/images/png-encoder.ts`. Error kind: RangeError.
/// Uses adaptive PNG filtering plus fixed-Huffman deflate (beyond
/// stored blocks); falls back to stored for incompressible data
/// when it wins on size.
pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || rgba.len() != width * height * 4
    {
        return Err("PNG dimensions do not match the RGBA framebuffer".to_string());
    }
    let mut header = Vec::new();
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    let filtered = filter_image(rgba, width, height);
    let fixed = deflate_filtered(&filtered);
    let stored = deflate_stored(&filtered);
    // `deflate_fixed` wins on repetitive/gradient rows; stored wins
    // on noise — keep the smaller zlib payload.
    let compressed = if fixed.len() <= stored.len() {
        fixed
    } else {
        stored
    };
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    out.extend_from_slice(&chunk_data("IHDR", &header));
    out.extend_from_slice(&chunk_data("IDAT", &compressed));
    out.extend_from_slice(&chunk_data("IEND", &[]));
    Ok(out)
}
