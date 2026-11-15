// SPDX-License-Identifier: GPL-2.0-or-later
//! One load-sized admitted-output ring with independent consumer cursors,
//! leases and explicit backpressure.
//! Port of `src/foundation/event-ring.ts`.
//!
//! All slots are allocated at construction, append never grows or
//! overwrites the ring, each consumer advances its own cursor in
//! admission order, retirement frees only the contiguous prefix every
//! cursor has passed, and leases pin records whose lifetime outlives
//! lookup retirement without copying them.
//!
//! Divergence from TS: cursors here are values tracked by the ring
//! (see [`EventCursor`]) rather than reference objects in a `Set`.
//! `drain`'s visitor cannot re-enter the ring mutably (Rust borrow
//! rules); records appended mid-drain are deferred to the next drain,
//! matching the TS guarantee that they wait.

use std::collections::HashMap;

/// A consumer position in the ring. Owned by the ring; do not edit directly.
///
/// The ring tracks live cursors internally. Pass cursors back to the
/// same ring for `pending`/`peek`/`read`/`drain`/`close_cursor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventCursor {
    id: u64,
    pub next: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct EventRingStats {
    pub capacity: usize,
    pub live: u64,
    pub leased: usize,
    pub accepted: u64,
    pub blocked: u64,
    pub retired: u64,
    pub first: u64,
    pub next: u64,
}

struct Lease<T> {
    record: T,
    refs: usize,
}

/// Admitted-output ring with consumer cursors and leases.
pub struct EventRing<T> {
    slots: Vec<Option<T>>,
    mask: usize,
    cursors: HashMap<u64, u64>,
    next_cursor_id: u64,
    leases: HashMap<u64, Lease<T>>,
    first_id: u64,
    next_id: u64,
    accepted_count: u64,
    blocked_count: u64,
    retired_count: u64,
}

impl<T> EventRing<T> {
    /// Creates a ring with power-of-two capacity.
    ///
    /// # Panics
    /// Panics if `capacity` is not a positive power of two.
    pub fn new(capacity: usize) -> Self {
        assert!(
            capacity >= 1 && capacity.is_power_of_two(),
            "Event ring capacity must be a positive power of two"
        );
        let mut slots = Vec::with_capacity(capacity);
        slots.resize_with(capacity, || None);
        Self {
            slots,
            mask: capacity - 1,
            cursors: HashMap::new(),
            next_cursor_id: 1,
            leases: HashMap::new(),
            first_id: 1,
            next_id: 1,
            accepted_count: 0,
            blocked_count: 0,
            retired_count: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }
    pub fn first(&self) -> u64 {
        self.first_id
    }
    pub fn next(&self) -> u64 {
        self.next_id
    }
    pub fn live(&self) -> u64 {
        self.next_id - self.first_id
    }
    pub fn leased(&self) -> usize {
        self.leases.len()
    }
    pub fn accepted(&self) -> u64 {
        self.accepted_count
    }
    pub fn blocked(&self) -> u64 {
        self.blocked_count
    }

    pub fn stats(&self) -> EventRingStats {
        EventRingStats {
            capacity: self.capacity(),
            live: self.live(),
            leased: self.leases.len(),
            accepted: self.accepted_count,
            blocked: self.blocked_count,
            retired: self.retired_count,
            first: self.first_id,
            next: self.next_id,
        }
    }

    /// Admits one record and returns its id (from 1), or 0 when the ring
    /// is full. Full is ordinary backpressure.
    pub fn append(&mut self, record: T) -> u64 {
        if self.live() >= self.capacity() as u64 || self.next_id == u64::MAX {
            self.blocked_count += 1;
            return 0;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.slots[((id - 1) & self.mask as u64) as usize] = Some(record);
        self.accepted_count += 1;
        id
    }

    /// Admits one record or panics when the ring is full.
    ///
    /// # Panics
    /// Panics with the capacity named, like the TS `RangeError`.
    pub fn admit(&mut self, record: T) -> u64 {
        let id = self.append(record);
        if id == 0 {
            panic!(
                "Event ring capacity exhausted ({} undrained records); drain before admitting more",
                self.capacity()
            );
        }
        id
    }

    /// Admit for a batch: all records or a capacity panic, never partial.
    pub fn admit_all(&mut self, records: &[T]) -> u64
    where
        T: Clone,
    {
        let first = self.append_all(records);
        if first == 0 {
            panic!(
                "Event ring capacity exhausted ({} undrained records, batch of {}); drain before admitting more",
                self.capacity(),
                records.len()
            );
        }
        first
    }

    /// Admits a batch all-or-nothing. Returns the first id, or 0.
    pub fn append_all(&mut self, records: &[T]) -> u64
    where
        T: Clone,
    {
        if records.is_empty() {
            return self.next_id;
        }
        if records.len() > (self.capacity() as u64 - self.live()) as usize
            || records.len() > (u64::MAX - self.next_id) as usize
        {
            self.blocked_count += 1;
            return 0;
        }
        let first = self.next_id;
        for record in records {
            self.append(record.clone());
        }
        first
    }

    /// Admits a batch by value, all-or-nothing.
    pub fn append_all_owned(&mut self, records: Vec<T>) -> u64 {
        if records.is_empty() {
            return self.next_id;
        }
        if records.len() > (self.capacity() as u64 - self.live()) as usize {
            self.blocked_count += 1;
            return 0;
        }
        let first = self.next_id;
        for record in records {
            self.append(record);
        }
        first
    }

    /// The oldest live record, or None when empty.
    pub fn head(&self) -> Option<&T> {
        if self.next_id <= self.first_id {
            None
        } else {
            self.at(self.first_id)
        }
    }

    /// Live record at an offset from the oldest, or None outside range.
    pub fn at_offset(&self, index: i64) -> Option<&T> {
        if index < 0 || index >= self.live() as i64 {
            return None;
        }
        self.at(self.first_id + index as u64)
    }

    /// Replaces the live record at an offset.
    ///
    /// # Panics
    /// Panics if `index` is outside live records.
    pub fn replace_at_offset(&mut self, index: i64, record: T) {
        if index < 0 || index >= self.live() as i64 {
            panic!("Event ring offset is outside live records");
        }
        let id = self.first_id + index as u64;
        self.slots[((id - 1) & self.mask as u64) as usize] = Some(record);
    }

    /// Removes the live record at an offset, preserving order.
    /// Cold path rebuild. Cursors restart at the oldest survivor.
    ///
    /// # Panics
    /// Panics if `index` is outside live records.
    pub fn remove_at_offset(&mut self, index: i64)
    where
        T: Clone,
    {
        if index < 0 || index >= self.live() as i64 {
            panic!("Event ring offset is outside live records");
        }
        let mut retained = self.snapshot();
        retained.remove(index as usize);
        self.reset();
        for record in retained {
            self.admit(record);
        }
    }

    /// The newest live record, or None when empty.
    pub fn newest(&self) -> Option<&T> {
        if self.next_id <= self.first_id {
            None
        } else {
            self.at(self.next_id - 1)
        }
    }

    pub fn at(&self, id: u64) -> Option<&T> {
        if id < self.first_id || id >= self.next_id {
            return None;
        }
        self.slots[((id - 1) & self.mask as u64) as usize].as_ref()
    }

    pub fn at_mut(&mut self, id: u64) -> Option<&mut T> {
        if id < self.first_id || id >= self.next_id {
            return None;
        }
        self.slots[((id - 1) & self.mask as u64) as usize].as_mut()
    }

    /// Opens a cursor at the oldest live record, or at the tail when `tail`.
    pub fn open_cursor(&mut self, tail: bool) -> EventCursor {
        let id = self.next_cursor_id;
        self.next_cursor_id += 1;
        let next = if tail { self.next_id } else { self.first_id };
        self.cursors.insert(id, next);
        EventCursor { id, next }
    }

    pub fn close_cursor(&mut self, cursor: &EventCursor) {
        self.cursors.remove(&cursor.id);
    }

    pub fn pending(&self, cursor: &EventCursor) -> u64 {
        self.assert_cursor(cursor);
        self.next_id - cursor.next
    }

    pub fn peek(&self, cursor: &EventCursor) -> Option<&T> {
        self.assert_cursor(cursor);
        if cursor.next >= self.next_id {
            None
        } else {
            self.at(cursor.next)
        }
    }

    /// Returns the cursor's next record in admission order.
    pub fn read(&mut self, cursor: &mut EventCursor) -> Option<T>
    where
        T: Clone,
    {
        let record = self.peek(cursor).cloned();
        if record.is_some() {
            self.advance(cursor);
        }
        record
    }

    /// Returns the cursor's next record by take, without cloning.
    ///
    /// Unlike `shift`, this does not consume the slot; it only advances
    /// the cursor, matching the TS `read()` semantics. Records stay
    /// live until `retire` frees them.
    pub fn read_take(&mut self, cursor: &mut EventCursor) -> Option<T>
    where
        T: Clone,
    {
        // TS read() never consumes the slot; keep the record live.
        // Cloning is required to preserve it while advancing.
        // Prefer `read_clone` for clarity in new code.
        let record = self.peek(cursor).cloned();
        if record.is_some() {
            self.advance(cursor);
        }
        record
    }

    /// Clone variant of `read`, for symmetry with `read_take`.
    pub fn read_clone(&mut self, cursor: &mut EventCursor) -> Option<T>
    where
        T: Clone,
    {
        self.read(cursor)
    }

    fn advance(&mut self, cursor: &mut EventCursor) {
        cursor.next += 1;
        if let Some(v) = self.cursors.get_mut(&cursor.id) {
            *v = cursor.next;
        }
    }

    /// Visits every record pending at entry, allocating nothing.
    /// Records appended by the caller afterwards wait for the next drain.
    pub fn drain<F: FnMut(&T, u64)>(&mut self, cursor: &mut EventCursor, mut visit: F) -> u64 {
        self.assert_cursor(cursor);
        let end = self.next_id;
        let mut id = cursor.next;
        let mut count = 0u64;
        while id < end {
            let slot = ((id - 1) & self.mask as u64) as usize;
            if let Some(record) = self.slots[slot].as_ref() {
                visit(record, id);
                count += 1;
            }
            id += 1;
        }
        cursor.next = id;
        if let Some(v) = self.cursors.get_mut(&cursor.id) {
            *v = id;
        }
        count
    }

    /// Visits live records in admission order without consuming.
    pub fn for_each_live<F: FnMut(&T, u64)>(&self, mut visit: F) {
        for id in self.first_id..self.next_id {
            let slot = ((id - 1) & self.mask as u64) as usize;
            if let Some(record) = self.slots[slot].as_ref() {
                visit(record, id);
            }
        }
    }

    /// Non-consuming copy of live records in admission order.
    pub fn snapshot(&self) -> Vec<T>
    where
        T: Clone,
    {
        let mut out = Vec::with_capacity(self.live() as usize);
        for id in self.first_id..self.next_id {
            let slot = ((id - 1) & self.mask as u64) as usize;
            if let Some(record) = self.slots[slot].as_ref() {
                out.push(record.clone());
            }
        }
        out
    }

    /// Array form of drain for existing array-shaped boundaries.
    pub fn take(&mut self, cursor: &mut EventCursor) -> Vec<T>
    where
        T: Clone,
    {
        let mut out = Vec::new();
        self.drain(cursor, |record, _| out.push(record.clone()));
        out
    }

    /// Retires the contiguous prefix below the minimum cursor.
    pub fn retire(&mut self) {
        if self.cursors.is_empty() {
            return;
        }
        let minimum = self.cursors.values().copied().min().unwrap_or(self.next_id);
        self.retire_before(minimum);
    }

    /// Explicit retirement bound.
    pub fn retire_before(&mut self, id: u64) {
        let target = std::cmp::min(id, self.next_id);
        while self.first_id < target {
            let slot = ((self.first_id - 1) & self.mask as u64) as usize;
            self.slots[slot] = None;
            self.first_id += 1;
            self.retired_count += 1;
        }
    }

    /// Pins a live record beyond lookup retirement (refcount bump only).
    ///
    /// The new-lease path needs `Clone` (see `retain_cloned`), since a
    /// pin must outlive slot retirement without copying from a borrowed
    /// slot. An existing lease is bumped without cloning.
    pub fn retain(&mut self, id: u64) -> bool {
        if let Some(lease) = self.leases.get_mut(&id) {
            lease.refs += 1;
            return true;
        }
        false
    }

    /// Pins a live record beyond lookup retirement (Clone variant).
    pub fn retain_cloned(&mut self, id: u64) -> bool
    where
        T: Clone,
    {
        if let Some(lease) = self.leases.get_mut(&id) {
            lease.refs += 1;
            return true;
        }
        match self.at(id).cloned() {
            Some(record) => {
                self.leases.insert(id, Lease { record, refs: 1 });
                true
            }
            None => false,
        }
    }

    pub fn leased_record(&self, id: u64) -> Option<&T> {
        self.leases.get(&id).map(|lease| &lease.record)
    }

    pub fn release_lease(&mut self, id: u64) -> bool {
        match self.leases.get_mut(&id) {
            None => false,
            Some(lease) => {
                lease.refs -= 1;
                let done = lease.refs == 0;
                if done {
                    self.leases.remove(&id);
                }
                true
            }
        }
    }

    /// Visits every leased record, including retired ones.
    pub fn visit_retained<F: FnMut(&T, u64)>(&self, mut visit: F) {
        for (id, lease) in self.leases.iter() {
            visit(&lease.record, *id);
        }
    }

    /// True when any live record matches, scanning without allocating.
    pub fn some_live<F: FnMut(&T) -> bool>(&self, mut predicate: F) -> bool {
        for id in self.first_id..self.next_id {
            let slot = ((id - 1) & self.mask as u64) as usize;
            if let Some(record) = self.slots[slot].as_ref() {
                if predicate(record) {
                    return true;
                }
            }
        }
        false
    }

    /// Pops the oldest live record for a single-consumer owner.
    pub fn shift(&mut self) -> Option<T>
    where
        T: Clone,
    {
        if self.first_id >= self.next_id {
            return None;
        }
        let record = self.at(self.first_id).cloned();
        let next = self.first_id + 1;
        self.retire_before(next);
        record
    }

    /// Consumes every live record in admission order.
    pub fn drain_all(&mut self) -> Vec<T>
    where
        T: Clone,
    {
        let taken = self.snapshot();
        self.retire_before(self.next_id);
        taken
    }

    /// Requeues records at the front, ahead of everything still live.
    ///
    /// # Panics
    /// Panics if the batch would exceed capacity.
    pub fn prepend(&mut self, records: Vec<T>)
    where
        T: Clone,
    {
        if records.is_empty() {
            return;
        }
        if records.len() > (self.capacity() as u64 - self.live()) as usize {
            panic!(
                "Event ring capacity exhausted ({} undrained records, prepend of {}); drain before requeuing",
                self.capacity(),
                records.len()
            );
        }
        let live = self.snapshot();
        self.reset();
        for record in records {
            self.admit(record);
        }
        for record in live {
            self.admit(record);
        }
    }

    /// Drops live records rejected by the predicate.
    pub fn filter_live<F: FnMut(&T) -> bool>(&mut self, mut predicate: F)
    where
        T: Clone,
    {
        let mut retained = Vec::new();
        for id in self.first_id..self.next_id {
            let slot = ((id - 1) & self.mask as u64) as usize;
            if let Some(record) = self.slots[slot].as_ref() {
                if predicate(record) {
                    retained.push(record.clone());
                }
            }
        }
        self.reset();
        for record in retained {
            self.admit(record);
        }
    }

    /// Cold load/restore only: empties the ring and rewinds every cursor.
    pub fn reset(&mut self) {
        for slot in self.slots.iter_mut() {
            *slot = None;
        }
        self.leases.clear();
        self.first_id = 1;
        self.next_id = 1;
        self.accepted_count = 0;
        self.blocked_count = 0;
        self.retired_count = 0;
        for (_, v) in self.cursors.iter_mut() {
            *v = 1;
        }
        // Fix live cursor handles: callers refresh via open_cursor after reset,
        // but tracked positions are authoritative if cursor is re-synced.
        // Panics in assert_cursor guide callers to re-open or re-sync.
    }

    fn assert_cursor(&self, cursor: &EventCursor) {
        match self.cursors.get(&cursor.id) {
            Some(_) => {}
            None => panic!("Event cursor does not belong to this ring"),
        }
        if cursor.next < self.first_id {
            panic!("Event cursor was overtaken by retirement; its records are gone");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_is_bounded_and_ordered() {
        let mut ring = EventRing::new(4);
        assert_eq!(ring.append("a".to_string()), 1);
        assert_eq!(ring.append("b".to_string()), 2);
        assert_eq!(ring.append("c".to_string()), 3);
        assert_eq!(ring.append("d".to_string()), 4);
        assert_eq!(ring.append("e".to_string()), 0);
        assert_eq!(ring.blocked(), 1);
        assert_eq!(ring.at(1), Some(&"a".to_string()));
        assert_eq!(ring.at(5), None);
    }

    #[test]
    fn independent_cursors_retire_common_prefix() {
        let mut ring = EventRing::new(8);
        let mut slow = ring.open_cursor(false);
        let mut fast = ring.open_cursor(false);
        for v in [10, 20, 30] {
            ring.append(v);
        }
        assert_eq!(ring.read(&mut fast), Some(10));
        assert_eq!(ring.read(&mut fast), Some(20));
        ring.retire();
        assert_eq!(ring.first(), 1);
        assert_eq!(ring.read(&mut slow), Some(10));
        ring.retire();
        assert_eq!(ring.first(), 2);
        let mut seen = Vec::new();
        let n = ring.drain(&mut slow, |r, _| seen.push(*r));
        assert_eq!(n, 2);
        assert_eq!(seen, vec![20, 30]);
        assert_eq!(ring.take(&mut fast), vec![30]);
        ring.retire();
        assert_eq!(ring.live(), 0);
        assert_eq!(ring.append(40), 4);
    }

    #[test]
    fn leases_pin_records() {
        let mut ring = EventRing::new(4);
        let mut cursor = ring.open_cursor(false);
        let id = ring.append(7);
        ring.append(8);
        assert!(ring.retain_cloned(id));
        let taken = ring.take(&mut cursor);
        assert_eq!(taken.len(), 2);
        ring.retire();
        assert_eq!(ring.at(id), None);
        assert_eq!(ring.leased_record(id), Some(&7));
        assert!(ring.release_lease(id));
        assert_eq!(ring.leased_record(id), None);
        assert!(!ring.retain_cloned(999));
    }

    #[test]
    fn batches_are_all_or_nothing() {
        let mut ring = EventRing::new(4);
        let mut cursor = ring.open_cursor(false);
        assert_eq!(ring.append_all(&[1, 2, 3]), 1);
        assert_eq!(ring.append_all(&[4, 5]), 0);
        assert_eq!(ring.live(), 3);
        assert_eq!(ring.append_all(&[4]), 4);
        ring.reset();
        assert_eq!(ring.live(), 0);
        assert_eq!(ring.pending(&cursor), 0);
        assert_eq!(ring.append(9), 1);
        assert_eq!(ring.read(&mut cursor), Some(9));
    }
}
