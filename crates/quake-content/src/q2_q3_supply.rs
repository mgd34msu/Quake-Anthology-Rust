// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 to Q3 cross supply policy.
//! Pure tables from `src/content/composition/q2-q3-supply.ts`:
//! base Q2 supply quantities feed the selected Q3 arsenal's capacities.

/// Weapon owners: (destination, source).
pub const WEAPON_OWNERS: &[(&str, &str)] = &[
    ("q3:weapon/shotgun", "q2:weapon_shotgun"),
    ("q3:weapon/machinegun", "q2:weapon_machinegun"),
    ("q3:weapon/grenadelauncher", "q2:weapon_grenadelauncher"),
    ("q3:weapon/rocketlauncher", "q2:weapon_rocketlauncher"),
    ("q3:weapon/plasmagun", "q2:weapon_hyperblaster"),
    ("q3:weapon/lightning", "q2:weapon_hyperblaster"),
    ("q3:weapon/railgun", "q2:weapon_railgun"),
    ("q3:weapon/bfg", "q2:weapon_bfg"),
];

/// Ammo destination slices.
pub const AMMO_SHELLS: &[&str] = &["q3:ammo/shotgun"];
pub const AMMO_BULLETS: &[&str] = &["q3:ammo/machinegun"];
pub const AMMO_CELLS: &[&str] = &["q2:ammo_cells", "q3:ammo/plasmagun", "q3:ammo/lightning", "q3:ammo/bfg"];
pub const AMMO_ROCKETS: &[&str] = &["q3:ammo/rocketlauncher"];
pub const AMMO_SLUGS: &[&str] = &["q3:ammo/railgun"];
pub const AMMO_GRENADES: &[&str] = &["q2:ammo_grenades", "q3:ammo/grenadelauncher"];

/// Ammo rows: (source, destinations).
pub const AMMO: &[(&str, &[&str])] = &[
    ("q2:ammo_shells", AMMO_SHELLS),
    ("q2:ammo_bullets", AMMO_BULLETS),
    ("q2:ammo_cells", AMMO_CELLS),
    ("q2:ammo_rockets", AMMO_ROCKETS),
    ("q2:ammo_slugs", AMMO_SLUGS),
    ("q2:ammo_grenades", AMMO_GRENADES),
];

/// Weapon destination slices.
pub const W_SHOTGUN: &[&str] = &["q3:weapon/shotgun"];
pub const W_MACHINEGUN: &[&str] = &["q3:weapon/machinegun"];
pub const W_GRENADELAUNCHER: &[&str] = &["q3:weapon/grenadelauncher"];
pub const W_ROCKETLAUNCHER: &[&str] = &["q3:weapon/rocketlauncher"];
pub const W_HYPERBLASTER: &[&str] = &["q3:weapon/plasmagun", "q3:weapon/lightning"];
pub const W_RAILGUN: &[&str] = &["q3:weapon/railgun"];
pub const W_BFG: &[&str] = &["q3:weapon/bfg"];

/// Weapon rows: (source, destinations).
pub const WEAPONS: &[(&str, &[&str])] = &[
    ("q2:weapon_shotgun", W_SHOTGUN),
    ("q2:weapon_supershotgun", W_SHOTGUN),
    ("q2:weapon_machinegun", W_MACHINEGUN),
    ("q2:weapon_chaingun", W_MACHINEGUN),
    ("q2:ammo_grenades", W_GRENADELAUNCHER),
    ("q2:weapon_grenadelauncher", W_GRENADELAUNCHER),
    ("q2:weapon_rocketlauncher", W_ROCKETLAUNCHER),
    ("q2:weapon_hyperblaster", W_HYPERBLASTER),
    ("q2:weapon_railgun", W_RAILGUN),
    ("q2:weapon_bfg", W_BFG),
];

#[cfg(test)]
mod q2_q3_supply_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(WEAPON_OWNERS.len(), 8);
        assert_eq!(AMMO.len(), 6);
        assert_eq!(WEAPONS.len(), 10);
        assert_eq!(AMMO[2].1, AMMO_CELLS);
        assert_eq!(AMMO_CELLS.len(), 4);
        assert_eq!(WEAPONS[7].1, W_HYPERBLASTER);
        assert_eq!(WEAPON_OWNERS[4], ("q3:weapon/plasmagun", "q2:weapon_hyperblaster"));
    }
}
