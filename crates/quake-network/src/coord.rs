// SPDX-License-Identifier: GPL-2.0-or-later
//! SizeBuf writer + message reader subset.
//! Port of `src/network/q1/message.ts` (coord/angle encodings).
//!
//! Coords scale by 8 into a short; angles by 256/360 into a byte.
//! `Q_rint` rounds half away from zero.
//!
//! Divergences: `byte` truncation yields 255 (TS yields -1); both are
//! covered by the `badread` flag checked by `finish`.
//! `string` stops at NUL or implicit end (TS also skips QP newlines in
//! `quakeworld` mode, not ported).

pub const PRFL_SHORTANGLE: u32 = 1 << 1;
pub const PRFL_FLOATANGLE: u32 = 1 << 2;
pub const PRFL_24BITCOORD: u32 = 1 << 3;
pub const PRFL_FLOATCOORD: u32 = 1 << 4;
pub const PRFL_INT32COORD: u32 = 1 << 7;

fn q_rint(x: f32) -> i32 {
    if x > 0.0 {
        (x + 0.5).trunc() as i32
    } else {
        (x - 0.5).trunc() as i32
    }
}

/// Growable message buffer with the `reserve` cursor from `SizeBuf`.
pub struct SizeBuf {
    pub data: Vec<u8>,
    pub offset: usize,
}

impl SizeBuf {
    pub fn new(capacity: usize) -> Self {
        Self {
            data: vec![0u8; capacity],
            offset: 0,
        }
    }

    pub fn clear(&mut self) {
        self.offset = 0;
    }

    fn reserve(&mut self, length: usize) -> usize {
        if self.offset + length > self.data.len() {
            self.data.resize((self.offset + length) * 2, 0);
        }
        let at = self.offset;
        self.offset += length;
        at
    }

    pub fn write_byte(&mut self, value: u8) {
        let at = self.reserve(1);
        self.data[at] = value;
    }

    pub fn write_short(&mut self, value: i16) {
        let at = self.reserve(2);
        self.data[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_long(&mut self, value: i32) {
        let at = self.reserve(4);
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_float(&mut self, value: f32) {
        let at = self.reserve(4);
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_string(&mut self, text: Option<&str>) {
        if let Some(text) = text {
            for byte in text.bytes() {
                self.write_byte(byte);
            }
        }
        self.write_byte(0);
    }

    /// `MSG_WriteCoord`: short of `trunc(n * 8)`.
    pub fn write_coord(&mut self, value: f32) {
        self.write_short((value * 8.0).trunc() as i16);
    }

    /// `MSG_WriteAngle`: byte of `trunc(trunc(n) * 256 / 360)`.
    pub fn write_angle(&mut self, value: f32) {
        let byte = ((value.trunc() * 256.0) / 360.0).trunc() as i32;
        self.write_byte(byte as u8);
    }

    pub fn write_coord_flags(&mut self, value: f32, flags: u32) {
        if flags & PRFL_FLOATCOORD != 0 {
            self.write_float(value);
        } else if flags & PRFL_INT32COORD != 0 {
            self.write_long(q_rint(value * 16.0));
        } else if flags & PRFL_24BITCOORD != 0 {
            self.write_short(value as i16);
            self.write_byte(((value * 255.0).trunc() as i32 % 255) as u8);
        } else {
            self.write_short(q_rint(value * 8.0) as i16);
        }
    }

    pub fn write_angle_flags(&mut self, value: f32, flags: u32) {
        if flags & PRFL_FLOATANGLE != 0 {
            self.write_float(value);
        } else if flags & PRFL_SHORTANGLE != 0 {
            self.write_short(q_rint((value * 65536.0) / 360.0) as i16);
        } else {
            self.write_byte(q_rint((value * 256.0) / 360.0) as u8);
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.offset]
    }
}

/// Cursor reader with `badread` truncation tracking.
pub struct MessageReader<'a> {
    data: &'a [u8],
    pub offset: usize,
    pub badread: bool,
}

impl<'a> MessageReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            offset: 0,
            badread: false,
        }
    }

    pub fn data_slice(&self, start: usize, end: usize) -> &[u8] {
        &self.data[start..end]
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Bulk read (`MSG_ReadData`); sets `badread` on truncation.
    pub fn read_data(&mut self, length: usize) -> Vec<u8> {
        match self.take(length) {
            Some(at) => self.data[at..at + length].to_vec(),
            None => Vec::new(),
        }
    }

    fn take(&mut self, length: usize) -> Option<usize> {
        if self.offset + length > self.data.len() {
            self.badread = true;
            return None;
        }
        let at = self.offset;
        self.offset += length;
        Some(at)
    }

    pub fn byte(&mut self) -> u8 {
        match self.take(1) {
            Some(at) => self.data[at],
            None => -1i8 as u8,
        }
    }

    pub fn char(&mut self) -> i8 {
        match self.take(1) {
            Some(at) => self.data[at] as i8,
            None => -1,
        }
    }

    pub fn short(&mut self) -> i16 {
        match self.take(2) {
            Some(at) => i16::from_le_bytes([self.data[at], self.data[at + 1]]),
            None => -1,
        }
    }

    pub fn long(&mut self) -> i32 {
        match self.take(4) {
            Some(at) => i32::from_le_bytes([
                self.data[at],
                self.data[at + 1],
                self.data[at + 2],
                self.data[at + 3],
            ]),
            None => -1,
        }
    }

    pub fn float(&mut self) -> f32 {
        match self.take(4) {
            Some(at) => f32::from_le_bytes([
                self.data[at],
                self.data[at + 1],
                self.data[at + 2],
                self.data[at + 3],
            ]),
            None => -1.0,
        }
    }

    pub fn string(&mut self, limit: usize) -> String {
        let mut text = String::new();
        while text.len() < limit {
            let byte = self.byte();
            if byte == 0 || self.badread {
                break;
            }
            text.push(byte as char);
        }
        text
    }

    pub fn coord(&mut self) -> f32 {
        self.short() as f32 / 8.0
    }

    pub fn angle(&mut self) -> f32 {
        self.char() as f32 * 360.0 / 256.0
    }

    pub fn coord_flags(&mut self, flags: u32) -> f32 {
        if flags & PRFL_FLOATCOORD != 0 {
            self.float()
        } else if flags & PRFL_INT32COORD != 0 {
            self.long() as f32 / 16.0
        } else if flags & PRFL_24BITCOORD != 0 {
            self.short() as f32 + self.byte() as f32 / 255.0
        } else {
            self.coord()
        }
    }

    pub fn angle_flags(&mut self, flags: u32) -> f32 {
        if flags & PRFL_FLOATANGLE != 0 {
            self.float()
        } else if flags & PRFL_SHORTANGLE != 0 {
            self.short() as f32 * 360.0 / 65536.0
        } else {
            self.angle()
        }
    }

    pub fn finish(&self) -> Result<(), String> {
        if self.badread {
            Err("Truncated message".to_string())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coord_round_trips() {
        let mut buf = SizeBuf::new(16);
        buf.write_coord(8.0);
        buf.write_coord(-2.5);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.coord(), 8.0);
        assert_eq!(reader.coord(), -2.5);
        assert!(reader.finish().is_ok());
    }

    #[test]
    fn angle_and_flags_round_trip() {
        let mut buf = SizeBuf::new(32);
        buf.write_angle(90.0);
        buf.write_coord_flags(1.5, PRFL_FLOATCOORD);
        buf.write_angle_flags(90.0, PRFL_SHORTANGLE);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.angle(), 90.0);
        assert_eq!(reader.coord_flags(PRFL_FLOATCOORD), 1.5);
        assert_eq!(reader.angle_flags(PRFL_SHORTANGLE), 90.0);
    }

    #[test]
    fn truncation_flags_badread() {
        let mut reader = MessageReader::new(&[1, 2]);
        assert_eq!(reader.short(), 0x0201);
        assert_eq!(reader.short(), -1);
        assert!(reader.finish().is_err());
    }
}
