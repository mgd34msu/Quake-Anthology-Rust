// SPDX-License-Identifier: GPL-2.0-or-later
//! Network diagnostics bounds.
//! Port of `src/network/common/diagnostics.ts`
//! (`printablePeerText`, `DiagnosticBudget`).
//!
//! The TS reads `performance.now()`; the Rust budget takes the clock
//! as an explicit millisecond parameter.

/// `printablePeerText`: replace control characters and bound the length.
pub fn printable_peer_text(text: &str, limit: usize) -> String {
    text.chars()
        .map(|ch| if (ch as u32) <= 0x08 || (0x0b..=0x1f).contains(&(ch as u32)) || (ch as u32) == 0x7f { '?' } else { ch })
        .take(limit)
        .collect()
}

/// `DiagnosticBudget`: token bucket bounding per-packet diagnostics.
/// Burst 20, refill 2/second by default.
#[derive(Clone, Copy, Debug)]
pub struct DiagnosticBudget {
    burst: f64,
    per_second: f64,
    tokens: f64,
    last: f64,
}

impl DiagnosticBudget {
    pub fn new(burst: f64, per_second: f64, now_milliseconds: f64) -> Self {
        Self { burst, per_second, tokens: burst, last: now_milliseconds }
    }

    pub fn allow(&mut self, now_milliseconds: f64) -> bool {
        self.tokens = self.burst.min(self.tokens + (now_milliseconds - self.last) / 1000.0 * self.per_second);
        self.last = now_milliseconds;
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

impl Default for DiagnosticBudget {
    fn default() -> Self {
        Self::new(20.0, 2.0, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_text() {
        assert_eq!(printable_peer_text("a\x1bb", 256), "a?b");
        assert_eq!(printable_peer_text("ab\tcd", 256), "ab\tcd");
        assert_eq!(printable_peer_text("abcdef", 3), "abc");
    }

    #[test]
    fn budget() {
        let mut budget = DiagnosticBudget::new(20.0, 2.0, 0.0);
        for _ in 0..20 {
            assert!(budget.allow(0.0));
        }
        assert!(!budget.allow(0.0));
        assert!(budget.allow(500.0));
        assert!(!budget.allow(500.0));
        assert!(budget.allow(2000.0));
    }
}
