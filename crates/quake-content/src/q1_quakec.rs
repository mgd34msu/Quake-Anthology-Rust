// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 QC damage kernels. Pure core of
//! `src/content/q1/quakec/armor-points.ts`, `damage-call.ts`.

/// Damage roles.
pub const DAMAGE_ROLES: [&str; 4] = ["self", "inflictor", "attacker", "amount"];
/// Extra callback inputs.
pub const DAMAGE_INPUTS: [&str; 9] = [
    "self",
    "inflictor",
    "attacker",
    "amount",
    "knockback",
    "point",
    "direction",
    "normal",
    "time",
];
/// Parameter types.
pub const PARAM_TYPES: [&str; 5] = ["entity", "float", "vector", "string", "function"];
/// Armor items.
pub const ARMOR_ITEMS: [&str; 3] = ["q1:item_armor1", "q1:item_armor2", "q1:item_armorInv"];
/// Pinned armor absorption.
pub const PINNED_ABSORPTION: f64 = 0.8;
/// Pinned armor item.
pub const PINNED_ITEM: &str = "q1:item_armorInv";

/// Role valid.
pub fn role_valid(role: &str) -> bool {
    DAMAGE_ROLES.contains(&role)
}
/// Input valid.
pub fn input_valid(input: &str) -> bool {
    DAMAGE_INPUTS.contains(&input)
}
/// Param type valid.
pub fn param_valid(kind: &str) -> bool {
    PARAM_TYPES.contains(&kind)
}
/// Vector width: 3 else 1.
pub fn width_of(kind: &str) -> usize {
    if kind == "vector" {
        3
    } else {
        1
    }
}
/// Armor item valid.
pub fn armor_valid(item: &str) -> bool {
    ARMOR_ITEMS.contains(&item)
}
/// Role type: amount float else entity.
pub fn role_type(role: &str) -> &'static str {
    if role == "amount" {
        "float"
    } else {
        "entity"
    }
}

#[cfg(test)]
mod q1_quakec_tests {
    use super::*;

    #[test]
    fn roles() {
        assert_eq!(DAMAGE_ROLES.len(), 4);
        assert!(role_valid("amount"));
        assert!(!role_valid("knockback"));
        assert_eq!(DAMAGE_INPUTS.len(), 9);
        assert!(input_valid("direction"));
        assert!(!input_valid("damage"));
        assert_eq!(PARAM_TYPES.len(), 5);
        assert!(param_valid("vector"));
        assert_eq!(width_of("vector"), 3);
        assert_eq!(width_of("entity"), 1);
        assert_eq!(role_type("self"), "entity");
        assert_eq!(role_type("amount"), "float");
    }

    #[test]
    fn armor() {
        assert_eq!(ARMOR_ITEMS.len(), 3);
        assert!(armor_valid("q1:item_armorInv"));
        assert!(!armor_valid("q1:item_armor3"));
        assert_eq!(PINNED_ABSORPTION, 0.8);
        assert_eq!(PINNED_ITEM, "q1:item_armorInv");
    }
}
