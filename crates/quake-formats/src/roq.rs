// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ headers.
//! Pure core of `src/media/roq.ts` header checks and
//! `src/media/roq-stream.ts` chunk framing: magic, rate, and the 65536
//! chunk cap. VQ frames, codebooks, and audio stay deferred.

/// RoQ file header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoqHeader {
    pub rate: u16,
}

/// Chunk header: id, payload size, and flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoqChunkHeader {
    pub id: u16,
    pub size: u16,
    pub flags: u16,
}

fn u16le(data: &[u8], offset: usize) -> Result<u16, String> {
    let bytes = data.get(offset..offset + 2).ok_or_else(|| "Truncated RoQ data".to_string())?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// Reads the file header: magic and frame rate (stored 0 means 30).
pub fn read_roq_header(data: &[u8]) -> Result<RoqHeader, String> {
    if u16le(data, 0)? != 0x1084 {
        return Err("Invalid RoQ magic".to_string());
    }
    let rate = u16le(data, 6)?;
    Ok(RoqHeader { rate: if rate == 0 { 30 } else { rate } })
}

/// Reads and validates a chunk header.
pub fn read_roq_chunk_header(data: &[u8], offset: usize) -> Result<RoqChunkHeader, String> {
    let header = RoqChunkHeader { id: u16le(data, offset)?, size: u16le(data, offset + 2)?, flags: u16le(data, offset + 4)? };
    if header.size as usize > 65536 {
        return Err("RoQ chunk exceeds 65536 bytes".to_string());
    }
    Ok(header)
}

/// Validates RoQ quad dimensions.
pub fn validate_roq_dimensions(width: u16, height: u16) -> Result<(), String> {
    if width == 0
        || height == 0
        || width % 8 != 0
        || height % 8 != 0
        || width as u32 * height as u32 > 512 * 512
    {
        return Err("Invalid RoQ quad dimensions".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_rate_defaults() {
        let mut data = vec![0u8; 8];
        data[0..2].copy_from_slice(&0x1084u16.to_le_bytes());
        assert_eq!(read_roq_header(&data).unwrap(), RoqHeader { rate: 30 });
        data[6..8].copy_from_slice(&15u16.to_le_bytes());
        assert_eq!(read_roq_header(&data).unwrap().rate, 15);
    }

    #[test]
    fn header_rejects() {
        let mut data = vec![0u8; 8];
        data[0..2].copy_from_slice(&1u16.to_le_bytes());
        assert!(read_roq_header(&data).is_err());
        assert!(read_roq_header(&[0x84, 0x10, 0, 0]).is_err());
    }

    #[test]
    fn chunk_framing() {
        let mut data = vec![0u8; 8];
        data[0..2].copy_from_slice(&0x1001u16.to_le_bytes());
        data[2..4].copy_from_slice(&100u16.to_le_bytes());
        data[4..6].copy_from_slice(&3u16.to_le_bytes());
        assert_eq!(read_roq_chunk_header(&data, 0).unwrap(), RoqChunkHeader { id: 0x1001, size: 100, flags: 3 });
        assert_eq!(read_roq_chunk_header(&[0x01, 0x10, 0xff, 0xff, 0, 0], 0).unwrap().size, 65535);
        assert!(read_roq_chunk_header(&[0x01, 0x10], 0).is_err());
    }

    #[test]
    fn dimensions() {
        assert!(validate_roq_dimensions(320, 240).is_ok());
        assert!(validate_roq_dimensions(0, 240).is_err());
        assert!(validate_roq_dimensions(321, 240).is_err());
    }
}

fn f(value: f64) -> f64 {
    (value as f32) as f64
}

fn chroma(coefficient: f64, value: f64, bias: f64) -> i64 {
    let factor = f(f(f(coefficient) / 2.0) * 64.0 + 0.5);
    f(f(factor * value) + bias).trunc() as i64
}

fn validate_yuv(y: i64, u: i64, v: i64) -> Result<(), String> {
    if !(0..=255).contains(&y) || !(0..=255).contains(&u) || !(0..=255).contains(&v) {
        return Err("RoQ YUV values must be bytes".to_string());
    }
    Ok(())
}

/// ROQ_GenYUVTables 5/6/5 conversion.
pub fn yuv_to_rgb565(y: i64, u: i64, v: i64) -> Result<u16, String> {
    validate_yuv(y, u, v)?;
    let yy = (y << 6) | (y >> 2);
    let xu = 2 * u - 255;
    let xv = 2 * v - 255;
    let r = ((yy + chroma(1.402, xv as f64, 32.0)) >> 9).clamp(0, 31);
    let g = ((yy + chroma(0.34414, -xu as f64, 0.0) + chroma(0.71414, -xv as f64, 32.0)) >> 8).clamp(0, 63);
    let b = ((yy + chroma(1.772, xu as f64, 32.0)) >> 9).clamp(0, 31);
    Ok(((r << 11) | (g << 5) | b) as u16)
}

/// yuv_to_rgb24 as a little-endian RGBA word.
pub fn yuv_to_rgba(y: i64, u: i64, v: i64) -> Result<u32, String> {
    validate_yuv(y, u, v)?;
    let yy = (y << 6) | (y >> 2);
    let xu = 2 * u - 255;
    let xv = 2 * v - 255;
    let r = ((yy + chroma(1.402, xv as f64, 32.0)) >> 6).clamp(0, 255);
    let g = ((yy + chroma(0.34414, -xu as f64, 0.0) + chroma(0.71414, -xv as f64, 32.0)) >> 6).clamp(0, 255);
    let b = ((yy + chroma(1.772, xu as f64, 32.0)) >> 6).clamp(0, 255);
    Ok((r | (g << 8) | (b << 16) | 0xff000000) as u32)
}

/// Codebook mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoqCodebookMode {
    Normal,
    Half,
    SmoothedDouble,
}

/// Codebook format: gray lookup or color width (2 or 4 bytes per pixel).
#[derive(Clone, Copy, Debug)]
pub enum RoqCodebookFormat<'a> {
    Gray(&'a [u8]),
    Color { width: u32 },
}

/// Byte cursor over codebook input.
pub struct ByteCursor<'a> {
    /// Source label for errors.
    pub source: String,
    data: &'a [u8],
    /// Byte offset.
    pub offset: usize,
}

impl<'a> ByteCursor<'a> {
    /// New cursor over bytes.
    pub fn new(source: &str, data: &'a [u8]) -> Self {
        ByteCursor { source: source.to_string(), data, offset: 0 }
    }

    /// Remaining bytes.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.offset
    }

    /// Skips bytes.
    pub fn skip(&mut self, count: usize) -> Result<(), String> {
        if self.remaining() < count {
            return Err(format!("{} at {}: truncated RoQ codebook", self.source, self.offset));
        }
        self.offset += count;
        Ok(())
    }

    /// Reads a byte.
    pub fn u8(&mut self) -> Result<u8, String> {
        let byte = *self.data.get(self.offset).ok_or_else(|| format!("{} at {}: truncated RoQ codebook", self.source, self.offset))?;
        self.offset += 1;
        Ok(byte)
    }
}

/// Global RoQ codebook buffers (book2/4/8 byte views).
pub struct SourceRoqCodebooks {
    /// 2x2 book bytes.
    pub book2: Vec<u8>,
    /// 4x4 book bytes.
    pub book4: Vec<u8>,
    /// 8x8 book bytes.
    pub book8: Vec<u8>,
}

impl SourceRoqCodebooks {
    /// New zeroed codebooks.
    pub fn new() -> Self {
        SourceRoqCodebooks {
            book2: vec![0u8; 256 * 16 * 4 * 2],
            book4: vec![0u8; 256 * 64 * 4 * 2],
            book8: vec![0u8; 256 * 256 * 4 * 2],
        }
    }

    /// Zeroes all books.
    pub fn clear(&mut self) {
        self.book2.fill(0);
        self.book4.fill(0);
        self.book8.fill(0);
    }

    /// Decodes a codebook chunk into the global books.
    #[allow(clippy::too_many_arguments)]
    pub fn decode(
        &mut self,
        reader: &mut ByteCursor,
        flags: u16,
        mode: RoqCodebookMode,
        format: RoqCodebookFormat<'_>,
        diagnostic: bool,
    ) -> Result<(), String> {
        let width = match format {
            RoqCodebookFormat::Gray(gray) => {
                if gray.len() < 256 {
                    return Err(format!("{} at {}: RoQ gray lookup requires at least 256 bytes", reader.source, reader.offset));
                }
                1usize
            }
            RoqCodebookFormat::Color { width } => width as usize,
        };
        let count2 = if flags >> 8 == 0 { 256 } else { flags >> 8 } as usize;
        let mut count4 = if flags == 0 { 256 } else { flags & 0xff } as usize;
        let cell_pixels = match mode {
            RoqCodebookMode::Half => 2,
            RoqCodebookMode::Normal => 4,
            RoqCodebookMode::SmoothedDouble => 8,
        };
        let mut cursor = 0usize;
        for _ in 0..count2 {
            if matches!(format, RoqCodebookFormat::Gray(_)) && mode != RoqCodebookMode::SmoothedDouble {
                if mode == RoqCodebookMode::Half {
                    let y0 = reader.u8()? as i64;
                    reader.skip(1)?;
                    let y1 = reader.u8()? as i64;
                    reader.skip(3)?;
                    self.write(&format, width, cursor, y0, 0, 0)?;
                    cursor += width;
                    self.write(&format, width, cursor, y1, 0, 0)?;
                    cursor += width;
                } else {
                    let y0 = reader.u8()? as i64;
                    let y1 = reader.u8()? as i64;
                    let y2 = reader.u8()? as i64;
                    let y3 = reader.u8()? as i64;
                    reader.skip(2)?;
                    for gray_y in [y0, y1, y2, y3] {
                        self.write(&format, width, cursor, gray_y, 0, 0)?;
                        cursor += width;
                    }
                }
                continue;
            }
            let y0 = reader.u8()? as i64;
            if mode == RoqCodebookMode::Half {
                reader.skip(1)?;
                let y2 = reader.u8()? as i64;
                reader.skip(1)?;
                let u = reader.u8()? as i64;
                let v = reader.u8()? as i64;
                self.write(&format, width, cursor, y0, u, v)?;
                cursor += width;
                self.write(&format, width, cursor, y2, u, v)?;
                cursor += width;
                continue;
            }
            let y1 = reader.u8()? as i64;
            let y2 = reader.u8()? as i64;
            let y3 = reader.u8()? as i64;
            let (u, v) = if matches!(format, RoqCodebookFormat::Gray(_)) {
                reader.skip(2)?;
                (0, 0)
            } else {
                (reader.u8()? as i64, reader.u8()? as i64)
            };
            self.write(&format, width, cursor, y0, u, v)?;
            cursor += width;
            self.write(&format, width, cursor, y1, u, v)?;
            cursor += width;
            if mode == RoqCodebookMode::SmoothedDouble {
                for mixed in [((y0 * 3 + y2) / 4), ((y1 * 3 + y3) / 4), ((y0 + y2 * 3) / 4), ((y1 + y3 * 3) / 4)] {
                    self.write(&format, width, cursor, mixed, u, v)?;
                    cursor += width;
                }
            }
            self.write(&format, width, cursor, y2, u, v)?;
            cursor += width;
            self.write(&format, width, cursor, y3, u, v)?;
            cursor += width;
        }
        if diagnostic && flags == 0 && reader.remaining() == 0 {
            count4 = 0;
        }
        let row_pixels = if mode == RoqCodebookMode::Half { 1 } else { 2 };
        let rows = cell_pixels / row_pixels;
        let mut destination4 = 0usize;
        let mut destination8 = 0usize;
        for _ in 0..count4 * 2 {
            let mut left = reader.u8()? as usize * cell_pixels * width;
            let mut right = reader.u8()? as usize * cell_pixels * width;
            for _ in 0..rows {
                for start in [left, right] {
                    for column in 0..row_pixels {
                        let source = start + column * width;
                        let pixel = self.book2[source..source + width].to_vec();
                        self.book4[destination4..destination4 + width].copy_from_slice(&pixel);
                        destination4 += width;
                        self.book8[destination8..destination8 + width].copy_from_slice(&pixel);
                        self.book8[destination8 + width..destination8 + width * 2].copy_from_slice(&pixel);
                        destination8 += width * 2;
                    }
                }
                let row_bytes = row_pixels * width * 4;
                self.book8.copy_within(destination8 - row_bytes..destination8, destination8);
                destination8 += row_bytes;
                left += row_pixels * width;
                right += row_pixels * width;
            }
        }
        Ok(())
    }

    fn write(&mut self, format: &RoqCodebookFormat, width: usize, cursor: usize, y: i64, u: i64, v: i64) -> Result<(), String> {
        match format {
            RoqCodebookFormat::Gray(gray) => {
                self.book2[cursor] = gray[y as usize];
            }
            RoqCodebookFormat::Color { width: 2 } => {
                self.book2[cursor..cursor + 2].copy_from_slice(&yuv_to_rgb565(y, u, v)?.to_le_bytes());
            }
            RoqCodebookFormat::Color { width: 4 } => {
                self.book2[cursor..cursor + 4].copy_from_slice(&yuv_to_rgba(y, u, v)?.to_le_bytes());
            }
            _ => return Err("Invalid RoQ pixel width".to_string()),
        }
        let _ = width;
        Ok(())
    }
}

impl Default for SourceRoqCodebooks {
    fn default() -> Self {
        Self::new()
    }
}


#[cfg(test)]
mod codebook_tests {
    use super::*;

    #[test]
    fn yuv_tables() {
        let rgba = yuv_to_rgba(255, 128, 128).unwrap();
        let r = rgba & 0xff;
        assert!(r >= 254);
        assert!(yuv_to_rgb565(256, 0, 0).is_err());
        assert!(yuv_to_rgba(0, 0, 0).is_ok());
    }

    #[test]
    fn decodes_color_codebook() {
        let mut books = SourceRoqCodebooks::new();
        let mut input = Vec::new();
        for _ in 0..256 {
            input.extend_from_slice(&[10, 20, 30, 40, 128, 128]);
        }
        for _ in 0..512 {
            input.extend_from_slice(&[0, 1]);
        }
        let mut cursor = ByteCursor::new("<RoQ>", &input);
        books
            .decode(&mut cursor, 0, RoqCodebookMode::Normal, RoqCodebookFormat::Color { width: 4 }, false)
            .unwrap();
        assert_eq!(cursor.remaining(), 0);
        assert!(books.book2.iter().any(|byte| *byte != 0));
    }

    #[test]
    fn rejects_truncated_input() {
        let mut books = SourceRoqCodebooks::new();
        let mut cursor = ByteCursor::new("<RoQ>", &[]);
        assert!(books.decode(&mut cursor, 0, RoqCodebookMode::Normal, RoqCodebookFormat::Color { width: 4 }, false).is_err());
    }
}
