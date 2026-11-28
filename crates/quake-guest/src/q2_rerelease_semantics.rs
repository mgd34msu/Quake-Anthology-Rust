// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease inventory resolution.
//! Port of `src/compat/q2/rerelease/semantics.ts`
//! (`rereleaseInventoryItems`, validation kernel).
//!
//! Resolve declared item identities through the original API or explicit
//! source slots.

/// One inventory declaration row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryRow {
    pub item: String,
    pub source_kind: String,
    pub source_index: Option<i64>,
    pub source_name: Option<String>,
    pub capacity: i64,
}

/// One resolved inventory item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedInventoryItem {
    pub item: String,
    pub source_index: i64,
    pub capacity: i64,
}

/// Resolve inventory rows into source slots.
///
/// `lookup` stands in for the `Bot_GetItemID` game call (name -> index);
/// `inventory_count` is the client slot count; `cells_item`/`cells_index`
/// is the armor cells slot.
pub fn rerelease_inventory_items(
    rows: &[InventoryRow],
    inventory_count: i64,
    cells_item: &str,
    cells_index: i64,
    lookup: &dyn Fn(&str) -> Option<i64>,
) -> Result<Vec<ResolvedInventoryItem>, String> {
    let mut indices: Vec<i64> = Vec::new();
    let mut items: Vec<ResolvedInventoryItem> = Vec::new();
    for row in rows {
        if row.source_kind == "remaining" {
            continue;
        }
        let value = match row.source_kind.as_str() {
            "index" => row.source_index,
            _ => row.source_name.as_deref().and_then(lookup),
        };
        let Some(value) = value else {
            return Err(format!("Native item roster mismatch: {}", row.item));
        };
        if value < 0 || value >= inventory_count || indices.contains(&value) {
            return Err(format!("Native item roster mismatch: {}", row.item));
        }
        indices.push(value);
        items.push(ResolvedInventoryItem {
            item: row.item.clone(),
            source_index: value,
            capacity: row.capacity,
        });
    }
    if let Some(remaining) = rows.iter().find(|row| row.source_kind == "remaining") {
        let unnamed: Vec<i64> = (0..inventory_count)
            .filter(|index| !indices.contains(index))
            .collect();
        if unnamed.len() != 1 {
            return Err(
                "Source inventory declaration requires exactly one remaining slot".to_string(),
            );
        }
        items.push(ResolvedInventoryItem {
            item: remaining.item.clone(),
            source_index: unnamed[0],
            capacity: remaining.capacity,
        });
    }
    if items.len() as i64 != inventory_count
        || items
            .iter()
            .find(|row| row.item == cells_item)
            .map(|row| row.source_index)
            != Some(cells_index)
    {
        return Err("Native inventory roster differs from the declared source storage".to_string());
    }
    items.sort_by_key(|item| item.source_index);
    Ok(items)
}
