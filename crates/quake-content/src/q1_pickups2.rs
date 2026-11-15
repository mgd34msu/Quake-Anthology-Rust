// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 pickup kernels. Pure core of
//! `src/content/q1/foundation/pickups.ts`: item definitions, amounts,
//! respawns, and leave rules.

/// Health amounts: big 15, mega 100, normal 25.
pub const HEALTH_BIG: i32 = 15;
pub const HEALTH_MEGA: i32 = 100;
pub const HEALTH_NORMAL: i32 = 25;
/// Megahealth cap: 250 (500 MG3).
pub const MEGA_CAP: i32 = 250;
pub const MEGA_CAP_MG3: i32 = 500;
/// Armor (absorption, points, skin).
pub const ARMORS: [(&str, f64, i32, i32); 3] = [
    ("item_armor1", 0.3, 100, 0),
    ("item_armor2", 0.6, 150, 1),
    ("item_armorInv", 0.8, 200, 2),
];
/// Respawn times: health 20, armor 20, weapon 30, ammo 15/30, mega 120,
/// key/backpack -1, powerups 60/300.
pub const RESPAWN_HEALTH: i32 = 20;
pub const RESPAWN_ARMOR: i32 = 20;
pub const RESPAWN_WEAPON: i32 = 30;
pub const RESPAWN_AMMO_DM: i32 = 15;
pub const RESPAWN_AMMO: i32 = 30;
pub const RESPAWN_MEGA: i32 = 120;
pub const RESPAWN_NEVER: i32 = -1;

/// Weapon drop models by weapon.
pub fn weapon_model(weapon: &str) -> Option<&'static str> {
    match weapon {
        "supershotgun" => Some("g_shot"),
        "nailgun" => Some("g_nail"),
        "supernailgun" => Some("g_nail2"),
        "grenadelauncher" => Some("g_rock"),
        "rocketlauncher" => Some("g_rock2"),
        "lightning" => Some("g_light"),
        _ => None,
    }
}

/// Ammo amount scenarios: (normal, big).
pub fn ammo_amount(kind: &str, big: bool, mg3: bool) -> Option<i32> {
    match kind {
        "shells" => Some(if big { 40 } else { 20 }),
        "nails" => Some(if big { 50 } else { 25 }),
        "rockets" => Some(if big { 10 } else { 5 }),
        "cells" => Some(if mg3 {
            if big {
                20
            } else {
                10
            }
        } else if big {
            12
        } else {
            6
        }),
        _ => None,
    }
}

/// Apple item_weapon counts: shells (2sf), nails (nail variant), rockets.
pub fn weapon_ammo_kinds(spawnflags: i32) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    if (spawnflags & 2) != 0 {
        kinds.push("rockets");
    }
    if (spawnflags & 4) != 0 {
        kinds.push("nails");
    }
    if (spawnflags & 1) != 0 {
        kinds.push("shells");
    }
    kinds
}

/// Weapon-offer ammo amount: nail 30, lightning 15, else 5.
pub fn weapon_offer_amount(weapon: &str) -> i32 {
    match weapon {
        "nailgun" | "supernailgun" => 30,
        "lightning" => 15,
        _ => 5,
    }
}

/// Weapon rank (best-first).
pub fn weapon_rank(weapon: &str) -> usize {
    [
        "lightning",
        "rocketlauncher",
        "supernailgun",
        "grenadelauncher",
        "supershotgun",
        "nailgun",
        "shotgun",
        "axe",
    ]
    .iter()
    .position(|candidate| *candidate == weapon)
    .unwrap_or(usize::MAX)
}

/// Leave rule: coop or deathmatch 2/3/5.
pub fn leave_rule(coop: bool, deathmatch: i32) -> bool {
    coop || [2, 3, 5].contains(&deathmatch)
}

/// Weapon leave: refuse when owned and leaving.
pub fn weapon_take(leave: bool, owned: bool) -> &'static str {
    if leave && owned {
        "refused"
    } else if leave {
        "leave"
    } else {
        "taken"
    }
}

/// Weapon auto-switch: always, or new-and-not-owned.
pub fn auto_switch(mode: &str, owned: bool) -> bool {
    mode == "always" || (mode == "new" && !owned)
}

/// Autoswitch selection: always picks, better picks only on rank gain.
pub fn should_select(selection: &str, new_rank: usize, old_rank: usize) -> bool {
    selection == "always" || (selection == "better" && new_rank < old_rank)
}

/// Powerup respawn: invul/invis 300, else 60.
pub fn powerup_respawn(kind: &str) -> i32 {
    match kind {
        "invulnerability" | "invisibility" => 300,
        _ => 60,
    }
}

/// Powerup duration: horde quad/pent 5s, else 30s.
pub fn powerup_duration(kind: &str, horde: bool) -> i32 {
    if horde && (kind == "quad" || kind == "invulnerability") {
        5
    } else {
        30
    }
}

/// Health model: maps/b_bh10/100/25.
pub fn health_model(big: bool, mega: bool) -> String {
    format!(
        "maps/b_bh{}.bsp",
        if big {
            10
        } else if mega {
            100
        } else {
            25
        }
    )
}

/// Armor pickup guard: effective points at or above the cap refuses.
pub fn armor_refused(effective: f64, absorption: f64, points: i32) -> bool {
    effective >= absorption * points as f64
}

/// Backpack toss velocity.
pub fn backpack_velocity(rx: f64, ry: f64) -> [f64; 3] {
    [-100.0 + rx * 200.0, -100.0 + ry * 200.0, 300.0]
}

/// Place-item lift.
pub const PLACE_LIFT: f64 = 6.0;
/// Mega-rotate delay.
pub const MEGA_ROTATE_DELAY: f64 = 5.0;
/// Shared pickups reset delay.
pub const SHARED_RESET: f64 = 360.0;

#[cfg(test)]
mod q1_pickups_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(ARMORS.len(), 3);
        assert_eq!(weapon_model("supershotgun"), Some("g_shot"));
        assert_eq!(weapon_model("axe"), None);
        assert_eq!(ammo_amount("shells", true, false), Some(40));
        assert_eq!(ammo_amount("nails", false, false), Some(25));
        assert_eq!(ammo_amount("rockets", false, false), Some(5));
        assert_eq!(ammo_amount("cells", true, true), Some(20));
        assert_eq!(ammo_amount("cells", false, false), Some(6));
        assert_eq!(weapon_ammo_kinds(7), vec!["rockets", "nails", "shells"]);
        assert_eq!(weapon_offer_amount("nailgun"), 30);
        assert_eq!(weapon_offer_amount("lightning"), 15);
        assert_eq!(weapon_offer_amount("shotgun"), 5);
        assert_eq!(health_model(true, false), "maps/b_bh10.bsp");
        assert_eq!(health_model(false, true), "maps/b_bh100.bsp");
    }

    #[test]
    fn logic() {
        assert_eq!(weapon_rank("lightning"), 0);
        assert_eq!(weapon_rank("axe"), 7);
        assert!(leave_rule(true, 0));
        assert!(leave_rule(false, 3));
        assert!(!leave_rule(false, 1));
        assert_eq!(weapon_take(true, true), "refused");
        assert_eq!(weapon_take(true, false), "leave");
        assert_eq!(weapon_take(false, false), "taken");
        assert!(auto_switch("always", true));
        assert!(auto_switch("new", false));
        assert!(!auto_switch("new", true));
        assert!(!auto_switch("never", false));
        assert!(should_select("always", 5, 1));
        assert!(should_select("better", 1, 5));
        assert!(!should_select("better", 5, 1));
        assert_eq!(powerup_respawn("invulnerability"), 300);
        assert_eq!(powerup_respawn("quad"), 60);
        assert_eq!(powerup_duration("quad", true), 5);
        assert_eq!(powerup_duration("suit", true), 30);
        assert!(armor_refused(100.0, 0.6, 150));
        assert!(!armor_refused(50.0, 0.6, 150));
        assert_eq!(backpack_velocity(0.5, 0.5), [0.0, 0.0, 300.0]);
        assert_eq!(MEGA_CAP, 250);
        assert_eq!(MEGA_CAP_MG3, 500);
        assert_eq!(RESPAWN_NEVER, -1);
        assert_eq!(PLACE_LIFT, 6.0);
    }
}
