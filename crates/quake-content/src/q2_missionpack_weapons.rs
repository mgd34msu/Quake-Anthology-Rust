// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack weapon definitions. Generated from
//! `src/content/q2/missionpacks/weapons/definitions.ts` (Xatrix + Rogue
//! weapon frames); do not edit by hand.

/// One weapon definition's animation frames.
#[derive(Debug, PartialEq)]
pub struct WeaponFrames {
    pub name: &'static str,
    pub item: &'static str,
    pub classname: &'static str,
    pub ammo: Option<&'static str>,
    pub quantity: i32,
    pub warning: i32,
    pub view_model: &'static str,
    pub world_model: &'static str,
    pub player_model: i32,
    pub activate_last: i32,
    pub fire_last: i32,
    pub idle_last: i32,
    pub deactivate_last: i32,
    pub pauses: &'static [i32],
    pub fires: &'static [i32],
    pub repeating: bool,
    pub no_haste: bool,
}

/// Weapon definitions from `xatrixWeaponDefinitions` (3 weapons).
pub const XATRIX_WEAPONS: &[WeaponFrames] = &[
    WeaponFrames {
        name: "trap",
        item: "q2:ammo_trap",
        classname: "ammo_trap",
        ammo: Some("q2:ammo_trap"),
        quantity: 1,
        warning: 1,
        view_model: "models/weapons/v_trap/tris.md2",
        world_model: "models/weapons/g_trap/tris.md2",
        player_model: 0,
        activate_last: 0,
        fire_last: 15,
        idle_last: 48,
        deactivate_last: 48,
        pauses: &[29, 34, 39, 48],
        fires: &[12],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "ionripper",
        item: "q2:weapon_boomer",
        classname: "weapon_boomer",
        ammo: Some("q2:ammo_cells"),
        quantity: 2,
        warning: 10,
        view_model: "models/weapons/v_boomer/tris.md2",
        world_model: "models/weapons/g_boom/tris.md2",
        player_model: 13,
        activate_last: 4,
        fire_last: 6,
        idle_last: 36,
        deactivate_last: 39,
        pauses: &[36],
        fires: &[5],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "phalanx",
        item: "q2:weapon_phalanx",
        classname: "weapon_phalanx",
        ammo: Some("q2:ammo_magslug"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_shotx/tris.md2",
        world_model: "models/weapons/g_shotx/tris.md2",
        player_model: 12,
        activate_last: 5,
        fire_last: 20,
        idle_last: 58,
        deactivate_last: 63,
        pauses: &[29, 42, 55],
        fires: &[7, 8],
        repeating: false,
        no_haste: false,
    },
];

/// Weapon definitions from `rogueWeaponDefinitions` (6 weapons).
pub const ROGUE_WEAPONS: &[WeaponFrames] = &[
    WeaponFrames {
        name: "tesla",
        item: "q2:ammo_tesla",
        classname: "ammo_tesla",
        ammo: Some("q2:ammo_tesla"),
        quantity: 1,
        warning: 2,
        view_model: "models/weapons/v_tesla/tris.md2",
        world_model: "models/ammo/am_tesl/tris.md2",
        player_model: 0,
        activate_last: 0,
        fire_last: 8,
        idle_last: 32,
        deactivate_last: 32,
        pauses: &[21],
        fires: &[2],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "proxlauncher",
        item: "q2:weapon_proxlauncher",
        classname: "weapon_proxlauncher",
        ammo: Some("q2:ammo_prox"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_plaunch/tris.md2",
        world_model: "models/weapons/g_plaunch/tris.md2",
        player_model: 15,
        activate_last: 5,
        fire_last: 16,
        idle_last: 59,
        deactivate_last: 64,
        pauses: &[34, 51, 59],
        fires: &[6],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "chainfist",
        item: "q2:weapon_chainfist",
        classname: "weapon_chainfist",
        ammo: None,
        quantity: 0,
        warning: 0,
        view_model: "models/weapons/v_chainf/tris.md2",
        world_model: "models/weapons/g_chainf/tris.md2",
        player_model: 16,
        activate_last: 4,
        fire_last: 32,
        idle_last: 57,
        deactivate_last: 60,
        pauses: &[],
        fires: &[8, 9, 16, 17, 18, 30, 31],
        repeating: false,
        no_haste: true,
    },
    WeaponFrames {
        name: "disintegrator",
        item: "q2:weapon_disintegrator",
        classname: "weapon_disintegrator",
        ammo: Some("q2:ammo_disruptor"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_dist/tris.md2",
        world_model: "models/weapons/g_dist/tris.md2",
        player_model: 12,
        activate_last: 4,
        fire_last: 9,
        idle_last: 29,
        deactivate_last: 34,
        pauses: &[14, 19, 23],
        fires: &[5],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "etf_rifle",
        item: "q2:weapon_etf_rifle",
        classname: "weapon_etf_rifle",
        ammo: Some("q2:ammo_flechettes"),
        quantity: 1,
        warning: 30,
        view_model: "models/weapons/v_etf_rifle/tris.md2",
        world_model: "models/weapons/g_etf_rifle/tris.md2",
        player_model: 13,
        activate_last: 4,
        fire_last: 7,
        idle_last: 37,
        deactivate_last: 41,
        pauses: &[18, 28],
        fires: &[6, 7],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "heatbeam",
        item: "q2:weapon_plasmabeam",
        classname: "weapon_plasmabeam",
        ammo: Some("q2:ammo_cells"),
        quantity: 2,
        warning: 10,
        view_model: "models/weapons/v_beamer/tris.md2",
        world_model: "models/weapons/g_beamer/tris.md2",
        player_model: 14,
        activate_last: 8,
        fire_last: 12,
        idle_last: 39,
        deactivate_last: 44,
        pauses: &[35],
        fires: &[9, 10, 11, 12],
        repeating: false,
        no_haste: false,
    },
];

/// All missionpack weapon tables by variable name.
pub const MISSIONPACK_WEAPONS: &[(&str, &[WeaponFrames])] = &[
    ("xatrixWeaponDefinitions", XATRIX_WEAPONS),
    ("rogueWeaponDefinitions", ROGUE_WEAPONS),
];

/// Total missionpack weapons.
pub const MISSIONPACK_WEAPON_COUNT: usize = 9;

/// Looks up a weapon by table and name.
pub fn missionpack_weapon(table: &str, name: &str) -> Option<&'static WeaponFrames> {
    MISSIONPACK_WEAPONS
        .iter()
        .find(|(n, _)| *n == table)
        .and_then(|(_, weapons)| weapons.iter().find(|w| w.name == name))
}

#[cfg(test)]
mod weapon_def_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(MISSIONPACK_WEAPON_COUNT, 9);
        assert_eq!(MISSIONPACK_WEAPONS.len(), 2);
    }

    #[test]
    fn lookups() {
        let trap = missionpack_weapon("xatrixWeaponDefinitions", "trap").unwrap();
        assert_eq!(trap.quantity, 1);
        assert_eq!(trap.warning, 1);
        assert_eq!(trap.fire_last, 15);
        assert_eq!(trap.pauses, [29, 34, 39, 48]);
        assert_eq!(trap.fires, [12]);
        let ripper = missionpack_weapon("xatrixWeaponDefinitions", "ionripper").unwrap();
        assert_eq!(ripper.ammo, Some("q2:ammo_cells"));
        assert_eq!(ripper.quantity, 2);
        let fist = missionpack_weapon("rogueWeaponDefinitions", "chainfist").unwrap();
        assert_eq!(fist.ammo, None);
        assert_eq!(fist.quantity, 0);
        assert!(fist.no_haste);
        assert_eq!(fist.fires, [8, 9, 16, 17, 18, 30, 31]);
        assert!(missionpack_weapon("xatrixWeaponDefinitions", "chainfist").is_none());
        assert!(missionpack_weapon("nope", "trap").is_none());
    }
}
