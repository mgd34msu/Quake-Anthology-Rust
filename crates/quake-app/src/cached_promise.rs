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

impl<K, V> Default for PendingLoadCache<K, V>
where
    K: Eq + Hash,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> PendingLoadCache<K, V>
where
    K: Eq + Hash,
{
    pub fn new() -> Self {
        PendingLoadCache {
            entries: HashMap::new(),
            next: 0,
        }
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
