// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 to Q1 cross supply policy.
//! Pure tables from `src/content/composition/q2-q1-supply.ts`: Q2
//! quantities feed Q1 capacities. Slugs become nails; energy weapons
//! use lightning. Hipnotic stacking stays in `hipnotic_overlay`.

/// Weapon owners: (destination, source).
pub const WEAPON_OWNERS: &[(&str, &str)] = &[
    ("q1:weapon/axe", "q2:weapon_blaster"),
    ("q1:weapon/shotgun", "q2:weapon_shotgun"),
    ("q1:weapon/supershotgun", "q2:weapon_supershotgun"),
    ("q1:weapon/nailgun", "q2:weapon_machinegun"),
    ("q1:weapon/supernailgun", "q2:weapon_chaingun"),
    ("q1:weapon/grenadelauncher", "q2:weapon_grenadelauncher"),
    ("q1:weapon/rocketlauncher", "q2:weapon_rocketlauncher"),
    ("q1:weapon/lightning", "q2:weapon_hyperblaster"),
];

/// Ammo slices.
pub const A_SHELLS: &[&str] = &["q1:ammo/shells"];
pub const A_BULLETS: &[&str] = &["q1:ammo/nails"];
pub const A_CELLS: &[&str] = &["q2:ammo_cells", "q1:ammo/cells"];
pub const A_ROCKETS: &[&str] = &["q1:ammo/rockets"];
pub const A_SLUGS: &[&str] = &["q1:ammo/nails"];
pub const A_GRENADES: &[&str] = &["q2:ammo_grenades", "q1:ammo/rockets"];

/// Ammo rows.
pub const AMMO: &[(&str, &[&str])] = &[
    ("q2:ammo_shells", A_SHELLS),
    ("q2:ammo_bullets", A_BULLETS),
    ("q2:ammo_cells", A_CELLS),
    ("q2:ammo_rockets", A_ROCKETS),
    ("q2:ammo_slugs", A_SLUGS),
    ("q2:ammo_grenades", A_GRENADES),
];

/// Weapon slices.
pub const W_BLASTER: &[&str] = &["q1:weapon/axe"];
pub const W_SHOTGUN: &[&str] = &["q1:weapon/shotgun"];
pub const W_SUPERSHOTGUN: &[&str] = &["q1:weapon/supershotgun"];
pub const W_MACHINEGUN: &[&str] = &["q1:weapon/nailgun"];
pub const W_CHAINGUN: &[&str] = &["q1:weapon/supernailgun"];
pub const W_GRENADELAUNCHER: &[&str] = &["q1:weapon/grenadelauncher"];
pub const W_ROCKETLAUNCHER: &[&str] = &["q1:weapon/rocketlauncher"];
pub const W_HYPERBLASTER: &[&str] = &["q1:weapon/lightning"];
pub const W_SUPERNAILGUN: &[&str] = &["q1:weapon/supernailgun"];
pub const W_LIGHTNING: &[&str] = &["q1:weapon/lightning"];
pub const W_BFG: &[&str] = &["q1:weapon/lightning"];

/// Weapon rows.
pub const WEAPONS: &[(&str, &[&str])] = &[
    ("q2:weapon_blaster", W_BLASTER),
    ("q2:weapon_shotgun", W_SHOTGUN),
    ("q2:weapon_supershotgun", W_SUPERSHOTGUN),
    ("q2:weapon_machinegun", W_MACHINEGUN),
    ("q2:weapon_chaingun", W_CHAINGUN),
    ("q2:ammo_grenades", W_GRENADELAUNCHER),
    ("q2:weapon_grenadelauncher", W_GRENADELAUNCHER),
    ("q2:weapon_rocketlauncher", W_ROCKETLAUNCHER),
    ("q2:weapon_hyperblaster", W_HYPERBLASTER),
    ("q2:weapon_railgun", W_SUPERNAILGUN),
    ("q2:weapon_bfg", W_BFG),
];

#[cfg(test)]
mod q2_q1_supply_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(WEAPON_OWNERS.len(), 8);
        assert_eq!(AMMO.len(), 6);
        assert_eq!(WEAPONS.len(), 11);
        assert_eq!(AMMO[2].1, A_CELLS);
        assert_eq!(AMMO[4].1, A_SLUGS);
        assert_eq!(WEAPONS[9].1, W_SUPERNAILGUN);
        assert_eq!(WEAPON_OWNERS[0], ("q1:weapon/axe", "q2:weapon_blaster"));
    }
}
