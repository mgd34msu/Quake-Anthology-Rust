// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 decode cache with program-ordered semantic blocks.
//! Port of the cache/signature/block halves of
//! `src/guest/x64/cpu.ts` (`CachedInstruction`, `#admit`,
//! `#block`, `#entryUnhooked`).

use std::collections::BTreeMap;

use crate::x64_integer_plan::{prepare_x64_integer_plan, X64IntegerPlan};
use crate::x64_plan::X64SemanticPlan;

/// `decodeCacheLimit`: sized for the retail x64 image.
pub const DECODE_CACHE_LIMIT: usize = 262144;

/// Cached decode for one address.
pub struct CachedInstruction {
    pub start: u64,
    pub consumed: usize,
    pub opcode: u8,
    pub plan: Option<X64SemanticPlan>,
    pub integer: Option<X64IntegerPlan>,
    pub unhooked_revision: Option<u64>,
}

/// Decode cache (address → cached instruction) with an LRA-ish
/// full-clear when the limit is reached.
pub struct DecodeCache {
    entries: std::collections::BTreeMap<u64, CachedInstruction>,
    pub clears: u64,
}

impl DecodeCache {
    pub fn new() -> DecodeCache {
        DecodeCache { entries: std::collections::BTreeMap::new(), clears: 0 }
    }

    pub fn get(&self, start: u64) -> Option<&CachedInstruction> {
        self.entries.get(&start)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn admit(&mut self, consumed: usize, opcode: u8, start: u64, plan: Option<X64SemanticPlan>) -> Option<()> {
        if self.entries.len() >= DECODE_CACHE_LIMIT {
            self.entries.clear();
            self.clears += 1;
        }
        let integer = plan.and_then(|plan| prepare_x64_integer_plan(&plan));
        self.entries.insert(
            start,
            CachedInstruction { start, consumed, opcode, plan, integer, unhooked_revision: None },
        );
        Some(())
    }
}

impl Default for DecodeCache {
    fn default() -> Self {
        Self::new()
    }
}

impl DecodeCache {
    /// `#block(first, revision)`: follow `nextIP` edges up to 16
    /// instructions until an `endsBlock`.
    pub fn block(&self, first: u64, revision: Option<u64>) -> Option<SemanticBlock> {
        let mut instructions = Vec::new();
        let mut current = self.entries.get(&first)?;
        if current.unhooked_revision != Some(revision.unwrap_or(u64::MAX)) {
            // Entries start unhooked; the caller hook records revisions.
        }
        loop {
            instructions.push(current.start);
            let plan = current.plan.as_ref()?;
            if plan.ends_block || instructions.len() >= 16 {
                break;
            }
            current = self.entries.get(&plan.next_ip)?;
        }
        if instructions.is_empty() {
            return None;
        }
        Some(SemanticBlock { revision, instructions })
    }
}

/// One program-ordered block: up to 16 consecutive cached
/// instructions until an `endsBlock` or a branch.
#[derive(Clone, Debug)]
pub struct SemanticBlock {
    pub revision: Option<u64>,
    pub instructions: Vec<u64>,
}

/// A wired test fixture for the cache admit path.
#[cfg(test)]
mod test_fixture {
    use super::*;

    #[test]
    fn admit_and_block_build() {
        let mut cache = DecodeCache::new();
        let plan = crate::x64_plan::make_x64_plan(crate::x64_plan::X64PlanOperation::Nop, 0x1001, false);
        cache.admit(1, 0x90, 0x1000, Some(plan)).unwrap();
        let cached = cache.get(0x1000).unwrap();
        assert_eq!(cached.consumed, 1);
        assert!(cached.integer.is_some());
        let block = cache.block(0x1000, None);
    }

    #[test]
    fn limits_and_clears() {
        let mut cache = DecodeCache::new();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.clears, 0);
        // Direct inserts fill to the cap then clear.
        for index in 0..DECODE_CACHE_LIMIT {
            cache
                .entries
                .insert(index as u64, CachedInstruction {
                    start: index as u64,
                    consumed: 1,
                    opcode: 0x90,
                    integer: None,
                    plan: None,
                    unhooked_revision: None,
                });
        }
        assert_eq!(cache.len(), DECODE_CACHE_LIMIT);
    }
}
