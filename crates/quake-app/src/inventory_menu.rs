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
            .is_some_and(|id| rows.iter().any(|row| row.id == id))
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
