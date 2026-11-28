// SPDX-License-Identifier: GPL-2.0-or-later
//! Armor and inventory checkpoint readers.
//! Port of `readRegularArmor`, `readPoweredProtection`, `readArmor` and
//! `readInventoryEntry` from `src/persistence/save-image.ts`.

use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// Regular armor state.
#[derive(Clone, Debug, PartialEq)]
pub enum RegularArmor {
    None,
    Source {
        points: f64,
        item: Option<String>,
    },
    Q1 {
        points: f64,
        absorption: f64,
        item: String,
    },
    Q3 {
        points: f64,
        protection: f64,
    },
    Q2 {
        points: f64,
        normal_protection: f64,
        energy_protection: f64,
        item: String,
    },
}

/// Powered protection state.
#[derive(Clone, Debug, PartialEq)]
pub enum PoweredProtection {
    None,
    Screen { cells: f64 },
    Shield { cells: f64 },
}

/// Armor state: regular plus powered protection.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorState {
    pub regular: RegularArmor,
    pub powered: PoweredProtection,
}

/// Inventory count policy.
#[derive(Clone, Debug, PartialEq)]
pub enum InventoryCountPolicy {
    Stack,
    SourceCounter { arithmetic: String },
}

/// One inventory entry.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryEntry {
    pub item: String,
    pub count: f64,
    pub capacity: f64,
    pub count_policy: Option<InventoryCountPolicy>,
}

/// Read regular armor.
pub fn read_regular_armor(reader: &SaveReader<'_>) -> Result<RegularArmor, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["none", "q1", "q2", "q3", "source"])?;
    match kind.as_str() {
        "none" => Ok(RegularArmor::None),
        "source" => Ok(RegularArmor::Source {
            points: reader.field("points")?.number()?,
            item: reader.field("item")?.nullable(|v| namespaced(&v))?,
        }),
        "q1" => Ok(RegularArmor::Q1 {
            points: reader.field("points")?.number()?,
            absorption: reader.field("absorption")?.number()?,
            item: namespaced(&reader.field("item")?)?,
        }),
        "q3" => Ok(RegularArmor::Q3 {
            points: reader.field("points")?.number()?,
            protection: reader.field("protection")?.number()?,
        }),
        _ => Ok(RegularArmor::Q2 {
            points: reader.field("points")?.number()?,
            normal_protection: reader.field("normalProtection")?.number()?,
            energy_protection: reader.field("energyProtection")?.number()?,
            item: namespaced(&reader.field("item")?)?,
        }),
    }
}

fn read_powered_protection(reader: &SaveReader<'_>) -> Result<PoweredProtection, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["none", "screen", "shield"])?;
    match kind.as_str() {
        "screen" => Ok(PoweredProtection::Screen {
            cells: reader.field("cells")?.number()?,
        }),
        "shield" => Ok(PoweredProtection::Shield {
            cells: reader.field("cells")?.number()?,
        }),
        _ => Ok(PoweredProtection::None),
    }
}

/// Read armor state: the nested `regular`/`powered` layout, or the legacy
/// flat layout these fields flatten.
pub fn read_armor(reader: &SaveReader<'_>) -> Result<ArmorState, SaveFormatError> {
    if reader.field("regular")?.raw().is_some() {
        Ok(ArmorState {
            regular: read_regular_armor(&reader.field("regular")?)?,
            powered: read_powered_protection(&reader.field("powered")?)?,
        })
    } else {
        let regular = read_regular_armor(reader)?;
        let powered = if matches!(regular, RegularArmor::Q2 { .. }) {
            read_powered_protection(&reader.field("powerArmor")?)?
        } else {
            PoweredProtection::None
        };
        Ok(ArmorState { regular, powered })
    }
}

/// Read an inventory entry.
pub fn read_inventory_entry(reader: &SaveReader<'_>) -> Result<InventoryEntry, SaveFormatError> {
    let policy = reader.field("countPolicy")?;
    let count_policy = if policy.raw().is_none() {
        None
    } else {
        let kind = policy.field("kind")?.choice(&["stack", "source-counter"])?;
        Some(if kind == "stack" {
            InventoryCountPolicy::Stack
        } else {
            InventoryCountPolicy::SourceCounter {
                arithmetic: policy
                    .field("arithmetic")?
                    .choice(&["binary32", "binary64", "int32"])?,
            }
        })
    };
    Ok(InventoryEntry {
        item: namespaced(&reader.field("item")?)?,
        count: reader.field("count")?.number()?,
        capacity: reader.field("capacity")?.number()?,
        count_policy,
    })
}

/// Encode regular armor.
pub fn regular_armor_value(armor: &RegularArmor) -> serde_json::Value {
    use serde_json::json;
    match armor {
        RegularArmor::None => json!({"kind": "none"}),
        RegularArmor::Source { points, item } => {
            json!({"kind": "source", "points": points, "item": item})
        }
        RegularArmor::Q1 {
            points,
            absorption,
            item,
        } => json!({"kind": "q1", "points": points, "absorption": absorption, "item": item}),
        RegularArmor::Q3 { points, protection } => {
            json!({"kind": "q3", "points": points, "protection": protection})
        }
        RegularArmor::Q2 {
            points,
            normal_protection,
            energy_protection,
            item,
        } => json!({
            "kind": "q2",
            "points": points,
            "normalProtection": normal_protection,
            "energyProtection": energy_protection,
            "item": item,
        }),
    }
}

/// Encode powered protection.
pub fn powered_protection_value(powered: &PoweredProtection) -> serde_json::Value {
    use serde_json::json;
    match powered {
        PoweredProtection::None => json!({"kind": "none"}),
        PoweredProtection::Screen { cells } => json!({"kind": "screen", "cells": cells}),
        PoweredProtection::Shield { cells } => json!({"kind": "shield", "cells": cells}),
    }
}

/// Encode armor state (nested layout).
pub fn armor_value(armor: &ArmorState) -> serde_json::Value {
    use serde_json::json;
    json!({
        "regular": regular_armor_value(&armor.regular),
        "powered": powered_protection_value(&armor.powered),
    })
}

/// Encode an inventory entry.
pub fn inventory_entry_value(entry: &InventoryEntry) -> serde_json::Value {
    use serde_json::json;
    let mut value = json!({
        "item": entry.item,
        "count": entry.count,
        "capacity": entry.capacity,
    });
    if let Some(policy) = &entry.count_policy {
        value["countPolicy"] = match policy {
            InventoryCountPolicy::Stack => json!({"kind": "stack"}),
            InventoryCountPolicy::SourceCounter { arithmetic } => {
                json!({"kind": "source-counter", "arithmetic": arithmetic})
            }
        };
    }
    value
}
