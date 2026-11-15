// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game memory pool. Port of `content/q3/base/game/memory.ts`
//! (`g_mem.c`): 256KB module-owned static storage, 32-byte
//! alignment, allocation slices with retained string tails, and
//! SaveReader-based allocation/pool capture.

use base64::Engine;
use quake_persistence::save_value::SaveReader;

pub const GAME_MEMORY_BYTES: usize = 256 * 1024;

/// A source pointer into the game pool; string reads can reach
/// retained allocation tails.
pub struct GameMemoryAllocation {
    /// Offset into the pool (the TS `byteOffset`).
    pub offset: usize,
    pub length: usize,
}

impl GameMemoryAllocation {
    pub fn read_string(&self, pool: &[u8]) -> String {
        let remaining = &pool[self.offset.min(pool.len())..];
        let end = remaining
            .iter()
            .position(|byte| *byte == 0)
            .expect("Game string reads beyond the source memory pool");
        remaining[..end].iter().map(|byte| *byte as char).collect()
    }

    pub fn write_string(&self, pool: &mut [u8], value: &str) {
        let bytes = value.as_bytes();
        if bytes.len() + 1 > self.length {
            panic!("Game string exceeds its source allocation");
        }
        for (index, byte) in bytes.iter().enumerate() {
            if *byte == 0 {
                panic!("Game strings require non-NUL source bytes");
            }
            pool[self.offset + index] = *byte;
        }
        pool[self.offset + bytes.len()] = 0;
    }
}

/// Module-owned static storage. `initialize` rewinds it without
/// clearing former bytes.
pub struct GameMemory {
    pool: Vec<u8>,
    alloc_point: usize,
}

impl GameMemory {
    pub fn new() -> Self {
        GameMemory {
            pool: vec![0; GAME_MEMORY_BYTES],
            alloc_point: 0,
        }
    }

    pub fn allocated_bytes(&self) -> usize {
        self.alloc_point
    }

    pub fn capture_allocation(&self, allocation: &GameMemoryAllocation) -> serde_json::Value {
        serde_json::json!({
            "offset": allocation.offset,
            "length": allocation.length,
        })
    }

    pub fn restore_allocation(
        &self,
        value: &serde_json::Value,
    ) -> Result<GameMemoryAllocation, String> {
        let reader = SaveReader::with_path(value, "q3.memory.pointer");
        let offset_cell = reader.field("offset").map_err(|e| e.to_string())?;
        let offset = offset_cell.integer(0).map_err(|e| e.to_string())? as usize;
        let length_cell = reader.field("length").map_err(|e| e.to_string())?;
        let length = length_cell.integer(0).map_err(|e| e.to_string())? as usize;
        if offset > self.pool.len() || length > self.pool.len() - offset {
            return Err("allocation outside game pool".to_string());
        }
        Ok(GameMemoryAllocation { offset, length })
    }

    pub fn capture_save_state(&self) -> serde_json::Value {
        serde_json::json!({
            "pool": format!(
                "bytes:{}",
                base64::engine::general_purpose::STANDARD.encode(&self.pool)
            ),
            "allocPoint": self.alloc_point,
        })
    }

    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "q3.memory");
        let bytes: Vec<u8> = reader
            .field("pool")
            .map_err(|e| e.to_string())?
            .bytes()
            .map_err(|e| e.to_string())?
            .to_vec();
        let point = reader
            .field("allocPoint")
            .map_err(|e| e.to_string())?
            .integer(0)
            .map_err(|e| e.to_string())? as usize;
        if bytes.len() != GAME_MEMORY_BYTES || point > GAME_MEMORY_BYTES || point % 32 != 0 {
            return Err("invalid module memory extent".to_string());
        }
        self.pool = bytes;
        self.alloc_point = point;
        Ok(())
    }

    pub fn allocate(
        &mut self,
        size: i32,
        debug_print: Option<&dyn Fn(&str)>,
    ) -> GameMemoryAllocation {
        if size < 0 {
            panic!("G_Alloc requires a nonnegative source int size");
        }
        let size = size as usize;
        let aligned = (size + 31) & !31;
        if let Some(print) = debug_print {
            print(&format!(
                "G_Alloc of {} bytes ({} left)\n",
                size,
                (GAME_MEMORY_BYTES as i64 - self.alloc_point as i64 - aligned as i64) as i64
            ));
        }
        if self.alloc_point + size > GAME_MEMORY_BYTES {
            panic!("drop: G_Alloc: failed on allocation of {} bytes\n", size);
        }
        let allocation = GameMemoryAllocation {
            offset: self.alloc_point,
            length: size,
        };
        self.alloc_point += aligned;
        allocation
    }

    pub fn write_allocation(&mut self, allocation: &GameMemoryAllocation, value: &str) {
        allocation.write_string(&mut self.pool, value);
    }

    pub fn read_allocation(&self, allocation: &GameMemoryAllocation) -> String {
        allocation.read_string(&self.pool)
    }

    pub fn initialize(&mut self) {
        self.alloc_point = 0;
    }

    pub fn status(&self, print: &dyn Fn(&str)) {
        print(&format!(
            "Game memory status: {} out of {} bytes allocated\n",
            self.alloc_point, GAME_MEMORY_BYTES
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    fn silent(_text: &str) {}

    #[test]
    fn alloc_aligns_and_strings() {
        let print = silent;
        let mut memory = GameMemory::new();
        let a = memory.allocate(8, None);
        assert_eq!(a.offset, 0);
        assert_eq!(a.length, 8);
        assert_eq!(memory.allocated_bytes(), 32);
        let b = memory.allocate(100, None);
        assert_eq!(b.offset, 32);
        assert_eq!(memory.allocated_bytes(), 32 + 128);
        a.write_string(&mut memory.pool, "hello");
        assert_eq!(a.read_string(&memory.pool), "hello");
        let captured = memory.capture_allocation(&b);
        assert_eq!(captured["offset"], 32);
        assert_eq!(captured["length"], 100);
        let restored = memory.restore_allocation(&captured).expect("restore");
        assert_eq!(restored.offset, 32);
    }

    #[test]
    fn save_roundtrip() {
        let print = silent;
        let mut memory = GameMemory::new();
        let a = memory.allocate(8, None);
        a.write_string(&mut memory.pool, "abc");
        let saved = memory.capture_save_state();
        let mut next = GameMemory::new();
        next.restore_save_state(&saved).expect("restore");
        assert_eq!(next.allocated_bytes(), 32);
        let back: GameMemoryAllocation = next
            .restore_allocation(&next.capture_allocation(&GameMemoryAllocation {
                offset: 0,
                length: 4,
            }))
            .expect("restore");
        assert_eq!(back.read_string(&next.pool), "abc");
    }
}
