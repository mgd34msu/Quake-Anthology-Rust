// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic mission-pack message strings.
//! Port of `src/content/q1/missionpacks/messages.ts`.

/// Classic mission-pack strings, mirroring rerelease localization keys.
pub const CLASSIC_MISSION_MESSAGES: [(&str, &str); 48] = [
    ("$qc_wetsuit", "Wetsuit"),
    ("$qc_empathy_shields", "Empathy Shields"),
    ("$qc_mjolnir", "Mjolnir"),
    ("$qc_laser_cannon", "Laser Cannon"),
    ("$qc_prox_gun", "Proximity Gun"),
    ("$qc_power_shield", "Power Shield"),
    ("$qc_anti_grav_belt", "Anti-Grav Belt"),
    ("$qc_vengeance_sphere", "Vengeance Sphere"),
    ("$qc_lava_nails", "lava nails"),
    ("$qc_multi_rockets", "multi rockets"),
    ("$qc_quad_damage", "Quad Damage"),
    ("$qc_pentagram_of_protection", "Pentagram of Protection"),
    ("$qc_ring_of_shadows", "Ring of Shadows"),
    ("$qc_wetsuit_fade", "Air supply in Wetsuit is running out\n"),
    ("$qc_empathy_fade", "Empathy Shields are running out\n"),
    ("$qc_shield_failing", "Shield failing...\n"),
    ("$qc_shield_lost", "Shield Lost.\n"),
    ("$qc_antigrav_failing", "Antigrav failing...\n"),
    ("$qc_antigrav_lost", "Antigrav Lost.\n"),
    ("$qc_vengeance_lost", "Vengeance Sphere Lost\n"),
    ("$qc_you_are_denied_vengeance", "You are denied Vengeance"),
    ("$qc_lava_enabled", "Lava Enabled\n"),
    ("$qc_super_lava_enabled", "Super Lava Enabled\n"),
    ("$qc_multi_gl_enabled", "Multi Grenades Enabled\n"),
    ("$qc_multi_rl_enabled", "Multi Rockets Enabled\n"),
    ("$qc_plasma_enabled", "Plasma Gun Enabled\n"),
    ("$qc_no_weapon", "no weapon.\n"),
    ("$qc_not_enough_ammo", "not enough ammo.\n"),
    ("$qc_got_horn", "You got the Horn of Conjuring\n"),
    ("$qc_normal_nails", "Normal Nails\n"),
    ("$qc_normal_grenades", "Normal Grenades\n"),
    ("$qc_normal_rockets", "Normal Rockets\n"),
    ("$qc_lightning_gun", "Lightning Gun\n"),
    ("$qc_multi_gl", "Multi Grenades\n"),
    ("$qc_multi_rl", "Multi Rockets\n"),
    ("$qc_plasma_gun", "Plasma Gun\n"),
    ("$qc_no_ammo_available", "No ammo available!\n"),
    ("$qc_quad_cheat", "quad cheat\n"),
    ("$qc_wetsuit_cheat", "wetsuit cheat\n"),
    ("$qc_empathy_cheat", "empathy shields cheat\n"),
    ("$qc_genocide_cheat", "Genocide!\n"),
    ("$qc_dump_player_loc", "Dumping Player Location\n"),
    ("$qc_double_shotgun", "Double-barrelled Shotgun"),
    ("$qc_nailgun", "Nailgun"),
    ("$qc_super_nailgun", "Super Nailgun"),
    ("$qc_grenade_launcher", "Grenade Launcher"),
    ("$qc_rocket_launcher", "Rocket Launcher"),
    ("$qc_thunderbolt", "Thunderbolt"),
];

/// Classic mission-pack lookup.
pub fn classic_mission_message(key: &str) -> Option<&'static str> {
    CLASSIC_MISSION_MESSAGES
        .iter()
        .find(|entry| entry.0 == key)
        .map(|entry| entry.1)
}

/// `missionMessage` text resolution: classic edition prefers the table,
/// otherwise the key passes through.
pub fn mission_message_text(classic_edition: bool, key: &str) -> String {
    if classic_edition {
        classic_mission_message(key).unwrap_or(key).to_string()
    } else {
        key.to_string()
    }
}

/// `missionPickupMessage` send payload: the classic edition embeds the
/// resolved item name, otherwise the rerelease key takes it as an argument.
pub fn mission_pickup_message(classic_edition: bool, key: &str) -> (String, Vec<String>) {
    if classic_edition {
        let resolved = classic_mission_message(key).unwrap_or(key);
        (format!("You got the {resolved}\n"), Vec::new())
    } else {
        ("$qc_got_item".to_string(), vec![key.to_string()])
    }
}

#[cfg(test)]
mod q1_missionpack_messages_tests {
    use super::*;

    #[test]
    fn table_lookup() {
        assert_eq!(classic_mission_message("$qc_wetsuit"), Some("Wetsuit"));
        assert_eq!(classic_mission_message("$qc_mjolnir"), Some("Mjolnir"));
        assert_eq!(classic_mission_message("$qc_unknown"), None);
        assert_eq!(CLASSIC_MISSION_MESSAGES.len(), 48);
    }

    #[test]
    fn message_resolution() {
        assert_eq!(mission_message_text(true, "$qc_wetsuit"), "Wetsuit");
        assert_eq!(mission_message_text(true, "$qc_unknown"), "$qc_unknown");
        assert_eq!(mission_message_text(false, "$qc_wetsuit"), "$qc_wetsuit");
        let (text, args) = mission_pickup_message(true, "$qc_mjolnir");
        assert_eq!((text.as_str(), args), ("You got the Mjolnir\n", Vec::new()));
        let (text, args) = mission_pickup_message(false, "$qc_mjolnir");
        assert_eq!(text, "$qc_got_item");
        assert_eq!(args, vec!["$qc_mjolnir".to_string()]);
    }
}
