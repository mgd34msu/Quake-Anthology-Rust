// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 zone allocation shape (`world/collision/q3/allocation.ts`).
//!
//! The TS module is a single interface:
//! `interface ZoneAllocation { readonly bytes: Uint8Array }`
//! with the `CollisionWindingMemory` host (`allocate`/`free`) in
//! `polylib.ts`. This file ports that allocation shape plus the
//! winding-size bound the polylib library enforces when it
//! allocates through the memory host.

/// The winding allocation size bound from `polylib.ts`:
/// `points > (0x7fffffff - 4) / 12` faults.
pub const MAX_WINDING_POINTS: usize = ((0x7fff_ffffusize - 4) / 12) as usize;

/// Allocation bytes for `points` winding vertices: 4-byte count
/// plus 12 bytes (`vec3`) per point, as in `polylib.ts`.
pub fn winding_allocation_size(points: usize) -> Option<usize> {
    if points > MAX_WINDING_POINTS {
        return None;
    }
    Some(4 + points * 12)
}

/// Zone allocation: the `bytes` array shared with the winding
/// library. Zero-filled on allocation, as in `polylib.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneAllocation {
    pub bytes: Vec<u8>,
}

impl ZoneAllocation {
    /// Allocates `size` zeroed bytes (`new Uint8Array(size)`).
    pub fn new(size: usize) -> Self {
        Self {
            bytes: vec![0u8; size],
        }
    }

    /// Current allocation length in bytes.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// True when the allocation holds no bytes.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Zeroes the whole allocation (`allocation.bytes.fill(0)`).
    pub fn fill_zero(&mut self) {
        for byte in &mut self.bytes {
            *byte = 0;
        }
    }

    /// Borrow the allocation bytes.
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes
    }
}

impl ZoneAllocation {
    /// Winding allocation for `points` points; `None` when the
    /// polylib size bound rejects it
    /// (`"Invalid winding allocation size"`).
    pub fn for_winding_points(points: usize) -> Option<Self> {
        winding_allocation_size(points).map(Self::new)
    }
}

/// `CollisionWindingMemory` in `world/collision/q3/polylib.ts`:
/// the host hook the winding library allocates through.
pub trait WindingMemory {
    fn allocate(&mut self, bytes: usize) -> ZoneAllocation;
    fn free(&mut self, allocation: ZoneAllocation);
}

/// Heap-backed `WindingMemory`: every allocation is its own
/// `Vec<u8>`; `free` drops it.
#[derive(Clone, Debug, Default)]
pub struct HeapWindingMemory;

impl WindingMemory for HeapWindingMemory {
    fn allocate(&mut self, bytes: usize) -> ZoneAllocation {
        ZoneAllocation::new(bytes)
    }

    fn free(&mut self, _allocation: ZoneAllocation) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winding_sizes_match_polylib() {
        assert_eq!(winding_allocation_size(0), Some(4));
        assert_eq!(winding_allocation_size(4), Some(4 + 4 * 12));
        assert_eq!(winding_allocation_size(MAX_WINDING_POINTS).is_some(), true);
        assert_eq!(winding_allocation_size(MAX_WINDING_POINTS + 1), None);
        let allocation = ZoneAllocation::for_winding_points(4).unwrap();
        assert_eq!(allocation.len(), 4 + 4 * 12);
    }

    #[test]
    fn allocations_are_zeroed_and_refillable() {
        let mut allocation = ZoneAllocation::new(8);
        assert_eq!(allocation.len(), 8);
        assert!(!allocation.is_empty());
        assert_eq!(allocation.as_slice(), &[0u8; 8]);
        allocation.bytes[0] = 0xff;
        allocation.fill_zero();
        assert_eq!(allocation.as_slice(), &[0u8; 8]);
        assert!(ZoneAllocation::new(0).is_empty());
    }

    #[test]
    fn heap_memory_roundtrip() {
        let mut memory = HeapWindingMemory;
        let allocation = memory.allocate(16);
        assert_eq!(allocation.len(), 16);
        assert_eq!(allocation.as_slice(), &[0u8; 16]);
        memory.free(allocation);
        memory.free(ZoneAllocation::new(0));
    }
}
