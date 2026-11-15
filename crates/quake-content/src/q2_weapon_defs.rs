// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon definitions. Pure core of
//! `src/content/q2/foundation/weapons/definitions.ts` (ammo/quantity/warning/repeating rows).

/// Weapon defs: (name, ammo, quantity, warning, repeating).
pub const WEAPON_DEFS: [(&str, Option<&str>, usize, usize, bool); 11] = [
    ("blaster", None, 0, 0, false),
    ("shotgun", Some("q2:ammo_shells"), 1, 5, false),
    ("supershotgun", Some("q2:ammo_shells"), 2, 10, false),
    ("machinegun", Some("q2:ammo_bullets"), 1, 30, true),
    ("chaingun", Some("q2:ammo_bullets"), 1, 60, true),
    ("grenades", Some("q2:ammo_grenades"), 1, 2, false),
    ("grenadelauncher", Some("q2:ammo_grenades"), 1, 5, false),
    ("rocketlauncher", Some("q2:ammo_rockets"), 1, 5, false),
    ("hyperblaster", Some("q2:ammo_cells"), 1, 30, true),
    ("railgun", Some("q2:ammo_slugs"), 1, 5, false),
    ("bfg", Some("q2:ammo_cells"), 50, 50, false),
];

/// Weapon def lookup.
pub fn weapon_def(name: &str) -> Option<(&'static str, Option<&'static str>, usize, usize, bool)> {
    WEAPON_DEFS.iter().find(|entry| entry.0 == name).copied()
}
/// Repeating weapons count.
pub fn repeating_count() -> usize {
    WEAPON_DEFS.iter().filter(|entry| entry.4).count()
}

#[cfg(test)]
mod q2_weapon_defs_tests {
    use super::*;

    #[test]
    fn defs() {
        assert_eq!(WEAPON_DEFS.len(), 11);
        assert_eq!(
            weapon_def("bfg"),
            Some(("bfg", Some("q2:ammo_cells"), 50, 50, false))
        );
        assert_eq!(
            weapon_def("chaingun"),
            Some(("chaingun", Some("q2:ammo_bullets"), 1, 60, true))
        );
        assert_eq!(weapon_def("blaster"), Some(("blaster", None, 0, 0, false)));
        assert_eq!(weapon_def("nope"), None);
        assert_eq!(repeating_count(), 3);
        assert_eq!(weapon_def("grenades").map(|entry| entry.2), Some(1));
    }
}
