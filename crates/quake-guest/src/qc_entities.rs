// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC entity store (`QcEntityMemory` in `compat/qc/memory.ts`):
//! fixed-stride edict rows with per-entity word fields.
//!
//! The actor/cell coupling (world/`SessionActorRegistry` ownership) is a
//! separate phase: this store is the raw layout backing `entities.slot`,
//! `entities.reference`, and the `find`/`next` builtins (free-slot checks
//! are a caller-supplied hook on the builtin registry).

/// Entity row layout (`QcEntityLayout`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QcEntityLayout {
    pub stride_bytes: u64,
    pub variables_offset_bytes: u64,
    pub field_words: u64,
}

/// `QcEntityMemory`.
#[derive(Debug, Clone)]
pub struct QcEntityMemory {
    bytes: Vec<u8>,
    capacity: usize,
    current_count: usize,
    stride_bytes: usize,
    variables_offset_bytes: usize,
    field_words: usize,
}

type Result<T> = std::result::Result<T, String>;

impl QcEntityMemory {
    /// `new(layout, capacity, count)` (`RangeError` on bad values).
    pub fn new(layout: QcEntityLayout, capacity: usize, count: usize) -> Result<Self> {
        if capacity < 1
            || count < 1
            || count > capacity
            || layout.stride_bytes == 0
            || !layout.stride_bytes.is_multiple_of(4)
            || !layout.variables_offset_bytes.is_multiple_of(4)
            || layout.field_words == 0
            || layout.variables_offset_bytes + layout.field_words * 4 > layout.stride_bytes
            || (capacity as u64) * layout.stride_bytes > 0x7fff_ffffu64
        {
            return Err("Invalid QC entity layout/capacity".to_string());
        }
        Ok(Self {
            bytes: vec![0u8; capacity * layout.stride_bytes as usize],
            capacity,
            current_count: count,
            stride_bytes: layout.stride_bytes as usize,
            variables_offset_bytes: layout.variables_offset_bytes as usize,
            field_words: layout.field_words as usize,
        })
    }

    pub fn layout(&self) -> QcEntityLayout {
        QcEntityLayout {
            stride_bytes: self.stride_bytes as u64,
            variables_offset_bytes: self.variables_offset_bytes as u64,
            field_words: self.field_words as u64,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn count(&self) -> usize {
        self.current_count
    }

    pub fn set_count(&mut self, count: usize) -> Result<()> {
        if count < 1 || count > self.capacity {
            return Err("Invalid QC entity count".to_string());
        }
        self.current_count = count;
        Ok(())
    }

    fn check_slot(&self, slot: usize) -> Result<()> {
        if slot >= self.current_count {
            return Err(format!("invalid entity slot {slot}"));
        }
        Ok(())
    }

    /// `reference(slot)`: `slot * strideBytes`.
    pub fn reference(&self, slot: usize) -> Result<usize> {
        self.check_slot(slot)?;
        Ok(slot * self.stride_bytes)
    }

    /// `slot(reference)`: inverse of `reference` (reference must be
    /// stride-aligned and in range).
    pub fn slot(&self, reference: i64) -> Result<usize> {
        if reference < 0 || !(reference as usize).is_multiple_of(self.stride_bytes) {
            return Err(format!("invalid entity reference {reference}"));
        }
        let slot = reference as usize / self.stride_bytes;
        self.check_slot(slot)?;
        Ok(slot)
    }

    fn slot_row(&self, slot: usize) -> Result<usize> {
        self.check_slot(slot)?;
        Ok(slot * self.stride_bytes + self.variables_offset_bytes)
    }

    fn check_word(&self, field: usize) -> Result<()> {
        if field >= self.field_words {
            return Err(format!(
                "word {field} outside {}-word storage",
                self.field_words
            ));
        }
        Ok(())
    }

    /// Field word read at `(reference, field)`.
    pub fn read_int(&self, reference: i64, field: u64) -> Result<i32> {
        let slot = self.slot(reference)?;
        self.check_word(field as usize)?;
        let offset = self.slot_row(slot)? + field as usize * 4;
        Ok(i32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ]))
    }

    /// Field float read at `(reference, field)`.
    pub fn read_float(&self, reference: i64, field: u64) -> Result<f32> {
        self.read_int(reference, field)
            .map(|bits| f32::from_bits(bits as u32))
    }

    /// Field vector read at `(reference, field)`.
    pub fn read_vector(&self, reference: i64, field: u64) -> Result<[f32; 3]> {
        Ok([
            self.read_float(reference, field)?,
            self.read_float(reference, field + 1)?,
            self.read_float(reference, field + 2)?,
        ])
    }

    /// Field word write at `(reference, field)`.
    pub fn write_int(&mut self, reference: i64, field: u64, value: i32) -> Result<()> {
        let slot = self.slot(reference)?;
        self.check_word(field as usize)?;
        let offset = self.slot_row(slot)? + field as usize * 4;
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// Field float write at `(reference, field)`.
    pub fn write_float(&mut self, reference: i64, field: u64, value: f32) -> Result<()> {
        self.write_int(reference, field, value.to_bits() as i32)
    }

    /// Field vector write at `(reference, field)`.
    pub fn write_vector(&mut self, reference: i64, field: u64, value: [f32; 3]) -> Result<()> {
        for (index, component) in value.iter().enumerate() {
            self.write_float(reference, field + index as u64, *component)?;
        }
        Ok(())
    }

    /// `pointer(reference, field)`: absolute byte position.
    pub fn pointer(&self, reference: i64, field: u64) -> Result<usize> {
        self.slot(reference)?;
        if field as usize >= self.field_words {
            return Err(format!("invalid field offset {field}"));
        }
        Ok(reference as usize + self.variables_offset_bytes + field as usize * 4)
    }

    /// `resolvePointer(pointer, words)`: (slot, field-word) of a pointer.
    pub fn resolve_pointer(&self, pointer: u64, words: usize) -> Result<(usize, usize)> {
        if !pointer.is_multiple_of(4) {
            return Err(format!("invalid entity pointer {pointer}"));
        }
        let slot = (pointer / self.stride_bytes as u64) as usize;
        let raw = ((pointer as usize % self.stride_bytes) as i64
            - self.variables_offset_bytes as i64)
            / 4;
        if raw < 0 || (raw as usize) + words > self.field_words {
            return Err(format!(
                "pointer {pointer} does not address entity variables"
            ));
        }
        self.check_slot(slot)?;
        Ok((slot, raw as usize))
    }

    /// `restore(bytes, count)`: checkpoint restore (capacity-checked).
    pub fn restore(&mut self, bytes: &[u8], count: usize) -> Result<()> {
        if bytes.len() != self.bytes.len() {
            return Err("entity checkpoint capacity mismatch".to_string());
        }
        self.set_count(count)?;
        self.bytes.copy_from_slice(bytes);
        Ok(())
    }

    /// The full backing bytes (checkpoints).
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Mutable backing bytes (host metadata fields in the source prefix).
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    /// `at(slot)`: the slot's field-words view (`QcWords` in TS).
    pub fn at(&mut self, slot: usize) -> Result<QcSlotWords<'_>> {
        let offset = self.slot_row(slot)?;
        let store = &mut self.bytes;
        Ok(QcSlotWords {
            bytes: &mut store[offset..offset + self.field_words * 4],
        })
    }
}

/// Per-slot field-words view (`QcWords` in `memory.ts`): word-indexed
/// int/float/vector access over one entity row's variables region.
pub struct QcSlotWords<'a> {
    bytes: &'a mut [u8],
}

impl QcSlotWords<'_> {
    /// Word count of the view (`QcWords.length`).
    pub fn length(&self) -> usize {
        self.bytes.len() / 4
    }

    fn word_offset(&self, word: usize) -> Result<usize> {
        if word >= self.length() {
            return Err(format!(
                "word {word} outside {}-word storage",
                self.length()
            ));
        }
        Ok(word * 4)
    }

    /// `int(word)`.
    pub fn int(&self, word: usize) -> Result<i32> {
        let offset = self.word_offset(word)?;
        Ok(i32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ]))
    }

    /// `float(word)`.
    pub fn float(&self, word: usize) -> Result<f32> {
        self.int(word).map(|bits| f32::from_bits(bits as u32))
    }

    /// `setInt(word, value)`.
    pub fn set_int(&mut self, word: usize, value: i32) -> Result<()> {
        let offset = self.word_offset(word)?;
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// `setFloat(word, value)`.
    pub fn set_float(&mut self, word: usize, value: f32) -> Result<()> {
        self.set_int(word, value.to_bits() as i32)
    }

    /// `vector(word)`.
    pub fn vector(&self, word: usize) -> Result<[f32; 3]> {
        Ok([
            self.float(word)?,
            self.float(word + 1)?,
            self.float(word + 2)?,
        ])
    }

    /// `setVector(word, value)`.
    pub fn set_vector(&mut self, word: usize, value: [f32; 3]) -> Result<()> {
        for (index, component) in value.iter().enumerate() {
            self.set_float(word + index, *component)?;
        }
        Ok(())
    }

    /// The view bytes (`QcWords.bytes`, e.g. `initialize` zero-fill).
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> QcEntityMemory {
        QcEntityMemory::new(
            QcEntityLayout {
                stride_bytes: 1024,
                variables_offset_bytes: 96,
                field_words: 32,
            },
            4,
            4,
        )
        .expect("layout valid")
    }

    #[test]
    fn slot_words_alias_row_variables() {
        let mut store = store();
        let mut words = store.at(2).expect("slot valid");
        assert_eq!(words.length(), 32);
        words.set_int(5, -77).expect("word valid");
        words.set_float(6, 1.5).expect("word valid");
        words.set_vector(7, [1.0, 2.0, 3.0]).expect("vector valid");
        assert_eq!(words.int(5).expect("read"), -77);
        assert_eq!(words.float(6).expect("read"), 1.5);
        assert_eq!(words.vector(7).expect("vector valid"), [1.0, 2.0, 3.0]);
        // Writes alias the entity store: word 5 is row 2, offset 96 + 5*4.
        assert_eq!(store.read_int(2 * 1024, 5).expect("field valid"), -77);
    }

    #[test]
    fn slot_words_report_out_of_bounds() {
        let mut store = store();
        let mut words = store.at(0).expect("slot valid");
        assert_eq!(
            words.int(32).expect_err("too far"),
            "word 32 outside 32-word storage"
        );
        assert_eq!(
            words.set_float(33, 1.0).expect_err("too far"),
            "word 33 outside 32-word storage"
        );
        assert_eq!(
            words.vector(31).expect_err("vector overruns"),
            "word 32 outside 32-word storage"
        );
    }

    #[test]
    fn slot_words_require_valid_slot() {
        let mut store = store();
        assert!(store.at(4).is_err(), "past count");
        assert_eq!(
            store.at(4).err().expect("error message"),
            "invalid entity slot 4"
        );
    }
}
