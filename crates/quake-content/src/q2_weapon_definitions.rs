// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base weapon definitions.
//! Port of `src/content/q2/foundation/weapons/definitions.ts`
//! (`q2WeaponDefinition`, `q2WeaponFromClassname`, `Q2_BASE_WEAPONS`):
//! models, animation frame ranges, pause/fire frames, and ammo.

/// One Q2 base weapon definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2WeaponDefinition {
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
}

/// `Q2_BASE_WEAPONS`: all base definitions in source order.
pub const Q2_BASE_WEAPONS: &[Q2WeaponDefinition] = &[
    Q2WeaponDefinition {
        name: "blaster",
        item: "q2:weapon_blaster",
        classname: "weapon_blaster",
        ammo: None,
        quantity: 0,
        warning: 0,
        view_model: "models/weapons/v_blast/tris.md2",
        world_model: "",
        player_model: 1,
        activate_last: 4,
        fire_last: 8,
        idle_last: 52,
        deactivate_last: 55,
        pauses: &[19, 32],
        fires: &[5],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "shotgun",
        item: "q2:weapon_shotgun",
        classname: "weapon_shotgun",
        ammo: Some("q2:ammo_shells"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_shotg/tris.md2",
        world_model: "models/weapons/g_shotg/tris.md2",
        player_model: 2,
        activate_last: 7,
        fire_last: 18,
        idle_last: 36,
        deactivate_last: 39,
        pauses: &[22, 28, 34],
        fires: &[8, 9],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "supershotgun",
        item: "q2:weapon_supershotgun",
        classname: "weapon_supershotgun",
        ammo: Some("q2:ammo_shells"),
        quantity: 2,
        warning: 10,
        view_model: "models/weapons/v_shotg2/tris.md2",
        world_model: "models/weapons/g_shotg2/tris.md2",
        player_model: 3,
        activate_last: 6,
        fire_last: 17,
        idle_last: 57,
        deactivate_last: 61,
        pauses: &[29, 42, 57],
        fires: &[7],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "machinegun",
        item: "q2:weapon_machinegun",
        classname: "weapon_machinegun",
        ammo: Some("q2:ammo_bullets"),
        quantity: 1,
        warning: 30,
        view_model: "models/weapons/v_machn/tris.md2",
        world_model: "models/weapons/g_machn/tris.md2",
        player_model: 4,
        activate_last: 3,
        fire_last: 5,
        idle_last: 45,
        deactivate_last: 49,
        pauses: &[23, 45],
        fires: &[4, 5],
        repeating: true,
    },
    Q2WeaponDefinition {
        name: "chaingun",
        item: "q2:weapon_chaingun",
        classname: "weapon_chaingun",
        ammo: Some("q2:ammo_bullets"),
        quantity: 1,
        warning: 60,
        view_model: "models/weapons/v_chain/tris.md2",
        world_model: "models/weapons/g_chain/tris.md2",
        player_model: 5,
        activate_last: 4,
        fire_last: 31,
        idle_last: 61,
        deactivate_last: 64,
        pauses: &[38, 43, 51, 61],
        fires: &[5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21],
        repeating: true,
    },
    Q2WeaponDefinition {
        name: "grenades",
        item: "q2:ammo_grenades",
        classname: "ammo_grenades",
        ammo: Some("q2:ammo_grenades"),
        quantity: 1,
        warning: 2,
        view_model: "models/weapons/v_handgr/tris.md2",
        world_model: "models/items/ammo/grenades/medium/tris.md2",
        player_model: 6,
        activate_last: 0,
        fire_last: 15,
        idle_last: 48,
        deactivate_last: 48,
        pauses: &[29, 34, 39, 48],
        fires: &[12],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "grenadelauncher",
        item: "q2:weapon_grenadelauncher",
        classname: "weapon_grenadelauncher",
        ammo: Some("q2:ammo_grenades"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_launch/tris.md2",
        world_model: "models/weapons/g_launch/tris.md2",
        player_model: 7,
        activate_last: 5,
        fire_last: 16,
        idle_last: 59,
        deactivate_last: 64,
        pauses: &[34, 51, 59],
        fires: &[6],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "rocketlauncher",
        item: "q2:weapon_rocketlauncher",
        classname: "weapon_rocketlauncher",
        ammo: Some("q2:ammo_rockets"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_rocket/tris.md2",
        world_model: "models/weapons/g_rocket/tris.md2",
        player_model: 8,
        activate_last: 4,
        fire_last: 12,
        idle_last: 50,
        deactivate_last: 54,
        pauses: &[25, 33, 42, 50],
        fires: &[5],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "hyperblaster",
        item: "q2:weapon_hyperblaster",
        classname: "weapon_hyperblaster",
        ammo: Some("q2:ammo_cells"),
        quantity: 1,
        warning: 30,
        view_model: "models/weapons/v_hyperb/tris.md2",
        world_model: "models/weapons/g_hyperb/tris.md2",
        player_model: 9,
        activate_last: 5,
        fire_last: 20,
        idle_last: 49,
        deactivate_last: 53,
        pauses: &[],
        fires: &[6, 7, 8, 9, 10, 11],
        repeating: true,
    },
    Q2WeaponDefinition {
        name: "railgun",
        item: "q2:weapon_railgun",
        classname: "weapon_railgun",
        ammo: Some("q2:ammo_slugs"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_rail/tris.md2",
        world_model: "models/weapons/g_rail/tris.md2",
        player_model: 10,
        activate_last: 3,
        fire_last: 18,
        idle_last: 56,
        deactivate_last: 61,
        pauses: &[56],
        fires: &[4],
        repeating: false,
    },
    Q2WeaponDefinition {
        name: "bfg",
        item: "q2:weapon_bfg",
        classname: "weapon_bfg",
        ammo: Some("q2:ammo_cells"),
        quantity: 50,
        warning: 50,
        view_model: "models/weapons/v_bfg/tris.md2",
        world_model: "models/weapons/g_bfg/tris.md2",
        player_model: 11,
        activate_last: 8,
        fire_last: 32,
        idle_last: 55,
        deactivate_last: 58,
        pauses: &[39, 45, 50, 55],
        fires: &[9, 17],
        repeating: false,
    },
];

/// `q2WeaponDefinition`.
pub fn q2_weapon_definition(name: &str) -> Option<&'static Q2WeaponDefinition> {
    Q2_BASE_WEAPONS.iter().find(|definition| definition.name == name)
}

/// `q2WeaponFromClassname`.
pub fn q2_weapon_from_classname(classname: &str) -> Option<&'static Q2WeaponDefinition> {
    Q2_BASE_WEAPONS.iter().find(|definition| definition.classname == classname)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_twelve_weapons() {
        assert_eq!(Q2_BASE_WEAPONS.len(), 11);
        assert_eq!(Q2_BASE_WEAPONS[0].name, "blaster");
        assert_eq!(Q2_BASE_WEAPONS[10].name, "bfg");
        let blaster = q2_weapon_definition("blaster").unwrap();
        assert_eq!(blaster.player_model, 1);
        assert_eq!(blaster.ammo, None);
        let bfg = q2_weapon_definition("bfg").unwrap();
        assert_eq!(bfg.quantity, 50);
        assert_eq!(bfg.fires, &[9, 17]);
        let hyper = q2_weapon_definition("hyperblaster").unwrap();
        assert!(hyper.pauses.is_empty());
        assert!(hyper.repeating);
    }

    #[test]
    fn classname_roundtrip() {
        for definition in Q2_BASE_WEAPONS {
            assert_eq!(
                q2_weapon_from_classname(definition.classname).unwrap().name,
                definition.name
            );
        }
        assert_eq!(q2_weapon_from_classname("ammo_grenades").unwrap().name, "grenades");
        assert!(q2_weapon_from_classname("weapon_bfgx").is_none());
        assert!(q2_weapon_definition("nailgun").is_none());
    }
}
