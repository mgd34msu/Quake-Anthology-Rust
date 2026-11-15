// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpacks shared kernels. Port of
//! `src/content/q2/missionpacks/damage.ts` and the parameter tables of
//! `random-items.ts` (Xatrix/Rogue weapons and items).

/// Missionpack damage means of death (game DLL ordinals).
pub fn missionpack_damage(name: &str) -> Option<i32> {
    Some(match name {
        "ripper" => 34,
        "phalanx" => 35,
        "brainTentacle" => 36,
        "blastoff" => 37,
        "gekk" => 38,
        "trap" => 39,
        "chainfist" => 40,
        "disintegrator" => 41,
        "flechette" => 42,
        "blaster2" => 43,
        "heatbeam" => 44,
        "tesla" => 45,
        "prox" => 46,
        "nuke" => 47,
        "vengeanceSphere" => 48,
        "hunterSphere" => 49,
        "defenderSphere" => 50,
        "tracker" => 51,
        "deathballCrush" => 52,
        "doppleExplode" => 53,
        "doppleVengeance" => 54,
        "doppleHunter" => 55,
        _ => return None,
    })
}

pub const FRIENDLY_FIRE: i32 = 0x8000000;
pub const CANONICAL_GRAPPLE: i32 = 56;
pub const CANONICAL_TELEFRAG: i32 = 57;
pub const CANONICAL_BLUE_BLASTER: i32 = 58;

/// Classic validity: base <= 33, xatrix <= 39, rogue 40..55, ctf == 34.
pub fn valid_classic(game: &str, id: i32) -> bool {
    id <= 33
        || (game == "xatrix" && id <= 39)
        || (game == "rogue" && (40..=55).contains(&id))
        || (game == "ctf" && id == 34)
}

/// Native classic cause -> canonical (or None).
pub fn canonical_from_native_classic(game: &str, value: i64) -> Option<i32> {
    if value < 0 || value > (FRIENDLY_FIRE as i64 + 55) {
        return None;
    }
    let friendly = (value as i32) & FRIENDLY_FIRE != 0;
    let id = (value as i32) & !FRIENDLY_FIRE;
    if !valid_classic(game, id) {
        return None;
    }
    let base = if game == "ctf" && id == 34 {
        CANONICAL_GRAPPLE
    } else {
        id
    };
    Some(base + if friendly { FRIENDLY_FIRE } else { 0 })
}

/// Native rerelease cause -> canonical.
pub fn canonical_from_native_rerelease(id: i32, friendly: bool) -> Option<i32> {
    if !(0..=58).contains(&id) {
        return None;
    }
    let canonical = if id < 22 {
        id
    } else if id == 22 {
        CANONICAL_TELEFRAG
    } else if id <= 56 {
        id - 1
    } else if id == 57 {
        CANONICAL_GRAPPLE
    } else {
        CANONICAL_BLUE_BLASTER
    };
    Some(canonical + if friendly { FRIENDLY_FIRE } else { 0 })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicProfile {
    pub game: &'static str,
}

/// Canonical -> native classic (or None).
pub fn native_from_canonical_classic(game: &str, canonical: i64) -> Option<i64> {
    if canonical < 0 || canonical > FRIENDLY_FIRE as i64 + 58 {
        return None;
    }
    let friendly = (canonical as i32) & FRIENDLY_FIRE != 0;
    let id = (canonical as i32) & !FRIENDLY_FIRE;
    let raw = if game == "ctf" && id == CANONICAL_GRAPPLE {
        34
    } else {
        id
    };
    if (game == "ctf" && id == 34) || !valid_classic(game, raw) {
        return None;
    }
    Some(raw as i64 + if friendly { FRIENDLY_FIRE as i64 } else { 0 })
}

/// Canonical -> native rerelease id.
pub fn native_from_canonical_rerelease(canonical: i64) -> Option<(i32, bool)> {
    if canonical < 0 || canonical > FRIENDLY_FIRE as i64 + 58 {
        return None;
    }
    let friendly = (canonical as i32) & FRIENDLY_FIRE != 0;
    let id = (canonical as i32) & !FRIENDLY_FIRE;
    if id > 58 {
        return None;
    }
    let raw = if id < 22 {
        id
    } else if id <= 55 {
        id + 1
    } else if id == CANONICAL_GRAPPLE {
        57
    } else if id == CANONICAL_TELEFRAG {
        22
    } else {
        58
    };
    Some((raw, friendly))
}

/// Random-item category tables (original itemlist order), classic.
pub const RANDOM_CLASSIC: [(&str, &[&str]); 4] = [
    (
        "weapon",
        &[
            "weapon_blaster",
            "weapon_shotgun",
            "weapon_supershotgun",
            "weapon_machinegun",
            "weapon_chaingun",
            "weapon_etf_rifle",
            "weapon_grenadelauncher",
            "weapon_proxlauncher",
            "weapon_rocketlauncher",
            "weapon_hyperblaster",
            "weapon_plasmabeam",
            "weapon_railgun",
            "weapon_bfg",
            "weapon_chainfist",
        ],
    ),
    (
        "ammo",
        &[
            "ammo_grenades",
            "ammo_shells",
            "ammo_bullets",
            "ammo_cells",
            "ammo_rockets",
            "ammo_slugs",
            "ammo_flechettes",
            "ammo_prox",
            "ammo_tesla",
        ],
    ),
    (
        "power",
        &[
            "ammo_nuke",
            "item_quad",
            "item_invulnerability",
            "item_silencer",
            "item_breather",
            "item_enviro",
            "item_ir_goggles",
            "item_double",
            "item_compass",
            "item_sphere_vengeance",
            "item_sphere_hunter",
            "item_sphere_defender",
            "item_doppleganger",
        ],
    ),
    (
        "key",
        &[
            "key_data_cd",
            "key_power_cube",
            "key_pyramid",
            "key_data_spinner",
            "key_pass",
            "key_blue_key",
            "key_red_key",
            "key_commander_head",
            "key_airstrike_target",
            "key_nuke_container",
            "key_nuke",
        ],
    ),
];

/// Random-item category tables, rerelease.
pub const RANDOM_RERELEASE: [(&str, &[&str]); 4] = [
    (
        "weapon",
        &[
            "weapon_chainfist",
            "weapon_shotgun",
            "weapon_supershotgun",
            "weapon_machinegun",
            "weapon_etf_rifle",
            "weapon_chaingun",
            "weapon_grenadelauncher",
            "weapon_proxlauncher",
            "weapon_rocketlauncher",
            "weapon_hyperblaster",
            "weapon_boomer",
            "weapon_plasmabeam",
            "weapon_railgun",
            "weapon_phalanx",
            "weapon_bfg",
            "weapon_disintegrator",
        ],
    ),
    (
        "ammo",
        &[
            "ammo_grenades",
            "ammo_trap",
            "ammo_tesla",
            "ammo_shells",
            "ammo_bullets",
            "ammo_cells",
            "ammo_rockets",
            "ammo_slugs",
            "ammo_magslug",
            "ammo_flechettes",
            "ammo_prox",
            "ammo_disruptor",
        ],
    ),
    (
        "power",
        &[
            "ammo_nuke",
            "item_quad",
            "item_quadfire",
            "item_invulnerability",
            "item_invisibility",
            "item_silencer",
            "item_breather",
            "item_enviro",
            "item_adrenaline",
            "item_bandolier",
            "item_pack",
            "item_ir_goggles",
            "item_double",
            "item_sphere_vengeance",
            "item_sphere_hunter",
            "item_sphere_defender",
            "item_doppleganger",
            "item_health_mega",
        ],
    ),
    (
        "key",
        &[
            "key_data_cd",
            "key_power_cube",
            "key_explosive_charges",
            "key_yellow_key",
            "key_power_core",
            "key_pyramid",
            "key_data_spinner",
            "key_pass",
            "key_blue_key",
            "key_red_key",
            "key_green_key",
            "key_commander_head",
            "key_airstrike_target",
            "key_nuke_container",
            "key_nuke",
        ],
    ),
];

/// Category of a classname in a table (weapon first), or None.
pub fn random_category(
    classname: &str,
    table: &[(&'static str, &'static [&'static str])],
) -> Option<&'static str> {
    for &(name, entries) in table {
        if entries.contains(&classname) {
            return Some(name);
        }
    }
    None
}

/// Classic random pick: ceil(r * len) - 1 (may be None for r == 0).
pub fn random_pick_classic(choices: &[&'static str], random: f64) -> Option<&'static str> {
    let pick = (random * choices.len() as f64).ceil() as i64;
    choices.get((pick - 1) as usize).copied()
}

/// Classic health substitution: <0.6 health, <0.9 large, <0.99 adrenaline, else mega.
pub fn classic_health_substitute(chance: f64) -> &'static str {
    if chance < 0.6 {
        "item_health"
    } else if chance < 0.9 {
        "item_health_large"
    } else if chance < 0.99 {
        "item_adrenaline"
    } else {
        "item_health_mega"
    }
}

/// Classic armor substitution: <0.6 jacket, <0.9 combat, else body.
pub fn classic_armor_substitute(chance: f64) -> &'static str {
    if chance < 0.6 {
        "item_armor_jacket"
    } else if chance < 0.9 {
        "item_armor_combat"
    } else {
        "item_armor_body"
    }
}

/// Sphere chase speed from distance: >500 -> 500, <20 -> distance per frame,
/// else distance.
pub fn sphere_chase_speed(distance: f64, frame_seconds: f64) -> f64 {
    if distance > 500.0 {
        500.0
    } else if distance < 20.0 {
        distance / frame_seconds
    } else {
        distance
    }
}

#[cfg(test)]
mod missionpack_tests {
    use super::*;

    #[test]
    fn damage_cases() {
        assert_eq!(missionpack_damage("ripper"), Some(34));
        assert_eq!(missionpack_damage("doppleHunter"), Some(55));
        assert_eq!(missionpack_damage("nope"), None);
        assert!(valid_classic("base", 33));
        assert!(valid_classic("xatrix", 39));
        assert!(valid_classic("rogue", 40));
        assert!(valid_classic("rogue", 55));
        assert!(valid_classic("ctf", 34));
        assert!(!valid_classic("base", 34));
        assert!(!valid_classic("rogue", 39));
    }

    #[test]
    fn native_cases() {
        assert_eq!(canonical_from_native_classic("base", 11), Some(11));
        assert_eq!(
            canonical_from_native_classic("ctf", 34),
            Some(CANONICAL_GRAPPLE)
        );
        assert_eq!(
            canonical_from_native_classic("base", 11 + FRIENDLY_FIRE as i64),
            Some(11 + FRIENDLY_FIRE)
        );
        assert_eq!(canonical_from_native_classic("base", 34), None);
        assert_eq!(canonical_from_native_classic("base", 99), None);
        assert_eq!(canonical_from_native_rerelease(11, false), Some(11));
        assert_eq!(
            canonical_from_native_rerelease(22, false),
            Some(CANONICAL_TELEFRAG)
        );
        assert_eq!(canonical_from_native_rerelease(56, false), Some(55));
        assert_eq!(
            canonical_from_native_rerelease(57, false),
            Some(CANONICAL_GRAPPLE)
        );
        assert_eq!(
            canonical_from_native_rerelease(58, true),
            Some(CANONICAL_BLUE_BLASTER + FRIENDLY_FIRE)
        );
        assert_eq!(canonical_from_native_rerelease(59, false), None);
        assert_eq!(
            native_from_canonical_classic("ctf", CANONICAL_GRAPPLE as i64),
            Some(34)
        );
        assert_eq!(native_from_canonical_classic("base", 34), None);
        assert_eq!(
            native_from_canonical_rerelease(CANONICAL_GRAPPLE as i64),
            Some((57, false))
        );
        assert_eq!(
            native_from_canonical_rerelease(CANONICAL_TELEFRAG as i64),
            Some((22, false))
        );
        assert_eq!(native_from_canonical_rerelease(55), Some((56, false)));
        // round-trip
        let c = canonical_from_native_rerelease(40, true).unwrap();
        let (raw, friendly) = native_from_canonical_rerelease(c as i64).unwrap();
        assert_eq!((raw, friendly), (40, true));
    }

    #[test]
    fn random_cases() {
        assert_eq!(
            random_category("weapon_blaster", &RANDOM_CLASSIC),
            Some("weapon")
        );
        assert_eq!(random_category("ammo_nuke", &RANDOM_CLASSIC), Some("power"));
        assert_eq!(random_category("key_nuke", &RANDOM_CLASSIC), Some("key"));
        assert_eq!(random_category("weapon_boomer", &RANDOM_CLASSIC), None);
        assert_eq!(
            random_category("weapon_boomer", &RANDOM_RERELEASE),
            Some("weapon")
        );
        assert_eq!(random_pick_classic(&["a", "b", "c"], 0.5), Some("b"));
        assert_eq!(random_pick_classic(&["a", "b", "c"], 0.99), Some("c"));
        assert_eq!(random_pick_classic(&["a", "b", "c"], 0.0), None);
        assert_eq!(classic_health_substitute(0.5), "item_health");
        assert_eq!(classic_health_substitute(0.7), "item_health_large");
        assert_eq!(classic_health_substitute(0.95), "item_adrenaline");
        assert_eq!(classic_health_substitute(0.995), "item_health_mega");
        assert_eq!(classic_armor_substitute(0.5), "item_armor_jacket");
        assert_eq!(classic_armor_substitute(0.95), "item_armor_body");
        assert!((sphere_chase_speed(600.0, 0.1) - 500.0).abs() < 1e-9);
        assert!((sphere_chase_speed(10.0, 0.1) - 100.0).abs() < 1e-9);
        assert!((sphere_chase_speed(100.0, 0.1) - 100.0).abs() < 1e-9);
    }
}
