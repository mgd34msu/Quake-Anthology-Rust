// SPDX-License-Identifier: GPL-2.0-or-later
//! First-hole name-slot index.
//! Port of `src/core/resource-name-index.ts`.

use std::collections::{BTreeSet, HashMap, HashSet};

struct NameSlots {
    slots: BTreeSet<usize>,
    first: usize,
}

/// Source lookup order: a matching name must occur before the first free slot.
pub struct ResourceNameIndex {
    values: Vec<String>,
    reserved: HashSet<usize>,
    names: HashMap<String, NameSlots>,
    free: usize,
}

impl ResourceNameIndex {
    /// Creates an index with `capacity` slots. Panics if `capacity` is 0,
    /// mirroring the TS `RangeError`.
    pub fn new(capacity: usize, reserved: &[usize]) -> Self {
        assert!(capacity >= 1, "Invalid resource capacity");
        let mut index = Self {
            values: vec![String::new(); capacity],
            reserved: reserved.iter().copied().collect(),
            names: HashMap::new(),
            free: 1,
        };
        index.advance();
        index
    }

    pub fn clear(&mut self) {
        for value in &mut self.values {
            value.clear();
        }
        self.names.clear();
        self.free = 1;
        self.advance();
    }

    pub fn set(&mut self, index: usize, value: &str) {
        if index == 0 || index >= self.values.len() || self.reserved.contains(&index) {
            return;
        }
        let previous = self.values[index].clone();
        if previous == value {
            return;
        }
        if !previous.is_empty() {
            if let Some(entry) = self.names.get_mut(&previous) {
                entry.slots.remove(&index);
                if entry.slots.is_empty() {
                    self.names.remove(&previous);
                } else if entry.first == index {
                    entry.first = *entry.slots.first().expect("nonempty slots");
                }
            }
        }
        self.values[index] = value.to_string();
        if value.is_empty() {
            self.free = self.free.min(index);
        } else {
            match self.names.get_mut(value) {
                Some(entry) => {
                    entry.slots.insert(index);
                    entry.first = entry.first.min(index);
                }
                None => {
                    let mut slots = BTreeSet::new();
                    slots.insert(index);
                    self.names.insert(
                        value.to_string(),
                        NameSlots {
                            slots,
                            first: index,
                        },
                    );
                }
            }
            if index == self.free {
                self.advance();
            }
        }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        if name.is_empty() {
            return Some(0);
        }
        match self.names.get(name).map(|entry| entry.first) {
            Some(first) if first < self.free => Some(first),
            _ if self.free < self.values.len() => Some(self.free),
            _ => None,
        }
    }

    fn advance(&mut self) {
        while self.free < self.values.len()
            && (self.reserved.contains(&self.free) || !self.values[self.free].is_empty())
        {
            self.free += 1;
        }
    }
}
