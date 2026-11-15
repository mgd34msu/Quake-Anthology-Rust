// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game-module memory view.
//! Port of `src/compat/qvm/game-memory.ts` (`Q3GameMemory`): the
//! pointer-argument surface over one allocation that the server-game
//! traps read and write. Writes go through [`QvmMemory`] so watched
//! stores publish [`QvmCommittedWrite`] events.

use crate::qvm_memory::{q_strncpyz, QvmCommittedWrite, QvmMemory, QvmWriteRange};
use quake_contracts::math::Vec3;

/// Owned adapter over one QVM allocation.
pub struct GameMemory {
    memory: QvmMemory,
}

fn check_range(bytes_len: usize, offset: usize, length: usize) -> Result<(), String> {
    if offset.checked_add(length).is_none_or(|end| end > bytes_len) {
        return Err(format!(
            "QVM memory range {offset}..{} exceeds the {}-byte allocation",
            offset.saturating_add(length),
            bytes_len
        ));
    }
    Ok(())
}

impl GameMemory {
    pub fn new(memory: QvmMemory) -> Self {
        Self { memory }
    }

    pub fn memory(&self) -> &QvmMemory {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut QvmMemory {
        &mut self.memory
    }

    pub fn allocation_len(&self) -> usize {
        self.memory.bytes().len()
    }

    /// Nonnull pointer to its readable range start; null for 0.
    pub fn pointer(&self, pointer: i32) -> Result<Option<usize>, String> {
        self.memory.pointer(pointer)
    }

    /// Flat address named by a nonnull pointer, else null.
    pub fn address(&self, pointer: i32) -> Result<Option<usize>, String> {
        self.pointer(pointer)
    }

    /// Pointer word for a flat address; null address becomes 0.
    pub fn pointer_word(&self, address: Option<usize>) -> i32 {
        address.map_or(0, |offset| offset as i32)
    }

    /// Live span of an exact range; ranges leaving the allocation throw.
    pub fn span(&self, pointer: i32, length: usize, relative: usize) -> Result<(usize, usize), String> {
        self.memory.span(pointer, length, relative)
    }

    /// Live view by flat address; ranges leaving the allocation throw.
    pub fn view_at(&self, address: usize, length: usize) -> Result<(), String> {
        check_range(self.allocation_len(), address, length)
    }

    pub fn read_i32(&self, offset: usize) -> Result<i32, String> {
        check_range(self.allocation_len(), offset, 4)?;
        Ok(i32::from_le_bytes(
            self.memory.bytes()[offset..offset + 4]
                .try_into()
                .unwrap(),
        ))
    }

    pub fn read_f32(&self, offset: usize) -> Result<f32, String> {
        check_range(self.allocation_len(), offset, 4)?;
        Ok(f32::from_le_bytes(
            self.memory.bytes()[offset..offset + 4]
                .try_into()
                .unwrap(),
        ))
    }

    pub fn read_vec3(&self, offset: usize) -> Result<Vec3, String> {
        check_range(self.allocation_len(), offset, 12)?;
        Ok(Vec3 {
            x: self.read_f32(offset)?,
            y: self.read_f32(offset + 4)?,
            z: self.read_f32(offset + 8)?,
        })
    }

    pub fn write_i32(&mut self, offset: usize, value: i32) -> Result<Option<QvmCommittedWrite>, String> {
        check_range(self.allocation_len(), offset, 4)?;
        self.memory.write_i32_le(offset, value)
    }

    pub fn write_f32(&mut self, offset: usize, value: f32) -> Result<Option<QvmCommittedWrite>, String> {
        check_range(self.allocation_len(), offset, 4)?;
        self.memory
            .write_u32_le(offset, value.to_bits())
    }

    pub fn write_vec3(&mut self, offset: usize, value: Vec3) -> Result<Option<QvmCommittedWrite>, String> {
        check_range(self.allocation_len(), offset, 12)?;
        let mut bytes = [0u8; 12];
        bytes[0..4].copy_from_slice(&value.x.to_le_bytes());
        bytes[4..8].copy_from_slice(&value.y.to_le_bytes());
        bytes[8..12].copy_from_slice(&value.z.to_le_bytes());
        self.memory.write_bytes(offset, &bytes)
    }

    pub fn copy_bytes(&self, offset: usize, length: usize) -> Result<Vec<u8>, String> {
        check_range(self.allocation_len(), offset, length)?;
        Ok(self.memory.bytes()[offset..offset + length].to_vec())
    }

    /// `Q_strncpyz` AT a pointer.
    pub fn write_string(
        &mut self,
        pointer: i32,
        text: &str,
        capacity: usize,
    ) -> Result<Option<QvmCommittedWrite>, String> {
        let Some(start) = self.pointer(pointer)? else {
            return Err("QVM string requires a nonnull pointer".to_string());
        };
        check_range(self.allocation_len(), start, capacity)?;
        let mut destination = vec![0xFFu8; capacity];
        q_strncpyz(&mut destination, text, capacity)?;
        self.memory.write_bytes(start, &destination)
    }

    pub fn read_string(&self, pointer: i32) -> Result<String, String> {
        self.memory.read_string(pointer)
    }

    pub fn observe(&mut self, ranges: &[QvmWriteRange]) -> Result<(), String> {
        self.memory.observe(ranges)
    }

    /// Restore an exact copy of a borrowed byte range.
    pub fn write_bytes(&mut self, offset: usize, data: &[u8]) -> Result<Option<QvmCommittedWrite>, String> {
        check_range(self.allocation_len(), offset, data.len())?;
        self.memory.write_bytes(offset, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> GameMemory {
        GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap())
    }

    #[test]
    fn pointer_words_round_trip() {
        let mut game = game();
        assert_eq!(game.pointer(0).unwrap(), None);
        assert_eq!(game.address(16).unwrap(), Some(16));
        assert_eq!(game.pointer_word(Some(16)), 16);
        assert_eq!(game.pointer_word(None), 0);
        game.write_i32(32, -7).unwrap();
        assert_eq!(game.read_i32(32).unwrap(), -7);
        game.write_f32(40, 1.5).unwrap();
        assert_eq!(game.read_f32(40).unwrap(), 1.5);
        let vector = game.read_vec3(48).unwrap();
        assert_eq!(vector, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        game.write_vec3(48, Vec3 { x: 1.0, y: 2.0, z: 3.0 }).unwrap();
        assert_eq!(game.read_vec3(48).unwrap(), Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        assert!(game.view_at(65534, 4).is_err());
        assert!(game.read_i32(65533).is_err());
    }

    #[test]
    fn string_writes_terminate_and_zero_pad() {
        let mut game = game();
        game.write_string(100, "q3", 8).unwrap();
        assert_eq!(game.read_string(100).unwrap(), "q3");
        let bytes = game.copy_bytes(100, 8).unwrap();
        assert_eq!(&bytes[..4], b"q3\0\0");
        assert!(game.write_string(65530, "toolong", 8).is_err());
        assert!(game.write_string(0, "null", 8).is_err());
    }
}
