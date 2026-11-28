// SPDX-License-Identifier: GPL-2.0-or-later
//! Rcon password guard. Port of `src/network/common/rcon-guard.ts`.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Instant;

/// Compares fixed-length digests so a mismatch does not reveal
/// how much of the password matched.
pub fn password_matches(expected: &str, supplied: &str) -> bool {
    let left = quake_foundation::sha256(expected.as_bytes());
    let right = quake_foundation::sha256(supplied.as_bytes());
    let diff = left
        .iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    diff == 0 && !expected.is_empty()
}

/// Per-source failure backoff for rcon password guesses, bounded table.
pub struct RconGuard {
    free_attempts: u32,
    max_sources: usize,
    failures: HashMap<IpAddr, u32>,
    until: HashMap<IpAddr, Instant>,
}

impl RconGuard {
    pub fn new(free_attempts: u32, max_sources: usize) -> Self {
        Self {
            free_attempts,
            max_sources,
            failures: HashMap::new(),
            until: HashMap::new(),
        }
    }

    pub fn permitted(&self, from: IpAddr) -> bool {
        match self.until.get(&from) {
            None => true,
            Some(until) => Instant::now() >= *until,
        }
    }

    pub fn failed(&mut self, from: IpAddr) {
        if self.max_sources == 0 {
            return;
        }
        if self.failures.len() >= self.max_sources && !self.failures.contains_key(&from) {
            // Evict the entry with the earliest backoff expiry (or arbitrary if none).
            let evict = self
                .failures
                .keys()
                .min_by_key(|ip| self.until.get(*ip))
                .copied();
            if let Some(key) = evict {
                self.failures.remove(&key);
                self.until.remove(&key);
            }
        }
        let failures = self.failures.entry(from).or_insert(0).saturating_add(1);
        *self.failures.get_mut(&from).unwrap() = failures;
        if failures >= self.free_attempts {
            let exp = (failures - self.free_attempts).min(6);
            let backoff_ms = std::cmp::min(60_000, 1000u64.saturating_mul(1u64 << exp));
            self.until.insert(
                from,
                Instant::now() + std::time::Duration::from_millis(backoff_ms),
            );
        }
    }

    pub fn succeeded(&mut self, from: IpAddr) {
        self.failures.remove(&from);
        self.until.remove(&from);
    }
}

impl Default for RconGuard {
    fn default() -> Self {
        Self::new(3, 1024)
    }
}
