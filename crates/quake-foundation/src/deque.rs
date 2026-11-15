// SPDX-License-Identifier: GPL-2.0-or-later
//! Insertion-ordered deque.
//! Port of `src/core/commands/deque.ts` (`Deque`): cheap front
//! removal and front insertion for pending command chunks.

use std::collections::VecDeque;

/// Insertion-ordered queue with cheap front removal and front
/// insertion for pending command chunks.
pub struct Deque<T> {
    items: VecDeque<T>,
    alloc_start: usize,
}

impl<T> Deque<T> {
    pub fn new() -> Self {
        Self {
            items: VecDeque::new(),
            alloc_start: 0,
        }
    }

    pub fn live(&self) -> usize {
        self.items.len()
    }

    pub fn admit(&mut self, record: T) {
        self.items.push_back(record);
        self.alloc_start += 1;
    }

    pub fn head(&self) -> Option<&T> {
        self.items.front()
    }

    pub fn at(&self, index: i64) -> Option<&T> {
        if index < 0 {
            return None;
        }
        self.items.get(index as usize)
    }

    pub fn replace_at_offset(&mut self, index: i64, record: T) -> Result<(), String> {
        if index < 0 || index as usize >= self.live() {
            return Err("Deque offset outside live records".to_string());
        }
        self.items[index as usize] = record;
        Ok(())
    }

    pub fn remove_at_offset(&mut self, index: i64) -> Result<(), String> {
        if index < 0 || index as usize >= self.live() {
            return Err("Deque offset outside live records".to_string());
        }
        if index == 0 {
            self.shift();
            return Ok(());
        }
        self.items.remove(index as usize);
        Ok(())
    }

    pub fn shift(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub fn prepend(&mut self, records: Vec<T>) {
        for record in records.into_iter().rev() {
            self.items.push_front(record);
        }
    }

    pub fn snapshot(&self) -> Vec<&T> {
        self.items.iter().collect()
    }
}

impl<T> Default for Deque<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_and_shifts() {
        let mut deque = Deque::new();
        deque.admit(1);
        deque.admit(2);
        assert_eq!(deque.live(), 2);
        assert_eq!(deque.head(), Some(&1));
        assert_eq!(deque.shift(), Some(1));
        assert_eq!(deque.head(), Some(&2));
    }

    #[test]
    fn prepends_and_replaces() {
        let mut deque = Deque::new();
        deque.admit(3);
        deque.prepend(vec![1, 2]);
        assert_eq!(deque.snapshot(), vec![&1, &2, &3]);
        deque.replace_at_offset(0, 9).unwrap();
        assert_eq!(deque.head(), Some(&9));
        assert!(deque.replace_at_offset(99, 0).is_err());
    }
}
