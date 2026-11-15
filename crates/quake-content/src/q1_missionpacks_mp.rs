// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack kernels. Pure core of
//! `src/content/q1/missionpacks/types.ts`.

/// Mission weapons: (id, model, pickup, world model, ammo, pickup ammo, rank).
pub const MISSION_WEAPONS: [MissionWeapon; 8] = [
    (
        "hipnotic:laser",
        "progs/v_laserg.mdl",
        Some("weapon_laser_gun"),
        "progs/g_laserg.mdl",
        Some("q1:ammo/cells"),
        30,
        3,
    ),
    (
        "hipnotic:mjolnir",
        "progs/v_hammer.mdl",
        Some("weapon_mjolnir"),
        "progs/g_hammer.mdl",
        None,
        30,
        9,
    ),
    (
        "hipnotic:proximity",
        "progs/v_prox.mdl",
        Some("weapon_proximity_gun"),
        "progs/g_prox.mdl",
        Some("q1:ammo/rockets"),
        6,
        5,
    ),
    (
        "rogue:lava-nailgun",
        "progs/v_lava.mdl",
        None,
        "progs/g_nail.mdl",
        Some("rogue:ammo/lava-nails"),
        0,
        4,
    ),
    (
        "rogue:lava-supernailgun",
        "progs/v_lava2.mdl",
        None,
        "progs/g_nail2.mdl",
        Some("rogue:ammo/lava-nails"),
        0,
        2,
    ),
    (
        "rogue:multi-grenade",
        "progs/v_multi.mdl",
        None,
        "progs/g_rock.mdl",
        Some("rogue:ammo/multi-rockets"),
        0,
        6,
    ),
    (
        "rogue:multi-rocket",
        "progs/v_multi2.mdl",
        None,
        "progs/g_rock2.mdl",
        Some("rogue:ammo/multi-rockets"),
        0,
        1,
    ),
    (
        "rogue:plasma",
        "progs/v_plasma.mdl",
        None,
        "progs/g_light.mdl",
        Some("rogue:ammo/plasma"),
        0,
        0,
    ),
];
/// Mission powers: (pack, name).
pub const MISSION_POWERS: [(&str, &str); 4] = [
    ("hipnotic", "hipnotic:wetsuit"),
    ("hipnotic", "hipnotic:empathy"),
    ("rogue", "rogue:shield"),
    ("rogue", "rogue:antigrav"),
];

/// Weapon entry by id.
pub type MissionWeapon = (
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    Option<&'static str>,
    usize,
    usize,
);
pub fn mission_weapon(id: &str) -> Option<MissionWeapon> {
    MISSION_WEAPONS.iter().find(|entry| entry.0 == id).copied()
}
/// Weapon rank.
pub fn mission_rank(id: &str) -> Option<usize> {
    mission_weapon(id).map(|entry| entry.6)
}
/// Power valid.
pub fn power_valid(pack: &str, name: &str) -> bool {
    MISSION_POWERS.contains(&(pack, name))
}
/// Grenade flat velocity: 600 * aimed + z 200.
pub const GRENADE_SPEED: f64 = 600.0;
pub const GRENADE_Z: f64 = 200.0;

#[cfg(test)]
mod q1_missionpacks_tests {
    use super::*;

    #[test]
    fn weapons() {
        assert_eq!(MISSION_WEAPONS.len(), 8);
        assert_eq!(
            mission_weapon("hipnotic:laser"),
            Some((
                "hipnotic:laser",
                "progs/v_laserg.mdl",
                Some("weapon_laser_gun"),
                "progs/g_laserg.mdl",
                Some("q1:ammo/cells"),
                30,
                3
            ))
        );
        assert_eq!(mission_weapon("rogue:plasma").map(|entry| entry.6), Some(0));
        assert_eq!(mission_weapon("nope"), None);
        assert_eq!(mission_rank("rogue:multi-rocket"), Some(1));
        assert_eq!(mission_rank("hipnotic:mjolnir"), Some(9));
    }

    #[test]
    fn powers() {
        assert_eq!(MISSION_POWERS.len(), 4);
        assert!(power_valid("rogue", "rogue:antigrav"));
        assert!(power_valid("hipnotic", "hipnotic:wetsuit"));
        assert!(!power_valid("hipnotic", "rogue:antigrav"));
        assert_eq!(GRENADE_SPEED, 600.0);
        assert_eq!(GRENADE_Z, 200.0);
    }
}
