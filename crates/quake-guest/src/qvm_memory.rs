// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM allocation memory.
//! Port of `src/compat/qvm/memory.ts` (`Q_strncpyz`) and the
//! publication core of `src/compat/qvm/memory-writes.ts`
//! (`QvmMemoryWrites`): `VM_ArgPtr` from `qcommon/vm.c` and
//! `Q_strncpyz` from `game/q_shared.c`. Copyright (C) 1999-2005
//! Id Software, Inc. GPL-2.0-or-later.
//!
//! The TS observer invokes host callbacks on store; the Rust core
//! returns committed events for the caller to publish, and the
//! TS `QvmWritableView` DataView subclass is represented by
//! explicit scalar writes through [`QvmMemory`].

/// One watched store range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmWriteRange {
    pub byte_offset: usize,
    pub byte_length: usize,
}

/// One committed range's before/after bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCommittedBytes {
    pub byte_offset: usize,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

/// One committed publication, in sequence order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCommittedWrite {
    pub sequence: u64,
    pub ranges: Vec<QvmCommittedBytes>,
}

#[derive(Clone, Debug)]
struct WatchedRange {
    byte_offset: usize,
    before: Vec<u8>,
}

/// Publication ledger: watched ranges, page index, sequence,
/// lifecycle. Publication is returned as events, not invoked.
pub struct QvmMemoryWrites {
    bytes_len: usize,
    ranges: Vec<QvmWriteRange>,
    watched_pages: Vec<u8>,
    publishing: bool,
    closed: bool,
    sequence: u64,
}

impl QvmMemoryWrites {
    pub fn new(bytes_len: usize) -> Self {
        Self {
            bytes_len,
            ranges: Vec::new(),
            watched_pages: Vec::new(),
            publishing: false,
            closed: false,
            sequence: 0,
        }
    }

    pub fn intercepts(&self) -> bool {
        !self.ranges.is_empty() || self.publishing || self.closed
    }

    pub fn assert_not_publishing(&self) -> Result<(), String> {
        if self.publishing {
            return Err("QVM store publication permits bookkeeping only".to_string());
        }
        Ok(())
    }

    pub fn assert_live(&self) -> Result<(), String> {
        if self.closed {
            return Err("QVM memory has been retired".to_string());
        }
        Ok(())
    }

    pub fn assert_writable(&self) -> Result<(), String> {
        self.assert_not_publishing()?;
        self.assert_live()
    }

    pub fn range(&self, offset: usize, length: usize) -> Result<(), String> {
        if offset.checked_add(length).is_none_or(|end| end > self.bytes_len) {
            return Err("QVM raw memory range exceeds allocation".to_string());
        }
        Ok(())
    }

    /// Install a watch over `ranges` (sorted and merged).
    pub fn observe(&mut self, ranges: &[QvmWriteRange]) -> Result<(), String> {
        self.assert_live()?;
        let mut sorted: Vec<QvmWriteRange> = Vec::new();
        for range in ranges {
            self.range(range.byte_offset, range.byte_length)?;
            if range.byte_length != 0 {
                sorted.push(*range);
            }
        }
        sorted.sort_by_key(|range| range.byte_offset);
        let mut merged: Vec<QvmWriteRange> = Vec::new();
        for range in sorted {
            if let Some(previous) = merged.last().copied() {
                let previous_end = previous.byte_offset + previous.byte_length;
                if previous_end >= range.byte_offset {
                    let end = previous_end.max(range.byte_offset + range.byte_length);
                    merged.pop();
                    merged.push(QvmWriteRange {
                        byte_offset: previous.byte_offset,
                        byte_length: end - previous.byte_offset,
                    });
                    continue;
                }
            }
            merged.push(range);
        }
        self.ranges.extend(merged);
        self.index_watches();
        Ok(())
    }

    fn index_watches(&mut self) {
        if self.ranges.is_empty() {
            self.watched_pages = Vec::new();
            return;
        }
        let mut pages = vec![0u8; (self.bytes_len >> 12) + 1];
        for range in &self.ranges {
            let first = range.byte_offset >> 12;
            let last = ((range.byte_offset + range.byte_length - 1) >> 12) + 1;
            for page in first..last {
                pages[page] = 1;
            }
        }
        self.watched_pages = pages;
    }

    fn watched(&self, offset: usize, length: usize) -> bool {
        if length == 0 {
            return false;
        }
        for page in (offset >> 12)..=((offset + length - 1) >> 12) {
            if self.watched_pages.get(page) == Some(&1) {
                return true;
            }
        }
        false
    }

    /// Capture the watched bytes a store is about to change.
    pub fn before(&self, bytes: &[u8], offset: usize, length: usize) -> Result<Vec<WatchedRange>, String> {
        self.assert_writable()?;
        self.range(offset, length)?;
        if !self.watched(offset, length) {
            return Ok(Vec::new());
        }
        let mut captured = Vec::new();
        for range in &self.ranges {
            let start = offset.max(range.byte_offset);
            let end = (offset + length).min(range.byte_offset + range.byte_length);
            if start < end {
                captured.push(WatchedRange {
                    byte_offset: start,
                    before: bytes[start..end].to_vec(),
                });
            }
        }
        Ok(captured)
    }

    /// Build the committed publication for a captured store.
    pub fn after(&mut self, bytes: &[u8], captured: Vec<WatchedRange>) -> Option<QvmCommittedWrite> {
        if captured.is_empty() {
            return None;
        }
        self.sequence += 1;
        let ranges = captured
            .into_iter()
            .map(|range| QvmCommittedBytes {
                after: bytes[range.byte_offset..range.byte_offset + range.before.len()].to_vec(),
                byte_offset: range.byte_offset,
                before: range.before,
            })
            .collect();
        Some(QvmCommittedWrite {
            sequence: self.sequence,
            ranges,
        })
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.assert_not_publishing()?;
        self.ranges.clear();
        self.watched_pages.clear();
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), String> {
        self.clear()?;
        self.closed = true;
        Ok(())
    }
}

/// `Q_strncpyz`: at most capacity - 1 characters and a terminator,
/// the rest of the capacity zeroed.
pub fn q_strncpyz(destination: &mut [u8], source: &str, capacity: usize) -> Result<(), String> {
    if capacity < 1 {
        return Err("Q_strncpyz: destsize < 1".to_string());
    }
    if capacity > destination.len() {
        return Err("Q_strncpyz destination exceeds its allocation".to_string());
    }
    let mut index = 0;
    while index < capacity - 1 {
        let byte = if index < source.len() {
            source.as_bytes()[index] & 255
        } else {
            0
        };
        destination[index] = byte;
        if byte == 0 {
            break;
        }
        index += 1;
    }
    for slot in destination[index..capacity].iter_mut() {
        *slot = 0;
    }
    Ok(())
}

/// Interpreter allocation memory (`QvmMemory` core): pointer and
/// span arithmetic plus observed scalar writes.
pub struct QvmMemory {
    bytes: Vec<u8>,
    writes: QvmMemoryWrites,
}

impl QvmMemory {
    /// The allocation must be a nonzero power of two at most 2^30.
    pub fn new(bytes: Vec<u8>) -> Result<Self, String> {
        let length = bytes.len();
        if length == 0 || length > 0x4000_0000 || (length & (length - 1)) != 0 {
            return Err(
                "QVM memory allocation must be a nonzero power of two at most 2^30 bytes"
                    .to_string(),
            );
        }
        Ok(Self {
            writes: QvmMemoryWrites::new(bytes.len()),
            bytes,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn observe(&mut self, ranges: &[QvmWriteRange]) -> Result<(), String> {
        self.writes.observe(ranges)
    }

    pub fn close(&mut self) -> Result<(), String> {
        self.writes.close()
    }

    /// The readable allocation from a pointer to its end; null for 0.
    pub fn pointer(&self, word: i32) -> Result<Option<usize>, String> {
        Ok(if word == 0 {
            None
        } else {
            Some((word as u32 as usize) & (self.bytes.len() - 1))
        })
    }

    /// The live range of an exact span; out-of-allocation throws.
    pub fn span(&self, word: i32, length: usize, relative: usize) -> Result<(usize, usize), String> {
        let Some(start) = self.pointer(word)? else {
            return Err("QVM memory span requires a nonnull pointer".to_string());
        };
        let start = start + relative;
        self.writes
            .range(start, length)
            .map_err(|_| "QVM memory span exceeds allocation or has an invalid length".to_string())?;
        Ok((start, length))
    }

    pub fn read_string(&self, word: i32) -> Result<String, String> {
        let Some(start) = self.pointer(word)? else {
            return Err("QVM string requires a nonnull pointer".to_string());
        };
        let end = self.bytes[start..]
            .iter()
            .position(|byte| *byte == 0)
            .ok_or("QVM string has no terminator before the allocation ends".to_string())?;
        Ok(self.bytes[start..start + end]
            .iter()
            .map(|byte| *byte as char)
            .collect())
    }

    /// Observed little-endian scalar store.
    pub fn write_u32_le(&mut self, offset: usize, value: u32) -> Result<Option<QvmCommittedWrite>, String> {
        let captured = self.writes.before(&self.bytes, offset, 4)?;
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        Ok(self.writes.after(&self.bytes, captured))
    }

    pub fn write_i32_le(&mut self, offset: usize, value: i32) -> Result<Option<QvmCommittedWrite>, String> {
        self.write_u32_le(offset, value as u32)
    }

    /// Observed bulk store (memset-shaped). Returns empty when
    /// unwatched.
    pub fn write_bytes(&mut self, offset: usize, data: &[u8]) -> Result<Option<QvmCommittedWrite>, String> {
        let captured = self.writes.before(&self.bytes, offset, data.len())?;
        self.bytes[offset..offset + data.len()].copy_from_slice(data);
        Ok(self.writes.after(&self.bytes, captured))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_memory() -> QvmMemory {
        QvmMemory::new(vec![0u8; 64]).unwrap()
    }

    #[test]
    fn requires_power_of_two() {
        assert!(QvmMemory::new(vec![0u8; 3]).is_err());
        assert!(QvmMemory::new(vec![]).is_err());
        assert!(QvmMemory::new(vec![0u8; 16]).is_ok());
    }

    #[test]
    fn decodes_pointers_and_spans() {
        let memory = fresh_memory();
        assert_eq!(memory.pointer(0).unwrap(), None);
        assert_eq!(memory.pointer(8).unwrap(), Some(8));
        assert_eq!(memory.span(8, 4, 0).unwrap(), (8, 4));
        assert!(memory.span(0, 4, 0).is_err());
        assert!(memory.span(60, 8, 0).is_err());
    }

    #[test]
    fn publishes_watched_stores() {
        let mut memory = fresh_memory();
        memory
            .observe(&[QvmWriteRange {
                byte_offset: 0,
                byte_length: 16,
            }])
            .unwrap();
        let committed = memory.write_i32_le(4, 7).unwrap().expect("watched");
        assert_eq!(committed.sequence, 1);
        assert_eq!(committed.ranges[0].before, vec![0, 0, 0, 0]);
        assert_eq!(committed.ranges[0].after, vec![7, 0, 0, 0]);
        let unwatched = memory.write_i32_le(40, 1).unwrap();
        assert_eq!(unwatched, None);
    }

    #[test]
    fn strncpyz_pads_capacity() {
        let mut out = [0xffu8; 8];
        q_strncpyz(&mut out, "ab", 4).unwrap();
        assert_eq!(&out[..4], b"ab\0\0");
        assert!(q_strncpyz(&mut out, "ab", 9).is_err());
    }
}
