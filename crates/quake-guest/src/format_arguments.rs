// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest format arguments.
//! Port of `src/guest/runtime/common/format/arguments.ts`
//! (`FormatArguments` over a flat byte array).
//!
//! The TS class reads `readUint32`/`readPointer`/`writeUint32`
//! from mapped guest memory and walks a pointer. The portable
//! slice reads little-endian words from an opaque byte array.

/// `FormatArgumentType` in `src/guest/runtime/common/format/arguments.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatArgumentType {
    Int,
    Int64,
    Pointer,
    Double,
    LongDouble,
}

/// `FormatArguments` in `src/guest/runtime/common/format/arguments.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatArguments {
    bytes: Vec<u8>,
    next: i64,
    pointer_bytes: usize,
}

impl FormatArguments {
    pub fn new(bytes: Vec<u8>, pointer_bytes: usize) -> FormatArguments {
        FormatArguments { bytes, next: 0, pointer_bytes }
    }

    fn take_u32(&self, offset: i64) -> u32 {
        let start = offset as usize;
        let mut wide = [0u8; 4];
        if start < self.bytes.len() {
            let len = (self.bytes.len() - start).min(4);
            wide[..len].copy_from_slice(&self.bytes[start..start + len]);
        }
        u32::from_le_bytes(wide)
    }

    fn take_ptr(&self, offset: i64) -> i64 {
        let start = offset as usize;
        let mut wide = [0u8; 8];
        if start < self.bytes.len() {
            let len = (self.bytes.len() - start).min(self.pointer_bytes);
            wide[..len].copy_from_slice(&self.bytes[start..start + len]);
        }
        i64::from_le_bytes(wide)
    }

    /// `readUint32`: advance 4 and return the value.
    pub fn read_u32(&mut self) -> u32 {
        let value = self.take_u32(self.next);
        self.next += 4;
        value
    }

    /// `readPointer`: advance by the pointer width.
    pub fn read_pointer(&mut self) -> i64 {
        let value = self.take_ptr(self.next);
        self.next += self.pointer_bytes as i64;
        value
    }

    /// `offset(offset)`: rebase for a pulled argument and return
    /// a new short-lived cursor.
    pub fn offset(&self, offset: i64) -> FormatArguments {
        FormatArguments {
            bytes: self.bytes.clone(),
            next: offset,
            pointer_bytes: self.pointer_bytes,
        }
    }

    /// `writeUint32` counterpart for argument pull-back.
    pub fn write_u32(&mut self, destination_offset: i64, value: u32) {
        let start = destination_offset as usize;
        if start + 4 <= self.bytes.len() {
            self.bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_words_and_pointers() {
        let mut bytes = vec![0u8; 8];
        bytes[..4].copy_from_slice(&42u32.to_le_bytes());
        bytes[4..].copy_from_slice(&7u32.to_le_bytes());
        let mut arguments = FormatArguments::new(bytes, 8);
        assert_eq!(arguments.read_u32(), 42);
        assert_eq!(arguments.read_u32(), 7);
        let mut buffers = vec![0u8; 8];
        buffers[..4].copy_from_slice(&3u32.to_le_bytes());
        let mut wide_args = FormatArguments::new(buffers, 8);
        assert_eq!(wide_args.read_pointer(), 3);
        let mut rewrite = FormatArguments::new(vec![0u8; 8], 8);
        rewrite.write_u32(0, 9);
        assert_eq!(rewrite.read_u32(), 9);
    }
}
