// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF tech + scoreboard kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/techs.ts` and `presentation.ts`.

/// Tech definitions: (classname, model, icon, name).
pub const TECHS: [(&str, &str, &str, &str); 4] = [
    ("item_tech1", "resistance", "tech1", "Disruptor Shield"),
    ("item_tech2", "strength", "tech2", "Power Amplifier"),
    ("item_tech3", "haste", "tech3", "Time Accel"),
    ("item_tech4", "regeneration", "tech4", "AutoDoc"),
];
/// Tech timeout.
pub const TECH_TIMEOUT: f64 = 60.0;
/// Tech spawn setup delay.
pub const TECH_SETUP_DELAY: f64 = 2.0;
/// Tech setup veto flag.
pub const TECH_SETUP_VETO: i32 = 524288;
/// Tech pickup message throttle.
pub const TECH_MESSAGE_THROTTLE: f64 = 2.0;
/// Tech spawn spot walk cap.
pub const TECH_SPOT_CAP: i32 = 15;
/// Tech spawn spot random range.
pub const TECH_SPOT_RANGE: i32 = 16;
/// Tech spawn flags.
pub const TECH_SPAWNFLAGS: i32 = 0x10000;
/// Tech spawn effect.
pub const TECH_EFFECT: i32 = 1;
/// Tech spawn renders.
pub const TECH_RENDER: i32 = 512;
/// Tech spawn z offset.
pub const TECH_SPAWN_Z: f64 = 16.0;
/// Tech spawn velocity.
pub const TECH_THROW_SPEED: f64 = 100.0;
pub const TECH_THROW_UP: f64 = 300.0;
/// Tech death scatter range.
pub const TECH_SCATTER_RANGE: i32 = 600;
pub const TECH_SCATTER_HALF: i32 = 300;
/// Tech strength multiplier.
pub const STRENGTH_MULTIPLIER: i32 = 2;
/// Tech regen cap.
pub const REGEN_CAP: i32 = 150;
/// Tech regen step.
pub const REGEN_STEP: i32 = 5;
/// Tech regen sound cadence.
pub const REGEN_SOUND_CADENCE: f64 = 1.0;
/// Silencer volume.
pub const SILENCER_VOLUME: f64 = 0.2;
/// Tech sound channel.
pub const TECH_SOUND_CHANNEL: i32 = 2;
/// Tech damage sound throttle.
pub const TECH_SOUND_THROTTLE: f64 = 1.0;
/// Location priorities (classname, priority).
pub const LOCATION_PRIORITIES: [(&str, i32); 25] = [
    ("item_flag_team1", 1),
    ("item_flag_team2", 1),
    ("item_quad", 2),
    ("item_invulnerability", 2),
    ("weapon_bfg", 3),
    ("weapon_railgun", 4),
    ("weapon_rocketlauncher", 4),
    ("weapon_hyperblaster", 4),
    ("weapon_chaingun", 4),
    ("weapon_grenadelauncher", 4),
    ("weapon_machinegun", 4),
    ("weapon_supershotgun", 4),
    ("weapon_shotgun", 4),
    ("item_power_screen", 5),
    ("item_power_shield", 5),
    ("item_armor_body", 6),
    ("item_armor_combat", 6),
    ("item_armor_jacket", 6),
    ("item_silencer", 7),
    ("item_breather", 7),
    ("item_enviro", 7),
    ("item_adrenaline", 7),
    ("item_bandolier", 8),
    ("item_pack", 8),
    ("unused", 0),
];
/// Scoreboard row cap.
pub const SCOREBOARD_ROWS: usize = 16;
/// Scoreboard layout cap.
pub const LAYOUT_CAP: usize = 1000;
/// Scoreboard ping cap.
pub const PING_CAP: i32 = 999;
/// Scoreboard row height.
pub const ROW_HEIGHT: i32 = 8;
/// Scoreboard first row y.
pub const ROW_Y_BASE: i32 = 42;

/// Tech name lookup.
pub fn tech_name(classname: &str) -> Option<&'static str> {
    TECHS
        .iter()
        .find(|(tech, _, _, _)| *tech == classname)
        .map(|(_, _, _, name)| *name)
}

/// Tech spot walk count: min(15, floor(random * 16)).
pub fn spot_walk(random: f64) -> i32 {
    let raw = (random * 16.0).floor() as i32;
    raw.min(TECH_SPOT_CAP)
}

/// Strength damage: doubled damage.
pub fn strength_damage(damage: i32, has_tech: bool) -> i32 {
    if damage != 0 && has_tech {
        damage * STRENGTH_MULTIPLIER
    } else {
        damage
    }
}

/// Resistance damage: truncated half.
pub fn resistance_damage(take: i32, has_tech: bool) -> i32 {
    if take == 0 || !has_tech {
        take
    } else {
        (take as f64 / 2.0).trunc() as i32
    }
}

/// Silencer volume.
pub fn sound_volume(silencer_shots: i32) -> f64 {
    if silencer_shots > 0 {
        SILENCER_VOLUME
    } else {
        1.0
    }
}

/// Regen health: +5 to 150.
pub fn regen_health(health: i32) -> i32 {
    (health + REGEN_STEP).min(REGEN_CAP)
}

/// Regen armor: +5 to 150.
pub fn regen_armor(points: i32) -> i32 {
    (points + REGEN_STEP).min(REGEN_CAP)
}

/// Regen delay after a heal/armor step.
pub fn regen_delay(health_step: bool, armor_step: bool) -> f64 {
    let mut delay = 0.0;
    if health_step {
        delay += 0.5;
    }
    if armor_step {
        delay += 0.5;
    }
    delay
}

/// Location priority lookup.
pub fn location_priority(classname: &str) -> Option<i32> {
    LOCATION_PRIORITIES
        .iter()
        .find(|(tech, _)| *tech == classname)
        .map(|(_, priority)| *priority)
}

/// Scoreboard row sort key: score desc, slot asc.
pub fn row_cmp(a: (i32, i32), b: (i32, i32)) -> std::cmp::Ordering {
    b.0.cmp(&a.0).then(a.1.cmp(&b.1))
}

/// Ping cap.
pub fn capped_ping(ping: i32) -> i32 {
    ping.min(PING_CAP)
}

/// Layout append guard.
pub fn layout_fits(current: usize, text_len: usize) -> bool {
    current + text_len < LAYOUT_CAP
}

/// Team total string: padStart(4) score, padEnd(3) count.
pub fn total_text(total: i32, count: usize) -> String {
    format!("{:>4}/{:<3}", total, count)
}

#[cfg(test)]
mod q2_ctf_techs_tests {
    use super::*;

    #[test]
    fn techs() {
        assert_eq!(TECHS.len(), 4);
        assert_eq!(tech_name("item_tech2"), Some("Power Amplifier"));
        assert_eq!(tech_name("unknown"), None);
        assert_eq!(spot_walk(0.99), 15);
        assert_eq!(spot_walk(0.5), 8);
        assert_eq!(strength_damage(10, true), 20);
        assert_eq!(strength_damage(10, false), 10);
        assert_eq!(strength_damage(0, true), 0);
        assert_eq!(resistance_damage(10, true), 5);
        assert_eq!(resistance_damage(11, true), 5);
        assert_eq!(resistance_damage(10, false), 10);
        assert_eq!(sound_volume(3), 0.2);
        assert_eq!(sound_volume(0), 1.0);
        assert_eq!(regen_health(200), 150);
        assert_eq!(regen_armor(100), 105);
        assert_eq!(regen_delay(true, true), 1.0);
        assert_eq!(regen_delay(true, false), 0.5);
        assert_eq!(regen_delay(false, false), 0.0);
        assert_eq!(TECH_TIMEOUT, 60.0);
        assert_eq!(TECH_SETUP_VETO, 524288);
    }

    #[test]
    fn scoreboard() {
        assert_eq!(LOCATION_PRIORITIES.len(), 25);
        assert_eq!(location_priority("item_flag_team1"), Some(1));
        assert_eq!(location_priority("weapon_bfg"), Some(3));
        assert_eq!(location_priority("weapon_shotgun"), Some(4));
        assert_eq!(location_priority("item_pack"), Some(8));
        assert_eq!(location_priority("unknown"), None);
        assert_eq!(row_cmp((10, 5), (10, 2)), std::cmp::Ordering::Greater);
        assert_eq!(row_cmp((20, 9), (10, 1)), std::cmp::Ordering::Less);
        assert_eq!(capped_ping(5000), 999);
        assert!(layout_fits(500, 400));
        assert!(!layout_fits(500, 500));
        assert_eq!(total_text(7, 3), "   7/3  ");
        assert_eq!(SCOREBOARD_ROWS, 16);
        assert_eq!(ROW_Y_BASE, 42);
    }
}
