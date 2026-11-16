// SPDX-License-Identifier: GPL-2.0-or-later
//! Expansion supply tables. Pure core of
//! `src/content/composition/expansion-supply.ts`.

/// Expansion supply kinds.
pub const SUPPLY_KINDS: [&str; 5] = [
    "q1-rogue",
    "q1-mg3",
    "q2-xatrix",
    "q2-rogue",
    "q3-missionpack",
];
/// Periodic ammo owners: (item, source).
pub const PERIODIC_OWNERS: [(&str, &str); 12] = [
    ("rogue:ammo/lava-nails", "q3:ammo/nailgun"),
    ("rogue:ammo/multi-rockets", "q3:ammo/proxlauncher"),
    ("rogue:ammo/plasma", "q3:ammo/plasmagun"),
    ("q2:ammo_magslug", "q3:ammo/railgun"),
    ("q2:ammo_trap", "q3:ammo/proxlauncher"),
    ("q2:ammo_flechettes", "q3:ammo/nailgun"),
    ("q2:ammo_prox", "q3:ammo/proxlauncher"),
    ("q2:ammo_tesla", "q3:ammo/proxlauncher"),
    ("q2:ammo_disruptor", "q3:ammo/bfg"),
    ("q3:ammo/nailgun", "q3:ammo/machinegun"),
    ("q3:ammo/chaingun", "q3:ammo/machinegun"),
    ("q3:ammo/proxlauncher", "q3:ammo/grenadelauncher"),
];
/// Supply kind valid.
pub fn supply_valid(kind: &str) -> bool {
    SUPPLY_KINDS.contains(&kind)
}
/// Ammo source by item.
pub fn ammo_source(item: &str) -> Option<&'static str> {
    PERIODIC_OWNERS
        .iter()
        .find(|entry| entry.0 == item)
        .map(|entry| entry.1)
}
/// Q1 rogue weapon upgrades.
pub const Q1_ROGUE_UPGRADES: [(&str, &str); 5] = [
    ("q1:weapon/nailgun", "q1:weapon/rogue:lava-nailgun"),
    (
        "q1:weapon/supernailgun",
        "q1:weapon/rogue:lava-supernailgun",
    ),
    ("q1:weapon/grenadelauncher", "q1:weapon/rogue:multi-grenade"),
    ("q1:weapon/rocketlauncher", "q1:weapon/rogue:multi-rocket"),
    ("q1:weapon/lightning", "q1:weapon/rogue:plasma"),
];
/// Q2 rogue ammo upgrades.
pub const Q2_ROGUE_AMMO: [(&str, &str); 4] = [
    ("q2:ammo_bullets", "q2:ammo_flechettes"),
    ("q2:ammo_grenades", "q2:ammo_prox"),
    ("q2:ammo_cells", "q2:ammo_disruptor"),
    ("q2:ammo_slugs", "q2:ammo_disruptor"),
];

/// Expansion ammo upgrade map: (base item, expansion item).
/// Q1 rogue, Q2 xatrix, Q2 rogue, Q3 missionpack slices from
/// `src/content/composition/expansion-supply.ts`.
pub const AMMO_UPGRADES: [(&str, &[&str]); 9] = [
    ("q1:ammo/nails", &["rogue:ammo/lava-nails"]),
    ("q1:ammo/rockets", &["rogue:ammo/multi-rockets"]),
    ("q1:ammo/cells", &["rogue:ammo/plasma"]),
    ("q2:ammo_grenades", &["q2:ammo_trap"]),
    ("q2:ammo_cells", &["q2:ammo_magslug"]),
    ("q2:ammo_slugs", &["q2:ammo_magslug"]),
    ("q2:ammo_bullets", &["q2:ammo_flechettes"]),
    ("q3:ammo/machinegun", &["q3:ammo/nailgun", "q3:ammo/chaingun"]),
    ("q3:ammo/grenadelauncher", &["q3:ammo/proxlauncher"]),
];

/// Expansion weapon upgrade map: (base weapon, expansion weapons).
pub const WEAPON_UPGRADES: [(&str, &[&str]); 12] = [
    ("q1:weapon/nailgun", &["q1:weapon/rogue:lava-nailgun"]),
    ("q1:weapon/supernailgun", &["q1:weapon/rogue:lava-supernailgun"]),
    ("q1:weapon/grenadelauncher", &["q1:weapon/rogue:multi-grenade"]),
    ("q1:weapon/rocketlauncher", &["q1:weapon/rogue:multi-rocket"]),
    ("q1:weapon/lightning", &["q1:weapon/rogue:plasma"]),
    ("q1:weapon/lightning", &["q1:weapon/mg3:laser", "q1:weapon/mg3:mjolnir"]),
    ("q2:weapon_hyperblaster", &["q2:weapon_boomer", "q2:weapon_phalanx"]),
    ("q2:weapon_railgun", &["q2:weapon_phalanx"]),
    ("q2:weapon_shotgun", &["q2:weapon_chainfist"]),
    ("q2:weapon_machinegun", &["q2:weapon_etf_rifle"]),
    ("q3:weapon/machinegun", &["q3:weapon/nailgun", "q3:weapon/chaingun"]),
    ("q3:weapon/grenadelauncher", &["q3:weapon/proxlauncher"]),
];

/// Per-kind ammo upgrades (`ammo` in `expansion-supply.ts`).
pub fn ammo_upgrades(kind: &str, item: &str) -> Vec<&'static str> {
    match kind {
        "q1-rogue" => match item {
            "q1:ammo/nails" => vec!["rogue:ammo/lava-nails"],
            "q1:ammo/rockets" => vec!["rogue:ammo/multi-rockets"],
            "q1:ammo/cells" => vec!["rogue:ammo/plasma"],
            _ => Vec::new(),
        },
        "q1-mg3" => Vec::new(),
        "q2-xatrix" => match item {
            "q2:ammo_grenades" => vec!["q2:ammo_trap"],
            "q2:ammo_cells" => vec!["q2:ammo_magslug"],
            "q2:ammo_slugs" => vec!["q2:ammo_magslug"],
            _ => Vec::new(),
        },
        "q2-rogue" => match item {
            "q2:ammo_bullets" => vec!["q2:ammo_flechettes"],
            "q2:ammo_grenades" => vec!["q2:ammo_prox", "q2:ammo_tesla"],
            "q2:ammo_cells" => vec!["q2:ammo_disruptor"],
            "q2:ammo_slugs" => vec!["q2:ammo_disruptor"],
            _ => Vec::new(),
        },
        "q3-missionpack" => match item {
            "q3:ammo/machinegun" => vec!["q3:ammo/nailgun", "q3:ammo/chaingun"],
            "q3:ammo/grenadelauncher" => vec!["q3:ammo/proxlauncher"],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Per-kind weapon upgrades (`weapons` in `expansion-supply.ts`).
pub fn weapon_upgrades(kind: &str, item: &str) -> Vec<&'static str> {
    match kind {
        "q1-rogue" => match item {
            "q1:weapon/nailgun" => vec!["q1:weapon/rogue:lava-nailgun"],
            "q1:weapon/supernailgun" => vec!["q1:weapon/rogue:lava-supernailgun"],
            "q1:weapon/grenadelauncher" => vec!["q1:weapon/rogue:multi-grenade"],
            "q1:weapon/rocketlauncher" => vec!["q1:weapon/rogue:multi-rocket"],
            "q1:weapon/lightning" => vec!["q1:weapon/rogue:plasma"],
            _ => Vec::new(),
        },
        "q1-mg3" => match item {
            "q1:weapon/lightning" => vec!["q1:weapon/mg3:laser", "q1:weapon/mg3:mjolnir"],
            _ => Vec::new(),
        },
        "q2-xatrix" => match item {
            "q2:weapon_hyperblaster" => vec!["q2:weapon_boomer", "q2:weapon_phalanx"],
            "q2:weapon_railgun" => vec!["q2:weapon_phalanx"],
            _ => Vec::new(),
        },
        "q2-rogue" => match item {
            "q2:weapon_shotgun" => vec!["q2:weapon_chainfist"],
            "q2:weapon_machinegun" => vec!["q2:weapon_etf_rifle"],
            "q2:weapon_grenadelauncher" => vec!["q2:weapon_proxlauncher"],
            "q2:weapon_hyperblaster" => vec!["q2:weapon_plasmabeam", "q2:weapon_disintegrator"],
            "q2:weapon_railgun" => vec!["q2:weapon_disintegrator"],
            _ => Vec::new(),
        },
        "q3-missionpack" => match item {
            "q3:weapon/machinegun" => vec!["q3:weapon/nailgun", "q3:weapon/chaingun"],
            "q3:weapon/grenadelauncher" => vec!["q3:weapon/proxlauncher"],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Periodic ammo owners per kind (`periodicAmmo`).
pub fn periodic_ammo(kind: &str) -> Vec<(&'static str, &'static str)> {
    match kind {
        "q1-rogue" => vec![
            ("rogue:ammo/lava-nails", "q3:ammo/nailgun"),
            ("rogue:ammo/multi-rockets", "q3:ammo/proxlauncher"),
            ("rogue:ammo/plasma", "q3:ammo/plasmagun"),
        ],
        "q1-mg3" => Vec::new(),
        "q2-xatrix" => vec![
            ("q2:ammo_magslug", "q3:ammo/railgun"),
            ("q2:ammo_trap", "q3:ammo/proxlauncher"),
        ],
        "q2-rogue" => vec![
            ("q2:ammo_flechettes", "q3:ammo/nailgun"),
            ("q2:ammo_prox", "q3:ammo/proxlauncher"),
            ("q2:ammo_tesla", "q3:ammo/proxlauncher"),
            ("q2:ammo_disruptor", "q3:ammo/bfg"),
        ],
        "q3-missionpack" => vec![
            ("q3:ammo/nailgun", "q3:ammo/machinegun"),
            ("q3:ammo/chaingun", "q3:ammo/machinegun"),
            ("q3:ammo/proxlauncher", "q3:ammo/grenadelauncher"),
        ],
        _ => Vec::new(),
    }
}

/// `expansionSupply` in `src/content/composition/expansion-supply.ts`:
/// retains each base grant and stacks the selected expansions'
/// related equipment. First destination is stable; additional
/// destinations are deduped in order.
pub fn expansion_supply(
    profile: &quake_contracts::pickups::PickupSupplyProfile,
    expansions: &[&str],
) -> quake_contracts::pickups::PickupSupplyProfile {
    use quake_contracts::pickups::{PickupAmmoDestination, PickupOwnerPair};
    fn extend(
        rows: &[PickupAmmoDestination],
        expansions: &[&str],
        upgrades: fn(&str, &str) -> Vec<&'static str>,
    ) -> Vec<PickupAmmoDestination> {
        rows.iter()
            .map(|row| {
                let first = row.destinations.first().cloned().unwrap_or_default();
                let mut additional: Vec<String> = Vec::new();
                for expansion in expansions {
                    for destination in &row.destinations {
                        for upgrade in upgrades(expansion, destination) {
                            additional.push(upgrade.to_string());
                        }
                    }
                }
                let mut destinations = vec![first.clone()];
                let mut tail: Vec<String> = row.destinations.iter().skip(1).cloned().collect();
                for extra in additional {
                    if extra != first && !tail.contains(&extra) {
                        tail.push(extra);
                    }
                }
                destinations.extend(tail);
                PickupAmmoDestination {
                    source: row.source.clone(),
                    destinations,
                }
            })
            .collect()
    }
    let ammo = extend(&profile.ammo, expansions, ammo_upgrades);
    let weapons = extend(&profile.weapons, expansions, weapon_upgrades);
    // `weaponOwners`/`ammoOwners` are optional in TS; an empty Rust
    // vec stands for the absent key and stays absent.
    let weapon_owners = if profile.weapon_owners.is_empty() {
        Vec::new()
    } else {
        let mut owners = profile.weapon_owners.clone();
        for expansion in expansions {
            for owner in &profile.weapon_owners {
                for item in weapon_upgrades(expansion, &owner.item) {
                    owners.push(PickupOwnerPair {
                        item: item.to_string(),
                        source: owner.source.clone(),
                    });
                }
            }
        }
        owners
    };
    let ammo_owners = if profile.ammo_owners.is_empty() {
        Vec::new()
    } else {
        let mut owners = profile.ammo_owners.clone();
        for expansion in expansions {
            for (item, source) in periodic_ammo(expansion) {
                owners.push(PickupOwnerPair {
                    item: item.to_string(),
                    source: source.to_string(),
                });
            }
        }
        owners
    };
    quake_contracts::pickups::PickupSupplyProfile {
        id: format!("{}/{}", profile.id, expansions.join("+")),
        ammo,
        weapon_owners,
        ammo_owners,
        weapons,
    }
}

#[cfg(test)]
mod supply_tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(SUPPLY_KINDS.len(), 5);
        assert!(supply_valid("q1-mg3"));
        assert!(!supply_valid("q4"));
        assert_eq!(PERIODIC_OWNERS.len(), 12);
    }

    #[test]
    fn owners() {
        assert_eq!(ammo_source("q2:ammo_trap"), Some("q3:ammo/proxlauncher"));
        assert_eq!(ammo_source("q3:ammo/nailgun"), Some("q3:ammo/machinegun"));
        assert_eq!(ammo_source("missing"), None);
        assert_eq!(Q1_ROGUE_UPGRADES.len(), 5);
        assert_eq!(
            Q1_ROGUE_UPGRADES[0],
            ("q1:weapon/nailgun", "q1:weapon/rogue:lava-nailgun")
        );
        assert_eq!(Q2_ROGUE_AMMO.len(), 4);
        assert_eq!(Q2_ROGUE_AMMO[3], ("q2:ammo_slugs", "q2:ammo_disruptor"));
    }
}
