// SPDX-License-Identifier: GPL-2.0-or-later
//! Binary reader/writer. Port of `src/core/binary/index.ts`.

use std::fmt;

/// `BinaryError` in `core/binary/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BinaryError {
    pub source: String,
    pub offset: usize,
    pub message: String,
}

impl BinaryError {
    pub fn new(source: &str, offset: usize, message: impl Into<String>) -> Self {
        Self {
            source: source.to_string(),
            offset,
            message: message.into(),
        }
    }
}

impl fmt::Display for BinaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.source, self.offset, self.message)
    }
}

impl std::error::Error for BinaryError {}

/// `JSON.stringify` escaping for diagnostic strings (JS quote convention).
pub fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// `BinaryReader` in `core/binary/index.ts`.
#[derive(Clone, Debug)]
pub struct BinaryReader<'a> {
    data: &'a [u8],
    source: String,
    cursor: usize,
}

impl<'a> BinaryReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            source: "<buffer>".to_string(),
            cursor: 0,
        }
    }

    pub fn with_source(data: &'a [u8], source: &str) -> Self {
        Self {
            data,
            source: source.to_string(),
            cursor: 0,
        }
    }

    pub fn offset(&self) -> usize {
        self.cursor
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    pub fn length(&self) -> usize {
        self.data.len()
    }

    pub fn remaining(&self) -> usize {
        self.length() - self.cursor
    }

    fn fail(&self, offset: usize, length: usize) -> BinaryError {
        BinaryError::new(
            &self.source,
            offset,
            format!(
                "range of {length} bytes exceeds {}-byte input",
                self.length()
            ),
        )
    }

    /// Bounds check with JS safe-integer semantics: negative lengths and
    /// offsets beyond the input throw.
    fn check(&self, offset: usize, length: usize) -> Result<(), BinaryError> {
        if offset
            .checked_add(length)
            .is_none_or(|end| end > self.length())
        {
            return Err(self.fail(offset, length));
        }
        Ok(())
    }

    fn take(&mut self, length: usize) -> Result<usize, BinaryError> {
        let offset = self.cursor;
        self.check(offset, length)?;
        self.cursor += length;
        Ok(offset)
    }

    pub fn seek(&mut self, offset: usize) -> Result<(), BinaryError> {
        self.check(offset, 0)?;
        self.cursor = offset;
        Ok(())
    }

    pub fn skip(&mut self, length: usize) -> Result<(), BinaryError> {
        self.take(length)?;
        Ok(())
    }

    pub fn u8(&mut self) -> Result<u8, BinaryError> {
        Ok(self.data[self.take(1)?])
    }

    pub fn i8(&mut self) -> Result<i8, BinaryError> {
        Ok(self.u8()? as i8)
    }

    pub fn u16(&mut self) -> Result<u16, BinaryError> {
        let o = self.take(2)?;
        Ok((self.data[o] as u16) | ((self.data[o + 1] as u16) << 8))
    }

    pub fn i16(&mut self) -> Result<i16, BinaryError> {
        Ok(self.u16()? as i16)
    }

    pub fn u32(&mut self) -> Result<u32, BinaryError> {
        let o = self.take(4)?;
        Ok((self.data[o] as u32)
            | ((self.data[o + 1] as u32) << 8)
            | ((self.data[o + 2] as u32) << 16)
            | ((self.data[o + 3] as u32) << 24))
    }

    pub fn i32(&mut self) -> Result<i32, BinaryError> {
        Ok(self.u32()? as i32)
    }

    pub fn f32(&mut self) -> Result<f32, BinaryError> {
        let o = self.take(4)?;
        Ok(f32::from_le_bytes([
            self.data[o],
            self.data[o + 1],
            self.data[o + 2],
            self.data[o + 3],
        ]))
    }

    pub fn f64(&mut self) -> Result<f64, BinaryError> {
        let o = self.take(8)?;
        Ok(f64::from_le_bytes([
            self.data[o],
            self.data[o + 1],
            self.data[o + 2],
            self.data[o + 3],
            self.data[o + 4],
            self.data[o + 5],
            self.data[o + 6],
            self.data[o + 7],
        ]))
    }

    pub fn finite_f32(&mut self) -> Result<f32, BinaryError> {
        let offset = self.cursor;
        let value = self.f32()?;
        if !value.is_finite() {
            return Err(BinaryError::new(&self.source, offset, "non-finite float"));
        }
        Ok(value)
    }

    pub fn bytes(&mut self, length: usize) -> Result<&'a [u8], BinaryError> {
        let offset = self.take(length)?;
        Ok(&self.data[offset..offset + length])
    }

    pub fn fixed_string(&mut self, length: usize) -> Result<String, BinaryError> {
        let bytes = self.bytes(length)?;
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        String::from_utf8(bytes[..end].to_vec())
            .map_err(|_| BinaryError::new(&self.source, self.cursor, "invalid UTF-8"))
    }

    /// Quake byte strings preserve all eight bits; they are not UTF-8.
    pub fn fixed_byte_string(&mut self, length: usize) -> Result<String, BinaryError> {
        let bytes = self.bytes(length)?;
        let mut result = String::new();
        for &byte in bytes {
            if byte == 0 {
                break;
            }
            result.push(byte as char);
        }
        Ok(result)
    }

    /// A shared view of a checked range; offsets are relative to this reader's input.
    pub fn section(&self, offset: usize, length: usize) -> Result<BinaryReader<'a>, BinaryError> {
        self.check(offset, length)?;
        Ok(BinaryReader {
            data: &self.data[offset..offset + length],
            source: format!("{}@{offset}", self.source),
            cursor: 0,
        })
    }

    pub fn expect_magic(&mut self, magic: &str) -> Result<(), BinaryError> {
        let offset = self.cursor;
        let actual = self.fixed_string(magic.len())?;
        if actual != magic {
            return Err(BinaryError::new(
                &self.source,
                offset,
                format!(
                    "expected {}, got {}",
                    json_string(magic),
                    json_string(&actual)
                ),
            ));
        }
        Ok(())
    }

    pub fn records(
        &self,
        offset: usize,
        length: usize,
        stride: usize,
    ) -> Result<BinaryReader<'a>, BinaryError> {
        if stride == 0 || !length.is_multiple_of(stride) {
            return Err(BinaryError::new(
                &self.source,
                offset,
                format!("length {length} is not a multiple of record size {stride}"),
            ));
        }
        self.section(offset, length)
    }
}

/// `BinaryWriter` in `core/binary/index.ts`.
#[derive(Clone, Debug)]
pub struct BinaryWriter {
    data: Vec<u8>,
    capacity: usize,
    cursor: usize,
}

impl BinaryWriter {
    pub fn new(capacity: usize) -> Self {
        Self {
            data: vec![0; capacity],
            capacity,
            cursor: 0,
        }
    }

    pub fn offset(&self) -> usize {
        self.cursor
    }

    fn take(&mut self, length: usize) -> Result<usize, String> {
        if self
            .cursor
            .checked_add(length)
            .is_none_or(|end| end > self.data.len())
        {
            return Err(format!(
                "Binary output exceeds {}-byte capacity",
                self.data.len()
            ));
        }
        let offset = self.cursor;
        self.cursor += length;
        Ok(offset)
    }

    pub fn u8(&mut self, value: u8) -> Result<(), String> {
        let offset = self.take(1)?;
        self.data[offset] = value;
        Ok(())
    }

    pub fn i8(&mut self, value: i8) -> Result<(), String> {
        self.u8(value as u8)
    }

    pub fn u16(&mut self, value: u16) -> Result<(), String> {
        let o = self.take(2)?;
        self.data[o..o + 2].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn i16(&mut self, value: i16) -> Result<(), String> {
        self.u16(value as u16)
    }

    pub fn u32(&mut self, value: u32) -> Result<(), String> {
        let o = self.take(4)?;
        self.data[o..o + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn i32(&mut self, value: i32) -> Result<(), String> {
        self.u32(value as u32)
    }

    pub fn f32(&mut self, value: f32) -> Result<(), String> {
        let o = self.take(4)?;
        self.data[o..o + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn f64(&mut self, value: f64) -> Result<(), String> {
        let o = self.take(8)?;
        self.data[o..o + 8].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn bytes(&mut self, value: &[u8]) -> Result<(), String> {
        let offset = self.take(value.len())?;
        self.data[offset..offset + value.len()].copy_from_slice(value);
        Ok(())
    }

    pub fn finish(&self) -> &[u8] {
        &self.data[..self.cursor]
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_scalars_read_little_endian() {
        // `BinaryReader` in `core/binary/index.ts`: sequential u8/u16/u32
        // reads advance the cursor little-endian.
        let data = [0x01u8, 0x34, 0x12, 0x78, 0x56, 0x34, 0x12];
        let mut reader = BinaryReader::new(&data);
        assert_eq!(reader.u8().unwrap(), 0x01);
        assert_eq!(reader.u16().unwrap(), 0x1234);
        assert_eq!(reader.u32().unwrap(), 0x1234_5678);
        assert_eq!(reader.offset(), 7);
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn signed_and_float_reads_match_writer() {
        // Writer/reader round-trip in `core/binary/index.ts`.
        let mut writer = BinaryWriter::new(17);
        writer.i8(-2).unwrap();
        writer.i32(-70000).unwrap();
        writer.f32(0.5).unwrap();
        writer.f64(2.5).unwrap();
        let bytes = writer.finish().to_vec();
        let mut reader = BinaryReader::new(&bytes);
        assert_eq!(reader.i8().unwrap(), -2);
        assert_eq!(reader.i32().unwrap(), -70000);
        assert_eq!(reader.f32().unwrap(), 0.5);
        assert_eq!(reader.f64().unwrap(), 2.5);
    }

    #[test]
    fn overrun_reports_range_error() {
        // `BinaryReader` bounds-checks every take with a range error.
        let data = [1u8, 2, 3];
        let mut reader = BinaryReader::new(&data);
        assert!(reader.bytes(5).is_err());
        assert_eq!(reader.offset(), 0);
    }

    #[test]
    fn fixed_strings_stop_at_nul() {
        // `fixedString` in `core/binary/index.ts` stops at the NUL byte.
        let data = b"ab\0cd\0".to_vec();
        let mut reader = BinaryReader::new(&data);
        assert_eq!(reader.fixed_string(6).unwrap(), "ab");
        let mut reader = BinaryReader::new(&data);
        reader.skip(2).unwrap();
        assert_eq!(reader.fixed_string(4).unwrap(), "");
    }

    #[test]
    fn finite_float_rejects_non_finite() {
        // `finiteF32` in `core/binary/index.ts` rejects NaN/inf.
        let data = f32::NAN.to_le_bytes();
        let mut reader = BinaryReader::new(&data);
        assert!(reader.finite_f32().is_err());
        let data = 1.25f32.to_le_bytes();
        let mut reader = BinaryReader::new(&data);
        assert_eq!(reader.finite_f32().unwrap(), 1.25);
    }

    #[test]
    fn writer_capacity_overflow_errors() {
        // `BinaryWriter` in `core/binary/index.ts` errors past capacity.
        let mut writer = BinaryWriter::new(2);
        assert!(writer.bytes(&[1, 2, 3]).is_err());
        writer.bytes(&[1, 2]).unwrap();
        assert_eq!(writer.finish(), &[1, 2]);
        assert_eq!(writer.capacity(), 2);
    }
}
