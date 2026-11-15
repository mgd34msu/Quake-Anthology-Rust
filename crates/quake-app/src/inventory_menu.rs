// SPDX-License-Identifier: GPL-2.0-or-later
//! Inventory menu model.
//! Port of `src/ui/library/inventory.ts`
//! (`registerInventoryMenu`): root id and selection model.

/// Menu root.
pub const INVENTORY_MENU: &str = "menu:application:inventory";

/// Inventory item row.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryRow {
    pub id: String,
    pub label: String,
    pub count: i64,
    pub selected: bool,
}

/// Inventory selection state.
#[derive(Clone, Debug, Default)]
pub struct InventorySelection {
    selected: Option<String>,
}

impl InventorySelection {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconcile the selection against current rows: keep the
    /// selected row, else the default-selected row, else first.
    pub fn reconcile(&mut self, rows: &[InventoryRow]) {
        if self
            .selected
            .as_deref()
            .map_or(false, |id| rows.iter().any(|row| row.id == id))
        {
            return;
        }
        self.selected = rows
            .iter()
            .find(|row| row.selected)
            .map(|row| row.id.clone())
            .or_else(|| rows.first().map(|row| row.id.clone()));
    }

    pub fn select(&mut self, id: &str) {
        self.selected = Some(id.to_string());
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Use enabled only when a selection exists.
    pub fn use_enabled(&self) -> bool {
        self.selected.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_selection() {
        assert_eq!(INVENTORY_MENU, "menu:application:inventory");
        let rows = vec![
            InventoryRow { id: "a".to_string(), label: "A".to_string(), count: 1, selected: false },
            InventoryRow { id: "b".to_string(), label: "B".to_string(), count: 2, selected: true },
        ];
        let mut selection = InventorySelection::new();
        selection.reconcile(&rows);
        assert_eq!(selection.selected(), Some("b"));
        selection.select("a");
        selection.reconcile(&rows);
        assert_eq!(selection.selected(), Some("a"));
        assert!(selection.use_enabled());
        selection.reconcile(&[]);
        assert_eq!(selection.selected(), None);
        assert!(!selection.use_enabled());
    }
}
