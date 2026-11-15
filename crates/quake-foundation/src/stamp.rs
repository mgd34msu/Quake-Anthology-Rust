// SPDX-License-Identifier: GPL-2.0-or-later
//! Epoch visit marks.
//! Port of `src/foundation/stamp.ts`.
//!
//! Beginning a query is one epoch increment instead of clearing a set
//! or a boolean array, and test/mark are single array accesses.
//! Storage is caller-owned and sized before queries begin.

pub struct StampSet {
    marks: Vec<u32>,
    epoch: u32,
}

impl StampSet {
    /// Creates a stamp set with the given capacity.
    pub fn new(capacity: usize) -> Self {
        Self {
            marks: vec![0u32; capacity],
            epoch: 1,
        }
    }

    pub fn capacity(&self) -> usize {
        self.marks.len()
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Starts a new query. Epoch wrap re-zeroes the marks once.
    pub fn begin(&mut self) {
        if self.epoch == u32::MAX {
            for m in self.marks.iter_mut() {
                *m = 0;
            }
            self.epoch = 1;
        } else {
            self.epoch += 1;
        }
    }

    pub fn test(&self, index: usize) -> bool {
        *self.marks.get(index).unwrap_or(&0) == self.epoch
    }

    /// Returns true the first time an index is marked within this epoch.
    pub fn mark(&mut self, index: usize) -> bool {
        if self.test(index) {
            return false;
        }
        self.marks[index] = self.epoch;
        true
    }

    pub fn value(&self, index: usize) -> u32 {
        self.marks.get(index).copied().unwrap_or(0)
    }

    pub fn restore_mark(&mut self, index: usize, value: u32) {
        self.marks[index] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_marks() {
        let mut s = StampSet::new(4);
        assert!(s.mark(0));
        assert!(!s.mark(0));
        assert!(s.test(0));
        s.begin();
        assert!(!s.test(0));
        assert!(s.mark(0));
    }
}
