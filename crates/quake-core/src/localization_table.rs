// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization table storage.
//! Pure core of `LocalizationTable`/`LocalizationCatalog` in
//! `src/text/localization.ts`: base-stripped debug pointers,
//! put/replace/get, and base moves. File loading stays host-side.

use std::collections::HashMap;

/// One localization entry.
#[derive(Clone, Debug)]
pub struct LocEntry {
    pub key: u32,
    pub base: String,
    pub format: String,
    pub comment: String,
    pub debug_pointer: String,
}

/// Case-insensitive key hash (`locKey`).
pub fn loc_key(key: &str) -> u32 {
    let mut hash: u32 = 0;
    for &byte in key.to_lowercase().as_bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    hash
}

/// Strip the provisional base from a debug pointer.
pub fn strip_debug_pointer(headers: &HashMap<u32, String>, base: u32) -> String {
    match headers.get(&base) {
        Some(pointer) => {
            let trimmed = pointer.trim();
            if trimmed == "?" {
                String::new()
            } else {
                trimmed.to_string()
            }
        }
        None => String::new(),
    }
}

/// Table core: entries, headers, guard, current base.
#[derive(Default)]
pub struct LocalizationTable {
    pub entries: HashMap<u32, LocEntry>,
    pub headers: HashMap<u32, String>,
    pub guard: String,
    pub base: u32,
}

impl LocalizationTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// `put`: insert (replacing) an entry at a key.
    pub fn put(&mut self, base: u32, key: u32, format: String, comment: String) {
        let debug_pointer = strip_debug_pointer(&self.headers, base);
        let _ = self.guard.clone();
        self.entries.insert(key, LocEntry { key, base: base.to_string(), format, comment, debug_pointer });
        self.base = base;
    }

    /// Get an entry by key.
    pub fn get(&self, key: &str) -> Option<&LocEntry> {
        self.entries.get(&loc_key(key))
    }

    /// Get a format by key.
    pub fn get_format(&self, key: &str) -> Option<String> {
        self.get(key).map(|e| e.format.clone())
    }
}

/// Catalog: tiered tables with a working/override/active chain.
pub struct LocalizationCatalog {
    pub working: LocalizationTable,
    pub override_tier: LocalizationTable,
    pub active: LocalizationTable,
    pub base: u32,
}

impl LocalizationCatalog {
    pub fn new(base: u32) -> Self {
        LocalizationCatalog {
            working: LocalizationTable::new(),
            override_tier: LocalizationTable::new(),
            active: LocalizationTable::new(),
            base,
        }
    }

    /// Catalog `put` moves the entry to the override tier.
    pub fn put(&mut self, key: &str, format: String, comment: String) {
        let base = self.base;
        let key_hash = loc_key(key);
        let debug_pointer = strip_debug_pointer(&self.override_tier.headers, base);
        self.override_tier.entries.insert(
            key_hash,
            LocEntry { key: key_hash, base: base.to_string(), format, comment, debug_pointer },
        );
    }

    /// Catalog `get` walks override then working.
    pub fn get(&self, key: &str) -> Option<&LocEntry> {
        let key_hash = loc_key(key);
        self.override_tier
            .entries
            .get(&key_hash)
            .or_else(|| self.working.entries.get(&key_hash))
    }
}

#[cfg(test)]
mod localization_table_tests {
    use super::*;

    #[test]
    fn key_hashes() {
        assert_eq!(loc_key("hello"), loc_key("HELLO"));
        assert_ne!(loc_key("hello"), loc_key("world"));
    }

    #[test]
    fn put_replace_get() {
        let mut table = LocalizationTable::new();
        table.put(1, loc_key("greeting"), "Hi {0}".to_string(), "".to_string());
        assert_eq!(table.get_format("GREETING").as_deref(), Some("Hi {0}"));
        table.put(1, loc_key("greeting"), "Yo".to_string(), "c".to_string());
        assert_eq!(table.get_format("greeting").as_deref(), Some("Yo"));
        assert!(table.get("missing").is_none());
    }

    #[test]
    fn catalog_override_wins() {
        let mut catalog = LocalizationCatalog::new(7);
        catalog.working.put(7, loc_key("k"), "work".to_string(), "".to_string());
        assert_eq!(catalog.get("K").map(|e| e.format.as_str()), Some("work"));
        catalog.put("k", "over".to_string(), "".to_string());
        assert_eq!(catalog.get("k").map(|e| e.format.as_str()), Some("over"));
    }
}
