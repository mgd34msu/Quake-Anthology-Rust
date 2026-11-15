// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 to Q1 supply profiles.
//! Port of `src/content/composition/q3-q1-supply.ts`
//! (`Q3_Q1_SUPPLY_PROFILE`, `Q3_HIPNOTIC_SUPPLY_PROFILE`) and
//! the overlay helpers of `hipnotic-overlay.ts`: Q3 quantities
//! feed Q1 capacities. Rail uses nails; plasma and BFG use
//! lightning.

use quake_contracts::pickups::{
    PickupAmmoDestination, PickupOwnerPair, PickupSupplyProfile,
};

fn item(id: &str) -> String {
    id.to_string()
}

fn destination(source: &str, destinations: &[&str]) -> PickupAmmoDestination {
    PickupAmmoDestination {
        source: item(source),
        destinations: destinations.iter().map(|id| item(id)).collect(),
    }
}

fn owner(pair_item: &str, source: &str) -> PickupOwnerPair {
    PickupOwnerPair {
        item: item(pair_item),
        source: item(source),
    }
}

/// Q3 quantities feed Q1 capacities.
pub fn q3_q1_supply_profile() -> PickupSupplyProfile {
    PickupSupplyProfile {
        id: item("composition:q3-base-q1-supply"),
        ammo: vec![
            destination("q3:ammo/shotgun", &["q1:ammo/shells"]),
            destination("q3:ammo/machinegun", &["q1:ammo/nails"]),
            destination("q3:ammo/grenadelauncher", &["q1:ammo/rockets"]),
            destination("q3:ammo/rocketlauncher", &["q1:ammo/rockets"]),
            destination("q3:ammo/lightning", &["q1:ammo/cells"]),
            destination("q3:ammo/railgun", &["q1:ammo/nails"]),
            destination("q3:ammo/plasmagun", &["q1:ammo/cells"]),
            destination("q3:ammo/bfg", &["q1:ammo/cells"]),
        ],
        weapon_owners: vec![],
        ammo_owners: vec![
            owner("q1:ammo/shells", "q3:ammo/shotgun"),
            owner("q1:ammo/nails", "q3:ammo/machinegun"),
            owner("q1:ammo/rockets", "q3:ammo/rocketlauncher"),
            owner("q1:ammo/cells", "q3:ammo/lightning"),
        ],
        weapons: vec![
            destination("q3:weapon/gauntlet", &["q1:weapon/axe"]),
            destination("q3:weapon/shotgun", &["q1:weapon/supershotgun"]),
            destination("q3:weapon/machinegun", &["q1:weapon/nailgun"]),
            destination("q3:weapon/grenadelauncher", &["q1:weapon/grenadelauncher"]),
            destination("q3:weapon/rocketlauncher", &["q1:weapon/rocketlauncher"]),
            destination("q3:weapon/lightning", &["q1:weapon/lightning"]),
            destination("q3:weapon/railgun", &["q1:weapon/supernailgun"]),
            destination("q3:weapon/plasmagun", &["q1:weapon/lightning"]),
            destination("q3:weapon/bfg", &["q1:weapon/lightning"]),
        ],
    }
}

/// Adds each overlay item to the destinations of its source weapon.
pub fn overlay_weapons(
    weapons: &[PickupAmmoDestination],
    overlay: &[(&str, &[&str])],
) -> Vec<PickupAmmoDestination> {
    weapons
        .iter()
        .map(|entry| {
            let mut destinations = entry.destinations.clone();
            for (source, extra) in overlay {
                if *source == entry.source {
                    destinations.extend(extra.iter().map(|id| item(id)));
                }
            }
            PickupAmmoDestination {
                source: entry.source.clone(),
                destinations,
            }
        })
        .collect()
}

/// Q3 Hipnotic supply: plasmagun, grenadelauncher, and BFG also
/// grant Hipnotic weapons.
pub fn q3_hipnotic_supply_profile() -> PickupSupplyProfile {
    let base = q3_q1_supply_profile();
    let weapons = overlay_weapons(
        &base.weapons,
        &[
            ("q3:weapon/plasmagun", &["q1:weapon/hipnotic:laser"]),
            ("q3:weapon/grenadelauncher", &["q1:weapon/hipnotic:proximity"]),
            ("q3:weapon/bfg", &["q1:weapon/hipnotic:mjolnir"]),
        ],
    );
    PickupSupplyProfile {
        id: item("composition:q3-hipnotic-supply"),
        ammo: base.ammo,
        weapon_owners: base.weapon_owners,
        ammo_owners: base.ammo_owners,
        weapons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_base_profile() {
        let profile = q3_q1_supply_profile();
        assert_eq!(profile.weapons.len(), 9);
        assert_eq!(profile.ammo.len(), 8);
        assert_eq!(profile.ammo_owners.len(), 4);
    }

    #[test]
    fn overlays_hipnotic_weapons() {
        let profile = q3_hipnotic_supply_profile();
        assert_eq!(profile.id, "composition:q3-hipnotic-supply");
        let plasma = profile
            .weapons
            .iter()
            .find(|entry| entry.source == "q3:weapon/plasmagun")
            .unwrap();
        assert!(plasma.destinations.contains(&"q1:weapon/hipnotic:laser".to_string()));
    }
}
