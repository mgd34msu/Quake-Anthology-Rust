// SPDX-License-Identifier: GPL-2.0-or-later
//! Pending-load cache with rejection eviction.
//! Port of `cacheEvictingRejection`
//! (`src/app/bootstrap/cached-promise.ts`): a rejection is dropped from
//! the map so a transient failure can be retried; the eviction is
//! identity-compared so a stale rejection never drops a newer load.

use std::collections::HashMap;
use std::hash::Hash;

/// Identity of one pending load (the JS promise identity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadToken(u64);

/// A pending-load cache keyed by any hashable key.
pub struct PendingLoadCache<K, V> {
    entries: HashMap<K, (LoadToken, V)>,
    next: u64,
}

impl<K, V> PendingLoadCache<K, V>
where
    K: Eq + Hash,
{
    pub fn new() -> Self {
        PendingLoadCache { entries: HashMap::new(), next: 0 }
    }

    /// Stores a pending load under `key`, returning its identity.
    pub fn begin_load(&mut self, key: K, value: V) -> LoadToken {
        self.next += 1;
        let token = LoadToken(self.next);
        self.entries.insert(key, (token, value));
        token
    }

    /// The cached value for `key`, if any.
    pub fn get(&self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|(_, value)| value)
    }

    /// `cacheEvictingRejection`: drops a rejection from the cache, but
    /// only when the cached entry is still the load that rejected.
    pub fn evict_rejection(&mut self, key: &K, token: LoadToken) -> bool {
        match self.entries.get(key) {
            Some((stored, _)) if *stored == token => {
                self.entries.remove(key);
                true
            }
            _ => false,
        }
    }

    /// Stores `key`'s load result: successes are cached, rejections are
    /// evicted (by identity) so the call can be retried.
    pub fn settle<E>(&mut self, key: K, token: LoadToken, result: Result<V, E>) -> Result<&V, E>
    where
        K: Clone,
    {
        match result {
            Ok(value) => {
                self.entries.insert(key.clone(), (token, value));
                Ok(self.get(&key).unwrap())
            }
            Err(error) => {
                self.evict_rejection(&key, token);
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_and_reads() {
        let mut cache = PendingLoadCache::new();
        let token = cache.begin_load("a", 1);
        assert_eq!(cache.get(&"a"), Some(&1));
        let next = cache.begin_load("a", 2);
        assert_ne!(token, next);
        assert_eq!(cache.get(&"a"), Some(&2));
    }

    #[test]
    fn identity_compared_eviction() {
        let mut cache = PendingLoadCache::new();
        let stale = cache.begin_load("a", 1);
        let fresh = cache.begin_load("a", 2);
        // A stale rejection never drops the newer load.
        assert!(!cache.evict_rejection(&"a", stale));
        assert_eq!(cache.get(&"a"), Some(&2));
        // The current load's rejection does evict.
        assert!(cache.evict_rejection(&"a", fresh));
        assert_eq!(cache.get(&"a"), None);
        // Unknown keys and tokens never evict.
        assert!(!cache.evict_rejection(&"missing", fresh));
    }

    #[test]
    fn rejections_can_be_retried() {
        let mut cache = PendingLoadCache::new();
        let token = cache.begin_load("a", 1);
        let _settled = cache.settle("a", token, Err::<i32, _>(std::io::Error::new(std::io::ErrorKind::Other, "boom")));
        assert_eq!(cache.get(&"a"), None);
        let retry = cache.begin_load("a", 3);
        assert_eq!(cache.get(&"a"), Some(&3));
        let _ = cache.settle::<std::io::Error>("a", retry, Ok(4));
        assert_eq!(cache.get(&"a"), Some(&4));
    }
}
