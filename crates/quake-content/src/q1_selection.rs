// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 selection kernels. Pure core of
//! `src/content/q1/missionpacks/selection.ts`.

/// Hipnotic cycle.
pub const HIPNOTIC_CYCLE: [&str; 11] = [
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
/// Rogue cycle.
pub const ROGUE_CYCLE: [&str; 14] = [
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

/// Ammo required: supershotgun/supernailgun/lava-super 2 else 1.
pub fn ammo_required(weapon: &str) -> usize {
    if weapon == "supershotgun" || weapon == "supernailgun" || weapon == "rogue:lava-supernailgun" {
        2
    } else {
        1
    }
}
/// Ammo required in reverse cycle for lava-nailgun: 2.
pub fn cycle_ammo_required(weapon: &str, reverse: bool) -> usize {
    if reverse && weapon == "rogue:lava-nailgun" {
        2
    } else {
        ammo_required(weapon)
    }
}
/// Cycle next weapon.
pub fn cycle_next(current: usize, reverse: bool, len: usize) -> usize {
    if reverse {
        (current as i32 - 1).rem_euclid(len as i32) as usize
    } else {
        (current + 1) % len
    }
}
/// Rogue impulse weapon for 1-8: base or powered.
pub fn rogue_impulse(
    impulse: i32,
    powered_owned: bool,
    current_is_base: bool,
    base_has_ammo: bool,
) -> Option<&'static str> {
    let base = match impulse {
        1 => "axe",
        2 => "shotgun",
        3 => "supershotgun",
        4 => "nailgun",
        5 => "supernailgun",
        6 => "grenadelauncher",
        7 => "rocketlauncher",
        8 => "lightning",
        _ => return None,
    };
    if impulse == 1 {
        return Some(base);
    }
    let powered = match impulse {
        4 => "rogue:lava-nailgun",
        5 => "rogue:lava-supernailgun",
        6 => "rogue:multi-grenade",
        7 => "rogue:multi-rocket",
        8 => "rogue:plasma",
        _ => base,
    };
    Some(if powered_owned && (current_is_base || !base_has_ammo) {
        powered
    } else {
        base
    })
}
/// Rogue direct impulse 60-64.
pub fn rogue_direct_impulse(impulse: i32) -> Option<&'static str> {
    match impulse {
        60 => Some("rogue:lava-nailgun"),
        61 => Some("rogue:lava-supernailgun"),
        62 => Some("rogue:multi-grenade"),
        63 => Some("rogue:multi-rocket"),
        64 => Some("rogue:plasma"),
        _ => None,
    }
}
/// Rogue rerelease impulse 65-68.
pub fn rogue_rerelease_impulse(impulse: i32, rerelease: bool) -> Option<&'static str> {
    if !rerelease {
        return None;
    }
    match impulse {
        65 => Some("nailgun"),
        66 => Some("supernailgun"),
        67 => Some("grenadelauncher"),
        68 => Some("rocketlauncher"),
        _ => None,
    }
}

#[cfg(test)]
mod q1_selection_tests {
    use super::*;

    #[test]
    fn cycles() {
        assert_eq!(HIPNOTIC_CYCLE.len(), 11);
        assert_eq!(ROGUE_CYCLE.len(), 14);
        assert_eq!(ammo_required("supershotgun"), 2);
        assert_eq!(ammo_required("rogue:lava-supernailgun"), 2);
        assert_eq!(ammo_required("shotgun"), 1);
        assert_eq!(cycle_ammo_required("rogue:lava-nailgun", true), 2);
        assert_eq!(cycle_ammo_required("rogue:lava-nailgun", false), 1);
        assert_eq!(cycle_next(0, false, 11), 1);
        assert_eq!(cycle_next(10, false, 11), 0);
        assert_eq!(cycle_next(0, true, 14), 13);
    }

    #[test]
    fn impulses() {
        assert_eq!(rogue_impulse(2, true, false, true), Some("shotgun"));
        assert_eq!(
            rogue_impulse(4, true, true, true),
            Some("rogue:lava-nailgun")
        );
        assert_eq!(rogue_impulse(4, true, false, true), Some("nailgun"));
        assert_eq!(
            rogue_impulse(4, true, false, false),
            Some("rogue:lava-nailgun")
        );
        assert_eq!(rogue_impulse(4, false, true, true), Some("nailgun"));
        assert_eq!(rogue_impulse(1, false, false, true), Some("axe"));
        assert_eq!(rogue_impulse(22, true, true, true), None);
        assert_eq!(rogue_direct_impulse(60), Some("rogue:lava-nailgun"));
        assert_eq!(rogue_direct_impulse(64), Some("rogue:plasma"));
        assert_eq!(rogue_direct_impulse(65), None);
        assert_eq!(rogue_rerelease_impulse(65, true), Some("nailgun"));
        assert_eq!(rogue_rerelease_impulse(68, true), Some("rocketlauncher"));
        assert_eq!(rogue_rerelease_impulse(65, false), None);
    }
}
