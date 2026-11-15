// NEEDS-LIB-REGISTRATION: pub mod app_startup_library; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Library menu live layer.
//! Port of `src/ui/library/menu.ts` (`registerLibraryMenu`,
//! `LibraryEntry`): query filtering, scope view save/restore,
//! selection normalization, open/refresh/stop/create wiring, and
//! status text. `NativeUiController` stays host-bound; this module
//! owns the pure menu model over `ui_controller` kernels.

use std::collections::HashMap;

/// Library entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryEntry {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub unavailable: Option<String>,
}

impl LibraryEntry {
    /// Is the entry activatable (no `unavailable` reason)?
    pub fn available(&self) -> bool {
        self.unavailable.is_none()
    }

    /// Search haystack: label plus detail.
    pub fn haystack(&self) -> String {
        format!("{} {}", self.label, self.detail.clone().unwrap_or_default())
    }
}

/// Library service shape (`LibraryMenuService`).
#[derive(Clone, Debug, Default)]
pub struct LibraryService {
    pub scope: String,
    pub entries: Vec<LibraryEntry>,
    pub status: String,
    pub has_stop: bool,
    pub has_create: bool,
}

/// Control ids and geometry used by `registerLibraryMenu`.
pub const SEARCH_ID: &str = "ui:library:search";
pub const ENTRIES_ID: &str = "ui:library:entries";
pub const SEARCH_MAX_LENGTH: usize = 80;
pub const NAME_MAX_LENGTH: usize = 128;
pub const LIST_ROW_HEIGHT: i32 = 33;

/// Filter entries by case-insensitive query substring.
pub fn filter_entries(entries: &[LibraryEntry], query: &str) -> Vec<LibraryEntry> {
    if query.is_empty() {
        return entries.to_vec();
    }
    let needle = query.to_ascii_lowercase();
    entries
        .iter()
        .filter(|entry| entry.haystack().to_ascii_lowercase().contains(&needle))
        .cloned()
        .collect()
}

/// Normalize selection: keep if still present, else first entry.
pub fn normalize_selection(selected: Option<&str>, entries: &[LibraryEntry]) -> Option<String> {
    if let Some(current) = selected {
        if entries.iter().any(|entry| entry.id == current) {
            return Some(current.to_string());
        }
    }
    entries.first().map(|entry| entry.id.clone())
}

/// Per-scope saved view (`views` map in TS).
#[derive(Clone, Debug, Default)]
pub struct ScopeViews {
    views: HashMap<String, (String, Option<String>)>,
}

impl ScopeViews {
    pub fn new() -> Self {
        Self::default()
    }

    /// Save the current scope view before switching.
    pub fn save(&mut self, scope: &str, query: &str, selected: Option<&str>) {
        self.views.insert(
            scope.to_string(),
            (query.to_string(), selected.map(str::to_string)),
        );
    }

    /// Restore the next scope view (empty defaults on first visit).
    pub fn restore(&self, scope: &str) -> (String, Option<String>) {
        self.views.get(scope).cloned().unwrap_or_default()
    }

    /// Swap scopes: save old, restore new.
    pub fn swap(
        &mut self,
        old_scope: &str,
        next_scope: &str,
        query: &str,
        selected: Option<&str>,
    ) -> (String, Option<String>) {
        if old_scope != next_scope {
            self.save(old_scope, query, selected);
            let restored = self.restore(next_scope);
            return restored;
        }
        (query.to_string(), selected.map(str::to_string))
    }
}

/// Activate an entry id if available.
pub fn activate_entry(entries: &[LibraryEntry], id: &str) -> Option<String> {
    entries
        .iter()
        .find(|entry| entry.id == id && entry.available())
        .map(|entry| entry.id.clone())
}

/// Open-button enabled fact.
pub fn open_enabled(selected: Option<&str>, entries: &[LibraryEntry]) -> bool {
    match selected {
        None => false,
        Some(id) => entries
            .iter()
            .any(|entry| entry.id == id && entry.available()),
    }
}

/// Status text when not provided by the service.
pub fn status_text(service_status: &str, entry_count: usize) -> String {
    if !service_status.is_empty() {
        return service_status.to_string();
    }
    if entry_count == 0 {
        return "No matching entries".to_string();
    }
    String::new()
}

/// List row for one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryRow {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub enabled: bool,
}

pub fn library_row(entry: &LibraryEntry) -> LibraryRow {
    LibraryRow {
        id: entry.id.clone(),
        label: entry.label.clone(),
        detail: entry
            .unavailable
            .clone()
            .unwrap_or_else(|| entry.detail.clone().unwrap_or_default()),
        enabled: entry.available(),
    }
}

/// Create-name submit gate (non-blank name).
pub fn can_submit_create(name: &str) -> bool {
    !name.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<LibraryEntry> {
        vec![
            LibraryEntry {
                id: "a".to_string(),
                label: "Alpha".to_string(),
                detail: Some("one".to_string()),
                unavailable: None,
            },
            LibraryEntry {
                id: "b".to_string(),
                label: "Beta".to_string(),
                detail: None,
                unavailable: Some("locked".to_string()),
            },
            LibraryEntry {
                id: "c".to_string(),
                label: "Alphabet".to_string(),
                detail: Some("two".to_string()),
                unavailable: None,
            },
        ]
    }

    #[test]
    fn filter_case_insensitive() {
        assert_eq!(filter_entries(&entries(), "ALPHA").len(), 2);
        assert_eq!(filter_entries(&entries(), "nope").len(), 0);
        assert_eq!(filter_entries(&entries(), "").len(), 3);
        assert_eq!(filter_entries(&entries(), "one").len(), 1);
    }

    #[test]
    fn selection_normalization() {
        let filtered = filter_entries(&entries(), "alpha");
        assert_eq!(
            normalize_selection(Some("b"), &filtered).as_deref(),
            Some("a")
        );
        assert_eq!(
            normalize_selection(Some("a"), &filtered).as_deref(),
            Some("a")
        );
        assert_eq!(normalize_selection(None, &filtered).as_deref(), Some("a"));
        assert_eq!(normalize_selection(Some("a"), &[]), None);
    }

    #[test]
    fn scope_view_swap() {
        let mut views = ScopeViews::new();
        let (query, selected) = views.swap("s1", "s2", "hi", Some("a"));
        assert_eq!(query, "");
        assert_eq!(selected, None);
        let (query, selected) = views.swap("s2", "s1", "yo", Some("b"));
        assert_eq!(query, "hi");
        assert_eq!(selected.as_deref(), Some("a"));
        let (query, selected) = views.swap("s1", "s1", "keep", Some("c"));
        assert_eq!(query, "keep");
        assert_eq!(selected.as_deref(), Some("c"));
    }

    #[test]
    fn activation_and_status() {
        let list = entries();
        assert_eq!(activate_entry(&list, "a").as_deref(), Some("a"));
        assert_eq!(activate_entry(&list, "b"), None);
        assert!(open_enabled(Some("a"), &list));
        assert!(!open_enabled(Some("b"), &list));
        assert_eq!(status_text("", 0), "No matching entries");
        assert_eq!(status_text("", 2), "");
        assert_eq!(status_text("busy", 0), "busy");
        assert!(can_submit_create("  my lib  "));
        assert!(!can_submit_create("   "));
        assert_eq!(library_row(&list[1]).detail, "locked");
    }
}
