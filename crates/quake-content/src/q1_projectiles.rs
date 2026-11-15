// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 projectile kernels. Pure core of
//! `src/content/q1/base/projectiles.ts`.

/// Gib angular speed.
pub const GIB_ANGULAR: f64 = 600.0;
/// Meat spray z lift: 250 + 50*rand.
pub const MEAT_LIFT: f64 = 250.0;
/// Head bounds.
pub const HEAD_BOUNDS: [f64; 6] = [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0];
/// Backpack movement flag.
pub const BACKPACK_FLAG: i32 = 256;

/// Gib velocity scale: damage > -50 -> 0.7, > -200 -> 2, else 10.
pub fn gib_scale(damage: f64) -> f64 {
    if damage > -50.0 {
        0.7
    } else if damage > -200.0 {
        2.0
    } else {
        10.0
    }
}
/// Meat spray z velocity.
pub fn meat_z(velocity_z: f64, rand: f64) -> f64 {
    velocity_z + MEAT_LIFT + 50.0 * rand
}
/// Backpack weapons: (weapon, classic, localized).
pub const BACKPACK_WEAPONS: [(&str, &str, &str); 11] = [
    ("axe", "Axe", "$qc_axe"),
    ("shotgun", "Shotgun", "$qc_shotgun"),
    (
        "supershotgun",
        "Double-barrelled Shotgun",
        "$qc_double_shotgun",
    ),
    ("nailgun", "Nailgun", "$qc_nailgun"),
    ("supernailgun", "Super Nailgun", "$qc_super_nailgun"),
    (
        "grenadelauncher",
        "Grenade Launcher",
        "$qc_grenade_launcher",
    ),
    ("rocketlauncher", "Rocket Launcher", "$qc_rocket_launcher"),
    ("lightning", "Thunderbolt", "$qc_thunderbolt"),
    ("hipnotic:laser", "Laser Cannon", "$qc_laser_cannon"),
    ("hipnotic:proximity", "Proximity Gun", "$qc_prox_gun"),
    ("hipnotic:mjolnir", "Mjolnir", "$qc_mjolnir"),
];
/// Backpack display name.
pub fn backpack_name(weapon: &str) -> Option<(&'static str, &'static str)> {
    BACKPACK_WEAPONS
        .iter()
        .find(|entry| entry.0 == weapon)
        .map(|entry| (entry.1, entry.2))
}
/// Drop empty check.
pub fn backpack_empty(
    shells: usize,
    nails: usize,
    rockets: usize,
    cells: usize,
    extra: usize,
) -> bool {
    shells + nails + rockets + cells + extra == 0
}

#[cfg(test)]
mod q1_projectiles_tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(gib_scale(0.0), 0.7);
        assert_eq!(gib_scale(-49.0), 0.7);
        assert_eq!(gib_scale(-51.0), 2.0);
        assert_eq!(gib_scale(-201.0), 10.0);
        assert_eq!(meat_z(100.0, 0.5), 375.0);
        assert_eq!(GIB_ANGULAR, 600.0);
        assert_eq!(HEAD_BOUNDS, [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0]);
        assert_eq!(BACKPACK_FLAG, 256);
    }

    #[test]
    fn backpack() {
        assert_eq!(BACKPACK_WEAPONS.len(), 11);
        assert_eq!(
            backpack_name("lightning"),
            Some(("Thunderbolt", "$qc_thunderbolt"))
        );
        assert_eq!(
            backpack_name("hipnotic:mjolnir"),
            Some(("Mjolnir", "$qc_mjolnir"))
        );
        assert_eq!(backpack_name("missing"), None);
        assert!(backpack_empty(0, 0, 0, 0, 0));
        assert!(!backpack_empty(1, 0, 0, 0, 0));
        assert!(!backpack_empty(0, 0, 0, 0, 5));
    }
}
