// SPDX-License-Identifier: GPL-2.0-or-later
//! Rcon password guard.
//! Port of `src/network/common/rcon-guard.ts`
//! (`passwordMatches`, `RconGuard`): fixed-length digest
//! comparison plus per-source failure backoff with a bounded
//! table.

use quake_foundation::sha256;

/// Compares fixed-length digests so a mismatch does not reveal
/// how much of the password matched.
pub fn password_matches(expected: &str, supplied: &str) -> bool {
    let left = sha256(expected.as_bytes());
    let right = sha256(supplied.as_bytes());
    left.iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
        && !expected.is_empty()
}

/// Per-source failure backoff for rcon password guesses, with a
/// bounded table.
pub struct RconGuard {
    free_attempts: i32,
    capacity: usize,
    next_evict: usize,
    sources: Vec<Option<String>>,
    failures: Vec<i32>,
    until: Vec<f64>,
}

impl RconGuard {
    pub fn new(free_attempts: i32, max_sources: usize) -> Self {
        Self {
            free_attempts,
            capacity: max_sources,
            next_evict: 0,
            sources: vec![None; max_sources],
            failures: vec![0; max_sources],
            until: vec![0.0; max_sources],
        }
    }

    fn slot(&self, from: &str) -> Option<usize> {
        self.sources
            .iter()
            .position(|slot| slot.as_deref() == Some(from))
    }

    fn claim(&mut self, from: &str) -> Option<usize> {
        if self.capacity == 0 {
            return None;
        }
        if let Some(slot) = self.slot(from) {
            return Some(slot);
        }
        let slot = match self.sources.iter().position(|slot| slot.is_none()) {
            Some(free) => free,
            None => {
                let evicted = self.next_evict % self.capacity;
                self.next_evict = (evicted + 1) % self.capacity;
                evicted
            }
        };
        self.sources[slot] = Some(from.to_string());
        self.failures[slot] = 0;
        self.until[slot] = 0.0;
        Some(slot)
    }

    pub fn permitted(&self, from: &str, now: f64) -> bool {
        match self.slot(from) {
            None => true,
            Some(slot) => now >= self.until[slot],
        }
    }

    pub fn failed(&mut self, from: &str, now: f64) {
        let Some(slot) = self.claim(from) else {
            return;
        };
        let failures = self.failures[slot].saturating_add(1);
        self.failures[slot] = failures;
        if failures >= self.free_attempts {
            let exp = (failures - self.free_attempts).clamp(0, 10);
            self.until[slot] = now + (1000.0 * 2f64.powi(exp)).min(60_000.0);
        }
    }

    pub fn succeeded(&mut self, from: &str) {
        if let Some(slot) = self.slot(from) {
            self.sources[slot] = None;
        }
    }
}
