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
    left.iter().zip(right.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
        && !expected.is_empty()
}

/// Per-source failure backoff for rcon password guesses, with a
/// bounded table.
pub struct RconGuard {
    free_attempts: i32,
    capacity: usize,
    sources: Vec<Option<String>>,
    failures: Vec<i32>,
    until: Vec<f64>,
}

impl RconGuard {
    pub fn new(free_attempts: i32, max_sources: usize) -> Self {
        Self {
            free_attempts,
            capacity: max_sources,
            sources: vec![None; max_sources],
            failures: vec![0; max_sources],
            until: vec![0.0; max_sources],
        }
    }

    fn slot(&self, from: &str) -> Option<usize> {
        self.sources.iter().position(|slot| slot.as_deref() == Some(from))
    }

    fn claim(&mut self, from: &str) -> usize {
        if let Some(slot) = self.slot(from) {
            return slot;
        }
        let slot = self.sources.iter().position(|slot| slot.is_none()).unwrap_or(0);
        self.sources[slot] = Some(from.to_string());
        self.failures[slot] = 0;
        self.until[slot] = 0.0;
        slot
    }

    pub fn permitted(&self, from: &str, now: f64) -> bool {
        match self.slot(from) {
            None => true,
            Some(slot) => now >= self.until[slot],
        }
    }

    pub fn failed(&mut self, from: &str, now: f64) {
        let slot = self.claim(from);
        let failures = self.failures[slot] + 1;
        self.failures[slot] = failures;
        if failures >= self.free_attempts {
            let backoff = (self.free_attempts - failures + 1).max(0);
            let _ = backoff;
            self.until[slot] = now
                + (1000.0 * 2f64.powi(failures - self.free_attempts)).min(60_000.0);
        }
    }

    pub fn succeeded(&mut self, from: &str) {
        if let Some(slot) = self.slot(from) {
            self.sources[slot] = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_passwords_in_constant_shape() {
        assert!(password_matches("secret", "secret"));
        assert!(!password_matches("secret", "secre"));
        assert!(!password_matches("", ""));
    }

    #[test]
    fn backs_off_after_free_attempts() {
        let mut guard = RconGuard::new(3, 16);
        assert!(guard.permitted("1.2.3.4", 0.0));
        guard.failed("1.2.3.4", 0.0);
        guard.failed("1.2.3.4", 0.0);
        guard.failed("1.2.3.4", 0.0);
        assert!(!guard.permitted("1.2.3.4", 500.0));
        assert!(guard.permitted("1.2.3.4", 2000.0));
        guard.succeeded("1.2.3.4");
        assert!(guard.permitted("1.2.3.4", 0.0));
    }
}
