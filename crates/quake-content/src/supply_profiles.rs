// SPDX-License-Identifier: GPL-2.0-or-later
//! Composition supply profiles.
//! Port of `src/content/composition/q2-q1-supply.ts` and
//! `src/content/composition/q2-q3-supply.ts`:
//! Q2 quantities feed Q1/Q3 capacities.

use quake_contracts::pickups::{PickupAmmoDestination, PickupOwnerPair, PickupSupplyProfile};

/// `Q2_Q1_SUPPLY_PROFILE` in
/// `src/content/composition/q2-q1-supply.ts`.
pub fn q2_q1_supply_profile() -> PickupSupplyProfile {
    let owner = |item: &str, source: &str| PickupOwnerPair {
        item: item.to_string(),
        source: source.to_string(),
    };
    let ammo = |source: &str, destinations: &[&str]| PickupAmmoDestination {
        source: source.to_string(),
        destinations: destinations.iter().map(|item| (*item).to_string()).collect(),
    };
    PickupSupplyProfile {
        id: "composition:q2-base-q1-supply".to_string(),
        ammo: vec![
            ammo("q2:ammo_shells", &["q1:ammo/shells"]),
            ammo("q2:ammo_bullets", &["q1:ammo/nails"]),
            ammo("q2:ammo_cells", &["q2:ammo_cells", "q1:ammo/cells"]),
            ammo("q2:ammo_rockets", &["q1:ammo/rockets"]),
            ammo("q2:ammo_slugs", &["q1:ammo/nails"]),
            ammo("q2:ammo_grenades", &["q2:ammo_grenades", "q1:ammo/rockets"]),
        ],
        weapon_owners: vec![
            owner("q1:weapon/axe", "q2:weapon_blaster"),
            owner("q1:weapon/shotgun", "q2:weapon_shotgun"),
            owner("q1:weapon/supershotgun", "q2:weapon_supershotgun"),
            owner("q1:weapon/nailgun", "q2:weapon_machinegun"),
            owner("q1:weapon/supernailgun", "q2:weapon_chaingun"),
            owner("q1:weapon/grenadelauncher", "q2:weapon_grenadelauncher"),
            owner("q1:weapon/rocketlauncher", "q2:weapon_rocketlauncher"),
            owner("q1:weapon/lightning", "q2:weapon_hyperblaster"),
        ],
        ammo_owners: vec![],
        weapons: vec![
            ammo("q2:weapon_blaster", &["q1:weapon/axe"]),
            ammo("q2:weapon_shotgun", &["q1:weapon/shotgun"]),
            ammo("q2:weapon_supershotgun", &["q1:weapon/supershotgun"]),
            ammo("q2:weapon_machinegun", &["q1:weapon/nailgun"]),
            ammo("q2:weapon_chaingun", &["q1:weapon/supernailgun"]),
            ammo("q2:ammo_grenades", &["q1:weapon/grenadelauncher"]),
            ammo("q2:weapon_grenadelauncher", &["q1:weapon/grenadelauncher"]),
            ammo("q2:weapon_rocketlauncher", &["q1:weapon/rocketlauncher"]),
            ammo("q2:weapon_hyperblaster", &["q1:weapon/lightning"]),
            ammo("q2:weapon_railgun", &["q1:weapon/supernailgun"]),
            ammo("q2:weapon_bfg", &["q1:weapon/lightning"]),
        ],
    }
}

/// `Q2_Q3_SUPPLY_PROFILE` in
/// `src/content/composition/q2-q3-supply.ts`.
pub fn q2_q3_supply_profile() -> PickupSupplyProfile {
    let owner = |item: &str, source: &str| PickupOwnerPair {
        item: item.to_string(),
        source: source.to_string(),
    };
    let ammo = |source: &str, destinations: &[&str]| PickupAmmoDestination {
        source: source.to_string(),
        destinations: destinations.iter().map(|item| (*item).to_string()).collect(),
    };
    PickupSupplyProfile {
        id: "composition:q2-base-q3-supply".to_string(),
        ammo: vec![
            ammo("q2:ammo_shells", &["q3:ammo/shotgun"]),
            ammo("q2:ammo_bullets", &["q3:ammo/machinegun"]),
            ammo(
                "q2:ammo_cells",
                &["q2:ammo_cells", "q3:ammo/plasmagun", "q3:ammo/lightning", "q3:ammo/bfg"],
            ),
            ammo("q2:ammo_rockets", &["q3:ammo/rocketlauncher"]),
            ammo("q2:ammo_slugs", &["q3:ammo/railgun"]),
            ammo("q2:ammo_grenades", &["q2:ammo_grenades", "q3:ammo/grenadelauncher"]),
        ],
        weapon_owners: vec![
            owner("q3:weapon/shotgun", "q2:weapon_shotgun"),
            owner("q3:weapon/machinegun", "q2:weapon_machinegun"),
            owner("q3:weapon/grenadelauncher", "q2:weapon_grenadelauncher"),
            owner("q3:weapon/rocketlauncher", "q2:weapon_rocketlauncher"),
            owner("q3:weapon/plasmagun", "q2:weapon_hyperblaster"),
            owner("q3:weapon/lightning", "q2:weapon_hyperblaster"),
            owner("q3:weapon/railgun", "q2:weapon_railgun"),
            owner("q3:weapon/bfg", "q2:weapon_bfg"),
        ],
        ammo_owners: vec![],
        weapons: vec![
            ammo("q2:weapon_shotgun", &["q3:weapon/shotgun"]),
            ammo("q2:weapon_supershotgun", &["q3:weapon/shotgun"]),
            ammo("q2:weapon_machinegun", &["q3:weapon/machinegun"]),
            ammo("q2:weapon_chaingun", &["q3:weapon/machinegun"]),
            ammo("q2:ammo_grenades", &["q3:weapon/grenadelauncher"]),
            ammo("q2:weapon_grenadelauncher", &["q3:weapon/grenadelauncher"]),
            ammo("q2:weapon_rocketlauncher", &["q3:weapon/rocketlauncher"]),
            ammo(
                "q2:weapon_hyperblaster",
                &["q3:weapon/plasmagun", "q3:weapon/lightning"],
            ),
            ammo("q2:weapon_railgun", &["q3:weapon/railgun"]),
            ammo("q2:weapon_bfg", &["q3:weapon/bfg"]),
        ],
    }
}

/// `Q2_HIPNOTIC_SUPPLY_PROFILE` in
/// `src/content/composition/q2-q1-supply.ts`: the Q2-Q1 table with the
/// Hipnotic overlay stacked on its source weapons.
pub fn q2_hipnotic_supply_profile() -> PickupSupplyProfile {
    use crate::hipnotic_overlay::{overlay_owners, overlay_weapons, HipnoticOverlay};
    let base = q2_q1_supply_profile();
    let mut overlay = HipnoticOverlay::new();
    overlay.entries.push((
        "q2:weapon_hyperblaster".to_string(),
        vec!["q1:weapon/hipnotic:laser".to_string()],
    ));
    overlay.entries.push((
        "q2:weapon_grenadelauncher".to_string(),
        vec!["q1:weapon/hipnotic:proximity".to_string()],
    ));
    overlay.entries.push((
        "q2:weapon_bfg".to_string(),
        vec!["q1:weapon/hipnotic:mjolnir".to_string()],
    ));
    let mut weapon_owners = base.weapon_owners.clone();
    weapon_owners.extend(overlay_owners(&overlay));
    PickupSupplyProfile {
        id: "composition:q2-hipnotic-supply".to_string(),
        ammo: base.ammo,
        weapon_owners,
        ammo_owners: base.ammo_owners,
        weapons: overlay_weapons(&base.weapons, &overlay),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supply_profiles() {
        let q1 = q2_q1_supply_profile();
        assert_eq!(q1.id, "composition:q2-base-q1-supply");
        assert_eq!(q1.ammo.len(), 6);
        assert_eq!(q1.weapons.len(), 11);
        assert_eq!(q1.weapon_owners.len(), 8);
        let q3 = q2_q3_supply_profile();
        assert_eq!(q3.id, "composition:q2-base-q3-supply");
        assert_eq!(q3.weapons.len(), 10);
        assert_eq!(q3.weapons[7].source, "q2:weapon_hyperblaster");
    }
}
