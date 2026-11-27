// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon items and projectile behavior.
//! Port of `src/content/q3/foundation/arsenal.ts` (`Q3_WEAPON_ITEMS`,
//! `q3WeaponItem`) and `weapon-behavior.ts` (`q3ProjectileBehavior`).

/// One Q3 weapon item row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3WeaponItem {
    pub weapon: i32,
    pub item: &'static str,
    pub ammo: Option<&'static str>,
}

/// `Q3_WEAPON_ITEMS` (bg_pmove.c weapon list order).
pub const Q3_WEAPON_ITEMS: [Q3WeaponItem; 13] = [
    Q3WeaponItem {
        weapon: 1,
        item: "q3:weapon/gauntlet",
        ammo: None,
    },
    Q3WeaponItem {
        weapon: 2,
        item: "q3:weapon/machinegun",
        ammo: Some("q3:ammo/machinegun"),
    },
    Q3WeaponItem {
        weapon: 3,
        item: "q3:weapon/shotgun",
        ammo: Some("q3:ammo/shotgun"),
    },
    Q3WeaponItem {
        weapon: 4,
        item: "q3:weapon/grenadelauncher",
        ammo: Some("q3:ammo/grenadelauncher"),
    },
    Q3WeaponItem {
        weapon: 5,
        item: "q3:weapon/rocketlauncher",
        ammo: Some("q3:ammo/rocketlauncher"),
    },
    Q3WeaponItem {
        weapon: 6,
        item: "q3:weapon/lightning",
        ammo: Some("q3:ammo/lightning"),
    },
    Q3WeaponItem {
        weapon: 7,
        item: "q3:weapon/railgun",
        ammo: Some("q3:ammo/railgun"),
    },
    Q3WeaponItem {
        weapon: 8,
        item: "q3:weapon/plasmagun",
        ammo: Some("q3:ammo/plasmagun"),
    },
    Q3WeaponItem {
        weapon: 9,
        item: "q3:weapon/bfg",
        ammo: Some("q3:ammo/bfg"),
    },
    Q3WeaponItem {
        weapon: 10,
        item: "q3:weapon/grapple",
        ammo: None,
    },
    Q3WeaponItem {
        weapon: 11,
        item: "q3:weapon/nailgun",
        ammo: Some("q3:ammo/nailgun"),
    },
    Q3WeaponItem {
        weapon: 12,
        item: "q3:weapon/proxlauncher",
        ammo: Some("q3:ammo/proxlauncher"),
    },
    Q3WeaponItem {
        weapon: 13,
        item: "q3:weapon/chaingun",
        ammo: Some("q3:ammo/chaingun"),
    },
];

/// `q3WeaponItem`.
pub fn q3_weapon_item(weapon: i32) -> Option<Q3WeaponItem> {
    Q3_WEAPON_ITEMS
        .iter()
        .find(|entry| entry.weapon == weapon)
        .copied()
}

/// A Q3 projectile behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ProjectileBehavior {
    pub weapon: &'static str,
    pub role: &'static str,
}

/// `q3ProjectileBehavior`.
pub fn q3_projectile_behavior(weapon: i32) -> Result<Q3ProjectileBehavior, String> {
    let item =
        q3_weapon_item(weapon).ok_or_else(|| format!("Unknown Q3 projectile weapon {weapon}"))?;
    let role = match weapon {
        4 | 12 => "grenade",
        5 => "rocket",
        8 => "plasma",
        9 => "energy",
        10 => "grapple",
        11 => "nail",
        _ => return Err(format!("Q3 weapon {weapon} does not launch a projectile")),
    };
    Ok(Q3ProjectileBehavior {
        weapon: item.item,
        role,
    })
}

/// Whether a weapon is a mission-pack weapon (WP 11-13).
pub fn is_missionpack_weapon(weapon: i32) -> bool {
    (11..=13).contains(&weapon)
}

/// Base-game availability: mission-pack weapons are gated behind products.
pub fn q3_weapon_available(weapon: i32, missionpack: bool) -> bool {
    missionpack || weapon <= 10
}
