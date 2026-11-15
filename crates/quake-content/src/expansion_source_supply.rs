// SPDX-License-Identifier: GPL-2.0-or-later
//! Expansion source supply extension.
//! Pure core of `src/content/composition/expansion-source-supply.ts`:
//! expansion pickups reuse the selected composition's explicit base
//! supply groups, retaining original quantities via alias rows.

/// Ammo aliases: (expansion source, base source).
pub const AMMO_ALIASES: &[(&str, &str)] = &[
    ("rogue:ammo/lava-nails", "q1:ammo/nails"),
    ("rogue:ammo/multi-rockets", "q1:ammo/rockets"),
    ("rogue:ammo/plasma", "q1:ammo/cells"),
    ("q2:ammo_magslug", "q2:ammo_slugs"),
    ("q2:ammo_flechettes", "q2:ammo_bullets"),
    ("q2:ammo_disruptor", "q2:ammo_cells"),
    ("q2:ammo_trap", "q2:ammo_grenades"),
    ("q2:ammo_tesla", "q2:ammo_grenades"),
    ("q2:ammo_prox", "q2:ammo_grenades"),
    ("q3:ammo/nailgun", "q3:ammo/machinegun"),
    ("q3:ammo/chaingun", "q3:ammo/machinegun"),
    ("q3:ammo/proxlauncher", "q3:ammo/grenadelauncher"),
];

/// Weapon aliases: (expansion source, base source).
pub const WEAPON_ALIASES: &[(&str, &str)] = &[
    ("q1:weapon/hipnotic:laser", "q1:weapon/lightning"),
    ("q1:weapon/hipnotic:mjolnir", "q1:weapon/axe"),
    ("q1:weapon/hipnotic:proximity", "q1:weapon/grenadelauncher"),
    ("q1:weapon/mg3:laser", "q1:weapon/lightning"),
    ("q1:weapon/mg3:mjolnir", "q1:weapon/axe"),
    ("q1:weapon/rogue:lava-nailgun", "q1:weapon/nailgun"),
    ("q1:weapon/rogue:lava-supernailgun", "q1:weapon/supernailgun"),
    ("q1:weapon/rogue:multi-grenade", "q1:weapon/grenadelauncher"),
    ("q1:weapon/rogue:multi-rocket", "q1:weapon/rocketlauncher"),
    ("q1:weapon/rogue:plasma", "q1:weapon/lightning"),
    ("q2:weapon_boomer", "q2:weapon_hyperblaster"),
    ("q2:weapon_phalanx", "q2:weapon_railgun"),
    ("q2:weapon_plasmabeam", "q2:weapon_hyperblaster"),
    ("q2:weapon_etf_rifle", "q2:weapon_machinegun"),
    ("q2:weapon_proxlauncher", "q2:weapon_grenadelauncher"),
    ("q2:weapon_disintegrator", "q2:weapon_bfg"),
    ("q2:weapon_chainfist", "q2:weapon_shotgun"),
    ("q2:ammo_trap", "q2:ammo_grenades"),
    ("q2:ammo_tesla", "q2:ammo_grenades"),
    ("q3:weapon/nailgun", "q3:weapon/machinegun"),
    ("q3:weapon/chaingun", "q3:weapon/machinegun"),
    ("q3:weapon/proxlauncher", "q3:weapon/grenadelauncher"),
];

/// Profile id with the expansion-sources suffix.
pub fn expansion_profile_id(profile_id: &str) -> String {
    format!("{profile_id}/expansion-sources")
}

/// Appends alias rows whose base row exists and whose source is not
/// already present. Returns the extended rows.
pub fn extend_rows<'a>(
    rows: &[(&'a str, Vec<&'a str>)],
    aliases: &[(&'a str, &'a str)],
) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut out = rows.to_vec();
    for (source, base) in aliases {
        if out.iter().any(|row| row.0 == *source) {
            continue;
        }
        if let Some(mapping) = rows.iter().find(|row| row.0 == *base) {
            out.push((*source, mapping.1.clone()));
        }
    }
    out
}

/// Derives ammo owners for destinations with exactly one source,
/// skipping destinations already owned.
pub fn derived_ammo_owners<'a>(
    destinations: &[&'a str],
    rows: &[(&'a str, Vec<&'a str>)],
    existing: &[(&'a str, &'a str)],
) -> Vec<(&'a str, &'a str)> {
    let mut owners = existing.to_vec();
    for item in destinations {
        if owners.iter().any(|owner| owner.0 == *item) {
            continue;
        }
        let mut sources = rows.iter().filter(|row| row.1.contains(item));
        let source = sources.next();
        let unique = source.is_some() && sources.next().is_none();
        if unique {
            owners.push((*item, source.unwrap().0));
        }
    }
    owners
}

#[cfg(test)]
mod expansion_source_supply_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(AMMO_ALIASES.len(), 12);
        assert_eq!(WEAPON_ALIASES.len(), 22);
        assert_eq!(AMMO_ALIASES[0], ("rogue:ammo/lava-nails", "q1:ammo/nails"));
        assert_eq!(WEAPON_ALIASES[10], ("q2:weapon_boomer", "q2:weapon_hyperblaster"));
    }

    #[test]
    fn extend_and_owners() {
        assert_eq!(expansion_profile_id("composition:q1-base-q3-supply"), "composition:q1-base-q3-supply/expansion-sources");
        let rows = vec![
            ("q1:ammo/shells", vec!["q3:ammo/shotgun"]),
            ("q1:ammo/cells", vec!["q3:ammo/lightning"]),
        ];
        let extended = extend_rows(&rows, &[("rogue:ammo/plasma", "q1:ammo/cells"), ("rogue:ammo/lava-nails", "q1:ammo/nails")]);
        assert_eq!(extended.len(), 3);
        assert_eq!(extended[2], ("rogue:ammo/plasma", vec!["q3:ammo/lightning"]));
        let owners = derived_ammo_owners(&["q3:ammo/shotgun", "q3:ammo/lightning", "q3:ammo/x"], &rows, &[]);
        assert_eq!(owners.len(), 2);
        assert!(owners.contains(&("q3:ammo/shotgun", "q1:ammo/shells")));
        assert!(owners.contains(&("q3:ammo/lightning", "q1:ammo/cells")));
    }
}
