// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest string encoding and caching.
//! Port of `src/compat/q2/guest-strings.ts` (`latin1Bytes`,
//! `ReusableGuestString` / `CommandGuestStrings` policy).

use std::collections::HashMap;

/// `latin1Bytes`: UTF-16 code units masked to bytes.
pub fn latin1_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().map(|unit| (unit & 255) as u8).collect()
}

/// Whether `bytes` need a fresh allocation given the current capacity.
pub fn needs_allocation(capacity: usize, bytes_len: usize) -> bool {
    bytes_len + 1 > capacity
}

/// The capacity a block needs for a byte length (terminated).
pub fn terminated_len(bytes_len: usize) -> usize {
    bytes_len + 1
}

/// A reusable guest string slot (policy model).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReusableGuestString {
    pub address: Option<usize>,
    pub capacity: usize,
    pub text: Option<String>,
}

impl ReusableGuestString {
    /// Whether the current text matches (no rewrite needed).
    pub fn same_text(&self, text: &str) -> bool {
        self.text.as_deref() == Some(text)
    }

    /// Plan a set: returns the address to use and whether an allocation
    /// is required. Identical text is served from the existing address.
    pub fn plan_set(&self, text: &str, bytes_len: usize) -> (Option<usize>, bool) {
        if self.address.is_some() && self.same_text(text) {
            (self.address, false)
        } else {
            (self.address, self.address.is_none() || needs_allocation(self.capacity, bytes_len))
        }
    }

    /// Record a successful set.
    pub fn record(&mut self, address: usize, capacity: usize, text: &str) {
        self.address = Some(address);
        self.capacity = capacity;
        self.text = Some(text.to_string());
    }

    /// A byte set clears the text cache.
    pub fn record_bytes(&mut self, address: usize, capacity: usize) {
        self.address = Some(address);
        self.capacity = capacity;
        self.text = None;
    }
}

/// Command-scoped guest strings (policy model).
#[derive(Clone, Debug, Default)]
pub struct CommandGuestStrings {
    pub key: Option<String>,
    strings: HashMap<String, usize>,
    blocks: Vec<(usize, usize)>,
}

impl CommandGuestStrings {
    /// A fresh command scope.
    pub fn new() -> Self {
        Self::default()
    }

    /// The address for text in this command, or None to allocate.
    pub fn get(&self, command: &str, text: &str) -> Option<usize> {
        if self.key.as_deref() != Some(command) {
            return None;
        }
        self.strings.get(text).copied()
    }

    /// Record a new handout; a new command key invalidates the scope.
    pub fn record(&mut self, command: &str, text: &str, address: usize, block_bytes: usize) {
        if self.key.as_deref() != Some(command) {
            self.strings.clear();
            self.blocks.clear();
            self.key = Some(command.to_string());
        }
        self.strings.insert(text.to_string(), address);
        self.blocks.push((address, block_bytes));
    }

    /// Blocks handed out in the current scope.
    pub fn blocks(&self) -> &[(usize, usize)] {
        &self.blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin1_masks_code_units() {
        assert_eq!(latin1_bytes("AB"), vec![65, 66]);
        assert_eq!(latin1_bytes("é"), vec![233]);
        // Astral code points become surrogate units first
        assert_eq!(latin1_bytes("😀"), latin1_bytes("\u{1f600}"));
        assert_eq!(latin1_bytes("😀").len(), 2);
    }

    #[test]
    fn reusable_caches_same_text() {
        let mut slot = ReusableGuestString::default();
        let (_, allocate) = slot.plan_set("hello", 5);
        assert!(allocate);
        slot.record(100, 16, "hello");
        let (address, allocate) = slot.plan_set("hello", 5);
        assert_eq!(address, Some(100));
        assert!(!allocate);
        let (_, allocate) = slot.plan_set("longer text here", 16);
        assert!(allocate);
    }

    #[test]
    fn command_scope_resets_on_key_change() {
        let mut scope = CommandGuestStrings::new();
        scope.record("cmd1", "a", 10, 8);
        scope.record("cmd1", "b", 20, 8);
        assert_eq!(scope.get("cmd1", "a"), Some(10));
        assert_eq!(scope.get("cmd1", "b"), Some(20));
        scope.record("cmd2", "a", 30, 8);
        assert_eq!(scope.get("cmd2", "a"), Some(30));
        assert_eq!(scope.get("cmd2", "b"), None);
        assert_eq!(scope.blocks().len(), 1);
    }
}
