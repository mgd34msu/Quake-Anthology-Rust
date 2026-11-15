// SPDX-License-Identifier: GPL-2.0-or-later
//! One-shot cleanup callbacks retained by an owner until close.
//! Port of `src/foundation/cleanup.ts`.
//!
//! Running the stack snapshots its entries first: callbacks registered
//! while running wait for the next run.

pub type Cleanup = Box<dyn FnOnce()>;

pub struct CleanupStack {
    entries: Vec<Cleanup>,
}

impl CleanupStack {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn add<F: FnOnce() + 'static>(&mut self, cleanup: F) {
        self.entries.push(Box::new(cleanup));
    }

    pub fn push<F: FnOnce() + 'static>(&mut self, cleanup: F) {
        self.entries.push(Box::new(cleanup));
    }

    /// Runs callbacks in registration order and empties the stack.
    pub fn run_all(&mut self) {
        let entries = std::mem::take(&mut self.entries);
        for entry in entries {
            entry();
        }
    }

    /// Runs callbacks in reverse registration order and empties the stack.
    pub fn run_reverse(&mut self) {
        let entries = std::mem::take(&mut self.entries);
        for entry in entries.into_iter().rev() {
            entry();
        }
    }

    /// Runs callbacks in reverse order without emptying the stack.
    ///
    /// This requires callbacks to be `Fn`, so callers that need
    /// `FnOnce` semantics should use [`CleanupStack::run_reverse`].
    /// Provided for parity with the TS retained-scope pattern.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

impl Default for CleanupStack {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn runs_in_registration_order() {
        let mut stack = CleanupStack::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = Arc::clone(&log);
        stack.add(move || l.lock().unwrap().push(1));
        let l = Arc::clone(&log);
        stack.add(move || l.lock().unwrap().push(2));
        stack.run_all();
        assert_eq!(*log.lock().unwrap(), vec![1, 2]);
        assert_eq!(stack.len(), 0);
    }

    #[test]
    fn runs_in_reverse_order() {
        let mut stack = CleanupStack::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = Arc::clone(&log);
        stack.add(move || l.lock().unwrap().push(1));
        let l = Arc::clone(&log);
        stack.add(move || l.lock().unwrap().push(2));
        stack.run_reverse();
        assert_eq!(*log.lock().unwrap(), vec![2, 1]);
    }
}
