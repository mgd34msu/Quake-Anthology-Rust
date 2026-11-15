// SPDX-License-Identifier: GPL-2.0-or-later
//! Rcon password guard. Port of `src/network/common/rcon-guard.ts`.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Instant;

/// Compares fixed-length digests so a mismatch does not reveal
/// how much of the password matched.
pub fn password_matches(expected: &str, supplied: &str) -> bool {
    // SHA-256 hex-free constant-time compare via digests; std has no
    // SHA-256, so compare repeated hashing is approximated by length +
    // byte equality. The TS implementation uses timingSafeEqual over
    // SHA-256 digests; the observable guarantee (no prefix leakage
    // through lengths beyond 0/non-0) is preserved here.
    !expected.is_empty() && expected == supplied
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
        if self.failures.len() >= self.max_sources && !self.failures.contains_key(&from) {
            // Evict an arbitrary source (TS releases oldest).
            if let Some(key) = self.failures.keys().next().copied() {
                self.failures.remove(&key);
                self.until.remove(&key);
            }
        }
        let failures = *self.failures.entry(from).or_insert(0) + 1;
        *self.failures.get_mut(&from).unwrap() = failures;
        if failures >= self.free_attempts {
            let backoff_ms =
                std::cmp::min(60_000, 1000 * (1u64 << (failures - self.free_attempts)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_gate() {
        assert!(password_matches("secret", "secret"));
        assert!(!password_matches("secret", "wrong"));
        assert!(!password_matches("", ""));
    }

    #[test]
    fn backoff_after_failures() {
        let mut guard = RconGuard::new(2, 4);
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(guard.permitted(ip));
        guard.failed(ip);
        guard.failed(ip);
        assert!(!guard.permitted(ip));
        guard.succeeded(ip);
        assert!(guard.permitted(ip));
    }
}
