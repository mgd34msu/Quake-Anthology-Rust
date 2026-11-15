// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation type kernels. Pure core of
//! `src/content/q1/foundation/types.ts`: weapon bits, powerup ids,
//! warnings, cues, and vector helpers.

/// Weapon bit flags (IT_*).
pub const WEAPON_BITS: [(&str, i32); 8] = [
    ("axe", 4096),
    ("shotgun", 1),
    ("supershotgun", 2),
    ("nailgun", 4),
    ("supernailgun", 8),
    ("grenadelauncher", 16),
    ("rocketlauncher", 32),
    ("lightning", 64),
];

/// Weapon bit lookup.
pub fn weapon_bit(weapon: &str) -> Option<i32> {
    WEAPON_BITS
        .iter()
        .find(|(base, _)| *base == weapon)
        .map(|(_, bit)| *bit)
}

/// All weapon ids (base + modules).
pub const ALL_WEAPON_IDS: [&str; 20] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:mjolnir",
    "hipnotic:proximity",
    "rogue:lava-nailgun",
    "rogue:lava-supernailgun",
    "rogue:multi-grenade",
    "rogue:multi-rocket",
    "rogue:plasma",
    "rogue:grapple",
    "mg3:laser",
    "mg3:mjolnir",
    "ctf:grapple",
];

/// Powerup ids.
pub const POWERUP_IDS: [&str; 12] = [
    "quad",
    "invulnerability",
    "invisibility",
    "suit",
    "hipnotic:wetsuit",
    "hipnotic:empathy",
    "rogue:shield",
    "rogue:antigrav",
    "mg3:lavasuit",
    "q3:haste",
    "q3:regen",
    "q3:flight",
];

/// Warned powerup ids.
pub const WARNED_POWERUPS: [&str; 4] = ["invisibility", "invulnerability", "quad", "suit"];

/// Powerup warning (message, sound).
pub fn powerup_warning(powerup: &str) -> Option<(&'static str, &'static str)> {
    match powerup {
        "invisibility" => Some(("$qc_ring_fade", "items/inv2.wav")),
        "invulnerability" => Some(("$qc_protection_fade", "items/protect2.wav")),
        "quad" => Some(("$qc_quad_fade", "items/damage2.wav")),
        "suit" => Some(("$qc_biosuit_fade", "items/suit2.wav")),
        _ => None,
    }
}

/// Player cue state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerupCue {
    pub warned: bool,
    pub flash_at: f64,
    pub hum: f64,
}

impl Default for PowerupCue {
    fn default() -> PowerupCue {
        PowerupCue::new()
    }
}

impl PowerupCue {
    pub fn new() -> PowerupCue {
        PowerupCue {
            warned: false,
            flash_at: 0.0,
            hum: 0.0,
        }
    }
}

/// Player cues.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerCues {
    pub protect_sound_at: f64,
    pub wind_fly_sound_at: f64,
    pub quad_sound_at: f64,
    pub invisibility: PowerupCue,
    pub invulnerability: PowerupCue,
    pub quad: PowerupCue,
    pub suit: PowerupCue,
}

impl Default for PlayerCues {
    fn default() -> PlayerCues {
        PlayerCues {
            protect_sound_at: 0.0,
            wind_fly_sound_at: 0.0,
            quad_sound_at: 0.0,
            invisibility: PowerupCue::new(),
            invulnerability: PowerupCue::new(),
            quad: PowerupCue::new(),
            suit: PowerupCue::new(),
        }
    }
}

/// Is a base weapon.
pub fn is_base_weapon(weapon: &str) -> bool {
    WEAPON_BITS.iter().any(|(base, _)| *base == weapon)
}

/// Weapon item id.
pub fn weapon_item(weapon: &str) -> String {
    format!("q1:weapon/{weapon}")
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Normalize a vector (zero stays zero).
pub fn normalize(vector: [f64; 3]) -> [f64; 3] {
    let magnitude = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [
            f(vector[0] / magnitude),
            f(vector[1] / magnitude),
            f(vector[2] / magnitude),
        ]
    }
}

/// Path-end time: fround(time) + 999999, fround-chained.
pub fn path_end_time(time: f64) -> f64 {
    f(f(f(time)) + 999999.0)
}

/// Yaw for a direction: atan2 * 180/pi, +360 when negative.
pub fn yaw_for(direction: [f64; 3]) -> f64 {
    let yaw = f(f(direction[1].atan2(direction[0])) * 180.0 / std::f64::consts::PI);
    if yaw < 0.0 {
        yaw + 360.0
    } else {
        yaw
    }
}

/// Provider id.
pub const PROVIDER: &str = "q1:official";
/// Player bounds.
pub const PLAYER_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const PLAYER_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];

#[cfg(test)]
mod q1_types_tests {
    use super::*;

    #[test]
    fn bits_and_ids() {
        assert_eq!(weapon_bit("axe"), Some(4096));
        assert_eq!(weapon_bit("lightning"), Some(64));
        assert_eq!(weapon_bit("hipnotic:laser"), None);
        assert_eq!(ALL_WEAPON_IDS.len(), 20);
        assert_eq!(POWERUP_IDS.len(), 12);
        assert_eq!(WARNED_POWERUPS.len(), 4);
        assert!(is_base_weapon("shotgun"));
        assert!(!is_base_weapon("hipnotic:laser"));
        assert_eq!(weapon_item("shotgun"), "q1:weapon/shotgun");
        assert_eq!(weapon_item("hipnotic:laser"), "q1:weapon/hipnotic:laser");
        assert_eq!(
            powerup_warning("quad"),
            Some(("$qc_quad_fade", "items/damage2.wav"))
        );
        assert_eq!(powerup_warning("hipnotic:wetsuit"), None);
        assert_eq!(PROVIDER, "q1:official");
    }

    #[test]
    fn cues_and_math() {
        let cues = PlayerCues::default();
        assert!(!cues.quad.warned);
        assert_eq!(cues.quad.flash_at, 0.0);
        assert_eq!(normalize([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        assert_eq!(normalize([3.0, 4.0, 0.0]), [f(0.6), f(0.8), 0.0]);
        assert_eq!(path_end_time(0.0), 999999.0);
        assert!((yaw_for([1.0, 00.0, 0.0]) - 0.0).abs() < 1e-9);
        assert!((yaw_for([0.0, -1.0, 0.0]) - 270.0).abs() < 1e-6);
        assert_eq!(PLAYER_BOUNDS_MIN, [-16.0, -16.0, -24.0]);
        assert_eq!(PROVIDER, "q1:official");
    }
}
