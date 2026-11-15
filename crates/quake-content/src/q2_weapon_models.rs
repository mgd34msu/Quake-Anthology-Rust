// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon models. Pure core of
//! `src/content/q2/foundation/weapons/definitions.ts` (model rows).

/// Models: (name, viewModel, worldModel, playerModel).
pub const WEAPON_MODELS: [(&str, &str, &str, i32); 11] = [
    ("blaster", "models/weapons/v_blast/tris.md2", "", 1),
    (
        "shotgun",
        "models/weapons/v_shotg/tris.md2",
        "models/weapons/g_shotg/tris.md2",
        2,
    ),
    (
        "supershotgun",
        "models/weapons/v_shotg2/tris.md2",
        "models/weapons/g_shotg2/tris.md2",
        3,
    ),
    (
        "machinegun",
        "models/weapons/v_machn/tris.md2",
        "models/weapons/g_machn/tris.md2",
        4,
    ),
    (
        "chaingun",
        "models/weapons/v_chain/tris.md2",
        "models/weapons/g_chain/tris.md2",
        5,
    ),
    (
        "grenades",
        "models/weapons/v_handgr/tris.md2",
        "models/items/ammo/grenades/medium/tris.md2",
        6,
    ),
    (
        "grenadelauncher",
        "models/weapons/v_launch/tris.md2",
        "models/weapons/g_launch/tris.md2",
        7,
    ),
    (
        "rocketlauncher",
        "models/weapons/v_rocket/tris.md2",
        "models/weapons/g_rocket/tris.md2",
        8,
    ),
    (
        "hyperblaster",
        "models/weapons/v_hyperb/tris.md2",
        "models/weapons/g_hyperb/tris.md2",
        9,
    ),
    (
        "railgun",
        "models/weapons/v_rail/tris.md2",
        "models/weapons/g_rail/tris.md2",
        10,
    ),
    (
        "bfg",
        "models/weapons/v_bfg/tris.md2",
        "models/weapons/g_bfg/tris.md2",
        11,
    ),
];

/// Model row lookup.
pub fn weapon_model(name: &str) -> Option<(&'static str, &'static str, &str, i32)> {
    WEAPON_MODELS.iter().find(|entry| entry.0 == name).copied()
}
/// Player model number.
pub fn player_model(name: &str) -> Option<i32> {
    weapon_model(name).map(|entry| entry.3)
}

#[cfg(test)]
mod q2_weapon_models_tests {
    use super::*;

    #[test]
    fn models() {
        assert_eq!(WEAPON_MODELS.len(), 11);
        assert_eq!(
            weapon_model("bfg"),
            Some((
                "bfg",
                "models/weapons/v_bfg/tris.md2",
                "models/weapons/g_bfg/tris.md2",
                11
            ))
        );
        assert_eq!(
            weapon_model("blaster"),
            Some(("blaster", "models/weapons/v_blast/tris.md2", "", 1))
        );
        assert_eq!(weapon_model("nope"), None);
        assert_eq!(player_model("grenades"), Some(6));
        assert_eq!(player_model("nope"), None);
    }
}
