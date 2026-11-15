// SPDX-License-Identifier: GPL-2.0-or-later
//! QC items declaration validation.
//! Pure core of `validateQcItems` from `src/compat/qc/mod-items.ts`:
//! canonical-client admission, distinct storage binding, and the
//! binary32-exact capacity/mask rules a QuakeC float can represent.

use std::collections::{HashMap, HashSet};

/// QC field type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Float,
    String,
}

/// Program field definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramField {
    pub name: String,
    pub field_type: FieldType,
    pub offset: i64,
}

/// Actor field binding.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorField {
    pub name: String,
    pub binding: String,
    pub item: Option<String>,
}

/// Item definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDefinition {
    pub item: String,
    pub label: String,
    pub is_weapon: bool,
    pub ammo: Option<String>,
}

/// Capacity of a counter storage.
#[derive(Clone, Debug, PartialEq)]
pub enum Capacity {
    Constant { value: f64 },
    Field { name: String },
}

/// Item storage declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Storage {
    Counter { field: String, item: String, capacity: Capacity },
    Bits { field: String, private_mask: i64, items: Vec<(String, i64)> },
}

/// Weapon selector mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    pub field: String,
    pub values: Vec<(String, f64)>,
}

/// QC items declaration subset the validator consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub program_fields: Vec<ProgramField>,
    pub actor_fields: Vec<ActorField>,
    pub has_clients: bool,
    pub definitions: Vec<ItemDefinition>,
    pub storage: Vec<Storage>,
    pub weapons: Option<Weapons>,
}

/// Weapon-stage declarations.
#[derive(Clone, Debug, PartialEq)]
pub struct Weapons {
    pub selected: Selector,
    pub select: Selector,
    pub model_field: String,
    pub model_frame: String,
}

fn is_binary32(value: f64) -> bool {
    (value as f32) as f64 == value
}

/// `validateQcItems`.
pub fn validate_qc_items(declaration: &Declaration) -> Result<(), String> {
    if !declaration.has_clients || declaration.definitions.is_empty() {
        return Err("QC source items require canonical clients and definitions".to_string());
    }
    let definitions: HashSet<&str> = declaration.definitions.iter().map(|item| item.item.as_str()).collect();
    if definitions.len() != declaration.definitions.len()
        || declaration.definitions.iter().any(|item| item.label.is_empty())
    {
        return Err("QC item definitions are empty or duplicated".to_string());
    }
    let field = |name: &str, field_type: FieldType, allow_input: bool| -> Result<i64, String> {
        let definition = declaration.program_fields.iter().find(|item| item.name == name);
        let is_storage = declaration.actor_fields.iter().any(|item| {
            item.name == name && (item.binding == "private" || (allow_input && item.binding == "client-input"))
        });
        match definition {
            Some(definition) if definition.field_type == field_type && is_storage => Ok(definition.offset),
            _ => Err(format!("QC item storage {name} requires declared original storage")),
        }
    };
    let mut bound: HashSet<&str> = HashSet::new();
    let mut fields: HashMap<i64, &'static str> = HashMap::new();
    fn bind<'a>(bound: &mut HashSet<&'a str>, definitions: &HashSet<&'a str>, item: &'a str) -> Result<(), String> {
        if !definitions.contains(item) || !bound.insert(item) {
            return Err(format!("QC item {item} lacks distinct declared storage"));
        }
        Ok(())
    }
    for storage in &declaration.storage {
        match storage {
            Storage::Counter { field: name, item, capacity } => {
                let count_field = field(name, FieldType::Float, false)?;
                if fields.contains_key(&count_field) {
                    return Err("QC item storage fields overlap".to_string());
                }
                fields.insert(count_field, "count");
                bind(&mut bound, &definitions, item)?;
                if let Capacity::Field { name } = capacity {
                    let capacity_field = field(name, FieldType::Float, false)?;
                    if fields.get(&capacity_field) == Some(&"count") {
                        return Err("QC item capacity overlaps source storage".to_string());
                    }
                    fields.insert(capacity_field, "capacity");
                } else if let Capacity::Constant { value } = capacity {
                    if !value.is_finite() || *value < 0.0 || !is_binary32(*value) {
                        return Err("QC item capacity exceeds its source ABI".to_string());
                    }
                }
            }
            Storage::Bits { field: name, private_mask, items } => {
                let _ = field(name, FieldType::Float, false)?;
                if *private_mask < 0 || *private_mask > 0xffffff || items.is_empty() {
                    return Err("QC packed inventory requires an exact binary32 mask".to_string());
                }
                let mut mask = *private_mask;
                for (item, value) in items {
                    bind(&mut bound, &definitions, item)?;
                    if !value.is_power_of_two_within(0x800_000) || (mask & *value) != 0 {
                        return Err("QC packed inventory masks overlap or exceed source precision".to_string());
                    }
                    mask |= *value;
                }
            }
        }
    }
    if bound.len() != definitions.len() {
        return Err("QC item definition has no source storage".to_string());
    }
    let weapons: Vec<&ItemDefinition> = declaration.definitions.iter().filter(|item| item.is_weapon).collect();
    match (weapons.is_empty(), declaration.weapons.is_some()) {
        (true, true) | (false, false) => return Err("QC weapon definitions require their original source consumer".to_string()),
        _ => {}
    }
    let Some(weapons_stage) = &declaration.weapons else {
        return Ok(());
    };
    for name in ["think", "nextthink"] {
        if !declaration.actor_fields.iter().any(|item| item.name == name && item.binding == name) {
            return Err("QC weapons require continuing source think ownership".to_string());
        }
    }
    for (mapping, allow_input) in [(&weapons_stage.selected, false), (&weapons_stage.select, true)] {
        field(&mapping.field, FieldType::Float, allow_input)?;
        let items: HashSet<&str> = mapping.values.iter().map(|(item, _)| item.as_str()).collect();
        let values: HashSet<i64> = mapping.values.iter().map(|(_, value)| *value as i64).collect();
        if mapping.values.len() != weapons.len()
            || items.len() != weapons.len()
            || values.len() != weapons.len()
            || weapons.iter().any(|weapon| !mapping.values.iter().any(|(item, _)| item == &weapon.item))
            || mapping.values.iter().any(|(_, value)| !value.is_finite() || !is_binary32(*value) || *value == 0.0)
        {
            return Err("QC weapon selectors differ from their definitions".to_string());
        }
    }
    field(&weapons_stage.model_field, FieldType::String, false)?;
    field(&weapons_stage.model_frame, FieldType::Float, false)?;
    for weapon in &weapons {
        if let Some(ammo) = &weapon.ammo {
            if !definitions.contains(ammo.as_str())
                && !declaration.actor_fields.iter().any(|item| item.binding == "inventory" && item.item.as_deref() == Some(ammo.as_str()))
            {
                return Err("QC weapon has no declared ammo source".to_string());
            }
        }
    }
    Ok(())
}

trait PowerOfTwo {
    fn is_power_of_two_within(self, limit: i64) -> bool;
}

impl PowerOfTwo for i64 {
    fn is_power_of_two_within(self, limit: i64) -> bool {
        if self == 0 {
            return true;
        }
        self >= 1 && self <= limit && (self & (self - 1)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_declaration() -> Declaration {
        Declaration {
            program_fields: vec![
                ProgramField { name: "cells".to_string(), field_type: FieldType::Float, offset: 0 },
                ProgramField { name: "selected".to_string(), field_type: FieldType::Float, offset: 4 },
                ProgramField { name: "select".to_string(), field_type: FieldType::Float, offset: 8 },
                ProgramField { name: "model".to_string(), field_type: FieldType::String, offset: 12 },
                ProgramField { name: "frame".to_string(), field_type: FieldType::Float, offset: 16 },
            ],
            actor_fields: vec![
                ActorField { name: "cells".to_string(), binding: "private".to_string(), item: None },
                ActorField { name: "selected".to_string(), binding: "private".to_string(), item: None },
                ActorField { name: "select".to_string(), binding: "client-input".to_string(), item: None },
                ActorField { name: "model".to_string(), binding: "private".to_string(), item: None },
                ActorField { name: "frame".to_string(), binding: "private".to_string(), item: None },
                ActorField { name: "think".to_string(), binding: "think".to_string(), item: None },
                ActorField { name: "nextthink".to_string(), binding: "nextthink".to_string(), item: None },
            ],
            has_clients: true,
            definitions: vec![
                ItemDefinition { item: "w:blaster".to_string(), label: "Blaster".to_string(), is_weapon: true, ammo: Some("a:cells".to_string()) },
                ItemDefinition { item: "a:cells".to_string(), label: "Cells".to_string(), is_weapon: false, ammo: None },
                ItemDefinition { item: "w:shotgun".to_string(), label: "Shotgun".to_string(), is_weapon: true, ammo: None },
            ],
            storage: vec![
                Storage::Counter { field: "cells".to_string(), item: "a:cells".to_string(), capacity: Capacity::Constant { value: 100.0 } },
                Storage::Bits { field: "cells".to_string(), private_mask: 0, items: vec![("w:blaster".to_string(), 1), ("w:shotgun".to_string(), 2)] },
            ],
            weapons: Some(Weapons {
                selected: Selector { field: "selected".to_string(), values: vec![("w:blaster".to_string(), 1.0), ("w:shotgun".to_string(), 2.0)] },
                select: Selector { field: "select".to_string(), values: vec![("w:blaster".to_string(), 1.0), ("w:shotgun".to_string(), 2.0)] },
                model_field: "model".to_string(),
                model_frame: "frame".to_string(),
            }),
        }
    }

    #[test]
    fn valid_qc_items_pass() {
        assert!(validate_qc_items(&make_declaration()).is_ok());
    }

    #[test]
    fn admission_and_definition_guards() {
        let mut declaration = make_declaration();
        declaration.has_clients = false;
        assert_eq!(validate_qc_items(&declaration).unwrap_err(), "QC source items require canonical clients and definitions");
        let mut declaration = make_declaration();
        declaration.definitions.push(ItemDefinition { item: "a:cells".to_string(), label: "dup".to_string(), is_weapon: false, ammo: None });
        assert_eq!(validate_qc_items(&declaration).unwrap_err(), "QC item definitions are empty or duplicated");
        let mut declaration = make_declaration();
        declaration.definitions[0].label.clear();
        assert!(validate_qc_items(&declaration).is_err());
    }

    #[test]
    fn capacity_exactness_rules() {
        let mut declaration = make_declaration();
        declaration.storage = vec![
            Storage::Counter { field: "cells".to_string(), item: "a:cells".to_string(), capacity: Capacity::Constant { value: 0.1 } },
            Storage::Bits { field: "cells".to_string(), private_mask: 0, items: vec![("w:blaster".to_string(), 1), ("w:shotgun".to_string(), 2)] },
        ];
        assert!(validate_qc_items(&declaration).is_err()); // 0.1 is not binary32-exact
        let mut declaration = make_declaration();
        declaration.storage = vec![
            Storage::Counter { field: "cells".to_string(), item: "a:cells".to_string(), capacity: Capacity::Field { name: "cells".to_string() } },
            Storage::Bits { field: "cells".to_string(), private_mask: 0, items: vec![("w:blaster".to_string(), 1), ("w:shotgun".to_string(), 2)] },
        ];
        assert_eq!(validate_qc_items(&declaration).unwrap_err(), "QC item capacity overlaps source storage");
    }

    #[test]
    fn weapon_selector_rules() {
        let mut declaration = make_declaration();
        declaration.weapons.as_mut().unwrap().selected.values[1].1 = 0.0;
        assert_eq!(validate_qc_items(&declaration).unwrap_err(), "QC weapon selectors differ from their definitions");
        let mut declaration = make_declaration();
        declaration.actor_fields.retain(|item| item.binding != "think");
        assert_eq!(validate_qc_items(&declaration).unwrap_err(), "QC weapons require continuing source think ownership");
        let mut declaration = make_declaration();
        declaration.definitions[0].ammo = Some("a:rockets".to_string());
        assert_eq!(validate_qc_items(&declaration).unwrap_err(), "QC weapon has no declared ammo source");
    }
}
