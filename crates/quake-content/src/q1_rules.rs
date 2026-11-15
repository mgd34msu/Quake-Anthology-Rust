// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 rules kernels. Pure core of
//! `src/content/q1/base/rules.ts`: client notices, obituary message
//! keys, friendly-fire rolls, and gib thresholds.

/// Suicide score delta.
pub const SUICIDE_SCORE: i32 = -2;
/// Gib health threshold (grenade/rocket).
pub const GIB_THRESHOLD: i32 = -40;
/// Lava gib threshold.
pub const LAVA_GIB_THRESHOLD: i32 = -15;
/// Friendly-fire message roll splits.
pub const FF_QUARTERS: [f64; 4] = [0.25, 0.5, 0.75, 1.0];
/// MG monster obituary keys by classname.
pub const MG_MONSTER_KEYS: [(&str, &str); 16] = [
    ("monster_army", "$qc_ks_grunt"),
    ("monster_demon1", "$qc_ks_fiend"),
    ("monster_dog", "$qc_ks_rottweiler"),
    ("monster_enforcer", "$qc_ks_enforcer"),
    ("monster_fish", "$qc_ks_rotfish"),
    ("monster_hell_knight", "$qc_ks_deathknight"),
    ("monster_ranged_knight", "$qc_ks_deathknight"),
    ("monster_knight", "$qc_ks_knight"),
    ("monster_ogre", "$qc_ks_ogre"),
    ("monster_shalrath", "$qc_ks_vore"),
    ("monster_shambler", "$qc_ks_shambler"),
    ("monster_tarbaby", "$qc_ks_spawn"),
    ("monster_wizard", "$qc_ks_scrag"),
    ("monster_zombie", "$qc_ks_zombie"),
    ("monster_super_shambler", "$mg3_qc_obit_supershambler"),
    ("monster_lava_man", "$mg3_qc_obit_lavaman"),
];

/// MG variant keys.
pub const MG_VARIANT_KEYS: [(&str, &str); 3] = [
    ("monster_dog", "$mg3_qc_obit_demodog"),
    ("monster_ogre", "$mg3_qc_obit_rocketogre"),
    ("monster_tarbaby", "$mg3_qc_obit_slime"),
];

/// MG hazard keys.
pub const MG_HAZARD_KEYS: [(&str, &str); 5] = [
    ("explo_box", "$qc_ks_blew_up"),
    ("trap_shooter", "$qc_ks_spiked"),
    ("trap_spikeshooter", "$qc_ks_spiked"),
    ("fireball", "$qc_ks_lavaball"),
    ("trigger_changelevel", "$qc_ks_tried_leave"),
];

/// Client notice text by edition/event.
pub fn client_notice(classic: bool, event: &str, name: &str, frags: i32) -> String {
    if classic {
        match event {
            "connect" => format!("{name} entered the game\n"),
            "disconnect" => format!("{name} left the game with {frags} frags\n"),
            "suicide" => format!("{name} suicides\n"),
            _ => format!("{name} exited the level\n"),
        }
    } else {
        match event {
            "connect" => "$qc_entered".to_string(),
            "disconnect" => "$qc_left_game".to_string(),
            "suicide" => "$qc_suicides".to_string(),
            _ => "$qc_exited".to_string(),
        }
    }
}

/// Client notice score delta.
pub fn notice_score(event: &str) -> i32 {
    if event == "suicide" {
        SUICIDE_SCORE
    } else {
        0
    }
}

/// Weapon obituary key.
pub fn weapon_obituary(weapon: &str, gib: bool) -> Option<&'static str> {
    match weapon {
        "axe" => Some("$qc_death_ax"),
        "shotgun" => Some("$qc_death_sg"),
        "supershotgun" => Some("$qc_death_dbl"),
        "nailgun" => Some("$qc_death_nail"),
        "supernailgun" => Some("$qc_death_sng"),
        "grenadelauncher" => Some(if gib {
            "$qc_death_gl1"
        } else {
            "$qc_death_gl2"
        }),
        "rocketlauncher" => Some(if gib {
            "$qc_death_rl2"
        } else {
            "$qc_death_rl3"
        }),
        "lightning" => Some("$qc_death_lg2"),
        "ctf:grapple" => Some("$qc_death_hook1"),
        _ => None,
    }
}

/// Gib-gated weapon key.
pub fn gibbed(health: i32) -> bool {
    health < GIB_THRESHOLD
}

/// Friendly-fire message by roll.
pub fn ff_message(roll: f64) -> &'static str {
    if roll < 0.25 {
        "$qc_ff_teammate"
    } else if roll < 0.5 {
        "$qc_ff_glasses"
    } else if roll < 0.75 {
        "$qc_ff_otherteam"
    } else {
        "$qc_ff_friend"
    }
}

/// Suicide message by weapon/roll.
pub fn suicide_message(grenade: bool, roll: f64) -> &'static str {
    if grenade {
        "$qc_suicide_pin"
    } else if roll != 0.0 {
        "$qc_suicide_bored"
    } else {
        "$qc_suicide_loaded"
    }
}

/// Suicide log token.
pub fn suicide_log(grenade: bool) -> &'static str {
    if grenade {
        "grenade"
    } else {
        "rocket"
    }
}

/// Grapple message by roll.
pub fn hook_message(roll: f64) -> &'static str {
    if roll < 0.5 {
        "$qc_death_hook1"
    } else {
        "$qc_death_hook2"
    }
}

/// Lava message by health/roll.
pub fn lava_message(health: i32, roll: f64) -> &'static str {
    if health < LAVA_GIB_THRESHOLD {
        "$qc_death_lava1"
    } else if roll < 0.5 {
        "$qc_death_lava2"
    } else {
        "$qc_death_lava3"
    }
}

/// Drown message by roll.
pub fn drown_message(roll: f64) -> &'static str {
    if roll < 0.5 {
        "$qc_death_drown1"
    } else {
        "$qc_death_drown2"
    }
}

/// MG monster key (variant-aware).
pub fn mg_monster_key(classname: &str, variant: bool) -> Option<&'static str> {
    if variant {
        if let Some((_, key)) = MG_VARIANT_KEYS.iter().find(|(name, _)| *name == classname) {
            return Some(key);
        }
    }
    MG_MONSTER_KEYS
        .iter()
        .find(|(name, _)| *name == classname)
        .map(|(_, key)| *key)
}

/// Quad rocket message by roll.
pub fn quad_rocket_message(roll: f64) -> &'static str {
    if roll < 0.3 {
        "$qc_death_rl_quad1"
    } else if roll < 0.6 {
        "$qc_death_rl_quad2"
    } else {
        "$qc_death_rl1"
    }
}

#[cfg(test)]
mod q1_rules_tests {
    use super::*;

    #[test]
    fn notices() {
        assert_eq!(
            client_notice(true, "disconnect", "Bob", 7),
            "Bob left the game with 7 frags\n"
        );
        assert_eq!(
            client_notice(true, "connect", "Bob", 0),
            "Bob entered the game\n"
        );
        assert_eq!(client_notice(false, "suicide", "Bob", 0), "$qc_suicides");
        assert_eq!(notice_score("suicide"), -2);
        assert_eq!(notice_score("connect"), 0);
    }

    #[test]
    fn obituaries() {
        assert_eq!(MG_MONSTER_KEYS.len(), 16);
        assert_eq!(weapon_obituary("axe", false), Some("$qc_death_ax"));
        assert_eq!(
            weapon_obituary("grenadelauncher", true),
            Some("$qc_death_gl1")
        );
        assert_eq!(
            weapon_obituary("grenadelauncher", false),
            Some("$qc_death_gl2")
        );
        assert_eq!(
            weapon_obituary("rocketlauncher", true),
            Some("$qc_death_rl2")
        );
        assert!(gibbed(-41));
        assert!(!gibbed(-40));
        assert_eq!(ff_message(0.1), "$qc_ff_teammate");
        assert_eq!(ff_message(0.3), "$qc_ff_glasses");
        assert_eq!(ff_message(0.6), "$qc_ff_otherteam");
        assert_eq!(ff_message(0.9), "$qc_ff_friend");
        assert_eq!(suicide_message(true, 0.5), "$qc_suicide_pin");
        assert_eq!(suicide_message(false, 0.0), "$qc_suicide_loaded");
        assert_eq!(suicide_log(true), "grenade");
        assert_eq!(hook_message(0.4), "$qc_death_hook1");
        assert_eq!(hook_message(0.6), "$qc_death_hook2");
        assert_eq!(lava_message(-16, 0.9), "$qc_death_lava1");
        assert_eq!(drown_message(0.4), "$qc_death_drown1");
        assert_eq!(
            mg_monster_key("monster_dog", true),
            Some("$mg3_qc_obit_demodog")
        );
        assert_eq!(
            mg_monster_key("monster_dog", false),
            Some("$qc_ks_rottweiler")
        );
        assert_eq!(quad_rocket_message(0.1), "$qc_death_rl_quad1");
        assert_eq!(quad_rocket_message(0.8), "$qc_death_rl1");
    }
}
