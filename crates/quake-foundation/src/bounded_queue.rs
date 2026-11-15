// SPDX-License-Identifier: GPL-2.0-or-later
//! Fixed-capacity drop-oldest history.
//! Port of `src/foundation/bounded-queue.ts`.
//!
//! Storage is one load-sized ring; push/visit/shift are O(1) with no
//! array shifting or per-push allocation. Authoritative output never
//! uses this type: anything that must not lose records belongs in
//! [`crate::EventRing`], whose admission reports backpressure instead
//! of overwriting.

/// Fixed-capacity drop-oldest queue. See module docs.
pub struct BoundedQueue<T> {
    slots: Vec<Option<T>>,
    power_of_two: bool,
    head: usize,
    count: usize,
    dropped: u64,
}

impl<T> BoundedQueue<T> {
    /// Creates a queue with the given capacity (must be >= 1).
    ///
    /// # Panics
    /// Panics if `capacity` is 0.
    pub fn new(capacity: usize) -> Self {
        assert!(
            capacity >= 1,
            "Bounded queue capacity must be a positive safe integer"
        );
        let power_of_two = capacity.is_power_of_two();
        let mut slots = Vec::with_capacity(capacity);
        slots.resize_with(capacity, || None);
        Self {
            slots,
            power_of_two,
            head: 0,
            count: 0,
            dropped: 0,
        }
    }

    #[inline]
    fn wrap(&self, index: usize) -> usize {
        if self.power_of_two {
            index & (self.slots.len() - 1)
        } else {
            index % self.slots.len()
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Appends one value, discarding the oldest when full.
    pub fn push(&mut self, value: T) {
        if self.count >= self.capacity() {
            self.slots[self.head] = Some(value);
            self.head = self.wrap(self.head + 1);
            self.dropped += 1;
            return;
        }
        let idx = self.wrap(self.head + self.count);
        self.slots[idx] = Some(value);
        self.count += 1;
    }

    /// Removes and returns the oldest value, or `None` when empty.
    pub fn shift(&mut self) -> Option<T> {
        if self.count == 0 {
            return None;
        }
        let value = self.slots[self.head].take();
        self.head = self.wrap(self.head + 1);
        self.count -= 1;
        value
    }

    pub fn peek_oldest(&self) -> Option<&T> {
        if self.count == 0 {
            return None;
        }
        self.slots[self.head].as_ref()
    }

    pub fn peek_newest(&self) -> Option<&T> {
        if self.count == 0 {
            return None;
        }
        let idx = self.wrap(self.head + self.count - 1);
        self.slots[idx].as_ref()
    }

    /// Visits retained values oldest first, allocating nothing.
    pub fn for_each<F: FnMut(&T, usize)>(&self, mut visit: F) {
        for index in 0..self.count {
            let idx = self.wrap(self.head + index);
            if let Some(value) = self.slots[idx].as_ref() {
                visit(value, index);
            }
        }
    }

    pub fn at(&self, index: usize) -> Option<&T> {
        if index >= self.count {
            return None;
        }
        let idx = self.wrap(self.head + index);
        self.slots[idx].as_ref()
    }

    pub fn find_index<F: FnMut(&T) -> bool>(&self, mut predicate: F) -> Option<usize> {
        for index in 0..self.count {
            let idx = self.wrap(self.head + index);
            if let Some(value) = self.slots[idx].as_ref() {
                if predicate(value) {
                    return Some(index);
                }
            }
        }
        None
    }

    /// Replaces the value at an index, or appends when `index == len`
    /// and capacity remains.
    ///
    /// # Panics
    /// Panics if `index > len`.
    pub fn set_at(&mut self, index: usize, value: T) {
        if index == self.count {
            self.push(value);
            return;
        }
        assert!(
            index < self.count,
            "Bounded queue index is outside retained values"
        );
        let idx = self.wrap(self.head + index);
        self.slots[idx] = Some(value);
    }

    /// Removes the first matching retained value, compacting the ring.
    pub fn remove_first<F: FnMut(&T) -> bool>(&mut self, mut predicate: F) -> bool {
        for index in 0..self.count {
            let idx = self.wrap(self.head + index);
            let matches = self.slots[idx].as_ref().is_some_and(|v| predicate(v));
            if !matches {
                continue;
            }
            for move_idx in index..(self.count - 1) {
                let from = self.wrap(self.head + move_idx + 1);
                let to = self.wrap(self.head + move_idx);
                self.slots[to] = self.slots[from].take();
            }
            let last = self.wrap(self.head + self.count - 1);
            self.slots[last] = None;
            self.count -= 1;
            return true;
        }
        false
    }

    /// Keeps only matching values in their current order, compacting the ring.
    pub fn retain<F: FnMut(&T) -> bool>(&mut self, mut predicate: F) {
        let mut write = 0usize;
        for index in 0..self.count {
            let idx = self.wrap(self.head + index);
            let keep = self.slots[idx].as_ref().is_some_and(|v| predicate(v));
            if !keep {
                continue;
            }
            if write != index {
                let from = self.wrap(self.head + index);
                let to = self.wrap(self.head + write);
                self.slots[to] = self.slots[from].take();
            }
            write += 1;
        }
        for index in write..self.count {
            let idx = self.wrap(self.head + index);
            self.slots[idx] = None;
        }
        self.count = write;
    }

    /// Removes every retained value oldest first and returns them as a Vec.
    pub fn take_all(&mut self) -> Vec<T>
    where
        T: Clone,
    {
        let out = self.to_vec();
        self.clear();
        out
    }

    /// Vec copy for boundaries that already speak in Vecs.
    pub fn to_vec(&self) -> Vec<T>
    where
        T: Clone,
    {
        let mut out = Vec::with_capacity(self.count);
        self.for_each(|value, _| out.push(value.clone()));
        out
    }

    /// All values oldest first, consuming clones. Convenience for non-Clone-free checks.
    pub fn as_slice_ordered(&self) -> Vec<usize> {
        (0..self.count).collect()
    }

    pub fn clear(&mut self) {
        for slot in self.slots.iter_mut() {
            *slot = None;
        }
        self.head = 0;
        self.count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_drops_oldest_when_full() {
        let mut q = BoundedQueue::new(3);
        q.push(1);
        q.push(2);
        q.push(3);
        q.push(4);
        assert_eq!(q.len(), 3);
        assert_eq!(q.dropped(), 1);
        assert_eq!(q.peek_oldest(), Some(&2));
        assert_eq!(q.shift(), Some(2));
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn non_power_of_two_capacity_works() {
        let mut q = BoundedQueue::new(5);
        for i in 0..8 {
            q.push(i);
        }
        assert_eq!(q.len(), 5);
        assert_eq!(q.dropped(), 3);
    }

    #[test]
    fn retain_and_remove_first() {
        let mut q = BoundedQueue::new(6);
        for i in 0..6 {
            q.push(i);
        }
        assert!(q.remove_first(|v| *v == 2));
        assert_eq!(q.len(), 5);
        q.retain(|v| *v % 2 == 0);
        assert_eq!(q.len(), 2);
    }
}
