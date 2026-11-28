// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 memory/save kernels. Pure core of
//! `src/content/q3/base/game/memory.ts` plus the save-callback/level field
//! counts: pool size, alignment, string rules, callback families.

pub const GAME_MEMORY_BYTES: i32 = 256 * 1024;
pub const ALLOC_ALIGNMENT: i32 = 32;
pub const CALLBACK_FAMILIES: usize = 7;
pub const ENTITY_SLOT_LIMIT: i32 = 1023;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// Allocation alignment: round up to 32, mask off low bits.
pub fn align_size(size: i32) -> i32 {
    (size.wrapping_add(31)) & !31
}

/// Whether an allocation request is a valid int32 size.
pub fn alloc_size_valid(size: f64) -> bool {
    size.fract() == 0.0 && (0.0..=2147483647.0).contains(&size)
}

/// AllocPoint advance with overflow drop.
pub fn alloc_advance(point: i32, aligned: i32) -> Option<i32> {
    let next = point.wrapping_add(aligned);
    if !(0..=GAME_MEMORY_BYTES).contains(&next) {
        None
    } else {
        Some(next)
    }
}

/// AllocPoint validation from a save: within the pool, 32-aligned.
pub fn valid_alloc_point(point: i32) -> bool {
    (0..=GAME_MEMORY_BYTES).contains(&point) && point % 32 == 0
}

/// Write-string validity: non-NUL bytes within an allocation.
pub fn write_string_valid(value: &str, allocation: usize) -> bool {
    value.chars().all(|c| c != '\0' && (c as u32) <= 255) && value.len() < allocation
}

/// Read-string extent: NUL must exist inside the allocation.
pub fn read_string_end(bytes: &[u8]) -> Option<usize> {
    bytes.iter().position(|byte| *byte == 0)
}

/// Entity slot validity for module saves.
pub fn valid_entity_slot(slot: i32) -> bool {
    (0..=ENTITY_SLOT_LIMIT).contains(&slot)
}
