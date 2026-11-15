// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 random-item substitution kernels. Pure core of
//! `src/content/q2/missionpacks/random-items.ts`: category tables and
//! rerelease-classic pick probabilities.

/// Classic weapon category (14 entries).
pub const CLASSIC_WEAPONS: [&str; 14] = [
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
];

/// Classic ammo category (9 entries).
pub const CLASSIC_AMMO: [&str; 9] = [
    "ammo_grenades",
    "ammo_shells",
    "ammo_bullets",
    "ammo_cells",
    "ammo_rockets",
    "ammo_slugs",
    "ammo_flechettes",
    "ammo_prox",
    "ammo_tesla",
];

/// Classic power category (13 entries).
pub const CLASSIC_POWER: [&str; 13] = [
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
];

/// Classic key category (11 entries).
pub const CLASSIC_KEYS: [&str; 11] = [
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
];

/// Rerelease weapon category (16 entries).
pub const RERELEASE_WEAPONS: [&str; 16] = [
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
];

/// Rerelease ammo category (12 entries).
pub const RERELEASE_AMMO: [&str; 12] = [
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
];

/// Rerelease power category (18 entries).
pub const RERELEASE_POWER: [&str; 18] = [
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
];

/// Rerelease key category (15 entries).
pub const RERELEASE_KEYS: [&str; 15] = [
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
];

/// Classic ceil pick: ceil(random * len) - 1.
pub fn classic_pick(random: f64, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let pick = (random * count as f64).ceil() as i64;
    let index = pick - 1;
    if index < 0 {
        None
    } else {
        Some(index as usize)
    }
}

/// Classic health substitution: 0.6/0.9/0.99 thresholds.
pub fn classic_health(random: f64) -> &'static str {
    if random < 0.6 {
        "item_health"
    } else if random < 0.9 {
        "item_health_large"
    } else if random < 0.99 {
        "item_adrenaline"
    } else {
        "item_health_mega"
    }
}

/// Classic armor substitution: 0.6/0.9 thresholds.
pub fn classic_armor(random: f64) -> &'static str {
    if random < 0.6 {
        "item_armor_jacket"
    } else if random < 0.9 {
        "item_armor_combat"
    } else {
        "item_armor_body"
    }
}

/// Rerelease health substitution: 0.6 threshold.
pub fn rerelease_health(random: f64) -> &'static str {
    if random < 0.6 {
        "item_health"
    } else {
        "item_health_large"
    }
}

/// Rerelease armor substitution: 0.4/0.6/0.8/0.9 thresholds.
pub fn rerelease_armor(random: f64) -> &'static str {
    if random < 0.4 {
        "item_armor_jacket"
    } else if random < 0.6 {
        "item_armor_combat"
    } else if random < 0.8 {
        "item_armor_body"
    } else if random < 0.9 {
        "item_power_screen"
    } else {
        "item_power_shield"
    }
}

/// Rerelease small health/armor shard 50/50.
pub fn rerelease_shard(random: f64) -> &'static str {
    if random < 0.5 {
        "item_health_small"
    } else {
        "item_armor_shard"
    }
}

#[cfg(test)]
mod q2_random_items_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(CLASSIC_WEAPONS.len(), 14);
        assert_eq!(CLASSIC_AMMO.len(), 9);
        assert_eq!(CLASSIC_POWER.len(), 13);
        assert_eq!(CLASSIC_KEYS.len(), 11);
        assert_eq!(RERELEASE_WEAPONS.len(), 16);
        assert_eq!(RERELEASE_AMMO.len(), 12);
        assert_eq!(RERELEASE_POWER.len(), 18);
        assert_eq!(RERELEASE_KEYS.len(), 15);
        assert_eq!(CLASSIC_WEAPONS[0], "weapon_blaster");
        assert_eq!(RERELEASE_WEAPONS[0], "weapon_chainfist");
        assert_eq!(RERELEASE_POWER[17], "item_health_mega");
    }

    #[test]
    fn picks() {
        assert_eq!(classic_pick(0.5, 14), Some(6));
        assert_eq!(classic_pick(0.0, 14), None);
        assert_eq!(classic_pick(1.0, 14), Some(13));
        assert_eq!(classic_pick(0.5, 0), None);
        assert_eq!(classic_health(0.5), "item_health");
        assert_eq!(classic_health(0.7), "item_health_large");
        assert_eq!(classic_health(0.95), "item_adrenaline");
        assert_eq!(classic_health(0.995), "item_health_mega");
        assert_eq!(classic_armor(0.5), "item_armor_jacket");
        assert_eq!(classic_armor(0.7), "item_armor_combat");
        assert_eq!(classic_armor(0.95), "item_armor_body");
        assert_eq!(rerelease_health(0.5), "item_health");
        assert_eq!(rerelease_health(0.7), "item_health_large");
        assert_eq!(rerelease_armor(0.3), "item_armor_jacket");
        assert_eq!(rerelease_armor(0.5), "item_armor_combat");
        assert_eq!(rerelease_armor(0.7), "item_armor_body");
        assert_eq!(rerelease_armor(0.85), "item_power_screen");
        assert_eq!(rerelease_armor(0.95), "item_power_shield");
        assert_eq!(rerelease_shard(0.3), "item_health_small");
        assert_eq!(rerelease_shard(0.7), "item_armor_shard");
    }
}
