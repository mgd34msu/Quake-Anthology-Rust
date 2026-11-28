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

    /// Drops all pending callbacks without running them.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

impl Drop for CleanupStack {
    fn drop(&mut self) {
        self.run_reverse();
    }
}

impl Default for CleanupStack {
    fn default() -> Self {
        Self::new()
    }
}
