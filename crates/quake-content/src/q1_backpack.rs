// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 backpack kernels. Pure core of
//! `src/content/q1/base/projectiles.ts` (backpack contents).

/// Backpack lifetime: 120 seconds.
pub const PACK_LIFETIME: f64 = 120.0;
/// Backpack movement flag.
pub const PACK_FLAG: i32 = 256;
/// Backpack model.
pub const PACK_MODEL: &str = "progs/backpack.mdl";
/// Launch z velocity.
pub const PACK_LAUNCH_Z: f64 = 300.0;
/// Launch bounds.
pub const PACK_BOUNDS: [f64; 6] = [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0];

/// Rerelease ammo floor for a weapon.
pub fn ammo_floor(weapon: &str) -> usize {
    match weapon {
        "shotgun" | "supershotgun" => 5,
        "nailgun" | "supernailgun" => 20,
        "rocketlauncher" | "grenadelauncher" => 5,
        "lightning" => 15,
        _ => 0,
    }
}
/// Backpack message prefix (rerelease).
pub const PACK_GOT: &str = "$qc_backpack_got";
/// Rogue base weapon: lava/multi/plasma -> base class.
pub fn rogue_base_weapon(weapon: &str) -> &'static str {
    match weapon {
        "rogue:lava-nailgun" => "nailgun",
        "rogue:lava-supernailgun" => "supernailgun",
        "rogue:multi-grenade" => "grenadelauncher",
        "rogue:multi-rocket" => "rocketlauncher",
        "rogue:plasma" => "lightning",
        "axe" => "axe",
        "shotgun" => "shotgun",
        "supershotgun" => "supershotgun",
        "nailgun" => "nailgun",
        "supernailgun" => "supernailgun",
        "grenadelauncher" => "grenadelauncher",
        "rocketlauncher" => "rocketlauncher",
        "lightning" => "lightning",
        _ => "axe",
    }
}

/// Classic backpack weapon name.
pub fn backpack_weapon_name(weapon: &str) -> Option<&'static str> {
    Some(match weapon {
        "axe" => "Axe",
        "shotgun" => "Shotgun",
        "supershotgun" => "Double-barrelled Shotgun",
        "nailgun" => "Nailgun",
        "supernailgun" => "Super Nailgun",
        "grenadelauncher" => "Grenade Launcher",
        "rocketlauncher" => "Rocket Launcher",
        "lightning" => "Thunderbolt",
        "hipnotic:laser" => "Laser Cannon",
        "hipnotic:proximity" => "Proximity Gun",
        "hipnotic:mjolnir" => "Mjolnir",
        _ => return None,
    })
}
/// Classic backpack classic text: weapon + positive ammo entries.
pub fn backpack_classic_text(weapon: Option<&str>, shells: i32, nails: i32, rockets: i32, cells: i32) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = weapon.and_then(backpack_weapon_name) {
        parts.push(format!("the {}", name));
    }
    for (count, label) in [(shells, "shells"), (nails, "nails"), (rockets, "rockets"), (cells, "cells")] {
        if count > 0 {
            parts.push(format!("{} {}", count, label));
        }
    }
    format!("You get {}", parts.join(", "))
}

/// Backpack sound.
pub const PACK_SOUND: &str = "weapons/lock4.wav";
/// Launch xy velocity.
pub fn launch_xy(rand: f64) -> f64 {
    -100.0 + rand * 200.0
}

#[cfg(test)]
mod q1_backpack_tests {
    use super::*;

    #[test]
    fn floors() {
        assert_eq!(PACK_LIFETIME, 120.0);
        assert_eq!(PACK_FLAG, 256);
        assert_eq!(PACK_MODEL, "progs/backpack.mdl");
        assert_eq!(ammo_floor("shotgun"), 5);
        assert_eq!(ammo_floor("supershotgun"), 5);
        assert_eq!(ammo_floor("nailgun"), 20);
        assert_eq!(ammo_floor("supernailgun"), 20);
        assert_eq!(ammo_floor("rocketlauncher"), 5);
        assert_eq!(ammo_floor("grenadelauncher"), 5);
        assert_eq!(ammo_floor("lightning"), 15);
        assert_eq!(ammo_floor("axe"), 0);
        assert_eq!(PACK_LAUNCH_Z, 300.0);
        assert_eq!(PACK_BOUNDS, [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0]);
    }

    #[test]
    fn launch() {
        assert_eq!(PACK_GOT, "$qc_backpack_got");
        assert_eq!(PACK_SOUND, "weapons/lock4.wav");
        assert_eq!(launch_xy(0.0), -100.0);
        assert_eq!(launch_xy(0.5), 0.0);
        assert_eq!(launch_xy(1.0), 100.0);
        assert_eq!(backpack_weapon_name("nailgun"), Some("Nailgun"));
        assert_eq!(rogue_base_weapon("rogue:plasma"), "lightning");
        assert_eq!(
            backpack_classic_text(Some("shotgun"), 5, 0, 0, 0),
            "You get the Shotgun, 5 shells"
        );
    }
}
