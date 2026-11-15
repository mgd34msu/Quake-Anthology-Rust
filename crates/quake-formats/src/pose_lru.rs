// SPDX-License-Identifier: GPL-2.0-or-later
//! Interpolated pose cache.
//! Port of `src/formats/q12-model/pose-lru.ts` (`PoseLru`):
//! a bounded recency cache keyed by owner identity plus a
//! lerp string, with a capped entry count.

use std::collections::HashMap;

/// Bounded recency cache for interpolated poses.
pub struct PoseLru<V> {
    limit: usize,
    entries: HashMap<String, V>,
    order: Vec<String>,
}

impl<V> PoseLru<V> {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            entries: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub fn size(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&mut self, key: &str) -> Option<V>
    where
        V: Clone,
    {
        let value = self.entries.get(key).cloned()?;
        self.order.retain(|entry| entry != key);
        self.order.push(key.to_string());
        Some(value)
    }

    pub fn set(&mut self, key: &str, value: V) {
        self.order.retain(|entry| entry != key);
        self.entries.insert(key.to_string(), value);
        self.order.push(key.to_string());
        while self.entries.len() > self.limit {
            let oldest = self.order.remove(0);
            self.entries.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest() {
        let mut cache: PoseLru<i32> = PoseLru::new(2);
        cache.set("a", 1);
        cache.set("b", 2);
        cache.set("c", 3);
        assert_eq!(cache.size(), 2);
        assert!(cache.get("a").is_none());
        assert_eq!(cache.get("c"), Some(3));
    }

    #[test]
    fn refreshes_recency() {
        let mut cache: PoseLru<i32> = PoseLru::new(2);
        cache.set("a", 1);
        cache.set("b", 2);
        assert_eq!(cache.get("a"), Some(1));
        cache.set("c", 3);
        assert_eq!(cache.get("b"), None);
        assert_eq!(cache.get("a"), Some(1));
    }
}
