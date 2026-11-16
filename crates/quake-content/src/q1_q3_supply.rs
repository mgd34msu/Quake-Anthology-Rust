// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1-Q3 cross supply profiles.
//! Pure tables from `src/content/composition/q1-q3-supply.ts` and
//! `src/content/composition/q3-q1-supply.ts`: base Q1 authored pickups
//! with Q1 progression and selected base Q3 weapons, and Q3
//! quantities feeding Q1 capacities. The Hipnotic variant stacks its
//! overlay weapons on the Q3-Q1 table (see `hipnotic_overlay`).

use quake_contracts::movement::{ArsenalState, WeaponState};

use crate::q3_arsenal::{q3_spawn_loadout, WP_SHOTGUN};

/// Q1-Q3 ammo slices.
pub const Q1Q3_SHELLS: &[&str] = &["q3:ammo/shotgun"];
pub const Q1Q3_NAILS: &[&str] = &["q3:ammo/machinegun"];
pub const Q1Q3_ROCKETS: &[&str] = &["q3:ammo/rocketlauncher", "q3:ammo/grenadelauncher"];
pub const Q1Q3_CELLS: &[&str] = &["q3:ammo/lightning"];

/// Q1-Q3 ammo rows.
pub const Q1_Q3_AMMO: &[(&str, &[&str])] = &[
    ("q1:ammo/shells", Q1Q3_SHELLS),
    ("q1:ammo/nails", Q1Q3_NAILS),
    ("q1:ammo/rockets", Q1Q3_ROCKETS),
    ("q1:ammo/cells", Q1Q3_CELLS),
];

/// Q1-Q3 weapon slices.
pub const Q1Q3_GAUNTLET: &[&str] = &["q3:weapon/gauntlet"];
pub const Q1Q3_SHOTGUN: &[&str] = &["q3:weapon/shotgun"];
pub const Q1Q3_MACHINEGUN: &[&str] = &["q3:weapon/machinegun"];
pub const Q1Q3_GRENADELAUNCHER: &[&str] = &["q3:weapon/grenadelauncher"];
pub const Q1Q3_ROCKETLAUNCHER: &[&str] = &["q3:weapon/rocketlauncher"];
pub const Q1Q3_LIGHTNING: &[&str] = &["q3:weapon/lightning"];

/// Q1-Q3 weapon rows.
pub const Q1_Q3_WEAPONS: &[(&str, &[&str])] = &[
    ("q1:weapon/axe", Q1Q3_GAUNTLET),
    ("q1:weapon/shotgun", Q1Q3_SHOTGUN),
    ("q1:weapon/supershotgun", Q1Q3_SHOTGUN),
    ("q1:weapon/nailgun", Q1Q3_MACHINEGUN),
    ("q1:weapon/supernailgun", Q1Q3_MACHINEGUN),
    ("q1:weapon/grenadelauncher", Q1Q3_GRENADELAUNCHER),
    ("q1:weapon/rocketlauncher", Q1Q3_ROCKETLAUNCHER),
    ("q1:weapon/lightning", Q1Q3_LIGHTNING),
];

/// Q3-Q1 ammo owners: (item, source).
pub const Q3_Q1_AMMO_OWNERS: &[(&str, &str)] = &[
    ("q1:ammo/shells", "q3:ammo/shotgun"),
    ("q1:ammo/nails", "q3:ammo/machinegun"),
    ("q1:ammo/rockets", "q3:ammo/rocketlauncher"),
    ("q1:ammo/cells", "q3:ammo/lightning"),
];

/// Q3-Q1 ammo slices.
pub const Q3Q1_SHELLS: &[&str] = &["q1:ammo/shells"];
pub const Q3Q1_NAILS: &[&str] = &["q1:ammo/nails"];
pub const Q3Q1_ROCKETS: &[&str] = &["q1:ammo/rockets"];
pub const Q3Q1_CELLS: &[&str] = &["q1:ammo/cells"];

/// Q3-Q1 ammo rows (rail uses nails; plasma and BFG use lightning).
pub const Q3_Q1_AMMO: &[(&str, &[&str])] = &[
    ("q3:ammo/shotgun", Q3Q1_SHELLS),
    ("q3:ammo/machinegun", Q3Q1_NAILS),
    ("q3:ammo/grenadelauncher", Q3Q1_ROCKETS),
    ("q3:ammo/rocketlauncher", Q3Q1_ROCKETS),
    ("q3:ammo/lightning", Q3Q1_CELLS),
    ("q3:ammo/railgun", Q3Q1_NAILS),
    ("q3:ammo/plasmagun", Q3Q1_CELLS),
    ("q3:ammo/bfg", Q3Q1_CELLS),
];

/// Q3-Q1 weapon slices.
pub const Q3Q1_AXE: &[&str] = &["q1:weapon/axe"];
pub const Q3Q1_SUPERSHOTGUN: &[&str] = &["q1:weapon/supershotgun"];
pub const Q3Q1_NAILGUN: &[&str] = &["q1:weapon/nailgun"];
pub const Q3Q1_GRENADELAUNCHER: &[&str] = &["q1:weapon/grenadelauncher"];
pub const Q3Q1_ROCKETLAUNCHER: &[&str] = &["q1:weapon/rocketlauncher"];
pub const Q3Q1_LIGHTNING: &[&str] = &["q1:weapon/lightning"];
pub const Q3Q1_SUPERNAILGUN: &[&str] = &["q1:weapon/supernailgun"];

/// Q3-Q1 weapon rows.
pub const Q3_Q1_WEAPONS: &[(&str, &[&str])] = &[
    ("q3:weapon/gauntlet", Q3Q1_AXE),
    ("q3:weapon/shotgun", Q3Q1_SUPERSHOTGUN),
    ("q3:weapon/machinegun", Q3Q1_NAILGUN),
    ("q3:weapon/grenadelauncher", Q3Q1_GRENADELAUNCHER),
    ("q3:weapon/rocketlauncher", Q3Q1_ROCKETLAUNCHER),
    ("q3:weapon/lightning", Q3Q1_LIGHTNING),
    ("q3:weapon/railgun", Q3Q1_SUPERNAILGUN),
    ("q3:weapon/plasmagun", Q3Q1_LIGHTNING),
    ("q3:weapon/bfg", Q3Q1_LIGHTNING),
];

/// `q1Q3SupplyLoadout` in `content/composition/q1-q3-supply.ts`:
/// the spawn arsenal re-armed to shotgun with shotgun shells.
pub fn q1_q3_supply_loadout(provider: String, missionpack: bool) -> ArsenalState {
    let mut loadout = q3_spawn_loadout(provider, missionpack, false);
    loadout.active_weapon = Some("q3:weapon/shotgun".to_string());
    if let WeaponState::Q3 { source_weapon, .. } = &mut loadout.state {
        *source_weapon = WP_SHOTGUN;
    }
    for entry in loadout.ammo.iter_mut() {
        entry.count = if entry.item == "q3:weapon/gauntlet" || entry.item == "q3:weapon/shotgun" {
            1
        } else if entry.item == "q3:ammo/shotgun" {
            25
        } else {
            0
        };
    }
    loadout
}

/// `Q1_Q3_SUPPLY_PROFILE` in `src/content/composition/q1-q3-supply.ts`.
pub fn q1_q3_supply_profile() -> quake_contracts::pickups::PickupSupplyProfile {
    use quake_contracts::pickups::{PickupAmmoDestination, PickupOwnerPair};
    let dest = |source: &str, destinations: &[&str]| PickupAmmoDestination {
        source: source.to_string(),
        destinations: destinations.iter().map(|id| (*id).to_string()).collect(),
    };
    let _ = PickupOwnerPair {
        item: String::new(),
        source: String::new(),
    };
    quake_contracts::pickups::PickupSupplyProfile {
        id: "composition:q1-base-q3-supply".to_string(),
        ammo: Q1_Q3_AMMO.iter().map(|(source, destinations)| dest(source, destinations)).collect(),
        weapon_owners: Vec::new(),
        ammo_owners: Vec::new(),
        weapons: Q1_Q3_WEAPONS.iter().map(|(source, destinations)| dest(source, destinations)).collect(),
    }
}

/// `Q1_HIPNOTIC_SUPPLY_PROFILE` in
/// `src/content/composition/q1-hipnotic-supply.ts`: Q1-Q3 ammo/weapons
/// collapsed to identity destinations with the Hipnotic overlay.
pub fn q1_hipnotic_supply_profile() -> quake_contracts::pickups::PickupSupplyProfile {
    use quake_contracts::pickups::{PickupAmmoDestination, PickupOwnerPair};
    let dest = |source: &str, destinations: &[&str]| PickupAmmoDestination {
        source: source.to_string(),
        destinations: destinations.iter().map(|id| (*id).to_string()).collect(),
    };
    let base = q1_q3_supply_profile();
    let identity = |rows: &[PickupAmmoDestination]| -> Vec<PickupAmmoDestination> {
        rows.iter()
            .map(|row| PickupAmmoDestination {
                source: row.source.clone(),
                destinations: vec![row.source.clone()],
            })
            .collect()
    };
    let mut overlay = crate::hipnotic_overlay::HipnoticOverlay::new();
    overlay.entries.push((
        "q1:weapon/lightning".to_string(),
        vec!["q1:weapon/hipnotic:laser".to_string(), "q1:weapon/hipnotic:mjolnir".to_string()],
    ));
    overlay.entries.push((
        "q1:weapon/grenadelauncher".to_string(),
        vec!["q1:weapon/hipnotic:proximity".to_string()],
    ));
    let weapons = crate::hipnotic_overlay::overlay_weapons(&identity(&base.weapons), &overlay);
    let _ = PickupOwnerPair {
        item: String::new(),
        source: String::new(),
    };
    quake_contracts::pickups::PickupSupplyProfile {
        id: "composition:q1-hipnotic-supply".to_string(),
        ammo: identity(&base.ammo),
        weapon_owners: Vec::new(),
        ammo_owners: Vec::new(),
        weapons,
    }
}

#[cfg(test)]
mod q1_q3_supply_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(Q1_Q3_AMMO.len(), 4);
        assert_eq!(Q1_Q3_WEAPONS.len(), 8);
        assert_eq!(Q3_Q1_AMMO.len(), 8);
        assert_eq!(Q3_Q1_WEAPONS.len(), 9);
        assert_eq!(Q3_Q1_AMMO_OWNERS.len(), 4);
        assert_eq!(Q1Q3_ROCKETS, ["q3:ammo/rocketlauncher", "q3:ammo/grenadelauncher"]);
        assert_eq!(Q3_Q1_WEAPONS[6], ("q3:weapon/railgun", Q3Q1_SUPERNAILGUN));
    }

    #[test]
    fn shotgun_override() {
        let loadout = q1_q3_supply_loadout("p".to_string(), false);
        assert_eq!(loadout.active_weapon.as_deref(), Some("q3:weapon/shotgun"));
        let WeaponState::Q3 { source_weapon, .. } = loadout.state else { panic!() };
        assert_eq!(source_weapon, crate::q3_arsenal::WP_SHOTGUN);
        let count = |item: &str| {
            loadout
                .ammo
                .iter()
                .find(|entry| entry.item == item)
                .map(|entry| entry.count)
        };
        assert_eq!(count("q3:weapon/gauntlet"), Some(1));
        assert_eq!(count("q3:weapon/shotgun"), Some(1));
        assert_eq!(count("q3:ammo/shotgun"), Some(25));
        assert_eq!(count("q3:ammo/machinegun"), Some(0));
        assert_eq!(count("q3:weapon/machinegun"), Some(0));
    }
}
