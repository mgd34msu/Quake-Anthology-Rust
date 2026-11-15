// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon definitions.
//! Port of the definition shapes in
//! `src/content/q1/foundation/extensions.ts`:
//! weapon definitions, extensions, pickups, and weapon rules.
//! Game execution stays host-bound.

/// `Q1WeaponDefinition` in `src/content/q1/foundation/extensions.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WeaponDefinition {
    pub id: String,
    pub item: Option<String>,
    pub ammo: Option<String>,
    pub ammo_per_shot: Option<i32>,
    pub model: String,
    pub rank: i32,
}

/// `Q1PlayerExtension` identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PlayerExtension {
    pub id: String,
}

/// `Q1PickupRules` identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PickupRules {
    pub id: String,
}

/// `Q1WeaponRules` identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WeaponRules {
    pub id: String,
}

/// Extension phase names in order.
pub fn extension_phases() -> Vec<&'static str> {
    vec!["attach", "inventoryCapacity", "frame", "afterPhysics", "captureTravel", "restoreTravel"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_definitions() {
        let definition = Q1WeaponDefinition {
            id: "axe".to_string(),
            item: None,
            ammo: None,
            ammo_per_shot: None,
            model: "progs/axe.mdl".to_string(),
            rank: 1,
        };
        assert_eq!(definition.rank, 1);
        let extension = Q1PlayerExtension { id: "ext".to_string() };
        assert_eq!(extension.id, "ext");
        assert_eq!(extension_phases().len(), 6);
        assert_eq!(Q1WeaponRules { id: "r".to_string() }.id, "r");
        assert_eq!(Q1PickupRules { id: "p".to_string() }.id, "p");
    }
}
