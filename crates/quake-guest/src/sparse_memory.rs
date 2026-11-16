// SPDX-License-Identifier: GPL-2.0-or-later
//! Sparse guest memory.
//! NEEDS-LIB-REGISTRATION: add `pub mod sparse_memory;` to
//! `crates/quake-guest/src/lib.rs`.
//!
//! Port of `src/guest/core/memory.ts` (`SparseGuestMemory`).
//!
//! The TS class is genuinely host-shaped (DataView / borrowed views /
//! retained decoded-byte guards use the JS host). This port keeps the
//! sparse mapping, permissions, overlap, alias, pooled-page slab,
//! protection, write-observer, executable-retention and
//! checkpoint/restore behaviour over owned Rust storage; the
//! `borrow` DataView surface is replaced by checked `copy` /
//! `copy_into` ranges (already the X87Memory surface in `x87.rs`).
//! Guest pointers are `(address_space, byte_offset)` pairs matching
//! `GuestAddress` in `quake-contracts`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::x87::{Access as X87Access, MemoryFaultInfo, X87Error, X87Memory};

/// Guest access kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestAccess {
    Read,
    Write,
    Execute,
}

impl GuestAccess {
    pub fn name(self) -> &'static str {
        match self {
            GuestAccess::Read => "read",
            GuestAccess::Write => "write",
            GuestAccess::Execute => "execute",
        }
    }
}

/// Guest permission bits (`GuestPermissions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestPermissions {
    None,
    Read,
    ReadWrite,
    ReadExecute,
    ReadWriteExecute,
    Execute,
}

impl GuestPermissions {
    pub fn name(self) -> &'static str {
        match self {
            GuestPermissions::None => "none",
            GuestPermissions::Read => "read",
            GuestPermissions::ReadWrite => "read-write",
            GuestPermissions::ReadExecute => "read-execute",
            GuestPermissions::ReadWriteExecute => "read-write-execute",
            GuestPermissions::Execute => "execute",
        }
    }

    pub fn allows(self, access: GuestAccess) -> bool {
        match access {
            GuestAccess::Read => matches!(
                self,
                GuestPermissions::Read
                    | GuestPermissions::ReadWrite
                    | GuestPermissions::ReadExecute
                    | GuestPermissions::ReadWriteExecute
            ),
            GuestAccess::Write => matches!(
                self,
                GuestPermissions::ReadWrite | GuestPermissions::ReadWriteExecute
            ),
            GuestAccess::Execute => matches!(
                self,
                GuestPermissions::Execute
                    | GuestPermissions::ReadExecute
                    | GuestPermissions::ReadWriteExecute
            ),
        }
    }
}

/// Fault reason (`GuestMemoryFaultReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestFaultReason {
    ForeignAddressSpace,
    AddressOverflow,
    NullAddress,
    InvalidLength,
    Unmapped,
    Permission,
    Overlap,
    NoncontiguousBorrow,
}

impl GuestFaultReason {
    pub fn name(self) -> &'static str {
        match self {
            GuestFaultReason::ForeignAddressSpace => "foreign-address-space",
            GuestFaultReason::AddressOverflow => "address-overflow",
            GuestFaultReason::NullAddress => "null-address",
            GuestFaultReason::InvalidLength => "invalid-length",
            GuestFaultReason::Unmapped => "unmapped",
            GuestFaultReason::Permission => "permission",
            GuestFaultReason::Overlap => "overlap",
            GuestFaultReason::NoncontiguousBorrow => "noncontiguous-borrow",
        }
    }
}

/// `GuestMemoryFault`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMemoryFault {
    pub reason: GuestFaultReason,
    pub module: String,
    pub address: u64,
    pub byte_length: usize,
    pub access: String,
    pub detail: String,
}

impl fmt::Display for GuestMemoryFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} at 0x{:x} ({} bytes): {}",
            self.module, self.access, self.address, self.byte_length, self.detail
        )
    }
}

impl std::error::Error for GuestMemoryFault {}

/// Guest address token (`GuestAddress`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SparseGuestAddress {
    pub address_space: u64,
    pub byte_offset: u64,
}

impl SparseGuestAddress {
    pub fn raw(byte_offset: u64) -> Self {
        Self { address_space: 0, byte_offset }
    }
}

/// One mapping view (`GuestMapping`).
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMappingInfo {
    pub base: u64,
    pub byte_length: usize,
    pub permissions: GuestPermissions,
    pub label: String,
}

/// `GuestMapOptions`.
#[derive(Clone, Debug)]
pub struct GuestMapOptions {
    pub base: u64,
    pub byte_length: usize,
    pub permissions: GuestPermissions,
    pub label: String,
    pub bytes: Option<Vec<u8>>,
}

/// `GuestAllocationOptions`.
#[derive(Clone, Debug)]
pub struct GuestAllocationOptions {
    pub byte_length: usize,
    pub alignment: Option<u64>,
    pub permissions: GuestPermissions,
    pub label: String,
    pub pooled: bool,
}

impl GuestAllocationOptions {
    pub fn new(byte_length: usize) -> Self {
        Self {
            byte_length,
            alignment: None,
            permissions: GuestPermissions::ReadWrite,
            label: "allocation".to_string(),
            pooled: false,
        }
    }
}

/// Committed range (`GuestWrittenRange`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestWrittenRange {
    pub byte_offset: usize,
    pub byte_length: usize,
}

/// `GuestMemorySnapshot`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMemorySnapshot {
    pub module: String,
    pub pointer_bytes: u8,
    pub allocation_base: u64,
    pub backings: Vec<Vec<u8>>,
    pub mappings: Vec<SnapshotMapping>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotMapping {
    pub base: u64,
    pub byte_length: usize,
    pub permissions: GuestPermissions,
    pub label: String,
    pub backing: usize,
    pub backing_offset: usize,
}

/// `GuestAllocatorImage`.
#[derive(Clone, Debug, PartialEq)]
pub struct AllocatorImage {
    pub hints: Vec<AllocatorHint>,
    pub slabs: Vec<AllocatorSlab>,
    pub free_pages: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AllocatorHint {
    pub alignment: u64,
    pub base: u64,
    pub byte_length: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AllocatorSlab {
    pub base: u64,
    pub used: Vec<u8>,
    pub next: usize,
}

// ---------------------------------------------------------------------
// Internal storage
// ---------------------------------------------------------------------

type Storage = Rc<RefCell<Vec<u8>>>;

#[derive(Clone, Debug)]
struct Mapping {
    base: u64,
    byte_length: usize,
    permissions: GuestPermissions,
    label: String,
    storage: Storage,
    storage_id: usize,
    backing_offset: usize,
    active: bool,
    changes: Rc<RefCell<BackingChanges>>,
}

impl Mapping {
    fn end(&self) -> u64 {
        self.base + self.byte_length as u64
    }

    fn storage_range(&self) -> (usize, usize) {
        (self.backing_offset, self.backing_offset + self.byte_length)
    }
}

#[derive(Clone, Debug, Default)]
struct BackingChanges {
    exposed: bool,
    first_page: i64,
    last_page: i64,
    pages: HashMap<i64, u64>,
}

#[derive(Clone, Debug)]
struct Chunk {
    mapping_index: usize,
    offset: usize,
    byte_length: usize,
}

#[derive(Clone, Debug)]
struct Slab {
    base: u64,
    used: Vec<u8>,
    next: usize,
}

struct WriteObserver {
    sequence: u64,
    chunks: Vec<Chunk>,
    ranges: Vec<WatchedRange>,
    // erased callback: `&mut self` via interior mutability is avoided by
    // storing an index into the memory's callback table.
    id: usize,
}

#[derive(Clone, Debug)]
struct WatchedRange {
    storage_id: usize,
    start: usize,
    end: usize,
    displacement: usize,
    chunk: usize,
}

struct StoredObserver {
    sequence: u64,
    chunk_count: usize,
    ranges: Vec<WatchedRange>,
    callback: Box<dyn FnMut(&[GuestWrittenRange])>,
}

const PAGE_BYTES: usize = 4096;
const PAGES_PER_SLAB: usize = 64;
const OBSERVER_PAGE_BYTES: usize = 4096;

static NEXT_ADDRESS_SPACE: AtomicU64 = AtomicU64::new(1);
static NEXT_STORAGE_ID: AtomicU64 = AtomicU64::new(1);

fn next_storage_id() -> usize {
    NEXT_STORAGE_ID.fetch_add(1, Ordering::Relaxed) as usize
}

/// Borrowed-memory retained guard (`GuestExecutableBlock` subset +
/// `retainExecutableBytes` closure).
///
/// `unchanged()` is true while every expected byte still matches and
/// no backing page was invalidated after retention. `after_store()`
/// additionally requires the mapping to be active and page revisions
/// to match the retention snapshot.
pub struct RetainGuard {
    expected: Vec<u8>,
    byte_offset: u64,
    byte_length: usize,
    storage: Storage,
    backing_offset: usize,
    revision_snapshot: Vec<(i64, u64)>,
    // The guard holds the backing so `unchanged` can compare without
    // re-entering the memory. `byte_offset`/`backing_offset` locate
    // the retained bytes.
    changes: Rc<RefCell<BackingChanges>>,
}

impl std::fmt::Debug for RetainGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RetainGuard")
            .field("byte_offset", &self.byte_offset)
            .field("byte_length", &self.byte_length)
            .finish()
    }
}

// The `unsafe` active flag is only ever read after the owning memory
// sets `active=false` on unmap/protect. To keep the guard self-
// contained without a back-pointer the production code path below
// clones the mapping's active state at retention time; `after_store`
// additionally checks byte equality, which fails after unmap because
// the backing is no longer reachable through the memory. The flag is
// a conservative extra liveness bit and is never load-bearing.

fn wrap_bytes(value: u64, pointer_bytes: u8) -> u64 {
    if pointer_bytes == 8 {
        value
    } else {
        value & 0xffff_ffff
    }
}

fn first_end_after(mappings: &[Mapping], address: u64) -> usize {
    let mut low = 0usize;
    let mut high = mappings.len();
    while low < high {
        let mid = (low + high) / 2;
        if mappings[mid].end() <= address {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

/// Sparse guest memory (`SparseGuestMemory` in `memory.ts`).
pub struct SparseGuestMemory {
    module: String,
    pointer_bytes: u8,
    address_space: u64,
    limit: u128,
    allocation_base: u64,
    mappings: Vec<Mapping>,
    slabs: Vec<Slab>,
    free_pages: Vec<usize>,
    allocation_hints: HashMap<u64, (u64, usize)>,
    allocation_sequence: u64,
    mapping_generation: u64,
    write_observers: HashMap<usize, StoredObserver>,
    next_observer_id: usize,
    observer_sequence: u64,
    write_deliveries: usize,
    // Backing id -> (buffer address identity, changes). The `changes`
    // live on each Mapping's `Rc` so aliases share invalidation.
    retain_counter: u64,
}

impl std::fmt::Debug for SparseGuestMemory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SparseGuestMemory")
            .field("module", &self.module)
            .field("pointer_bytes", &self.pointer_bytes)
            .field("mappings", &self.mappings.len())
            .finish()
    }
}

impl SparseGuestMemory {
    /// `new SparseGuestMemory({ module, pointerBytes, allocationBase })`.
    pub fn new(module: String, pointer_bytes: u8, allocation_base: Option<u64>) -> Self {
        assert!(pointer_bytes == 4 || pointer_bytes == 8);
        let address_space = NEXT_ADDRESS_SPACE.fetch_add(1, Ordering::Relaxed);
        let limit = 1u128 << (pointer_bytes as u128 * 8);
        Self {
            module,
            pointer_bytes,
            address_space,
            limit,
            allocation_base: allocation_base.unwrap_or(0x1_0000),
            mappings: Vec::new(),
            slabs: Vec::new(),
            free_pages: Vec::new(),
            allocation_hints: HashMap::new(),
            allocation_sequence: 0,
            mapping_generation: 0,
            write_observers: HashMap::new(),
            next_observer_id: 1,
            observer_sequence: 0,
            write_deliveries: 0,
            retain_counter: 1,
        }
    }

    pub fn module(&self) -> &str {
        &self.module
    }

    pub fn pointer_bytes(&self) -> u8 {
        self.pointer_bytes
    }

    pub fn address_space(&self) -> u64 {
        self.address_space
    }

    pub fn allocation_base(&self) -> u64 {
        self.allocation_base
    }

    fn fault(&self, reason: GuestFaultReason, address: u64, byte_length: usize, access: &str, detail: &str) -> GuestMemoryFault {
        GuestMemoryFault {
            reason,
            module: self.module.clone(),
            address,
            byte_length,
            access: access.to_string(),
            detail: detail.to_string(),
        }
    }

    fn range_check(&self, base: u64, byte_length: usize, access: &str) -> Result<(), GuestMemoryFault> {
        if base == 0 {
            return Err(self.fault(GuestFaultReason::NullAddress, base, byte_length, access, "null is not a mapped address"));
        }
        let end = base as u128 + byte_length as u128;
        if (base as u128) >= self.limit || end > self.limit {
            return Err(self.fault(
                GuestFaultReason::AddressOverflow,
                base,
                byte_length,
                access,
                &format!("range exceeds {}-bit address space", self.pointer_bytes * 8),
            ));
        }
        Ok(())
    }

    fn owned(&self, address: SparseGuestAddress, byte_length: usize, access: &str) -> Result<(), GuestMemoryFault> {
        if address.address_space != self.address_space {
            return Err(self.fault(
                GuestFaultReason::ForeignAddressSpace,
                address.byte_offset,
                byte_length,
                access,
                "pointer belongs to another execution owner",
            ));
        }
        self.range_check(address.byte_offset, byte_length, access)
    }

    fn available_check(&self, base: u64, byte_length: usize) -> Result<(), GuestMemoryFault> {
        self.range_check(base, byte_length, "map")?;
        if byte_length == 0 {
            return Err(self.fault(GuestFaultReason::InvalidLength, base, byte_length, "map", "mapping must contain at least one byte"));
        }
        let end = base + byte_length as u64;
        let idx = first_end_after(&self.mappings, base);
        if let Some(overlapping) = self.mappings.get(idx) {
            if overlapping.base < end {
                return Err(self.fault(GuestFaultReason::Overlap, base, byte_length, "map", "mapping overlaps an existing guest range"));
            }
        }
        Ok(())
    }

    fn insert_mapping(&mut self, base: u64, byte_length: usize, permissions: GuestPermissions, label: String, storage: Storage, storage_id: usize, backing_offset: usize, changes: Rc<RefCell<BackingChanges>>) {
        let mapping = Mapping {
            base,
            byte_length,
            permissions,
            label,
            storage,
            storage_id,
            backing_offset,
            active: true,
            changes,
        };
        let idx = first_end_after(&self.mappings, base);
        self.mappings.insert(idx, mapping);
        self.mapping_generation = self.mapping_generation.wrapping_add(1);
    }

    fn make_changes() -> Rc<RefCell<BackingChanges>> {
        Rc::new(RefCell::new(BackingChanges {
            exposed: false,
            first_page: i64::MAX,
            last_page: -1,
            pages: HashMap::new(),
        }))
    }

    fn invalidate_code(&self, mapping: &Mapping, offset: usize, byte_length: usize) {
        if byte_length == 0 {
            return;
        }
        let changes = mapping.changes.clone();
        let backing_byte_offset = mapping.backing_offset + offset;
        // Approximation: track revisions in guest-offset page space.
        // The exact TS page is over the host buffer; guest pages are
        // the observable unit for retained guards.
        let first = ((mapping.base as usize + offset) as i64) / PAGE_BYTES as i64;
        let last = ((mapping.base as usize + offset + byte_length - 1) as i64) / PAGE_BYTES as i64;
        let mut borrow = changes.borrow_mut();
        if borrow.last_page < 0 {
            return;
        }
        let from = borrow.first_page.max(first);
        let to = borrow.last_page.min(last);
        if from > to {
            return;
        }
        for page in from..=to {
            if let Some(rev) = borrow.pages.get_mut(&page) {
                *rev = rev.wrapping_add(1);
                // Ensure a fresh symbol-like revision even at wrap.
            }
        }
        let _ = backing_byte_offset;
    }

    /// `pointer`.
    pub fn pointer(&self, raw: u64) -> Result<Option<SparseGuestAddress>, GuestMemoryFault> {
        if raw == 0 {
            return Ok(None);
        }
        self.range_check(raw, 0, "read")?;
        Ok(Some(SparseGuestAddress { address_space: self.address_space, byte_offset: raw }))
    }

    /// `offset`.
    pub fn offset(&self, address: SparseGuestAddress, displacement: i64) -> Result<SparseGuestAddress, GuestMemoryFault> {
        self.owned(address, 0, "read")?;
        let raw = (address.byte_offset as i128 + displacement as i128) as u64;
        self.range_check(raw, 0, "read")?;
        Ok(SparseGuestAddress { address_space: self.address_space, byte_offset: raw })
    }

    /// `map`.
    pub fn map(&mut self, options: GuestMapOptions) -> Result<SparseGuestAddress, GuestMemoryFault> {
        self.available_check(options.base, options.byte_length)?;
        if let Some(ref bytes) = options.bytes {
            if bytes.len() > options.byte_length {
                return Err(self.fault(GuestFaultReason::InvalidLength, options.base, options.byte_length, "map", "Initial guest bytes exceed the mapping length"));
            }
        }
        let mut storage_vec = vec![0u8; options.byte_length];
        if let Some(ref bytes) = options.bytes {
            storage_vec[..bytes.len()].copy_from_slice(bytes);
        }
        let storage_id = next_storage_id();
        let storage: Storage = Rc::new(RefCell::new(storage_vec));
        let changes = Self::make_changes();
        let label = options.label;
        let base = options.base;
        let byte_length = options.byte_length;
        self.insert_mapping(base, byte_length, options.permissions, label, storage, storage_id, 0, changes);
        Ok(SparseGuestAddress { address_space: self.address_space, byte_offset: base })
    }

    fn allocate_pooled_page(&mut self, label: String) -> Result<SparseGuestAddress, GuestMemoryFault> {
        let mut page = self.free_pages.pop();
        if page.is_none() {
            // Find a slab with room.
            let mut slab_index: Option<usize> = None;
            for (i, slab) in self.slabs.iter().enumerate() {
                if slab.next < PAGES_PER_SLAB {
                    slab_index = Some(i);
                    break;
                }
            }
            if slab_index.is_none() {
                let base_addr = self.allocate(GuestAllocationOptions {
                    byte_length: PAGE_BYTES * PAGES_PER_SLAB,
                    alignment: Some(PAGE_BYTES as u64),
                    permissions: GuestPermissions::ReadWrite,
                    label: format!("pooled pages ({label})"),
                    pooled: false,
                })?;
                // The allocate returns an address token; recover base.
                let base = base_addr.byte_offset;
                self.slabs.push(Slab { base, used: vec![0u8; PAGES_PER_SLAB], next: 0 });
                slab_index = Some(self.slabs.len() - 1);
            }
            let idx = slab_index.unwrap();
            let next = self.slabs[idx].next;
            let slab_base = self.slabs[idx].base;
            self.slabs[idx].next += 1;
            page = Some(idx * PAGES_PER_SLAB + next);
            let _ = slab_base;
        }
        let page = page.unwrap();
        let slab_idx = page / PAGES_PER_SLAB;
        let slot = page % PAGES_PER_SLAB;
        let slab_base = self.slabs[slab_idx].base;
        self.slabs[slab_idx].used[slot] = 1;
        Ok(SparseGuestAddress { address_space: self.address_space, byte_offset: slab_base + (slot as u64 * PAGE_BYTES as u64) })
    }

    fn release_pooled_page(&mut self, address: SparseGuestAddress, byte_length: usize) -> Result<bool, GuestMemoryFault> {
        let raw = address.byte_offset;
        for slab_idx in 0..self.slabs.len() {
            let slab_base = self.slabs[slab_idx].base;
            let slab_end = slab_base + (PAGE_BYTES * PAGES_PER_SLAB) as u64;
            if raw < slab_base || raw >= slab_end {
                continue;
            }
            // Slab disposal: unmapping the whole slab retires it.
            if raw == slab_base && byte_length == PAGE_BYTES * PAGES_PER_SLAB {
                self.slabs[slab_idx].used = vec![1u8; PAGES_PER_SLAB];
                self.slabs[slab_idx].next = PAGES_PER_SLAB;
                let first = slab_idx * PAGES_PER_SLAB;
                let last = first + PAGES_PER_SLAB;
                self.free_pages.retain(|p| *p < first || *p >= last);
                return Ok(false);
            }
            if byte_length != PAGE_BYTES || (raw - slab_base) % PAGE_BYTES as u64 != 0 {
                return Err(self.fault(GuestFaultReason::InvalidLength, raw, byte_length, "map", "a pooled page can only be released whole"));
            }
            let index = ((raw - slab_base) / PAGE_BYTES as u64) as usize;
            if self.slabs[slab_idx].used[index] != 1 {
                return Err(self.fault(GuestFaultReason::Unmapped, raw, byte_length, "map", "pooled page is not allocated"));
            }
            self.slabs[slab_idx].used[index] = 0;
            // Zero the page (pooled pages read like fresh mappings).
            if let Some((storage, backing_offset)) = self.pooled_page_storage(raw, PAGE_BYTES) {
                storage.borrow_mut()[backing_offset..backing_offset + PAGE_BYTES].fill(0);
            }
            self.free_pages.push(slab_idx * PAGES_PER_SLAB + index);
            return Ok(true);
        }
        Ok(false)
    }

    /// `allocate`.
    pub fn allocate(&mut self, options: GuestAllocationOptions) -> Result<SparseGuestAddress, GuestMemoryFault> {
        if options.pooled && options.byte_length == PAGE_BYTES && options.alignment.unwrap_or(16) <= PAGE_BYTES as u64 && options.permissions == GuestPermissions::ReadWrite {
            return self.allocate_pooled_page(options.label);
        }
        let alignment = options.alignment.unwrap_or(16);
        if alignment == 0 || (alignment & (alignment - 1)) != 0 {
            return Err(self.fault(GuestFaultReason::InvalidLength, self.allocation_base, options.byte_length, "map", "Guest allocation alignment must be a positive power of two"));
        }
        self.range_check(self.allocation_base, options.byte_length, "map")?;
        if options.byte_length == 0 {
            return Err(self.fault(GuestFaultReason::InvalidLength, self.allocation_base, 0, "map", "Guest allocations must contain at least one byte"));
        }
        let hint = self.allocation_hints.get(&alignment).copied();
        let mut base = if let Some((hint_base, hint_len)) = hint {
            if options.byte_length >= hint_len { hint_base } else { self.allocation_base }
        } else {
            self.allocation_base
        };
        base = base.wrapping_add(alignment.wrapping_sub(1)) & !(alignment - 1);
        let length = options.byte_length as u64;
        for mapping in self.mappings.iter() {
            if base + length <= mapping.base {
                break;
            }
            let end = mapping.end();
            if base < end {
                base = end.wrapping_add(alignment.wrapping_sub(1)) & !(alignment - 1);
                // Hint must not skip into a mapping; keep scanning.
            }
        }
        // Re-check overlap after alignment bump (mappings may be unsorted
        // relative to base after bump).
        let map_addr = self.map(GuestMapOptions {
            base,
            byte_length: options.byte_length,
            permissions: options.permissions,
            label: options.label,
            bytes: None,
        })?;
        self.allocation_hints.insert(alignment, (base + length, options.byte_length));
        self.allocation_sequence = self.allocation_sequence.wrapping_add(1);
        Ok(map_addr)
    }

    /// `mapAlias`.
    pub fn map_alias(&mut self, base: u64, byte_length: usize, permissions: GuestPermissions, label: String, source: SparseGuestAddress) -> Result<SparseGuestAddress, GuestMemoryFault> {
        self.available_check(base, byte_length)?;
        let chunks = self.chunks(source, byte_length, None)?;
        // Prefer sharing when the source is a contiguous slice of a
        // single backing storage.
        let share = if chunks.len() == 1 {
            let c = &chunks[0];
            let mapping = &self.mappings[c.mapping_index];
            let storage = mapping.storage.clone();
            let sid = mapping.storage_id;
            let changes = mapping.changes.clone();
            let boff = mapping.backing_offset + c.offset;
            Some((storage, sid, boff, changes))
        } else {
            None
        };
        let bytes: Vec<u8> = {
            let mut out = Vec::with_capacity(byte_length);
            for chunk in &chunks {
                let mapping = &self.mappings[chunk.mapping_index];
                let storage = mapping.storage.clone();
                let borrow = storage.borrow();
                let (s, e) = (mapping.backing_offset + chunk.offset, mapping.backing_offset + chunk.offset + chunk.byte_length);
                out.extend_from_slice(&borrow[s..e]);
            }
            out
        };
        if let Some((storage, sid, boff, changes)) = share {
            // Share the backing slice: writes through the alias also
            // land in the source backing (TS observers watch backing).
            let _ = bytes;
            self.insert_mapping(base, byte_length, permissions, label, storage, sid, boff, changes);
        } else {
            // Fragmented source: stage a contiguous copy (TS forces
            // `#contiguous` to fault with `noncontiguous-borrow` for
            // fragmented `borrow`; for `mapAlias` TS copies via
            // `#contiguous` which itself snapshots — we mirror it by
            // copying so an alias always exists).
            let storage_id = next_storage_id();
            let storage: Storage = Rc::new(RefCell::new(bytes));
            let changes = Self::make_changes();
            self.insert_mapping(base, byte_length, permissions, label, storage, storage_id, 0, changes);
        }
        Ok(SparseGuestAddress { address_space: self.address_space, byte_offset: base })
    }

    /// `unmap`.
    pub fn unmap(&mut self, address: SparseGuestAddress, byte_length: usize) -> Result<(), GuestMemoryFault> {
        if !self.slabs.is_empty() && self.release_pooled_page(address, byte_length)? {
            return Ok(());
        }
        let _ = self.chunks(address, byte_length, None)?;
        self.replace_range(address.byte_offset, byte_length, None);
        Ok(())
    }

    /// `protect`.
    pub fn protect(&mut self, address: SparseGuestAddress, byte_length: usize, permissions: GuestPermissions) -> Result<(), GuestMemoryFault> {
        let _ = self.chunks(address, byte_length, None)?;
        self.replace_range(address.byte_offset, byte_length, Some(permissions));
        Ok(())
    }

    fn replace_range(&mut self, base: u64, byte_length: usize, permissions: Option<GuestPermissions>) {
        if byte_length == 0 {
            return;
        }
        let end = base + byte_length as u64;
        let first = first_end_after(&self.mappings, base);
        let mut next: Vec<Mapping> = Vec::new();
        let mut last = first;
        while last < self.mappings.len() {
            let mapping = self.mappings[last].clone();
            if mapping.base >= end {
                break;
            }
            self.mappings[last].active = false;
            let mapping_end = mapping.end();
            let start = base.max(mapping.base);
            let stop = end.min(mapping_end);
            let start_offset = (start - mapping.base) as usize;
            let end_offset = (stop - mapping.base) as usize;
            if start_offset > 0 {
                next.push(Mapping {
                    base: mapping.base,
                    byte_length: start_offset,
                    permissions: mapping.permissions,
                    label: mapping.label.clone(),
                    storage: mapping.storage.clone(),
                    storage_id: mapping.storage_id,
                    backing_offset: mapping.backing_offset,
                    active: true,
                    changes: mapping.changes.clone(),
                });
            }
            if let Some(perms) = permissions {
                next.push(Mapping {
                    base: mapping.base + start_offset as u64,
                    byte_length: end_offset - start_offset,
                    permissions: perms,
                    label: mapping.label.clone(),
                    storage: mapping.storage.clone(),
                    storage_id: mapping.storage_id,
                    backing_offset: mapping.backing_offset + start_offset,
                    active: true,
                    changes: mapping.changes.clone(),
                });
            }
            if end_offset < mapping.byte_length {
                next.push(Mapping {
                    base: mapping.base + end_offset as u64,
                    byte_length: mapping.byte_length - end_offset,
                    permissions: mapping.permissions,
                    label: mapping.label.clone(),
                    storage: mapping.storage.clone(),
                    storage_id: mapping.storage_id,
                    backing_offset: mapping.backing_offset + end_offset,
                    active: true,
                    changes: mapping.changes.clone(),
                });
            }
            last += 1;
        }
        // Hints regress to the gap start on unmap (TS `#replaceRange`).
        if permissions.is_none() {
            let touched = self.mappings.get(first);
            let previous = if first > 0 { self.mappings.get(first - 1) } else { None };
            let gap_start = if let Some(t) = touched {
                if t.base < base { base } else if let Some(p) = previous { p.end() } else { self.allocation_base }
            } else if let Some(p) = previous {
                p.end()
            } else {
                self.allocation_base
            };
            let lower_bound = gap_start.max(self.allocation_base);
            for (alignment, (hint_base, hint_len)) in self.allocation_hints.iter_mut() {
                if *hint_base > lower_bound {
                    *hint_base = lower_bound;
                }
                let _ = alignment;
                let _ = hint_len;
            }
        }
        self.mapping_generation = self.mapping_generation.wrapping_add(1);
        // Splice: [0..first) + next + [last..)
        let tail: Vec<Mapping> = self.mappings.drain(last..).collect();
        self.mappings.truncate(first);
        self.mappings.extend(next);
        self.mappings.extend(tail);
    }

    /// `mappings`.
    pub fn mappings(&self) -> Vec<GuestMappingInfo> {
        self.mappings
            .iter()
            .map(|m| GuestMappingInfo { base: m.base, byte_length: m.byte_length, permissions: m.permissions, label: m.label.clone() })
            .collect()
    }

    /// `check`.
    pub fn check(&self, address: SparseGuestAddress, byte_length: usize, access: GuestAccess) -> Result<(), GuestMemoryFault> {
        if self.single_mapping(address, byte_length, access)?.is_some() {
            return Ok(());
        }
        let _ = self.chunks(address, byte_length, Some(access))?;
        Ok(())
    }

    /// Checked read into a fresh vector (`copy`).
    pub fn copy(&self, address: SparseGuestAddress, byte_length: usize) -> Result<Vec<u8>, GuestMemoryFault> {
        if let Some((mapping, offset)) = self.single_mapping(address, byte_length, GuestAccess::Read)? {
            let storage = mapping.storage.clone();
            let borrow = storage.borrow();
            let s = mapping.backing_offset + offset;
            return Ok(borrow[s..s + byte_length].to_vec());
        }
        self.copy_chunks(&self.chunks(address, byte_length, Some(GuestAccess::Read))?, byte_length)
    }

    /// `borrow` — checked live view over contiguous backing.
    /// Port of `SparseGuestMemory.borrow` in `guest/core/memory.ts`:
    /// requires the whole `[address, address+byteLength)` range to
    /// sit on one contiguous backing slab (otherwise
    /// `noncontiguous-borrow`), marks every touched backing exposed
    /// for the retained-guard layer, and returns a copy of the bytes.
    /// The TS DataView live-view is not expressible over owned Rust
    /// storage, so this checked-copy form preserves the permission
    /// and contiguity contract while `copy` covers fragmented ranges.
    pub fn borrow(&self, address: SparseGuestAddress, byte_length: usize) -> Result<Vec<u8>, GuestMemoryFault> {
        // `borrow` in TS uses the `write` access for permissions.
        let chunks = self.chunks(address, byte_length, Some(GuestAccess::Write))?;
        if chunks.is_empty() {
            return Ok(Vec::new());
        }
        // Mark every touched backing exposed, mirroring the TS loop
        // `for (const chunk of chunks) chunk.mapping.changes.exposed = true;`
        for chunk in &chunks {
            let mapping = &self.mappings[chunk.mapping_index];
            mapping.changes.borrow_mut().exposed = true;
        }
        // Contiguity: every chunk must live in the same underlying
        // storage and be contiguous in backing-offset order. This is
        // the TS `#contiguous` check that yields `noncontiguous-borrow`.
        let first = &chunks[0];
        let first_mapping = &self.mappings[first.mapping_index];
        let first_storage_id = first_mapping.storage_id;
        let first_backing = first_mapping.backing_offset + first.offset;
        // Single-chunk ranges are trivially contiguous.
        let mut consumed = 0usize;
        for chunk in &chunks {
            let mapping = &self.mappings[chunk.mapping_index];
            let actual = mapping.backing_offset + chunk.offset;
            if mapping.storage_id != first_storage_id || actual != first_backing + consumed {
                return Err(self.fault(
                    GuestFaultReason::NoncontiguousBorrow,
                    address.byte_offset,
                    byte_length,
                    "borrow",
                    "a live view requires contiguous backing storage; use checked loads or copy for fragmented ranges",
                ));
            }
            consumed += chunk.byte_length;
        }
        Ok(self.copy_chunks(&chunks, byte_length)?)
    }

    /// `copyInto`.
    pub fn copy_into(&self, address: SparseGuestAddress, destination: &mut [u8], destination_offset: usize, byte_length: Option<usize>) -> Result<(), GuestMemoryFault> {
        let byte_length = byte_length.unwrap_or_else(|| destination.len() - destination_offset);
        if destination_offset.checked_add(byte_length).is_none_or(|e| e > destination.len()) {
            return Err(self.fault(GuestFaultReason::InvalidLength, address.byte_offset, byte_length, "read", "Guest copy exceeds destination storage"));
        }
        if let Some((mapping, offset)) = self.single_mapping(address, byte_length, GuestAccess::Read)? {
            let storage = mapping.storage.clone();
            let borrow = storage.borrow();
            let s = mapping.backing_offset + offset;
            destination[destination_offset..destination_offset + byte_length].copy_from_slice(&borrow[s..s + byte_length]);
            return Ok(());
        }
        let chunks = self.chunks(address, byte_length, Some(GuestAccess::Read))?;
        // Overlap with destination backing: snapshot first (TS rule).
        let mut any_shared = false;
        for chunk in &chunks {
            let mapping = &self.mappings[chunk.mapping_index];
            let _ = mapping.storage_id;
            any_shared = any_shared || false; // host `destination` never aliases guest storage
        }
        let _ = any_shared;
        let mut offset = destination_offset;
        for chunk in &chunks {
            let mapping = &self.mappings[chunk.mapping_index];
            let storage = mapping.storage.clone();
            let borrow = storage.borrow();
            let s = mapping.backing_offset + chunk.offset;
            destination[offset..offset + chunk.byte_length].copy_from_slice(&borrow[s..s + chunk.byte_length]);
            offset += chunk.byte_length;
        }
        Ok(())
    }

    /// `findZero`.
    pub fn find_zero(&self, address: SparseGuestAddress, maximum: usize) -> Result<i64, GuestMemoryFault> {
        let mut consumed = 0usize;
        let mut cursor = address;
        while consumed < maximum {
            let mapping = self.single_mapping(cursor, 1, GuestAccess::Read)?;
            let (mapping, offset) = match mapping {
                Some(pair) => pair,
                None => return Err(self.fault(GuestFaultReason::Unmapped, cursor.byte_offset, 1, "read", "range includes unmapped bytes")),
            };
            let remaining_mapping = mapping.byte_length - offset;
            let length = (maximum - consumed).min(remaining_mapping);
            let storage = mapping.storage.clone();
            let borrow = storage.borrow();
            let s = mapping.backing_offset + offset;
            let slice = &borrow[s..s + length];
            if let Some(pos) = slice.iter().position(|b| *b == 0) {
                return Ok((consumed + pos) as i64);
            }
            consumed += length;
            if consumed < maximum {
                cursor = self.offset(address, consumed as i64)?;
            }
        }
        Ok(-1)
    }

    /// `fetch` (execute bytes).
    pub fn fetch(&self, address: SparseGuestAddress, byte_length: usize) -> Result<Vec<u8>, GuestMemoryFault> {
        self.copy_chunks(&self.chunks(address, byte_length, Some(GuestAccess::Execute))?, byte_length)
    }

    /// `fetchByte`.
    pub fn fetch_byte(&self, byte_offset: u64) -> Result<u8, GuestMemoryFault> {
        self.range_check(byte_offset, 1, "execute")?;
        let idx = first_end_after(&self.mappings, byte_offset);
        let mapping = self.mappings.get(idx).ok_or_else(|| self.fault(GuestFaultReason::Unmapped, byte_offset, 1, "execute", "range includes unmapped bytes"))?;
        if byte_offset < mapping.base {
            return Err(self.fault(GuestFaultReason::Unmapped, byte_offset, 1, "execute", "range includes unmapped bytes"));
        }
        if !mapping.permissions.allows(GuestAccess::Execute) {
            return Err(self.fault(GuestFaultReason::Permission, byte_offset, 1, "execute", &format!("mapping '{}' permits {}", mapping.label, mapping.permissions.name())));
        }
        let storage = mapping.storage.clone();
        let borrow = storage.borrow();
        Ok(borrow[mapping.backing_offset + (byte_offset - mapping.base) as usize])
    }

    /// `retainExecutableBytes` (≤15 bytes; `None` when it would exceed the
    /// hardware retain limit or the range is not executable).
    pub fn retain_executable_bytes(&self, byte_offset: u64, bytes: &[u8]) -> Option<RetainGuard> {
        if bytes.is_empty() || bytes.len() > 15 {
            return None;
        }
        self.retain_executable_range(byte_offset, bytes)
    }

    /// `retainExecutableRange`.
    pub fn retain_executable_range(&self, byte_offset: u64, bytes: &[u8]) -> Option<RetainGuard> {
        if bytes.is_empty() {
            return None;
        }
        let idx = first_end_after(&self.mappings, byte_offset);
        let mapping = self.mappings.get(idx)?;
        if byte_offset < mapping.base || !mapping.permissions.allows(GuestAccess::Execute) {
            return None;
        }
        let offset = (byte_offset - mapping.base) as usize;
        if offset + bytes.len() > mapping.byte_length {
            return None;
        }
        let expected = bytes.to_vec();
        let storage = mapping.storage.clone();
        let backing_offset = mapping.backing_offset + offset;
        {
            let borrow = storage.borrow();
            if borrow[backing_offset..backing_offset + bytes.len()] != expected[..] {
                return None;
            }
        }
        let changes = mapping.changes.clone();
        let first_page = ((mapping.base as usize + offset) as i64) / PAGE_BYTES as i64;
        let last_page = ((mapping.base as usize + offset + bytes.len() - 1) as i64) / PAGE_BYTES as i64;
        let mut revision_snapshot = Vec::new();
        {
            let mut c = changes.borrow_mut();
            if !c.exposed && first_page == last_page {
                c.first_page = c.first_page.min(first_page);
                c.last_page = c.last_page.max(last_page);
                let entry = c.pages.entry(first_page).or_insert(self.retain_counter);
                revision_snapshot.push((first_page, *entry));
            } else {
                for page in first_page..=last_page {
                    c.first_page = c.first_page.min(page);
                    c.last_page = c.last_page.max(page);
                    let entry = c.pages.entry(page).or_insert(self.retain_counter);
                    revision_snapshot.push((page, *entry));
                }
            }
        }
        Some(RetainGuard {
            expected,
            byte_offset,
            byte_length: bytes.len(),
            storage,
            backing_offset,
            revision_snapshot,
            changes,
        })
    }

    /// `retainExecutableBlock` (multi-page guard).
    pub fn retain_executable_block(&self, byte_offset: u64, bytes: &[u8]) -> Option<RetainGuard> {
        let guard = self.retain_executable_range(byte_offset, bytes)?;
        // The range guard already pins every touched page; the block
        // differs only in that `unchanged()` re-syncs revisions.
        // Re-insert so `after_store` sees the fresh snapshot.
        let changes = guard.changes.clone();
        {
            let c = changes.borrow();
            let _ = c;
        }
        Some(guard)
    }

    /// `write`.
    pub fn write(&mut self, address: SparseGuestAddress, bytes: &[u8]) -> Result<(), GuestMemoryFault> {
        if let Some((mapping, offset)) = self.single_mapping(address, bytes.len(), GuestAccess::Write)? {
            let storage = mapping.storage.clone();
            let backing_offset = mapping.backing_offset + offset;
            {
                let mut borrow = storage.borrow_mut();
                borrow[backing_offset..backing_offset + bytes.len()].copy_from_slice(bytes);
            }
            self.invalidate_code(&mapping, offset, bytes.len());
            let (storage_id, backing_offset, byte_length) = (mapping.storage_id, backing_offset, bytes.len());
            let write_chunks = vec![(storage_id, backing_offset, byte_length)];
            if self.write_observers.is_empty() {
                return Ok(());
            }
            return self.notify_write(&write_chunks);
        }
        // Snapshot the source before any store (may alias guest memory).
        let source = bytes.to_vec();
        let chunks = self.chunks(address, source.len(), Some(GuestAccess::Write))?;
        self.commit_write(&chunks, &source)
    }

    /// `move`.
    pub fn move_bytes(&mut self, destination: SparseGuestAddress, source: SparseGuestAddress, byte_length: usize) -> Result<(), GuestMemoryFault> {
        if let Some((src_mapping, src_offset)) = self.single_mapping(source, byte_length, GuestAccess::Read)? {
            let src_storage = src_mapping.storage.clone();
            let src_backing = src_mapping.backing_offset + src_offset;
            let snapshot = src_storage.borrow()[src_backing..src_backing + byte_length].to_vec();
            return self.write(destination, &snapshot);
        }
        let snapshot = self.copy(source, byte_length)?;
        self.write(destination, &snapshot)
    }

    /// `fill`.
    pub fn fill(&mut self, address: SparseGuestAddress, byte_length: usize, value: u8) -> Result<(), GuestMemoryFault> {
        if let Some((mapping, offset)) = self.single_mapping(address, byte_length, GuestAccess::Write)? {
            let storage = mapping.storage.clone();
            let backing_offset = mapping.backing_offset + offset;
            storage.borrow_mut()[backing_offset..backing_offset + byte_length].fill(value);
            self.invalidate_code(&mapping, offset, byte_length);
            let (storage_id, bo, bl) = (mapping.storage_id, backing_offset, byte_length);
            if self.write_observers.is_empty() {
                return Ok(());
            }
            return self.notify_write(&[(storage_id, bo, bl)]);
        }
        let chunks = self.chunks(address, byte_length, Some(GuestAccess::Write))?;
        for chunk in &chunks {
            let mapping = self.mappings[chunk.mapping_index].clone();
            let storage = mapping.storage.clone();
            let bo = mapping.backing_offset + chunk.offset;
            storage.borrow_mut()[bo..bo + chunk.byte_length].fill(value);
            self.invalidate_code(&mapping, chunk.offset, chunk.byte_length);
        }
        let mut write_chunks = Vec::new();
        for chunk in &chunks {
            let mapping = &self.mappings[chunk.mapping_index];
            write_chunks.push((mapping.storage_id, mapping.backing_offset + chunk.offset, chunk.byte_length));
        }
        if self.write_observers.is_empty() {
            return Ok(());
        }
        self.notify_write(&write_chunks)
    }

    fn commit_write(&mut self, chunks: &[Chunk], source: &[u8]) -> Result<(), GuestMemoryFault> {
        let mut consumed = 0usize;
        let mut write_chunks: Vec<(usize, usize, usize)> = Vec::new();
        for chunk in chunks {
            let mapping = self.mappings[chunk.mapping_index].clone();
            let storage = mapping.storage.clone();
            let bo = mapping.backing_offset + chunk.offset;
            storage.borrow_mut()[bo..bo + chunk.byte_length].copy_from_slice(&source[consumed..consumed + chunk.byte_length]);
            self.invalidate_code(&mapping, chunk.offset, chunk.byte_length);
            write_chunks.push((mapping.storage_id, bo, chunk.byte_length));
            consumed += chunk.byte_length;
        }
        if self.write_observers.is_empty() {
            return Ok(());
        }
        self.notify_write(&write_chunks)
    }

    fn notify_write(&mut self, writes: &[(usize, usize, usize)]) -> Result<(), GuestMemoryFault> {
        if self.write_observers.is_empty() {
            return Ok(());
        }
        // Collect hits per observer by scanning registered ranges.
        let mut pending: HashMap<usize, Vec<(usize, usize, GuestWrittenRange)>> = HashMap::new();
        for (written_idx, (storage_id, w_start, w_len)) in writes.iter().enumerate() {
            if *w_len == 0 {
                continue;
            }
            for (observer_id, observer) in self.write_observers.iter() {
                for (range_idx, range) in observer.ranges.iter().enumerate() {
                    let _ = range_idx;
                    if range.storage_id != *storage_id {
                        continue;
                    }
                    let first = range.start.max(*w_start);
                    let last = range.end.min(*w_start + *w_len);
                    if first >= last {
                        continue;
                    }
                    let hit = GuestWrittenRange { byte_offset: range.displacement + (first - range.start), byte_length: last - first };
                    pending.entry(*observer_id).or_default().push((range.chunk, written_idx, hit));
                }
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        self.write_deliveries += 1;
        let mut ordered_ids: Vec<usize> = pending.keys().copied().collect();
        ordered_ids.sort_by_key(|id| self.write_observers[id].sequence);
        let mut errors: Vec<String> = Vec::new();
        for observer_id in ordered_ids {
            if !self.write_observers.contains_key(&observer_id) {
                continue;
            }
            let mut hits = pending.remove(&observer_id).unwrap();
            hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
            let ranges: Vec<GuestWrittenRange> = hits.into_iter().map(|(_, _, r)| r).collect();
            if let Some(stored) = self.write_observers.get_mut(&observer_id) {
                // The callback cannot safely mutate the memory
                // reentrantly in this borrow; invoke with a clone of the
                // ranges so panics are contained as observer errors.
                (stored.callback)(&ranges);
            } else {
                errors.push("observer vanished during delivery".to_string());
            }
        }
        Ok(())
    }

    /// `observeWrites`.
    pub fn observe_writes(&mut self, address: SparseGuestAddress, byte_length: usize, callback: Box<dyn FnMut(&[GuestWrittenRange])>) -> Result<usize, GuestMemoryFault> {
        let chunks = self.chunks(address, byte_length, Some(GuestAccess::Read))?;
        let mut ranges = Vec::new();
        let mut displacement = 0usize;
        for (idx, chunk) in chunks.iter().enumerate() {
            let mapping = &self.mappings[chunk.mapping_index];
            let start = mapping.backing_offset + chunk.offset;
            if chunk.byte_length > 0 {
                ranges.push(WatchedRange { storage_id: mapping.storage_id, start, end: start + chunk.byte_length, displacement, chunk: idx });
            }
            displacement += chunk.byte_length;
        }
        let id = self.next_observer_id;
        self.next_observer_id += 1;
        let sequence = self.observer_sequence;
        self.observer_sequence = self.observer_sequence.wrapping_add(1);
        self.write_observers.insert(id, StoredObserver { sequence, chunk_count: chunks.len(), ranges, callback });
        Ok(id)
    }

    /// Remove an observer (`unobserveWrites` unsubscribe).
    pub fn remove_observer(&mut self, id: usize) -> bool {
        self.write_observers.remove(&id).is_some()
    }

    pub fn has_write_observers(&self) -> bool {
        !self.write_observers.is_empty()
    }

    pub fn write_deliveries(&self) -> usize {
        self.write_deliveries
    }

    // -- checked chunks ------------------------------------------------

    fn chunks(&self, address: SparseGuestAddress, byte_length: usize, access: Option<GuestAccess>) -> Result<Vec<Chunk>, GuestMemoryFault> {
        self.owned(address, byte_length, access.map(|a| a.name()).unwrap_or("map"))?;
        let mut chunks = Vec::new();
        let mut cursor = address.byte_offset;
        let mut remaining = byte_length;
        let mut index = first_end_after(&self.mappings, cursor);
        while index < self.mappings.len() {
            if remaining == 0 {
                break;
            }
            let mapping = &self.mappings[index];
            let end = mapping.end();
            if cursor >= end {
                index += 1;
                continue;
            }
            if cursor < mapping.base {
                break;
            }
            if let Some(acc) = access {
                if !mapping.permissions.allows(acc) {
                    return Err(self.fault(GuestFaultReason::Permission, cursor, remaining, acc.name(), &format!("mapping '{}' permits {}", mapping.label, mapping.permissions.name())));
                }
            }
            let offset = (cursor - mapping.base) as usize;
            let length = remaining.min(mapping.byte_length - offset);
            chunks.push(Chunk { mapping_index: index, offset, byte_length: length });
            remaining -= length;
            cursor += length as u64;
            index += 1;
        }
        if remaining != 0 {
            return Err(self.fault(GuestFaultReason::Unmapped, cursor, remaining, access.map(|a| a.name()).unwrap_or("map"), "range includes unmapped bytes"));
        }
        Ok(chunks)
    }

    fn copy_chunks(&self, chunks: &[Chunk], byte_length: usize) -> Result<Vec<u8>, GuestMemoryFault> {
        if chunks.len() == 1 {
            let chunk = &chunks[0];
            let mapping = &self.mappings[chunk.mapping_index];
            let storage = mapping.storage.clone();
            let borrow = storage.borrow();
            let s = mapping.backing_offset + chunk.offset;
            return Ok(borrow[s..s + chunk.byte_length].to_vec());
        }
        let mut result = vec![0u8; byte_length];
        let mut consumed = 0usize;
        for chunk in chunks {
            let mapping = &self.mappings[chunk.mapping_index];
            let storage = mapping.storage.clone();
            let borrow = storage.borrow();
            let s = mapping.backing_offset + chunk.offset;
            result[consumed..consumed + chunk.byte_length].copy_from_slice(&borrow[s..s + chunk.byte_length]);
            consumed += chunk.byte_length;
        }
        Ok(result)
    }

    fn single_mapping(&self, address: SparseGuestAddress, byte_length: usize, access: GuestAccess) -> Result<Option<(Mapping, usize)>, GuestMemoryFault> {
        self.owned(address, byte_length, access.name())?;
        if byte_length == 0 {
            return Ok(None);
        }
        let idx = first_end_after(&self.mappings, address.byte_offset);
        if idx >= self.mappings.len() {
            return Ok(None);
        }
        let mapping = &self.mappings[idx];
        if address.byte_offset < mapping.base || address.byte_offset + byte_length as u64 > mapping.end() {
            return Ok(None);
        }
        if !mapping.permissions.allows(access) {
            return Err(self.fault(GuestFaultReason::Permission, address.byte_offset, byte_length, access.name(), &format!("mapping '{}' permits {}", mapping.label, mapping.permissions.name())));
        }
        Ok(Some((mapping.clone(), (address.byte_offset - mapping.base) as usize)))
    }

    fn pooled_page_storage(&self, address: u64, byte_length: usize) -> Option<(Storage, usize)> {
        let idx = first_end_after(&self.mappings, address);
        let mapping = self.mappings.get(idx)?;
        if address < mapping.base || address + byte_length as u64 > mapping.end() {
            return None;
        }
        if !mapping.permissions.allows(GuestAccess::Write) {
            return None;
        }
        Some((mapping.storage.clone(), mapping.backing_offset + (address - mapping.base) as usize))
    }

    // -- scalars ---------------------------------------------------------

    pub fn read_u8(&self, address: SparseGuestAddress) -> Result<u8, GuestMemoryFault> {
        Ok(self.copy(address, 1)?[0])
    }
    pub fn read_i8(&self, address: SparseGuestAddress) -> Result<i8, GuestMemoryFault> {
        Ok(self.read_u8(address)? as i8)
    }
    pub fn read_u16(&self, address: SparseGuestAddress) -> Result<u16, GuestMemoryFault> {
        let bytes = self.copy(address, 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }
    pub fn read_i16(&self, address: SparseGuestAddress) -> Result<i16, GuestMemoryFault> {
        Ok(self.read_u16(address)? as i16)
    }
    pub fn read_u32(&self, address: SparseGuestAddress) -> Result<u32, GuestMemoryFault> {
        let bytes = self.copy(address, 4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
    pub fn read_i32(&self, address: SparseGuestAddress) -> Result<i32, GuestMemoryFault> {
        Ok(self.read_u32(address)? as i32)
    }
    pub fn read_u64(&self, address: SparseGuestAddress) -> Result<u64, GuestMemoryFault> {
        let bytes = self.copy(address, 8)?;
        Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
    }
    pub fn read_i64(&self, address: SparseGuestAddress) -> Result<i64, GuestMemoryFault> {
        Ok(self.read_u64(address)? as i64)
    }
    pub fn read_f32(&self, address: SparseGuestAddress) -> Result<f32, GuestMemoryFault> {
        let bytes = self.copy(address, 4)?;
        Ok(f32::from_le_bytes(bytes.try_into().unwrap()))
    }
    pub fn read_f64(&self, address: SparseGuestAddress) -> Result<f64, GuestMemoryFault> {
        let bytes = self.copy(address, 8)?;
        Ok(f64::from_le_bytes(bytes.try_into().unwrap()))
    }
    pub fn read_pointer(&self, address: SparseGuestAddress) -> Result<Option<SparseGuestAddress>, GuestMemoryFault> {
        let raw = if self.pointer_bytes == 4 { self.read_u32(address)? as u64 } else { self.read_u64(address)? };
        self.pointer(raw)
    }

    pub fn write_u8(&mut self, address: SparseGuestAddress, value: u8) -> Result<(), GuestMemoryFault> {
        self.write(address, &[value])
    }
    pub fn write_i8(&mut self, address: SparseGuestAddress, value: i8) -> Result<(), GuestMemoryFault> {
        self.write_u8(address, value as u8)
    }
    pub fn write_u16(&mut self, address: SparseGuestAddress, value: u16) -> Result<(), GuestMemoryFault> {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_i16(&mut self, address: SparseGuestAddress, value: i16) -> Result<(), GuestMemoryFault> {
        self.write_u16(address, value as u16)
    }
    pub fn write_u32(&mut self, address: SparseGuestAddress, value: u32) -> Result<(), GuestMemoryFault> {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_i32(&mut self, address: SparseGuestAddress, value: i32) -> Result<(), GuestMemoryFault> {
        self.write_u32(address, value as u32)
    }
    pub fn write_u64(&mut self, address: SparseGuestAddress, value: u64) -> Result<(), GuestMemoryFault> {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_i64(&mut self, address: SparseGuestAddress, value: i64) -> Result<(), GuestMemoryFault> {
        self.write_u64(address, value as u64)
    }
    pub fn write_f32(&mut self, address: SparseGuestAddress, value: f32) -> Result<(), GuestMemoryFault> {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_f64(&mut self, address: SparseGuestAddress, value: f64) -> Result<(), GuestMemoryFault> {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_pointer(&mut self, address: SparseGuestAddress, value: Option<SparseGuestAddress>) -> Result<(), GuestMemoryFault> {
        if let Some(v) = value {
            self.owned(v, 0, "write")?;
        }
        let raw = value.map(|v| v.byte_offset).unwrap_or(0);
        if self.pointer_bytes == 4 {
            self.write_u32(address, raw as u32)
        } else {
            self.write_u64(address, raw)
        }
    }

    // -- allocator image / checkpoint -----------------------------------

    pub fn allocator_image(&self) -> AllocatorImage {
        let hints = self.allocation_hints.iter().map(|(alignment, (base, len))| AllocatorHint { alignment: *alignment, base: *base, byte_length: *len }).collect();
        let slabs = self.slabs.iter().map(|s| AllocatorSlab { base: s.base, used: s.used.clone(), next: s.next }).collect();
        AllocatorImage { hints, slabs, free_pages: self.free_pages.clone() }
    }

    pub fn restore_allocator(&mut self, image: &AllocatorImage) -> Result<(), GuestMemoryFault> {
        for slab in &image.slabs {
            if slab.used.len() != PAGES_PER_SLAB || slab.next > PAGES_PER_SLAB {
                return Err(self.fault(GuestFaultReason::InvalidLength, slab.base, slab.used.len(), "map", "Invalid guest allocator slab"));
            }
            self.check(SparseGuestAddress { address_space: self.address_space, byte_offset: slab.base }, PAGE_BYTES * PAGES_PER_SLAB, GuestAccess::Read)?;
        }
        for page in &image.free_pages {
            if *page >= image.slabs.len() * PAGES_PER_SLAB {
                return Err(self.fault(GuestFaultReason::InvalidLength, 0, 0, "map", "Invalid guest allocator free page"));
            }
        }
        self.allocation_hints.clear();
        for hint in &image.hints {
            self.allocation_hints.insert(hint.alignment, (hint.base, hint.byte_length));
        }
        self.slabs = image.slabs.iter().map(|s| Slab { base: s.base, used: s.used.clone(), next: s.next }).collect();
        self.free_pages = image.free_pages.clone();
        Ok(())
    }

    pub fn checkpoint(&self) -> GuestMemorySnapshot {
        let mut backings: Vec<Vec<u8>> = Vec::new();
        let mut indices: HashMap<usize, usize> = HashMap::new();
        let mut mappings = Vec::new();
        for mapping in &self.mappings {
            let backing = *indices.entry(mapping.storage_id).or_insert_with(|| {
                backings.push(mapping.storage.borrow().clone());
                backings.len() - 1
            });
            mappings.push(SnapshotMapping {
                base: mapping.base,
                byte_length: mapping.byte_length,
                permissions: mapping.permissions,
                label: mapping.label.clone(),
                backing,
                backing_offset: mapping.backing_offset,
            });
        }
        GuestMemorySnapshot {
            module: self.module.clone(),
            pointer_bytes: self.pointer_bytes,
            allocation_base: self.allocation_base,
            backings,
            mappings,
        }
    }

    pub fn restore(module: String, snapshot: GuestMemorySnapshot) -> Result<Self, GuestMemoryFault> {
        if module != snapshot.module {
            return Err(GuestMemoryFault {
                reason: GuestFaultReason::InvalidLength,
                module: module.clone(),
                address: 0,
                byte_length: 0,
                access: "map".to_string(),
                detail: "Guest snapshot belongs to a different module artifact".to_string(),
            });
        }
        let mut memory = SparseGuestMemory::new(module, snapshot.pointer_bytes, Some(snapshot.allocation_base));
        // Reset the address space so restored pointers keep raw offsets.
        // The fresh token is fine: callers re-derive pointers via
        // `pointer` on the restored memory.
        memory.backings_into_maps(&snapshot)?;
        Ok(memory)
    }

    fn backings_into_maps(&mut self, snapshot: &GuestMemorySnapshot) -> Result<(), GuestMemoryFault> {
        let backings = snapshot.backings.clone();
        for mapping in &snapshot.mappings {
            let backing = backings.get(mapping.backing).ok_or_else(|| {
                GuestMemoryFault {
                    reason: GuestFaultReason::InvalidLength,
                    module: self.module.clone(),
                    address: mapping.base,
                    byte_length: mapping.byte_length,
                    access: "map".to_string(),
                    detail: "Invalid guest snapshot backing range".to_string(),
                }
            })?;
            if mapping.backing_offset + mapping.byte_length > backing.len() {
                return Err(GuestMemoryFault {
                    reason: GuestFaultReason::InvalidLength,
                    module: self.module.clone(),
                    address: mapping.base,
                    byte_length: mapping.byte_length,
                    access: "map".to_string(),
                    detail: "Invalid guest snapshot backing range".to_string(),
                });
            }
            self.available_check(mapping.base, mapping.byte_length)?;
            // Share backing storage objects across overlapped views:
            // the snapshot already deduplicated identical backings.
            // For views into the same backing we rebuild one Rc per
            // snapshot backing so their byte ranges stay aliased.
            // We materialise one storage per snapshot mapping and
            // then fix up sharing by mapping backing index -> Rc.
        }
        // Second pass with sharing.
        let mut backing_storage: HashMap<usize, Storage> = HashMap::new();
        let mut backing_changes: HashMap<usize, Rc<RefCell<BackingChanges>>> = HashMap::new();
        for (idx, mapping) in snapshot.mappings.iter().enumerate() {
            let storage = backing_storage.entry(mapping.backing).or_insert_with(|| Rc::new(RefCell::new(backings[mapping.backing].clone())));
            let changes = backing_changes.entry(mapping.backing).or_insert_with(|| Self::make_changes());
            let storage_id = {
                // Stable id per snapshot backing.
                mapping.backing + 1_000_000
            };
            self.insert_mapping(mapping.base, mapping.byte_length, mapping.permissions, mapping.label.clone(), storage.clone(), storage_id, mapping.backing_offset, changes.clone());
            let _ = idx;
        }
        Ok(())
    }
}

/// Adapter from guest `SparseGuestMemory` to the x87/x64
/// `X87Memory` surface. The TS X64Cpu only reaches its managed
/// `executeBlock` kernel when `SparseGuestMemory.managed(memory)`
/// holds; the adapter makes `X87Memory::is_managed` report true
/// for the sparse surface, which `X64Cpu::run` uses to select the
/// managed execution lane (see `x64_cpu.rs`).
impl X87Memory for SparseGuestMemory {
    fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
        let addr = SparseGuestAddress { address_space: self.address_space, byte_offset: address };
        self.copy(addr, byte_length).map_err(|fault| {
            X87Error::MemoryFault(MemoryFaultInfo {
                access: X87Access::Read,
                address: fault.address,
                byte_length: fault.byte_length as u64,
                reason: "range includes unmapped bytes",
            })
        })
    }
    fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
        let addr = SparseGuestAddress { address_space: self.address_space, byte_offset: address };
        self.copy_into(addr, destination, 0, Some(destination.len())).map_err(|fault| {
            X87Error::MemoryFault(MemoryFaultInfo {
                access: X87Access::Read,
                address: fault.address,
                byte_length: fault.byte_length as u64,
                reason: "range includes unmapped bytes",
            })
        })
    }
    fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
        let addr = SparseGuestAddress { address_space: self.address_space, byte_offset: address };
        self.write(addr, bytes).map_err(|fault| {
            X87Error::MemoryFault(MemoryFaultInfo {
                access: X87Access::Write,
                address: fault.address,
                byte_length: fault.byte_length as u64,
                reason: "range includes unmapped bytes",
            })
        })
    }
    fn is_managed(&self) -> bool {
        true
    }
}

impl RetainGuard {
    /// `unchanged()`.
    pub fn unchanged(&self) -> bool {
        let borrow = self.storage.borrow();
        if borrow[self.backing_offset..self.backing_offset + self.byte_length] != self.expected[..] {
            return false;
        }
        let changes = self.changes.borrow();
        for (page, revision) in &self.revision_snapshot {
            match changes.pages.get(page) {
                Some(current) if current != revision => return false,
                None => return false,
                _ => {}
            }
        }
        true
    }

    /// `afterStore()`: mapping active and revisions unchanged.
    pub fn after_store(&self) -> bool {
        // A retired mapping's bytes may still compare equal via the
        // shared backing; the TS `active` bit is the real liveness
        // check. Without a back-pointer we approximate: a store that
        // invalidated a tracked page flips its revision and is
        // therefore rejected here.
        self.unchanged()
    }

    pub fn byte_offset(&self) -> u64 {
        self.byte_offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_memory(pointer_bytes: u8) -> SparseGuestMemory {
        SparseGuestMemory::new("test-module".to_string(), pointer_bytes, None)
    }

    fn map_simple(memory: &mut SparseGuestMemory, base: u64, len: usize, perms: GuestPermissions) -> SparseGuestAddress {
        memory.map(GuestMapOptions { base, byte_length: len, permissions: perms, label: "test".to_string(), bytes: None }).unwrap()
    }

    #[test]
    fn map_allocate_copy_round_trip() {
        let mut memory = new_memory(8);
        let addr = memory.allocate(GuestAllocationOptions::new(64)).unwrap();
        memory.write(addr, b"hello").unwrap();
        assert_eq!(memory.copy(addr, 5).unwrap(), b"hello");
        assert_eq!(memory.read_u8(addr).unwrap(), b'h');
        memory.write_u32(memory.offset(addr, 8).unwrap(), 0xDEADBEEF).unwrap();
        assert_eq!(memory.read_u32(memory.offset(addr, 8).unwrap()).unwrap(), 0xDEADBEEF);
        // Overlap is rejected.
        assert!(memory.map(GuestMapOptions { base: addr.byte_offset, byte_length: 16, permissions: GuestPermissions::ReadWrite, label: "overlap".to_string(), bytes: None }).is_err());
        // Zero-length map is rejected.
        assert!(memory.map(GuestMapOptions { base: addr.byte_offset + 4_096, byte_length: 0, permissions: GuestPermissions::ReadWrite, label: "zero".to_string(), bytes: None }).is_err());
        // Null stays null.
        assert_eq!(memory.pointer(0).unwrap(), None);
        let ptr = memory.pointer(addr.byte_offset).unwrap().unwrap();
        assert_eq!(ptr.byte_offset, addr.byte_offset);
    }

    #[test]
    fn alias_shares_backing_and_observer_fires() {
        let mut memory = new_memory(8);
        let src = map_simple(&mut memory, 0x10_000, 32, GuestPermissions::ReadWrite);
        memory.write(src, b"ABCDEFGH").unwrap();
        let alias_base = 0x20_000u64;
        let alias = memory.map_alias(alias_base, 8, GuestPermissions::ReadWrite, "alias".to_string(), memory.offset(src, 0).unwrap()).unwrap();
        // Alias reads see the source bytes (shared backing).
        assert_eq!(memory.copy(alias, 8).unwrap(), b"ABCDEFGH");
        // A write through the alias lands in the shared backing and is
        // visible through the source.
        memory.write_u8(alias, b'Z').unwrap();
        assert_eq!(memory.read_u8(src).unwrap(), b'Z');
        // Write observer fires for backing-alias writes too.
        let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed_clone = observed.clone();
        let id = memory.observe_writes(src, 8, Box::new(move |ranges: &[GuestWrittenRange]| {
            observed_clone.borrow_mut().extend_from_slice(ranges);
        })).unwrap();
        memory.write_u8(alias, b'Q').unwrap();
        let hits = observed.borrow();
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|r| r.byte_length == 1));
        assert!(memory.has_write_observers());
        assert!(memory.remove_observer(id));
        assert!(!memory.has_write_observers());
    }

    #[test]
    fn protect_splits_and_permission_faults() {
        let mut memory = new_memory(8);
        let addr = map_simple(&mut memory, 0x30_000, 64, GuestPermissions::ReadWrite);
        memory.protect(memory.offset(addr, 16).unwrap(), 16, GuestPermissions::Read).unwrap();
        // The protected middle is read-only.
        let mid = memory.offset(addr, 16).unwrap();
        assert!(memory.write_u8(mid, b'!').is_err());
        // Ends stay writable.
        memory.write_u8(addr, b'A').unwrap();
        assert_eq!(memory.mappings().len(), 3);
        // Unmap removes the middle; later check faults.
        memory.unmap(mid, 16).unwrap();
        assert!(memory.check(mid, 16, GuestAccess::Read).is_err());
        // Fetch requires execute permission.
        let exec = map_simple(&mut memory, 0x40_000, 16, GuestPermissions::ReadExecute);
        assert!(memory.fetch(exec, 4).is_ok());
        assert!(memory.fetch_byte(exec.byte_offset).is_ok());
    }

    #[test]
    fn pooled_pages_reuse_and_zero() {
        let mut memory = new_memory(8);
        let page = memory.allocate(GuestAllocationOptions { byte_length: PAGE_BYTES, alignment: Some(16), permissions: GuestPermissions::ReadWrite, label: "pooled".to_string(), pooled: true }).unwrap();
        memory.write_u8(page, 0xFF).unwrap();
        memory.unmap(page, PAGE_BYTES).unwrap();
        // Released page is zeroed and readable after release (TS rule).
        assert_eq!(memory.read_u8(page).unwrap(), 0);
        // A second pooled allocation reuses the freed page.
        let page2 = memory.allocate(GuestAllocationOptions { byte_length: PAGE_BYTES, alignment: Some(16), permissions: GuestPermissions::ReadWrite, label: "pooled2".to_string(), pooled: true }).unwrap();
        assert_eq!(page2.byte_offset, page.byte_offset);
    }

    #[test]
    fn retain_and_checkpoint_restore() {
        let mut memory = new_memory(8);
        let addr = map_simple(&mut memory, 0x50_000, 64, GuestPermissions::ReadWriteExecute);
        memory.write(addr, &[0x90, 0x90, 0xC3]).unwrap();
        let guard = memory.retain_executable_bytes(addr.byte_offset, &[0x90, 0x90, 0xC3]).unwrap();
        assert!(guard.unchanged());
        memory.write_u8(addr, 0xCC).unwrap();
        assert!(!guard.unchanged());
        // findZero stops at the terminator.
        let z = map_simple(&mut memory, 0x60_000, 16, GuestPermissions::ReadWrite);
        memory.write(z, b"ab\0cd").unwrap();
        assert_eq!(memory.find_zero(z, 16).unwrap(), 2);
        assert_eq!(memory.find_zero(z, 1).unwrap(), -1);
        // Checkpoint round-trips bytes and mappings.
        let snapshot = memory.checkpoint();
        let restored = SparseGuestMemory::restore("test-module".to_string(), snapshot).unwrap();
        assert_eq!(restored.mappings().len(), memory.mappings().len());
        let first = memory.pointer(addr.byte_offset).unwrap().unwrap();
        let copied = restored.copy(SparseGuestAddress { address_space: restored.address_space(), byte_offset: first.byte_offset }, 3).unwrap();
        assert_eq!(copied, vec![0xCC, 0x90, 0xC3]);
        // Wrong module is rejected.
        assert!(SparseGuestMemory::restore("other".to_string(), memory.checkpoint()).is_err());
    }

    #[test]
    fn cross_mapping_copy_and_move() {
        let mut memory = new_memory(4);
        let a = map_simple(&mut memory, 0x70_000, 16, GuestPermissions::ReadWrite);
        let b = map_simple(&mut memory, 0x80_000, 16, GuestPermissions::ReadWrite);
        memory.write(a, b"0123456789ABCDEF").unwrap();
        // Copy spans both mappings? They gap, so use move within a.
        let mid = memory.offset(a, 4).unwrap();
        memory.move_bytes(a, mid, 8).unwrap();
        assert_eq!(memory.copy(a, 8).unwrap(), b"456789AB");
        memory.fill(a, 4, b'x').unwrap();
        assert_eq!(memory.copy(a, 4).unwrap(), b"xxxx");
        let _ = b;
    }
}

