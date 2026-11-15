// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base item kernels. Pure core of
//! `src/content/q2/foundation/items.ts`.

/// Ammo definitions: (classname, name).
pub const AMMO_DEFS: [(&str, &str); 6] = [
    ("ammo_shells", "Shells"),
    ("ammo_bullets", "Bullets"),
    ("ammo_cells", "Cells"),
    ("ammo_rockets", "Rockets"),
    ("ammo_slugs", "Slugs"),
    ("ammo_grenades", "Grenades"),
];
/// Weapon names/icons: (key, name, icon).
pub const WEAPON_NAMES: [(&str, &str, &str); 11] = [
    ("blaster", "Blaster", "w_blaster"),
    ("shotgun", "Shotgun", "w_shotgun"),
    ("supershotgun", "Super Shotgun", "w_sshotgun"),
    ("machinegun", "Machinegun", "w_machinegun"),
    ("chaingun", "Chaingun", "w_chaingun"),
    ("grenades", "Grenades", "a_grenades"),
    ("grenadelauncher", "Grenade Launcher", "w_glauncher"),
    ("rocketlauncher", "Rocket Launcher", "w_rlauncher"),
    ("hyperblaster", "HyperBlaster", "w_hyperblaster"),
    ("railgun", "Railgun", "w_railgun"),
    ("bfg", "BFG10K", "w_bfg"),
];
/// Ammo icon ids from `ammunition` in `items.ts`.
pub const AMMO_ICONS: [&str; 6] = [
    "a_shells", "a_bullets", "a_cells", "a_rockets", "a_slugs", "a_grenades",
];

/// `q2BaseItemIcons`: ammo icons plus all base weapon icons.
pub fn q2_base_item_icons() -> Vec<(String, &'static str)> {
    let mut icons: Vec<(String, &'static str)> = AMMO_DEFS
        .iter()
        .zip(AMMO_ICONS.iter())
        .map(|(entry, icon)| (format!("q2:{}", entry.0), *icon))
        .collect();
    icons.extend(
        WEAPON_CLASSNAMES
            .iter()
            .map(|classname| {
                let key = classname.strip_prefix("weapon_").unwrap_or(classname);
                let icon = weapon_name_icon(key).map(|entry| entry.1).unwrap_or("");
                (format!("q2:{classname}"), icon)
            }),
    );
    // The grenades weapon row shares the ammo item id (`q2:ammo_grenades`).
    icons.push((
        "q2:ammo_grenades".to_string(),
        weapon_name_icon("grenades").map(|entry| entry.1).unwrap_or(""),
    ));
    icons
}

/// Weapon capacity.
pub const WEAPON_CAPACITY: usize = 32767;

/// Ammo capacities from `ammunition` in `items.ts`.
pub const AMMO_CAPACITIES: [(&str, usize); 6] = [
    ("ammo_shells", 100),
    ("ammo_bullets", 200),
    ("ammo_cells", 200),
    ("ammo_rockets", 50),
    ("ammo_slugs", 50),
    ("ammo_grenades", 50),
];

/// Weapon classnames from `Q2_BASE_WEAPONS` (grenades excluded: its row is
/// the ammo row).
pub const WEAPON_CLASSNAMES: [&str; 10] = [
    "weapon_blaster",
    "weapon_shotgun",
    "weapon_supershotgun",
    "weapon_machinegun",
    "weapon_chaingun",
    "weapon_grenadelauncher",
    "weapon_rocketlauncher",
    "weapon_hyperblaster",
    "weapon_railgun",
    "weapon_bfg",
];

/// Key pickup names from `keys` in `items.ts`.
pub const KEY_NAMES: [(&str, &str); 9] = [
    ("key_data_cd", "Data CD"),
    ("key_power_cube", "Power Cube"),
    ("key_pyramid", "Pyramid Key"),
    ("key_data_spinner", "Data Spinner"),
    ("key_pass", "Security Pass"),
    ("key_blue_key", "Blue Key"),
    ("key_red_key", "Red Key"),
    ("key_commander_head", "Commander's Head"),
    ("key_airstrike_target", "Airstrike Marker"),
];

/// `q2ItemPickupName`: pickup display name for a base classname.
pub fn q2_item_pickup_name(classname: &str) -> Option<&'static str> {
    if let Some(name) = ammo_name(classname) {
        return Some(name);
    }
    if let Some(key) = classname.strip_prefix("weapon_") {
        if let Some((name, _)) = weapon_name_icon(key) {
            return Some(name);
        }
    }
    KEY_NAMES
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}

/// `q2BaseWeaponInventory`: ammo rows with their capacities plus weapon
/// rows at 32767.
pub fn q2_base_weapon_inventory() -> Vec<(String, usize)> {
    let mut inventory: Vec<(String, usize)> = AMMO_CAPACITIES
        .iter()
        .map(|(classname, capacity)| (format!("q2:{classname}"), *capacity))
        .collect();
    inventory.extend(
        WEAPON_CLASSNAMES
            .iter()
            .map(|classname| (format!("q2:{classname}"), WEAPON_CAPACITY)),
    );
    inventory
}

/// Ammo display name.
pub fn ammo_name(classname: &str) -> Option<&'static str> {
    AMMO_DEFS
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}
/// Weapon name/icon.
pub fn weapon_name_icon(key: &str) -> Option<(&'static str, &'static str)> {
    WEAPON_NAMES
        .iter()
        .find(|entry| entry.0 == key)
        .map(|entry| (entry.1, entry.2))
}

#[cfg(test)]
mod q2_base_items_tests {
    use super::*;

    #[test]
    fn ammo() {
        assert_eq!(AMMO_DEFS.len(), 6);
        assert_eq!(ammo_name("ammo_shells"), Some("Shells"));
        assert_eq!(ammo_name("ammo_cells"), Some("Cells"));
        assert_eq!(ammo_name("ammo_nails"), None);
    }

    #[test]
    fn weapons() {
        assert_eq!(WEAPON_NAMES.len(), 11);
        assert_eq!(weapon_name_icon("bfg"), Some(("BFG10K", "w_bfg")));
        assert_eq!(
            weapon_name_icon("supershotgun"),
            Some(("Super Shotgun", "w_sshotgun"))
        );
        assert_eq!(weapon_name_icon("bfg4"), None);
        assert_eq!(WEAPON_CAPACITY, 32767);
    }

    #[test]
    fn pickup_names() {
        assert_eq!(q2_item_pickup_name("ammo_shells"), Some("Shells"));
        assert_eq!(q2_item_pickup_name("weapon_bfg"), Some("BFG10K"));
        assert_eq!(q2_item_pickup_name("key_data_cd"), Some("Data CD"));
        assert_eq!(q2_item_pickup_name("item_nope"), None);
    }

    #[test]
    fn base_icons() {
        let icons = q2_base_item_icons();
        assert_eq!(icons.len(), 17);
        assert_eq!(icons[0], ("q2:ammo_shells".to_string(), "a_shells"));
        assert!(icons.contains(&("q2:weapon_bfg".to_string(), "w_bfg")));
    }

    #[test]
    fn base_inventory_rows() {
        let inventory = q2_base_weapon_inventory();
        assert_eq!(inventory.len(), 16);
        assert_eq!(inventory[0], ("q2:ammo_shells".to_string(), 100));
        assert_eq!(inventory[5], ("q2:ammo_grenades".to_string(), 50));
        assert_eq!(inventory[6], ("q2:weapon_blaster".to_string(), 32767));
        assert_eq!(inventory[15], ("q2:weapon_bfg".to_string(), 32767));
    }
}
