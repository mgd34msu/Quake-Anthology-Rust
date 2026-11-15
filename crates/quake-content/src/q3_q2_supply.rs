// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 to Q2 cross supply policy.
//! Pure tables from `src/content/composition/q3-q2-supply.ts`: base
//! Q3 pickup quantities feed the selected base Q2 arsenal and its
//! shared equipment pools, plus the start loadout.

/// Ammo owners: (item, source).
pub const AMMO_OWNERS: &[(&str, &str)] = &[
    ("q2:ammo_bullets", "q3:ammo/machinegun"),
    ("q2:ammo_shells", "q3:ammo/shotgun"),
    ("q2:ammo_grenades", "q3:ammo/grenadelauncher"),
    ("q2:ammo_rockets", "q3:ammo/rocketlauncher"),
    ("q2:ammo_cells", "q3:ammo/lightning"),
    ("q2:ammo_slugs", "q3:ammo/railgun"),
];

/// Ammo slices.
pub const A_BULLETS: &[&str] = &["q2:ammo_bullets"];
pub const A_SHELLS: &[&str] = &["q2:ammo_shells"];
pub const A_GRENADES: &[&str] = &["q2:ammo_grenades"];
pub const A_ROCKETS: &[&str] = &["q2:ammo_rockets"];
pub const A_CELLS: &[&str] = &["q2:ammo_cells"];
pub const A_SLUGS: &[&str] = &["q2:ammo_slugs"];

/// Ammo rows.
pub const AMMO: &[(&str, &[&str])] = &[
    ("q3:ammo/machinegun", A_BULLETS),
    ("q3:ammo/shotgun", A_SHELLS),
    ("q3:ammo/grenadelauncher", A_GRENADES),
    ("q3:ammo/rocketlauncher", A_ROCKETS),
    ("q3:ammo/lightning", A_CELLS),
    ("q3:ammo/plasmagun", A_CELLS),
    ("q3:ammo/bfg", A_CELLS),
    ("q3:ammo/railgun", A_SLUGS),
];

/// Weapon slices.
pub const W_BLASTER: &[&str] = &["q2:weapon_blaster"];
pub const W_MACHINEGUN: &[&str] = &["q2:weapon_machinegun", "q2:weapon_chaingun"];
pub const W_SHOTGUN: &[&str] = &["q2:weapon_shotgun", "q2:weapon_supershotgun"];
pub const W_GRENADELAUNCHER: &[&str] = &["q2:weapon_grenadelauncher"];
pub const W_ROCKETLAUNCHER: &[&str] = &["q2:weapon_rocketlauncher"];
pub const W_HYPERBLASTER: &[&str] = &["q2:weapon_hyperblaster"];
pub const W_RAILGUN: &[&str] = &["q2:weapon_railgun"];
pub const W_BFG: &[&str] = &["q2:weapon_bfg"];

/// Weapon rows.
pub const WEAPONS: &[(&str, &[&str])] = &[
    ("q3:weapon/gauntlet", W_BLASTER),
    ("q3:weapon/machinegun", W_MACHINEGUN),
    ("q3:weapon/shotgun", W_SHOTGUN),
    ("q3:weapon/grenadelauncher", W_GRENADELAUNCHER),
    ("q3:weapon/rocketlauncher", W_ROCKETLAUNCHER),
    ("q3:weapon/lightning", W_HYPERBLASTER),
    ("q3:weapon/plasmagun", W_HYPERBLASTER),
    ("q3:weapon/railgun", W_RAILGUN),
    ("q3:weapon/bfg", W_BFG),
];

/// Start loadout weapon.
pub const LOADOUT_WEAPON: &str = "q2:weapon_machinegun";

/// Start loadout inventory: (item, count).
pub const LOADOUT_INVENTORY: &[(&str, i32)] = &[
    ("q2:weapon_blaster", 1),
    ("q2:weapon_machinegun", 1),
    ("q2:weapon_chaingun", 1),
    ("q2:ammo_bullets", 100),
];

#[cfg(test)]
mod q3_q2_supply_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(AMMO_OWNERS.len(), 6);
        assert_eq!(AMMO.len(), 8);
        assert_eq!(WEAPONS.len(), 9);
        assert_eq!(WEAPONS[1].1, W_MACHINEGUN);
        assert_eq!(AMMO[5].1, A_CELLS);
        assert_eq!(LOADOUT_WEAPON, "q2:weapon_machinegun");
        assert_eq!(LOADOUT_INVENTORY[3], ("q2:ammo_bullets", 100));
    }
}

/// `q3Q2SupplyLoadout`: the base Q2 arsenal starting loadout.
pub fn q3_q2_supply_loadout() -> (&'static str, &'static [(&'static str, i32)]) {
    (LOADOUT_WEAPON, LOADOUT_INVENTORY)
}
