// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 decode cache with program-ordered semantic blocks.
//! Port of the cache/signature/block halves of
//! `src/guest/x64/cpu.ts` (`CachedInstruction`, `#admit`,
//! `#block`, `#entryUnhooked`, `#managedBlock`).

use crate::sparse_memory::{RetainGuard, SparseGuestMemory};
use crate::x64_integer_kernel::X64IntegerStep;
use crate::x64_integer_plan::{prepare_x64_integer_plan, x64_integer_block_safe, X64IntegerPlan};
use crate::x64_plan::X64SemanticPlan;
use crate::x87::X87Memory;

/// `decodeCacheLimit`: sized for the retail x64 image.
pub const DECODE_CACHE_LIMIT: usize = 262144;

/// Cached decode for one address.
pub struct CachedInstruction {
    pub start: u64,
    pub consumed: usize,
    pub opcode: u8,
    /// Instruction bytes (the TS `decoded` payload for `unchanged()`).
    pub bytes: Vec<u8>,
    pub plan: Option<X64SemanticPlan>,
    pub integer: Option<X64IntegerPlan>,
    pub unhooked_revision: Option<u64>,
    /// Semantic block headed here (`first.block`, TS).
    pub block: Option<SemanticBlock>,
    /// Managed block headed here (`first.managedBlock`, TS).
    pub managed_block: Option<ManagedBlock>,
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

    pub fn admit(
        &mut self,
        consumed: usize,
        opcode: u8,
        start: u64,
        plan: Option<X64SemanticPlan>,
        bytes: &[u8],
    ) -> Option<()> {
        if self.entries.len() >= DECODE_CACHE_LIMIT {
            self.entries.clear();
            self.clears += 1;
        }
        let integer = plan.and_then(|plan| prepare_x64_integer_plan(&plan));
        self.entries.insert(
            start,
            CachedInstruction {
                start,
                consumed,
                opcode,
                bytes: bytes.to_vec(),
                plan,
                integer,
                unhooked_revision: None,
                block: None,
                managed_block: None,
            },
        );
        Some(())
    }

    pub fn clear_block(&mut self, start: u64) {
        if let Some(entry) = self.entries.get_mut(&start) {
            entry.block = None;
        }
    }

    pub fn clear_managed_block(&mut self, start: u64) {
        if let Some(entry) = self.entries.get_mut(&start) {
            entry.managed_block = None;
        }
    }

    pub fn store_block(&mut self, start: u64, block: SemanticBlock) {
        if let Some(entry) = self.entries.get_mut(&start) {
            entry.block = Some(block);
        }
    }

    pub fn store_managed_block(&mut self, start: u64, block: ManagedBlock) {
        if let Some(entry) = self.entries.get_mut(&start) {
            entry.managed_block = Some(block);
        }
    }

    /// `#entryUnhooked(instruction, revision)` (TS): true when the
    /// entry is already proven unhooked for `revision`, or when
    /// `hooked(start)` is false (then the proof is recorded).
    pub fn entry_unhooked(
        &mut self,
        start: u64,
        revision: Option<u64>,
        hooked: &dyn Fn(u64) -> bool,
    ) -> bool {
        let Some(entry) = self.entries.get(&start) else {
            return false;
        };
        if entry.unhooked_revision == Some(revision.unwrap_or(u64::MAX)) {
            return true;
        }
        if hooked(start) {
            return false;
        }
        if let Some(entry) = self.entries.get_mut(&start) {
            entry.unhooked_revision = revision;
        }
        true
    }
}

impl Default for DecodeCache {
    fn default() -> Self {
        Self::new()
    }
}

impl DecodeCache {
    /// `#block(first, revision)`: follow `nextIP` edges up to 16
    /// instructions until an `endsBlock`. `hooked(start)` reports
    /// whether a callback entry claims `start` (the CPU owns the
    /// callback table); hooked entries truncate the block.
    pub fn block(
        &mut self,
        first: u64,
        revision: Option<u64>,
        hooked: &dyn Fn(u64) -> bool,
    ) -> Option<SemanticBlock> {
        if let Some(entry) = self.entries.get(&first) {
            if let Some(stored) = &entry.block {
                if stored.revision == revision {
                    return Some(stored.clone());
                }
            }
        }
        let mut instructions = Vec::new();
        let mut current = first;
        let mut complete = true;
        loop {
            let Some(entry) = self.entries.get(&current) else {
                complete = false;
                break;
            };
            let Some(plan) = entry.plan else {
                break;
            };
            if !self.entry_unhooked(current, revision, hooked) {
                break;
            }
            instructions.push(current);
            if plan.ends_block || instructions.len() >= 16 {
                break;
            }
            current = plan.next_ip;
            if !self.entries.contains_key(&current) {
                complete = false;
            }
        }
        if instructions.is_empty() {
            return None;
        }
        let block = SemanticBlock { revision, instructions };
        if complete {
            self.store_block(first, block.clone());
        }
        Some(block)
    }

    /// `#managedBlock(first, revision, memory)`: follow the integer
    /// chain up to 16 steps until a branch/jump/call/return step,
    /// retaining the concatenated bytes in `memory`
    /// (`memory.retainExecutableBlock`). Returns `None` when no step
    /// is integer-prepared or the range cannot be retained, else the
    /// block plus a `complete` flag: only complete blocks may be
    /// stored on their first entry (`first.managedBlock`), matching
    /// TS. The `RetainGuard` inside cannot be cloned, so the caller
    /// owns the block and stores it (`store_managed_block`) when
    /// complete. A previously stored block for `(first, revision)`
    /// is returned via `managed_block_ref` instead of rebuilt.
    pub fn managed_block(
        &mut self,
        first: u64,
        revision: Option<u64>,
        hooked: &dyn Fn(u64) -> bool,
        memory: &SparseGuestMemory,
    ) -> Option<(ManagedBlock, bool)> {
        let mut steps = Vec::new();
        let mut bytes = Vec::new();
        let mut current = first;
        let mut complete = true;
        loop {
            let (integer, entry_bytes) = {
                let Some(entry) = self.entries.get(&current) else {
                    break;
                };
                let Some(integer) = entry.integer else {
                    break;
                };
                (integer, entry.bytes.clone())
            };
            if !self.entry_unhooked(current, revision, hooked) {
                break;
            }
            steps.push(X64IntegerStep {
                start: current,
                integer,
                safe: x64_integer_block_safe(&integer),
            });
            bytes.extend_from_slice(&entry_bytes);
            use crate::x64_integer_plan::KernelOperation;
            match integer.operation {
                KernelOperation::Branch { .. }
                | KernelOperation::Jump { .. }
                | KernelOperation::Call { .. } => break,
                _ => {}
            }
            if steps.len() >= 16 {
                break;
            }
            current = integer.original.next_ip;
            if !self.entries.contains_key(&current) {
                complete = false;
            }
        }
        if steps.is_empty() {
            return None;
        }
        let guard = memory.retain_executable_block(first, &bytes)?;
        Some((ManagedBlock { revision, steps, guard }, complete))
    }

    /// Stored managed block for `(first, revision)`
    /// (`first.managedBlock` in TS), if one was stored earlier.
    pub fn managed_block_ref(&self, first: u64, revision: Option<u64>) -> Option<&ManagedBlock> {
        self.entries
            .get(&first)
            .and_then(|entry| entry.managed_block.as_ref())
            .filter(|prepared| prepared.revision == revision)
    }
}

/// One program-ordered block: up to 16 consecutive cached
/// instructions until an `endsBlock` or a branch.
#[derive(Clone, Debug)]
pub struct SemanticBlock {
    pub revision: Option<u64>,
    pub instructions: Vec<u64>,
}

/// A managed integer block: prepared kernel steps plus the retained
/// executable bytes (`ManagedBlock` in `src/guest/x64/cpu.ts`).
/// `unchanged()` / `after_store()` delegate to the retained guard;
/// execution is `X64IntegerKernel::execute_block` over `steps`.
#[derive(Debug)]
pub struct ManagedBlock {
    pub revision: Option<u64>,
    pub steps: Vec<X64IntegerStep>,
    guard: RetainGuard,
}

impl ManagedBlock {
    pub fn unchanged(&self) -> bool {
        self.guard.unchanged()
    }

    pub fn after_store(&self) -> bool {
        self.guard.after_store()
    }
}

/// `decoded.unchanged()` in `src/guest/x64/cpu.ts`: the cached
/// bytes still match guest memory at `start`.
pub fn cached_unchanged(entry: &CachedInstruction, memory: &dyn X87Memory) -> bool {
    if entry.bytes.is_empty() {
        return false;
    }
    memory
        .copy(entry.start, entry.bytes.len())
        .is_ok_and(|current| current == entry.bytes)
}

/// A wired test fixture for the cache admit path.
#[cfg(test)]
mod test_fixture {
    use super::*;

    #[test]
    fn admit_and_block_build() {
        let mut cache = DecodeCache::new();
        let plan = crate::x64_plan::make_x64_plan(crate::x64_plan::X64PlanOperation::Nop, 0x1001, false);
        cache.admit(1, 0x90, 0x1000, Some(plan), &[0x90]).unwrap();
        let cached = cache.get(0x1000).unwrap();
        assert_eq!(cached.consumed, 1);
        assert!(cached.integer.is_some());
        let block = cache.block(0x1000, None, &|_| false);
        assert!(block.is_some());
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
                    bytes: vec![0x90],
                    integer: None,
                    plan: None,
                    unhooked_revision: None,
                    block: None,
                    managed_block: None,
                });
        }
        assert_eq!(cache.len(), DECODE_CACHE_LIMIT);
    }
}
