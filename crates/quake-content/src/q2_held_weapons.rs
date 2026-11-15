// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 held-weapon models. Pure core of
//! `src/content/q2/foundation/held-weapons.ts`.

/// Native held model names by item.
pub const NATIVE_MODELS: [(&str, &str); 20] = [
    ("q2:weapon_blaster", "w_blaster"),
    ("q2:weapon_shotgun", "w_shotgun"),
    ("q2:weapon_supershotgun", "w_sshotgun"),
    ("q2:weapon_machinegun", "w_machinegun"),
    ("q2:weapon_chaingun", "w_chaingun"),
    ("q2:ammo_grenades", "a_grenades"),
    ("q2:weapon_grenadelauncher", "w_glauncher"),
    ("q2:weapon_rocketlauncher", "w_rlauncher"),
    ("q2:weapon_hyperblaster", "w_hyperblaster"),
    ("q2:weapon_railgun", "w_railgun"),
    ("q2:weapon_bfg", "w_bfg"),
    ("q2:ammo_trap", "a_trap"),
    ("q2:weapon_boomer", "w_ripper"),
    ("q2:weapon_phalanx", "w_phalanx"),
    ("q2:ammo_tesla", "a_tesla"),
    ("q2:weapon_proxlauncher", "w_plauncher"),
    ("q2:weapon_chainfist", "w_chainfist"),
    ("q2:weapon_disintegrator", "w_disrupt"),
    ("q2:weapon_etf_rifle", "w_etfrifle"),
    ("q2:weapon_plasmabeam", "w_plasma"),
];
/// Grapple model path.
pub const GRAPPLE_VIEW_MODEL: &str = "models/weapons/grapple/tris.md2";
pub const GRAPPLE_MODEL: &str = "w_grapple";
pub const GRAPPLE_PATH: &str = "players/male/w_grapple.md2";
/// Fallback held weapon.
pub const HELD_FALLBACK: &str = "players/male/weapon.md2";
/// Reference frame.
pub const HELD_REFERENCE_FRAME: i32 = 0;

/// Male blaster grip: the shared stand01 player-space registration.
pub const MALE_BLASTER_GRIP: ([f64; 3], [[f64; 3]; 3]) = (
    [-2.5316378672917685, -9.27009121576945, 4.795252025127411],
    [
        [0.9701912999153137, -0.16778743267059326, -0.17486034333705902],
        [0.16538193821907043, 0.9858221411705017, -0.02834496460855007],
        [0.17713716626167297, -0.0014186727348715067, 0.9841850996017456],
    ],
);

/// Held weapon model resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeaponModel {
    pub path: String,
    pub fallback: &'static str,
    pub reference_frame: i32,
    pub grip: ([f64; 3], [[f64; 3]; 3]),
}

/// `q2HeldWeapon`: resolves the held model name for a view model or item.
/// Base, xatrix, and rogue definitions are represented here by the
/// caller-supplied table; the grapple view model falls back to `w_grapple`.
/// Port of held-weapons.ts:
///   weapon = item ? weapons.find(w => w.item === item)
///                 : weapons.find(w => w.viewModel === viewModel)
///   name = weapon ? nativeModels.get(weapon.item)
///                 : viewModel === grapple ? "w_grapple" : undefined
pub fn q2_held_weapon(
    view_model: &str,
    item: Option<&str>,
    weapons: &[(String, String)],
) -> Option<HeldWeaponModel> {
    let weapon_item: Option<&str> = match item {
        Some(item) => weapons.iter().find(|(it, _)| it == item).map(|(it, _)| it.as_str()),
        None => weapons
            .iter()
            .find(|(_, model)| model == view_model)
            .map(|(it, _)| it.as_str()),
    };
    let name = match weapon_item {
        Some(it) => native_model(it),
        None => grapple_model(view_model),
    }?;
    Some(HeldWeaponModel {
        path: held_path(name),
        fallback: HELD_FALLBACK,
        reference_frame: HELD_REFERENCE_FRAME,
        grip: MALE_BLASTER_GRIP,
    })
}

/// Held path for a model name.
pub fn held_path(model: &str) -> String {
    format!("players/male/{model}.md2")
}
/// Native model for an item.
pub fn native_model(item: &str) -> Option<&'static str> {
    NATIVE_MODELS
        .iter()
        .find(|entry| entry.0 == item)
        .map(|entry| entry.1)
}
/// Grapple model by view path.
pub fn grapple_model(view_model: &str) -> Option<&'static str> {
    if view_model == GRAPPLE_VIEW_MODEL {
        Some(GRAPPLE_MODEL)
    } else {
        None
    }
}

#[cfg(test)]
mod q2_held_tests {
    use super::*;

    #[test]
    fn native() {
        assert_eq!(NATIVE_MODELS.len(), 20);
        assert_eq!(native_model("q2:weapon_blaster"), Some("w_blaster"));
        assert_eq!(native_model("q2:weapon_plasmabeam"), Some("w_plasma"));
        assert_eq!(native_model("q2:weapon_railgun"), Some("w_railgun"));
        assert_eq!(native_model("missing"), None);
        assert_eq!(held_path("w_bfg"), "players/male/w_bfg.md2");
        assert_eq!(GRAPPLE_PATH, "players/male/w_grapple.md2");
        assert_eq!(HELD_REFERENCE_FRAME, 0);
        assert_eq!(HELD_FALLBACK, "players/male/weapon.md2");
    }

    #[test]
    fn grapple_and_items() {
        assert_eq!(grapple_model(GRAPPLE_VIEW_MODEL), Some("w_grapple"));
        assert_eq!(grapple_model("other"), None);
        let items: Vec<&str> = NATIVE_MODELS.iter().map(|entry| entry.0).collect();
        assert!(items.contains(&"q2:ammo_tesla"));
        assert!(items.contains(&"q2:ammo_trap"));
        assert!(items.contains(&"q2:weapon_disintegrator"));
    }
}

#[cfg(test)]
mod full_tests {
    use super::*;

    fn table() -> Vec<(String, String)> {
        vec![
            ("q2:weapon_blaster".to_string(), "models/weapons/blaster/tris.md2".to_string()),
            ("q2:weapon_bfg".to_string(), "models/weapons/bfg/tris.md2".to_string()),
        ]
    }

    #[test]
    fn resolves_by_item_and_view_model() {
        let weapons = table();
        let by_item = q2_held_weapon("anything", Some("q2:weapon_blaster"), &weapons).unwrap();
        assert_eq!(by_item.path, "players/male/w_blaster.md2");
        assert_eq!(by_item.fallback, HELD_FALLBACK);
        assert_eq!(by_item.reference_frame, 0);
        let by_view = q2_held_weapon("models/weapons/bfg/tris.md2", None, &weapons).unwrap();
        assert_eq!(by_view.path, "players/male/w_bfg.md2");
        assert!(q2_held_weapon("nope", Some("q2:weapon_missing"), &weapons).is_none());
        let grapple = q2_held_weapon(GRAPPLE_VIEW_MODEL, None, &weapons).unwrap();
        assert_eq!(grapple.path, GRAPPLE_PATH);
    }

    #[test]
    fn by_item_requires_table_membership() {
        // TS: by-item requires weapons.find(item); otherwise fallback is grapple only.
        let weapons = table();
        // native model exists but weapons table does not contain the item -> None (unless grapple)
        assert!(q2_held_weapon("something", Some("q2:weapon_railgun"), &weapons).is_none());
        // grapple view model wins when item not in table
        let g = q2_held_weapon(GRAPPLE_VIEW_MODEL, Some("q2:weapon_railgun"), &weapons).unwrap();
        assert_eq!(g.path, GRAPPLE_PATH);
        // item in table but missing native model -> None (no grapple fallback)
        let weapons2 = vec![("q2:weapon_missing".to_string(), "x".to_string())];
        assert!(q2_held_weapon("anything", Some("q2:weapon_missing"), &weapons2).is_none());
        // even with grapple viewModel, a found weapon with missing native does not fall back
        assert!(q2_held_weapon(GRAPPLE_VIEW_MODEL, Some("q2:weapon_missing"), &weapons2).is_none());
    }
}
