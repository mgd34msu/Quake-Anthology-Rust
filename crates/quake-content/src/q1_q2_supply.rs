// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 to Q2 cross supply policy.
//! Pure core of `src/content/composition/q1-q2-supply.ts`: base weapon
//! progression for the "better" pickup gate, ammo/weapon destination
//! tables, and the starting loadout.

/// Q2 base weapon progression (incoming pickup rank order).
pub const Q2_BASE_WEAPONS: &[&str] = &[
    "q2:weapon_blaster",
    "q2:weapon_shotgun",
    "q2:weapon_supershotgun",
    "q2:weapon_machinegun",
    "q2:weapon_chaingun",
    "q2:ammo_grenades",
    "q2:weapon_grenadelauncher",
    "q2:weapon_rocketlauncher",
    "q2:weapon_hyperblaster",
    "q2:weapon_railgun",
    "q2:weapon_bfg",
];

/// Ammo destination rows: (source, destinations).
pub const Q1_Q2_AMMO_SHELLS: &[&str] = &["q2:ammo_shells"];
pub const Q1_Q2_AMMO_NAILS: &[&str] = &["q2:ammo_bullets"];
pub const Q1_Q2_AMMO_ROCKETS: &[&str] = &["q2:ammo_rockets", "q2:ammo_grenades"];
pub const Q1_Q2_AMMO_CELLS: &[&str] = &["q2:ammo_cells"];
pub const Q1_Q2_AMMO: &[(&str, &[&str])] = &[
    ("q1:ammo/shells", Q1_Q2_AMMO_SHELLS),
    ("q1:ammo/nails", Q1_Q2_AMMO_NAILS),
    ("q1:ammo/rockets", Q1_Q2_AMMO_ROCKETS),
    ("q1:ammo/cells", Q1_Q2_AMMO_CELLS),
];

/// Weapon destination rows: (source, destinations).
pub const Q1_Q2_WEAPON_AXE: &[&str] = &["q2:weapon_blaster"];
pub const Q1_Q2_WEAPON_SHOTGUN: &[&str] = &["q2:weapon_shotgun"];
pub const Q1_Q2_WEAPON_SUPERSHOTGUN: &[&str] = &["q2:weapon_supershotgun"];
pub const Q1_Q2_WEAPON_NAILGUN: &[&str] = &["q2:weapon_machinegun"];
pub const Q1_Q2_WEAPON_SUPERNAILGUN: &[&str] = &["q2:weapon_chaingun"];
pub const Q1_Q2_WEAPON_GRENADELAUNCHER: &[&str] = &["q2:weapon_grenadelauncher"];
pub const Q1_Q2_WEAPON_ROCKETLAUNCHER: &[&str] = &["q2:weapon_rocketlauncher"];
pub const Q1_Q2_WEAPON_LIGHTNING: &[&str] = &["q2:weapon_hyperblaster"];
pub const Q1_Q2_WEAPONS: &[(&str, &[&str])] = &[
    ("q1:weapon/axe", Q1_Q2_WEAPON_AXE),
    ("q1:weapon/shotgun", Q1_Q2_WEAPON_SHOTGUN),
    ("q1:weapon/supershotgun", Q1_Q2_WEAPON_SUPERSHOTGUN),
    ("q1:weapon/nailgun", Q1_Q2_WEAPON_NAILGUN),
    ("q1:weapon/supernailgun", Q1_Q2_WEAPON_SUPERNAILGUN),
    ("q1:weapon/grenadelauncher", Q1_Q2_WEAPON_GRENADELAUNCHER),
    ("q1:weapon/rocketlauncher", Q1_Q2_WEAPON_ROCKETLAUNCHER),
    ("q1:weapon/lightning", Q1_Q2_WEAPON_LIGHTNING),
];

/// Start loadout weapon.
pub const LOADOUT_WEAPON: &str = "q2:weapon_shotgun";

/// Start loadout inventory: (item, count).
pub const LOADOUT_INVENTORY: &[(&str, i32)] = &[
    ("q2:weapon_blaster", 1),
    ("q2:weapon_shotgun", 1),
    ("q2:ammo_shells", 25),
];

fn base_index(item: &str) -> Option<usize> {
    Q2_BASE_WEAPONS.iter().position(|weapon| *weapon == item)
}

/// Starting loadout returned by `q1Q2SupplyLoadout`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1Q2SupplyLoadout {
    pub weapon: &'static str,
    pub inventory: &'static [(&'static str, i32)],
}

/// `q1Q2SupplyLoadout`.
pub fn q1_q2_supply_loadout() -> Q1Q2SupplyLoadout {
    Q1Q2SupplyLoadout { weapon: LOADOUT_WEAPON, inventory: LOADOUT_INVENTORY }
}

/// `q1Q2PickupSelect`: "always" takes everything, "never" nothing,
/// "better" takes strictly later base weapons.
pub fn q1_q2_pickup_select(current: Option<&str>, incoming: &str, selection: &str) -> Result<bool, String> {
    if selection != "better" {
        return Ok(selection == "always");
    }
    let next = base_index(incoming).ok_or_else(|| "Cross-game Q2 pickup ranking requires base weapons".to_string())?;
    let previous = match current {
        None => -1i32,
        Some(item) => base_index(item).ok_or_else(|| "Cross-game Q2 pickup ranking requires base weapons".to_string())? as i32,
    };
    Ok(next as i32 > previous)
}

#[cfg(test)]
mod q1_q2_supply_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(Q2_BASE_WEAPONS.len(), 11);
        assert_eq!(Q2_BASE_WEAPONS[5], "q2:ammo_grenades");
        assert_eq!(Q1_Q2_AMMO.len(), 4);
        assert_eq!(Q1_Q2_WEAPONS.len(), 8);
        assert_eq!(Q1_Q2_AMMO[2].1, Q1_Q2_AMMO_ROCKETS);
        assert_eq!(Q1_Q2_WEAPONS[7], ("q1:weapon/lightning", Q1_Q2_WEAPON_LIGHTNING));
        assert_eq!(LOADOUT_WEAPON, "q2:weapon_shotgun");
        assert_eq!(LOADOUT_INVENTORY[2], ("q2:ammo_shells", 25));
    }

    #[test]
    fn loadout() {
        let loadout = q1_q2_supply_loadout();
        assert_eq!(loadout.weapon, "q2:weapon_shotgun");
        assert_eq!(loadout.inventory, LOADOUT_INVENTORY);
        assert_eq!(loadout.inventory.len(), 3);
        assert_eq!(loadout.inventory[2], ("q2:ammo_shells", 25));
    }

    #[test]
    fn select() {
        assert_eq!(q1_q2_pickup_select(None, "q2:weapon_bfg", "always"), Ok(true));
        assert_eq!(q1_q2_pickup_select(None, "q2:weapon_bfg", "never"), Ok(false));
        assert_eq!(q1_q2_pickup_select(None, "q2:weapon_bfg", "better"), Ok(true));
        assert_eq!(q1_q2_pickup_select(Some("q2:weapon_shotgun"), "q2:weapon_blaster", "better"), Ok(false));
        assert_eq!(q1_q2_pickup_select(Some("q2:weapon_shotgun"), "q2:weapon_bfg", "better"), Ok(true));
        assert!(q1_q2_pickup_select(None, "q1:weapon/axe", "better").is_err());
        assert!(q1_q2_pickup_select(Some("q1:weapon/axe"), "q2:weapon_bfg", "better").is_err());
    }
}
