// SPDX-License-Identifier: GPL-2.0-or-later
//! Hipnotic supply variants.
//! Pure tables from `src/content/composition/q1-hipnotic-supply.ts`,
//! `q3-q1-supply.ts` (Hipnotic weapons), and `q2-q1-supply.ts`
//! (Hipnotic weapons): the Hipnotic profile keeps the foreign
//! ownership and stacks its overlay weapons on the base table.

/// Q1-Hipnotic: lightning grants both laser and mjolnir.
pub const Q1_HIPNOTIC_LIGHTNING: &[&str] = &["q1:weapon/hipnotic:laser", "q1:weapon/hipnotic:mjolnir"];
/// Q1-Hipnotic: grenadelauncher also grants proximity.
pub const Q1_HIPNOTIC_PROXIMITY: &[&str] = &["q1:weapon/hipnotic:proximity"];
/// Q1-Hipnotic overlay: (source, extra items).
pub const Q1_HIPNOTIC_OVERLAY: &[(&str, &[&str])] = &[("q1:weapon/lightning", Q1_HIPNOTIC_LIGHTNING), ("q1:weapon/grenadelauncher", Q1_HIPNOTIC_PROXIMITY)];

/// Q3-Hipnotic: plasmagun grants the laser.
pub const Q3_HIPNOTIC_LASER: &[&str] = &["q1:weapon/hipnotic:laser"];
/// Q3-Hipnotic: grenadelauncher grants proximity.
pub const Q3_HIPNOTIC_PROXIMITY: &[&str] = &["q1:weapon/hipnotic:proximity"];
/// Q3-Hipnotic: BFG grants mjolnir.
pub const Q3_HIPNOTIC_MJOLNIR: &[&str] = &["q1:weapon/hipnotic:mjolnir"];
/// Q3-Hipnotic overlay.
pub const Q3_HIPNOTIC_OVERLAY: &[(&str, &[&str])] = &[
    ("q3:weapon/plasmagun", Q3_HIPNOTIC_LASER),
    ("q3:weapon/grenadelauncher", Q3_HIPNOTIC_PROXIMITY),
    ("q3:weapon/bfg", Q3_HIPNOTIC_MJOLNIR),
];

/// Q2-Hipnotic: hyperblaster grants the laser.
pub const Q2_HIPNOTIC_LASER: &[&str] = &["q1:weapon/hipnotic:laser"];
/// Q2-Hipnotic: grenadelauncher grants proximity.
pub const Q2_HIPNOTIC_PROXIMITY: &[&str] = &["q1:weapon/hipnotic:proximity"];
/// Q2-Hipnotic: BFG grants mjolnir.
pub const Q2_HIPNOTIC_MJOLNIR: &[&str] = &["q1:weapon/hipnotic:mjolnir"];
/// Q2-Hipnotic overlay.
pub const Q2_HIPNOTIC_OVERLAY: &[(&str, &[&str])] = &[
    ("q2:weapon_hyperblaster", Q2_HIPNOTIC_LASER),
    ("q2:weapon_grenadelauncher", Q2_HIPNOTIC_PROXIMITY),
    ("q2:weapon_bfg", Q2_HIPNOTIC_MJOLNIR),
];

/// Identity destination for a Q1 ammo source.
pub fn identity_destination(source: &str) -> Vec<&str> {
    vec![source]
}

/// Weapon stack for a source with overlay extras appended.
pub fn stacked_weapon<'a>(source: &str, base: &[&'a str], overlay: &[(&'a str, &[&'a str])]) -> Vec<&'a str> {
    let mut out = base.to_vec();
    for (overlay_source, extras) in overlay {
        if *overlay_source == source {
            out.extend(extras.iter().copied());
        }
    }
    out
}

#[cfg(test)]
mod hipnotic_supply_tests {
    use super::*;

    #[test]
    fn overlays() {
        assert_eq!(Q1_HIPNOTIC_OVERLAY.len(), 2);
        assert_eq!(Q3_HIPNOTIC_OVERLAY.len(), 3);
        assert_eq!(Q2_HIPNOTIC_OVERLAY.len(), 3);
        assert_eq!(Q1_HIPNOTIC_LIGHTNING.len(), 2);
        assert_eq!(identity_destination("q1:ammo/cells"), ["q1:ammo/cells"]);
    }

    #[test]
    fn stacking() {
        let base = ["q1:weapon/lightning"];
        assert_eq!(
            stacked_weapon("q1:weapon/lightning", &base, Q1_HIPNOTIC_OVERLAY),
            ["q1:weapon/lightning", "q1:weapon/hipnotic:laser", "q1:weapon/hipnotic:mjolnir"]
        );
        assert_eq!(stacked_weapon("q1:weapon/axe", &["q1:weapon/axe"], Q1_HIPNOTIC_OVERLAY), ["q1:weapon/axe"]);
    }
}
