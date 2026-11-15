// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 mission weapon cycles.
//! Port of the order/cycling tables in
//! `src/content/q1/missionpacks/selection.ts`: hipnotic and
//! rogue weapon orders with CTF-gated grapple skipping.

/// Hipnotic weapon order.
pub const HIPNOTIC_CYCLE: &[&str] = &[
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "hipnotic:proximity",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:mjolnir",
];

/// Rogue weapon order.
pub const ROGUE_CYCLE: &[&str] = &[
    "axe",
    "rogue:grapple",
    "shotgun",
    "supershotgun",
    "nailgun",
    "rogue:lava-nailgun",
    "supernailgun",
    "rogue:lava-supernailgun",
    "grenadelauncher",
    "rogue:multi-grenade",
    "rocketlauncher",
    "rogue:multi-rocket",
    "lightning",
    "rogue:plasma",
];

/// Ammo required to select a weapon.
pub fn count_required(weapon: &str) -> usize {
    if matches!(
        weapon,
        "supershotgun" | "supernailgun" | "rogue:lava-supernailgun"
    ) {
        2
    } else {
        1
    }
}

/// CTF admission: grapple needs deathmatch with teamplay >= 4.
pub fn grapple_allowed(deathmatch: i32, teamplay: i32) -> bool {
    deathmatch != 0 && teamplay >= 4
}

/// Hipnotic grenadelauncher fallback to proximity when the
/// launcher is not owned (`missionWeaponImpulse`).
pub fn hipnotic_fallback(selected: &str, owns_grenadelauncher: bool) -> &str {
    if selected == "grenadelauncher" && !owns_grenadelauncher {
        "hipnotic:proximity"
    } else {
        selected
    }
}

/// Hipnotic impulse mapping (`hipnoticSelected`).
pub fn hipnotic_selected(impulse: i32, current: &str, rerelease: bool) -> Option<&'static str> {
    match impulse {
        1 => Some("axe"),
        2 => Some("shotgun"),
        3 => Some("supershotgun"),
        4 => Some("nailgun"),
        5 => Some("supernailgun"),
        6 => Some(if current == "grenadelauncher" {
            "hipnotic:proximity"
        } else {
            "grenadelauncher"
        }),
        7 => Some("rocketlauncher"),
        8 => Some("lightning"),
        225 => Some("hipnotic:laser"),
        226 => Some("hipnotic:mjolnir"),
        227 => if rerelease { Some("hipnotic:proximity") } else { None },
        228 => if rerelease { Some("grenadelauncher") } else { None },
        _ => None,
    }
}

/// Rogue impulse mapping (`rogueSelected`); `ctf` is grapple
/// admission, `owns_powered`/`base_has_ammo` resolve the paired
/// base/powered weapons.
pub fn rogue_selected(
    impulse: i32,
    current: &str,
    ctf: bool,
    rerelease: bool,
    owns_powered: bool,
    base_has_ammo: bool,
) -> Option<&'static str> {
    match impulse {
        1 => Some(if ctf && current == "axe" {
            "rogue:grapple"
        } else {
            "axe"
        }),
        2 => Some("shotgun"),
        3 => Some("supershotgun"),
        4 => Some(rogue_paired("nailgun", "rogue:lava-nailgun", current, owns_powered, base_has_ammo)),
        5 => Some(rogue_paired("supernailgun", "rogue:lava-supernailgun", current, owns_powered, base_has_ammo)),
        6 => Some(rogue_paired("grenadelauncher", "rogue:multi-grenade", current, owns_powered, base_has_ammo)),
        7 => Some(rogue_paired("rocketlauncher", "rogue:multi-rocket", current, owns_powered, base_has_ammo)),
        8 => Some(rogue_paired("lightning", "rogue:plasma", current, owns_powered, base_has_ammo)),
        22 => if ctf { Some("rogue:grapple") } else { None },
        60 => Some("rogue:lava-nailgun"),
        61 => Some("rogue:lava-supernailgun"),
        62 => Some("rogue:multi-grenade"),
        63 => Some("rogue:multi-rocket"),
        64 => Some("rogue:plasma"),
        65 => if rerelease { Some("nailgun") } else { None },
        66 => if rerelease { Some("supernailgun") } else { None },
        67 => if rerelease { Some("grenadelauncher") } else { None },
        68 => if rerelease { Some("rocketlauncher") } else { None },
        _ => None,
    }
}

/// Paired base/powered weapon: powered wins when owned and either
/// currently selected or the base has no ammo.
fn rogue_paired(
    base: &'static str,
    powered: &'static str,
    current: &str,
    owns_powered: bool,
    base_has_ammo: bool,
) -> &'static str {
    if owns_powered && (current == base || !base_has_ammo) {
        powered
    } else {
        base
    }
}

/// Alias ammo item for rogue impulses 65-68 while holding a rogue
/// weapon other than the grapple.
pub fn rogue_alias_ammo(impulse: i32, current: &str) -> Option<&'static str> {
    if (65..=68).contains(&impulse) && current.starts_with("rogue:") && current != "rogue:grapple" {
        Some(if impulse <= 66 {
            "rogue:ammo/lava-nails"
        } else {
            "rogue:ammo/multi-rockets"
        })
    } else {
        None
    }
}

/// Cycle selection: advance (or retreat) to the next owned weapon
/// with enough ammo.
pub fn cycle_next(
    order: &[&str],
    current: &str,
    reverse: bool,
    owns: &impl Fn(&str) -> bool,
    has_ammo: &impl Fn(&str, usize) -> bool,
    allowed: &impl Fn(&str) -> bool,
) -> Option<String> {
    let index = order.iter().position(|weapon| *weapon == current)?;
    for step in 1..=order.len() {
        let offset = if reverse {
            order.len() * 2 + index - step
        } else {
            index + step
        };
        let Some(next) = order.get(offset % order.len()) else {
            continue;
        };
        if !allowed(next) {
            continue;
        }
        let mut required = count_required(next);
        if reverse && *next == "rogue:lava-nailgun" {
            required = 2;
        }
        if owns(next) && has_ammo(next, required) {
            return Some((*next).to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_cycles() {
        assert_eq!(HIPNOTIC_CYCLE.len(), 11);
        assert_eq!(ROGUE_CYCLE.len(), 14);
        assert_eq!(count_required("supershotgun"), 2);
        assert_eq!(count_required("axe"), 1);
        assert!(grapple_allowed(1, 4));
        assert!(!grapple_allowed(1, 3));
        let next = cycle_next(
            ROGUE_CYCLE,
            "axe",
            false,
            &|weapon| weapon == "shotgun",
            &|_, _| true,
            &|weapon| weapon != "rogue:grapple",
        );
        assert_eq!(next, Some("shotgun".to_string()));
        let next = cycle_next(
            ROGUE_CYCLE,
            "shotgun",
            true,
            &|weapon| weapon == "axe",
            &|_, _| true,
            &|weapon| weapon != "rogue:grapple",
        );
        assert_eq!(next, Some("axe".to_string()));
    }

    #[test]
    fn impulse_mapping() {
        assert_eq!(hipnotic_selected(6, "axe", false), Some("grenadelauncher"));
        assert_eq!(hipnotic_selected(6, "grenadelauncher", false), Some("hipnotic:proximity"));
        assert_eq!(hipnotic_selected(225, "axe", false), Some("hipnotic:laser"));
        assert_eq!(hipnotic_selected(226, "axe", false), Some("hipnotic:mjolnir"));
        assert_eq!(hipnotic_selected(227, "axe", true), Some("hipnotic:proximity"));
        assert_eq!(hipnotic_selected(227, "axe", false), None);
        assert_eq!(hipnotic_selected(228, "axe", true), Some("grenadelauncher"));
        assert_eq!(hipnotic_selected(99, "axe", true), None);
        assert_eq!(hipnotic_fallback("grenadelauncher", false), "hipnotic:proximity");
        assert_eq!(hipnotic_fallback("grenadelauncher", true), "grenadelauncher");
        assert_eq!(hipnotic_fallback("nailgun", false), "nailgun");
        assert_eq!(rogue_selected(1, "axe", true, false, false, true), Some("rogue:grapple"));
        assert_eq!(rogue_selected(1, "axe", false, false, false, true), Some("axe"));
        assert_eq!(rogue_selected(4, "nailgun", false, false, true, true), Some("rogue:lava-nailgun"));
        assert_eq!(rogue_selected(4, "shotgun", false, false, true, false), Some("rogue:lava-nailgun"));
        assert_eq!(rogue_selected(4, "shotgun", false, false, false, true), Some("nailgun"));
        assert_eq!(rogue_selected(22, "axe", false, false, false, true), None);
        assert_eq!(rogue_selected(22, "axe", true, false, false, true), Some("rogue:grapple"));
        assert_eq!(rogue_selected(61, "axe", false, false, false, true), Some("rogue:lava-supernailgun"));
        assert_eq!(rogue_selected(65, "axe", false, true, false, true), Some("nailgun"));
        assert_eq!(rogue_selected(65, "axe", false, false, false, true), None);
        assert_eq!(rogue_alias_ammo(65, "rogue:plasma"), Some("rogue:ammo/lava-nails"));
        assert_eq!(rogue_alias_ammo(67, "rogue:plasma"), Some("rogue:ammo/multi-rockets"));
        assert_eq!(rogue_alias_ammo(65, "rogue:grapple"), None);
        assert_eq!(rogue_alias_ammo(65, "nailgun"), None);
        assert_eq!(rogue_alias_ammo(64, "rogue:plasma"), None);
    }
}
