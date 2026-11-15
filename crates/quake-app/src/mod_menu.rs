// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod menu model.
//! Port of `src/ui/mods/menu.ts` (`registerModMenu`):
//! root id, search filtering, and toggle rules.

/// Menu root.
pub const MOD_MENU: &str = "menu:mods:root";

/// Search maximum length.
pub const SEARCH_MAX: usize = 80;

/// Row.
#[derive(Clone, Debug, PartialEq)]
pub struct ModMenuRow {
    pub id: String,
    pub title: String,
    pub source: String,
    pub enabled: bool,
    pub unavailable: Option<String>,
}

/// `ModMenuRow` search filter.
pub fn filter_rows(rows: &[ModMenuRow], query: &str) -> Vec<ModMenuRow> {
    let terms: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    rows.iter()
        .filter(|row| {
            let text = format!("{} {}", row.title, row.source).to_lowercase();
            terms.iter().all(|term| text.contains(term))
        })
        .cloned()
        .collect()
}

/// Toggle eligibility: enabled rows can toggle off; unavailable
/// rows cannot toggle.
pub fn can_toggle(row: &ModMenuRow) -> bool {
    row.enabled || row.unavailable.is_none()
}

/// `ModMenuService` status message.
pub fn status_message(rows: &[ModMenuRow], service_status: &str) -> String {
    if !service_status.is_empty() {
        return service_status.to_string();
    }
    format!("{} enabled", rows.iter().filter(|row| row.enabled).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_menu() {
        assert_eq!(MOD_MENU, "menu:mods:root");
        let rows = vec![
            ModMenuRow {
                id: "a".to_string(),
                title: "Alpha Mod".to_string(),
                source: "q1:alpha".to_string(),
                enabled: true,
                unavailable: None,
            },
            ModMenuRow {
                id: "b".to_string(),
                title: "Beta Mod".to_string(),
                source: "q2:beta".to_string(),
                enabled: false,
                unavailable: Some("missing".to_string()),
            },
        ];
        assert_eq!(filter_rows(&rows, "alpha").len(), 1);
        assert_eq!(filter_rows(&rows, "").len(), 2);
        assert!(can_toggle(&rows[0]));
        assert!(!can_toggle(&rows[1]));
        assert_eq!(status_message(&rows, ""), "1 enabled");
        assert_eq!(status_message(&rows, "busy"), "busy");
    }
}
