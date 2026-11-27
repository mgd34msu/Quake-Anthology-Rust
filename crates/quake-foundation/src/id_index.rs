// SPDX-License-Identifier: GPL-2.0-or-later
//! (string-id, discriminator) hash index over integer values.
//! Port of `src/foundation/id-index.ts`.
//!
//! Storage is reserved before insertion, hot lookup is a bucket walk
//! over typed arrays with no string keys or per-lookup allocation,
//! and duplicate keys retain admission order.

const NO_ENTRY: i32 = -1;

fn hash_of(key: u32, discriminator: u32, mask: usize) -> usize {
    // Mirrors Math.imul(0x9e3779b1) / Math.imul(0x85ebca6b) in TS.
    let h = key.wrapping_mul(0x9e37_79b1_u32) ^ discriminator.wrapping_mul(0x85eb_ca6b_u32);
    (h as usize) & mask
}

/// Cursor walking matching entries newest-first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdIndexCursor {
    /// Next entry number to visit, or -1 when exhausted.
    pub entry: i32,
    pub key: u32,
    pub discriminator: u32,
}

/// Values are caller indices (nonnegative). Reserve capacity before inserting.
pub struct IdIndex {
    keys: Vec<u32>,
    discriminators: Vec<u32>,
    values: Vec<i32>,
    next_entry: Vec<i32>,
    buckets: Vec<i32>,
    entry_count: usize,
    reserved_count: usize,
}

impl IdIndex {
    pub fn new() -> Self {
        Self {
            keys: Vec::new(),
            discriminators: Vec::new(),
            values: Vec::new(),
            next_entry: Vec::new(),
            buckets: Vec::new(),
            entry_count: 0,
            reserved_count: 0,
        }
    }

    pub fn count(&self) -> usize {
        self.entry_count
    }

    pub fn capacity(&self) -> usize {
        self.keys.len()
    }

    /// Grows entry storage and rehashes buckets. Cold path: call at load.
    ///
    /// # Panics
    /// Panics if `additional` is negative (not applicable, but kept for API parity;
    /// this version takes `usize` so no panic path).
    pub fn reserve(&mut self, additional: usize) {
        let needed = self.entry_count + additional;
        if needed > self.reserved_count {
            self.reserved_count = needed;
        }
        if needed <= self.keys.len() && !self.buckets.is_empty() {
            return;
        }
        let mut capacity = if self.keys.is_empty() {
            64
        } else {
            self.keys.len()
        };
        while capacity < needed {
            capacity *= 2;
        }
        let mut keys = vec![0u32; capacity];
        let mut discriminators = vec![0u32; capacity];
        let mut next_entry = vec![NO_ENTRY; capacity];
        let mut values = vec![-1i32; capacity];
        keys[..self.entry_count].copy_from_slice(&self.keys[..self.entry_count]);
        discriminators[..self.entry_count]
            .copy_from_slice(&self.discriminators[..self.entry_count]);
        values[..self.entry_count].copy_from_slice(&self.values[..self.entry_count]);

        let mut bucket_count = 128usize;
        while bucket_count < capacity * 2 {
            bucket_count *= 2;
        }
        let mut buckets = vec![NO_ENTRY; bucket_count];
        let mask = bucket_count - 1;
        // Admission order with prepends leaves newest at each bucket head.
        for entry in 0..self.entry_count {
            let key = keys[entry];
            let discriminator = discriminators[entry];
            let bucket = hash_of(key, discriminator, mask);
            next_entry[entry] = buckets[bucket];
            buckets[bucket] = entry as i32;
        }
        self.keys = keys;
        self.discriminators = discriminators;
        self.next_entry = next_entry;
        self.buckets = buckets;
        self.values = values;
    }

    /// Inserts one entry. Requires a prior reserve covering the new count.
    ///
    /// # Panics
    /// Panics when insertion exceeds its reservation, or value is negative.
    pub fn insert(&mut self, key: u32, discriminator: u32, value: i32) {
        assert!(
            self.entry_count < self.reserved_count && self.entry_count < self.keys.len(),
            "Id index insertion exceeds its reservation; reserve at load"
        );
        assert!(value >= 0, "Id index values are nonnegative caller indices");
        let entry = self.entry_count;
        self.entry_count += 1;
        self.keys[entry] = key;
        self.discriminators[entry] = discriminator;
        self.values[entry] = value;
        let bucket = hash_of(key, discriminator, self.buckets.len() - 1);
        self.next_entry[entry] = self.buckets[bucket];
        self.buckets[bucket] = entry as i32;
    }

    /// Returns the most recently inserted matching value, or -1.
    pub fn find(&self, key: u32, discriminator: u32) -> i32 {
        if self.buckets.is_empty() {
            return -1;
        }
        let mut entry = self.buckets[hash_of(key, discriminator, self.buckets.len() - 1)];
        while entry != NO_ENTRY {
            let e = entry as usize;
            if self.keys[e] == key && self.discriminators[e] == discriminator {
                return self.values[e];
            }
            entry = self.next_entry[e];
        }
        -1
    }

    pub fn begin(&self, key: u32, discriminator: u32) -> IdIndexCursor {
        if self.buckets.is_empty() {
            return IdIndexCursor {
                entry: NO_ENTRY,
                key,
                discriminator,
            };
        }
        IdIndexCursor {
            entry: self.buckets[hash_of(key, discriminator, self.buckets.len() - 1)],
            key,
            discriminator,
        }
    }

    /// Advances to the next matching value in reverse admission order, or -1.
    pub fn next(&self, cursor: &mut IdIndexCursor) -> i32 {
        let mut entry = cursor.entry;
        while entry != NO_ENTRY {
            let e = entry as usize;
            let following = self.next_entry[e];
            if self.keys[e] == cursor.key && self.discriminators[e] == cursor.discriminator {
                cursor.entry = following;
                return self.values[e];
            }
            entry = following;
        }
        cursor.entry = NO_ENTRY;
        -1
    }

    /// Removes matching entries, preserving remaining admission order. Invalidates cursors.
    pub fn remove(&mut self, key: u32, discriminator: u32) -> bool {
        let removed = self.retain(|k, d, _| k != key || d != discriminator);
        removed > 0
    }

    pub fn remove_value(&mut self, key: u32, discriminator: u32, value: i32) -> bool {
        let removed = self.retain(|k, d, v| k != key || d != discriminator || v != value);
        removed > 0
    }

    /// Keeps selected entries in admission order, rebuilding buckets once. Returns removals.
    pub fn retain<F: FnMut(u32, u32, i32) -> bool>(&mut self, mut keep: F) -> usize {
        let mut write = 0usize;
        for entry in 0..self.entry_count {
            let key = self.keys[entry];
            let discriminator = self.discriminators[entry];
            let value = self.values[entry];
            if !keep(key, discriminator, value) {
                continue;
            }
            if write != entry {
                self.keys[write] = key;
                self.discriminators[write] = discriminator;
                self.values[write] = value;
            }
            write += 1;
        }
        let removed = self.entry_count - write;
        self.entry_count = write;
        if self.buckets.is_empty() {
            return removed;
        }
        for b in self.buckets.iter_mut() {
            *b = NO_ENTRY;
        }
        let mask = self.buckets.len() - 1;
        for entry in 0..self.entry_count {
            let bucket = hash_of(self.keys[entry], self.discriminators[entry], mask);
            self.next_entry[entry] = self.buckets[bucket];
            self.buckets[bucket] = entry as i32;
        }
        removed
    }

    pub fn clear(&mut self) {
        self.entry_count = 0;
        for b in self.buckets.iter_mut() {
            *b = NO_ENTRY;
        }
    }
}

impl Default for IdIndex {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retain_on_empty_index_does_not_underflow_and_preserves_order() {
        let mut empty = IdIndex::new();
        assert_eq!(empty.retain(|_, _, _| true), 0);

        let mut idx = IdIndex::new();
        idx.reserve(8);
        idx.insert(7, 1, 10);
        idx.insert(7, 1, 20);
        idx.insert(7, 1, 30);
        assert_eq!(idx.retain(|_, _, v| v != 20), 1);

        let mut cursor = idx.begin(7, 1);
        assert_eq!(idx.next(&mut cursor), 30);
        assert_eq!(idx.next(&mut cursor), 10);
        assert_eq!(idx.next(&mut cursor), -1);
    }

    #[test]
    fn cleanup_stack_runs_in_reverse_on_drop() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let log = Rc::new(RefCell::new(Vec::new()));
        {
            let mut stack = crate::cleanup::CleanupStack::new();
            let l1 = log.clone();
            stack.push(move || l1.borrow_mut().push(1));
            let l2 = log.clone();
            stack.push(move || l2.borrow_mut().push(2));
        }
        assert_eq!(*log.borrow(), vec![2, 1]);
    }
}
