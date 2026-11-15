// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld delta-request window.
//! Port of `recordDeltaRequest` in
//! `src/network/q1/quakeworld.ts` (the 64-sequence
//! retention window for delta requests).

use std::collections::BTreeMap;

/// `recordDeltaRequest` window state.
#[derive(Clone, Debug, Default)]
pub struct QwDeltaWindow {
    requests: BTreeMap<i64, Option<i64>>,
}

impl QwDeltaWindow {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a request, evicting entries 64 or more old.
    pub fn record(&mut self, command_sequence: i64, base_sequence: Option<i64>) {
        self.requests.insert(command_sequence, base_sequence);
        self.requests.retain(|sequence, _| *sequence > command_sequence - 64);
    }

    pub fn get(&self, command_sequence: i64) -> Option<Option<i64>> {
        self.requests.get(&command_sequence).copied()
    }

    pub fn len(&self) -> usize {
        self.requests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }
}

#[cfg(test)]
mod qw_delta_window_tests {
    use super::*;

    #[test]
    fn window() {
        let mut window = QwDeltaWindow::new();
        for seq in 0..=100 {
            window.record(seq, Some(seq - 1));
        }
        assert_eq!(window.len(), 64);
        assert_eq!(window.get(37), Some(Some(36)));
        assert!(window.get(36).is_none());
        let mut window = QwDeltaWindow::new();
        window.record(10, None);
        assert_eq!(window.get(10), Some(None));
        window.record(10, Some(5));
        assert_eq!(window.get(10), Some(Some(5)));
    }
}
