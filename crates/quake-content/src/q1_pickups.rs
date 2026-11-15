// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 pickup rules. Port of the pure core of
//! `src/content/q1/foundation/pickups.ts` (items.qc).

/// Weapon rank order (lower is better).
pub const WEAPON_RANK: [&str; 8] = [
    "lightning",
    "rocketlauncher",
    "supernailgun",
    "grenadelauncher",
    "supershotgun",
    "nailgun",
    "shotgun",
    "axe",
];

/// Rank of a weapon (unknown sorts last).
pub fn weapon_rank(weapon: &str) -> usize {
    WEAPON_RANK
        .iter()
        .position(|&w| w == weapon)
        .unwrap_or(WEAPON_RANK.len())
}

/// Better-weapon switch gate for "better" selection mode.
pub fn better_weapon(candidate: &str, current: &str) -> bool {
    weapon_rank(candidate) < weapon_rank(current)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TakeOutcome {
    Refused,
    Taken,
    Leave,
}

/// Weapon take: leave+owned refuses; leave alone takes+leaves.
pub fn take_weapon(leave: bool, owned: bool, accepted: bool) -> TakeOutcome {
    if leave && owned {
        return TakeOutcome::Refused;
    }
    if !accepted {
        return TakeOutcome::Refused;
    }
    if leave {
        TakeOutcome::Leave
    } else {
        TakeOutcome::Taken
    }
}

/// Weapon leave rule: coop or deathmatch 2/3/5.
pub fn weapon_leave(coop: bool, deathmatch: i32) -> bool {
    coop || [2, 3, 5].contains(&deathmatch)
}

/// Health pickup message amount: big 15, mega 100, else 25.
pub fn health_message_amount(spawnflags: i32) -> i64 {
    if spawnflags & 1 != 0 {
        15
    } else if spawnflags & 2 != 0 {
        100
    } else {
        25
    }
}

/// Item name keys for pickup messages.
pub fn weapon_name_key(classname: &str) -> Option<&'static str> {
    Some(match classname {
        "weapon_supershotgun" => "$qc_double_shotgun",
        "weapon_nailgun" => "$qc_nailgun",
        "weapon_supernailgun" => "$qc_super_nailgun",
        "weapon_grenadelauncher" => "$qc_grenade_launcher",
        "weapon_rocketlauncher" => "$qc_rocket_launcher",
        "weapon_lightning" => "$qc_thunderbolt",
        _ => return None,
    })
}

/// Key message suffix by world type: key/rune/keycard.
pub fn key_message_key(color: &str, world_type: i64) -> String {
    let suffix = if world_type == 2 {
        "keycard"
    } else if world_type == 1 {
        "runekey"
    } else {
        "key"
    };
    format!("$qc_{}_{}", color, suffix)
}

/// Item place drop distance.
pub const PLACE_DROP: f64 = 256.0;
/// Item place height lift.
pub const PLACE_LIFT: f64 = 6.0;

#[cfg(test)]
mod pickup_tests {
    use super::*;

    #[test]
    fn rank_cases() {
        assert_eq!(weapon_rank("lightning"), 0);
        assert_eq!(weapon_rank("axe"), 7);
        assert_eq!(weapon_rank("nope"), 8);
        assert!(better_weapon("rocketlauncher", "shotgun"));
        assert!(!better_weapon("shotgun", "rocketlauncher"));
        assert!(!better_weapon("shotgun", "shotgun"));
    }

    #[test]
    fn take_cases() {
        assert_eq!(take_weapon(true, true, true), TakeOutcome::Refused);
        assert_eq!(take_weapon(true, false, true), TakeOutcome::Leave);
        assert_eq!(take_weapon(false, true, true), TakeOutcome::Taken);
        assert_eq!(take_weapon(false, true, false), TakeOutcome::Refused);
        assert!(weapon_leave(true, 0));
        assert!(weapon_leave(false, 2));
        assert!(weapon_leave(false, 5));
        assert!(!weapon_leave(false, 1));
        assert_eq!(health_message_amount(1), 15);
        assert_eq!(health_message_amount(2), 100);
        assert_eq!(health_message_amount(3), 15);
        assert_eq!(health_message_amount(0), 25);
        assert_eq!(weapon_name_key("weapon_nailgun"), Some("$qc_nailgun"));
        assert_eq!(weapon_name_key("weapon_axe"), None);
        assert_eq!(key_message_key("silver", 1), "$qc_silver_runekey");
        assert_eq!(key_message_key("gold", 2), "$qc_gold_keycard");
        assert_eq!(key_message_key("silver", 0), "$qc_silver_key");
    }
}
