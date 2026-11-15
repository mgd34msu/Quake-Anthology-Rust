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
