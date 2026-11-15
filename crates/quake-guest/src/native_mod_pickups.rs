// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod pickup rule validation.
//! Pure core of `validateNativeModPickups` from
//! `src/compat/q2/native-mod-pickups.ts`: unique rule ids, unique
//! offered items, declared storage owners for every write, and
//! source-decision requirements on operations.

use std::collections::HashSet;

/// Pickup write declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    Protection { channel: String },
    Inventory { item: String, fields: String },
}

/// Pickup operation declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    BooleanGrant { grant_returns_void: bool },
    GateThenGrant { gate_returns_void: bool, grant_accepts_nonzero: bool, grant_returns_void: bool },
}

/// Pickup rule declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub offered: Vec<String>,
    pub writes: Vec<Write>,
    pub operation: Operation,
}

/// Declaration context the validator consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub pickups: Option<Vec<Rule>>,
    pub has_clients: bool,
    pub protection_channels: Vec<String>,
    pub item_definitions: Vec<String>,
    pub actor_inventory_fields: Vec<String>,
    pub item_counter_capacity_fields: Vec<String>,
    pub actor_capacity_fields: Vec<String>,
}

/// `validateNativeModPickups`.
pub fn validate_native_mod_pickups(declaration: &Declaration) -> Result<(), String> {
    let Some(pickups) = &declaration.pickups else {
        return Ok(());
    };
    let mut ids: HashSet<&str> = HashSet::new();
    let mut offered: HashSet<&str> = HashSet::new();
    for rule in pickups {
        if !declaration.has_clients || ids.contains(rule.id.as_str()) || rule.id.is_empty() || rule.offered.is_empty() {
            return Err("Native pickups require unique rules and source client admission".to_string());
        }
        ids.insert(rule.id.as_str());
        for item in &rule.offered {
            if !offered.insert(item.as_str()) {
                return Err("Ambiguous native original pickup item".to_string());
            }
        }
        for write in &rule.writes {
            match write {
                Write::Protection { channel } => {
                    if !declaration.protection_channels.iter().any(|owner| owner == channel) {
                        return Err("Native pickup has no protection owner".to_string());
                    }
                }
                Write::Inventory { item, fields } => {
                    if fields != "capacity"
                        && !declaration.item_definitions.iter().any(|definition| definition == item)
                        && !declaration.actor_inventory_fields.iter().any(|owner| owner == item)
                    {
                        return Err("Native pickup has no declared inventory storage".to_string());
                    }
                    if fields != "count"
                        && !declaration.item_counter_capacity_fields.iter().any(|owner| owner == item)
                        && !declaration.actor_capacity_fields.iter().any(|owner| owner == item)
                    {
                        return Err("Native pickup has no declared inventory capacity storage".to_string());
                    }
                }
            }
        }
        let bad_operation = match rule.operation {
            Operation::BooleanGrant { grant_returns_void } => grant_returns_void,
            Operation::GateThenGrant { gate_returns_void, grant_accepts_nonzero, grant_returns_void } => {
                gate_returns_void || (grant_accepts_nonzero && grant_returns_void)
            }
        };
        if bad_operation {
            return Err("Native pickup requires its declared source decision".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_declaration() -> Declaration {
        Declaration {
            pickups: Some(vec![Rule {
                id: "cell".to_string(),
                offered: vec!["a:cells".to_string()],
                writes: vec![Write::Inventory { item: "a:cells".to_string(), fields: "count-and-capacity".to_string() }],
                operation: Operation::GateThenGrant { gate_returns_void: false, grant_accepts_nonzero: false, grant_returns_void: false },
            }]),
            has_clients: true,
            protection_channels: vec!["regular".to_string()],
            item_definitions: vec!["a:cells".to_string()],
            actor_inventory_fields: vec![],
            item_counter_capacity_fields: vec!["a:cells".to_string()],
            actor_capacity_fields: vec![],
        }
    }

    #[test]
    fn valid_pickups_pass() {
        assert!(validate_native_mod_pickups(&make_declaration()).is_ok());
        let empty = Declaration { pickups: None, ..make_declaration() };
        assert!(validate_native_mod_pickups(&empty).is_ok());
    }

    #[test]
    fn rule_identity_guards() {
        let mut declaration = make_declaration();
        declaration.has_clients = false;
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickups require unique rules and source client admission");
        let mut declaration = make_declaration();
        let duplicate = declaration.pickups.as_ref().unwrap()[0].clone();
        declaration.pickups.as_mut().unwrap().push(duplicate);
        assert!(validate_native_mod_pickups(&declaration).is_err());
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap().push(Rule {
            id: "other".to_string(),
            offered: vec!["a:cells".to_string()],
            writes: vec![],
            operation: Operation::BooleanGrant { grant_returns_void: false },
        });
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Ambiguous native original pickup item");
    }

    #[test]
    fn write_owner_guards() {
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].writes = vec![Write::Protection { channel: "power".to_string() }];
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup has no protection owner");
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].writes = vec![Write::Inventory { item: "a:rockets".to_string(), fields: "count".to_string() }];
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup has no declared inventory storage");
        let mut declaration = make_declaration();
        declaration.item_counter_capacity_fields.clear();
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup has no declared inventory capacity storage");
    }

    #[test]
    fn operation_decision_guards() {
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].operation = Operation::BooleanGrant { grant_returns_void: true };
        assert_eq!(validate_native_mod_pickups(&declaration).unwrap_err(), "Native pickup requires its declared source decision");
        let mut declaration = make_declaration();
        declaration.pickups.as_mut().unwrap()[0].operation = Operation::GateThenGrant {
            gate_returns_void: false,
            grant_accepts_nonzero: true,
            grant_returns_void: true,
        };
        assert!(validate_native_mod_pickups(&declaration).is_err());
    }
}
