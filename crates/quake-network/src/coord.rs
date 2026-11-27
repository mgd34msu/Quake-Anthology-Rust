// SPDX-License-Identifier: GPL-2.0-or-later
//! SizeBuf writer + message reader subset.
//! Port of `src/network/q1/message.ts` (coord/angle encodings).
//!
//! Coords scale by 8 into a short; angles by 256/360 into a byte.
//! `Q_rint` rounds half away from zero.
//!
//! Divergences: `byte` truncation yields 255 (TS yields -1); both are
//! covered by the `badread` flag checked by `finish`.
//! `string` stops at NUL or implicit end; QuakeWorld newline skipping
//! is in `string_quakeworld`.
//! Throwing `bytes`/`finish` paths return `q2_message::PacketError`
//! (`"Truncated message" at byte {offset}`); the `String`/`Vec`
//! wrappers delegate to them and preserve prior behavior.
//! Writer overflow: the TS `SizeBuf::reserve` throws `RangeError`
//! (`"Invalid message write size"` / `"Quake message overflow"`);
//! the infallible `write_*` signatures panic with the same messages
//! (cf. `q2_message::Q2SzBuf`, which returns `ComError` instead).
//! With `allowoverflow` the cursor resets to 0 and `overflowed`
//! is set, matching the TS reset semantics.

use crate::q2_message::PacketError;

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

/// Fixed-capacity message buffer (`SizeBuf` in `message.ts`).
/// `data` is allocated at `maxsize` and never grows; `offset` is the
/// TS `cursize`. Overflow semantics match `SizeBuf::reserve`.
pub struct SizeBuf {
    pub data: Vec<u8>,
    pub offset: usize,
    pub maxsize: usize,
    pub allowoverflow: bool,
    pub overflowed: bool,
}

impl SizeBuf {
    pub fn new(capacity: usize) -> Self {
        Self::new_with_overflow(capacity, false)
    }

    /// `new SizeBuf(maxsize, allowoverflow)` in `message.ts`.
    pub fn new_with_overflow(capacity: usize, allowoverflow: bool) -> Self {
        Self {
            data: vec![0u8; capacity],
            offset: 0,
            maxsize: capacity,
            allowoverflow,
            overflowed: false,
        }
    }

    pub fn clear(&mut self) {
        self.offset = 0;
        self.overflowed = false;
    }

    fn reserve(&mut self, length: usize) -> usize {
        // TS: `length > maxsize` throws "Invalid message write size"
        // (negative/non-integer counts are unrepresentable in `usize`).
        if length > self.maxsize {
            panic!("Invalid message write size");
        }
        // TS: `cursize + length > maxsize` throws "Quake message
        // overflow" unless `allowoverflow`, in which case the cursor
        // resets to 0 and `overflowed` is set. Written as
        // `offset > maxsize - length` to avoid any `usize` overflow.
        if self.offset > self.maxsize - length {
            if !self.allowoverflow {
                panic!("Quake message overflow");
            }
            self.offset = 0;
            self.overflowed = true;
        }
        let at = self.offset;
        self.offset += length;
        at
    }

    pub fn write_byte(&mut self, value: u8) {
        let at = self.reserve(1);
        self.data[at] = value;
    }

    /// `MSG_WriteChar` in `message.ts`: alias of a single byte write.
    pub fn write_char(&mut self, value: u8) {
        self.write_byte(value);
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

/// `SZ_Write` in `message.ts`: bulk copy into a `SizeBuf`.
/// The TS `length > data.length` range error is unrepresentable:
/// Rust callers pass the already-sliced `data`, whose length IS the
/// copy length. Overflow follows [`SizeBuf::reserve`] (fixed
/// capacity: panic `"Invalid message write size"` when the copy
/// alone exceeds `maxsize`, `"Quake message overflow"` past the end
/// without `allowoverflow`, reset + `overflowed` otherwise).
pub fn sz_write(buf: &mut SizeBuf, data: &[u8]) {
    let at = buf.reserve(data.len());
    buf.data[at..at + data.len()].copy_from_slice(data);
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

    /// `remaining` getter in `message.ts`: `max(0, len - offset)`.
    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.offset)
    }

    /// `MessageReader.bytes(length)` in `message.ts`: returns a copy
    /// of the next `length` bytes or a `PacketError`.
    /// A failed take leaves `offset` unchanged, so the error carries
    /// the current offset. Negative/non-integer counts (TS
    /// `"Invalid byte count"`) are unrepresentable with `usize`;
    /// only the `"Truncated message"` path is reachable.
    pub fn bytes(&mut self, length: usize) -> Result<Vec<u8>, PacketError> {
        match self.take(length) {
            Some(at) => Ok(self.data[at..at + length].to_vec()),
            None => Err(PacketError::new(
                "Truncated message".to_string(),
                self.offset,
            )),
        }
    }

    /// Bulk read (`MSG_ReadData`); sets `badread` on truncation.
    /// Delegates to `bytes`; a truncated read yields `Vec::new()`.
    pub fn read_data(&mut self, length: usize) -> Vec<u8> {
        self.bytes(length).unwrap_or_default()
    }

    fn take(&mut self, length: usize) -> Option<usize> {
        if length > self.data.len().saturating_sub(self.offset) {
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
        self.string_quakeworld(limit, false)
    }

    /// `String(limit, quakeworld)` in `message.ts`: when `quakeworld`
    /// is true, LF bytes (10) are skipped.
    pub fn string_quakeworld(&mut self, limit: usize, quakeworld: bool) -> String {
        let mut text = String::new();
        while text.len() < limit {
            let byte = self.byte();
            if byte == 0 || self.badread {
                break;
            }
            if quakeworld && byte == 10 {
                continue;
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

    /// `MessageReader.finish()` in `message.ts` returning
    /// `q2_message::PacketError`: `"Truncated message"` at the
    /// current offset when `badread`.
    pub fn finish_checked(&self) -> Result<(), PacketError> {
        if self.badread {
            Err(PacketError::new(
                "Truncated message".to_string(),
                self.offset,
            ))
        } else {
            Ok(())
        }
    }

    /// String-error wrapper over `finish_checked`; the error string is
    /// `PacketError.message` (`"Truncated message"`), without the
    /// Display suffix, to preserve prior behavior.
    pub fn finish(&self) -> Result<(), String> {
        self.finish_checked().map_err(|error| error.message)
    }
}
