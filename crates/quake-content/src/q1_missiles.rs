// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missile kernels. Pure core of
//! `src/content/q1/base/projectiles.ts`.

/// Missile lifetime default: 5 seconds.
pub const MISSILE_LIFETIME: f64 = 5.0;
/// Spike lifetime: 6 seconds.
pub const SPIKE_LIFETIME: f64 = 6.0;
/// Laser speed.
pub const LASER_SPEED: f64 = 600.0;
/// Laser damage.
pub const LASER_DAMAGE: usize = 15;
/// Laser class.
pub const LASER_CLASS: &str = "enforcer_laser";
/// Laser model.
pub const LASER_MODEL: &str = "laser";

/// Hipnotic laser profile.
pub const HIPNOTIC_LASER_DAMAGE: usize = 18;
/// Hipnotic laser light damage.
pub const HIPNOTIC_LASER_LIGHT_DAMAGE: usize = 25;
/// Hipnotic laser speed.
pub const HIPNOTIC_LASER_SPEED: f64 = 1000.0;
/// Hipnotic laser model.
pub const HIPNOTIC_LASER_MODEL: &str = "progs/lasrspik.mdl";
/// Hipnotic laser angular z.
pub const HIPNOTIC_LASER_ANGULAR_Z: f64 = 400.0;

/// Rogue plasma direct damage: 80 + 20*rand.
pub fn rogue_plasma_direct_damage(rand: f64) -> f64 {
    80.0 + 20.0 * rand
}

/// Hand grenade recovery seconds: classic 1, else haste/quad scaled.
pub fn hand_recovery_seconds(classic: bool, haste: bool, quad_fire: bool) -> f64 {
    if classic {
        1.0
    } else {
        (if haste { 0.5 } else { 1.0 }) * (if quad_fire { 0.5 } else { 1.0 })
    }
}
/// Hand grenade deadline: classic now+seconds, else ms-rounded.
pub fn hand_deadline(now: f64, seconds: f64, classic: bool) -> f64 {
    if classic {
        now + seconds
    } else {
        ((now * 1000.0).round() + (seconds * 1000.0).round()) / 1000.0
    }
}
/// Rogue plasma water damage: 35 * ammo.
pub fn rogue_plasma_water_damage(ammo: i32) -> i32 {
    35 * ammo
}

/// Multi-grenade radius damage: mini player 90 else 60, big 120.
pub fn multi_grenade_damage(mini: bool, player: bool) -> i32 {
    if mini {
        if player { 90 } else { 60 }
    } else {
        120
    }
}

/// Proximity mine model.
pub const PROXIMITY_MODEL: &str = "progs/proxbomb.mdl";
/// Proximity mine health.
pub const PROXIMITY_HEALTH: i32 = 5;
/// Proximity mine arming base.
pub const PROXIMITY_ARM_BASE: f64 = 15.0;
/// Proximity mine mine cap.
pub const PROXIMITY_MINE_CAP: usize = 15;
/// Proximity mine sense radius.
pub const PROXIMITY_SENSE_RADIUS: f64 = 140.0;
/// Proximity blast radius damage.
pub const PROXIMITY_BLAST: usize = 95;
/// Mjolnir animation base with few cells.
pub const MJOLNIR_ANIM_LOW: i32 = 32;
/// Mjolnir animation base with enough cells.
pub const MJOLNIR_ANIM_HIGH: i32 = 38;
/// Mjolnir melee damage.
pub const MJOLNIR_DAMAGE: usize = 50;
/// Mjolnir zombie damage.
pub const MJOLNIR_ZOMBIE_DAMAGE: usize = 70;

/// Mjolnir animation base by cell count.
pub fn mjolnir_anim_base(cells: usize) -> i32 {
    if cells < 30 { MJOLNIR_ANIM_LOW } else { MJOLNIR_ANIM_HIGH }
}

/// Hipnotic laser damage for a light shot.
pub fn hipnotic_laser_damage(light: bool) -> usize {
    if light {
        HIPNOTIC_LASER_LIGHT_DAMAGE
    } else {
        HIPNOTIC_LASER_DAMAGE
    }
}

/// Backpack weapon rank: lightning 1, rocketlauncher 2, supernailgun 3,
/// grenadelauncher 4, supershotgun 5, nailgun 6, else 7.
pub fn weapon_rank(weapon: &str) -> usize {
    match weapon {
        "lightning" => 1,
        "rocketlauncher" => 2,
        "supernailgun" => 3,
        "grenadelauncher" => 4,
        "supershotgun" => 5,
        "nailgun" => 6,
        _ => 7,
    }
}
/// Spike model for a kind.
pub fn spike_model(kind: &str) -> &'static str {
    match kind {
        "wizard2" => "w_spike2",
        "wizard" => "w_spike",
        "knight" => "k_spike",
        _ => "spike",
    }
}
/// Spike classname for a kind.
pub fn spike_class(kind: &str) -> &'static str {
    match kind {
        "wizard" | "wizard2" => "wizard_spike",
        "knight" => "knight_spike",
        "superspike" => "superspike",
        _ => "spike",
    }
}

/// Spike projectile kind: the super variant flies as `superspike`.
pub fn spike_projectile(kind: &str) -> &'static str {
    if kind == "superspike" {
        "superspike"
    } else {
        "spike"
    }
}

/// Enforcer laser glow: the standard bolt carries effect 8, the alt bolt none.
pub fn laser_glow(is_alt: bool) -> Option<i32> {
    if is_alt {
        None
    } else {
        Some(8)
    }
}

/// `createMissile` yaw for a velocity (0..360).
pub fn yaw_for(direction: [f64; 3]) -> f64 {
    let yaw = direction[1].atan2(direction[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw + 360.0
    } else {
        yaw
    }
}

/// `createMissile` flight angles: (pitch, yaw) for a velocity.
pub fn missile_angles(velocity: [f64; 3]) -> (f64, f64) {
    let horizontal = (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt();
    let pitch = -velocity[2].atan2(horizontal) * 180.0 / std::f64::consts::PI;
    (pitch, yaw_for(velocity))
}

/// Ogre grenade blast radius, lifetime and spin.
pub const OGRE_GRENADE_RADIUS: usize = 40;
pub const OGRE_GRENADE_LIFE: f64 = 2.5;
pub const OGRE_GRENADE_ANGULAR: f64 = 300.0;

/// Zombie grenade lifetime, direct damage and spin.
pub const ZOMBIE_GRENADE_LIFE: f64 = 2.5;
pub const ZOMBIE_GRENADE_DAMAGE: usize = 10;
pub const ZOMBIE_GRENADE_ANGULAR: (f64, f64, f64) = (3000.0, 1000.0, 2000.0);

/// Vore ball speed, spin, spawn raise, zombie hit and blast radius.
pub const VORE_BALL_SPEED: f64 = 400.0;
pub const VORE_BALL_ANGULAR: f64 = 300.0;
pub const VORE_BALL_UP: f64 = 10.0;
pub const VORE_BALL_ZOMBIE_DAMAGE: usize = 110;
pub const VORE_BALL_RADIUS: usize = 40;

/// `castLightning` reach and blood spray.
pub const LIGHTNING_RANGE: f64 = 600.0;
pub const LIGHTNING_BLOOD: usize = 40;

#[cfg(test)]
mod q1_missiles_tests {
    use super::*;

    #[test]
    fn missiles() {
        assert_eq!(MISSILE_LIFETIME, 5.0);
        assert_eq!(SPIKE_LIFETIME, 6.0);
        assert_eq!(LASER_SPEED, 600.0);
        assert_eq!(LASER_DAMAGE, 15);
        assert_eq!(LASER_CLASS, "enforcer_laser");
        assert_eq!(HIPNOTIC_LASER_DAMAGE, 18);
        assert_eq!(HIPNOTIC_LASER_LIGHT_DAMAGE, 25);
        assert_eq!(HIPNOTIC_LASER_SPEED, 1000.0);
        assert_eq!(hipnotic_laser_damage(true), 25);
        assert_eq!(hipnotic_laser_damage(false), 18);
        assert_eq!(PROXIMITY_HEALTH, 5);
        assert_eq!(multi_grenade_damage(true, true), 90);
        assert_eq!(multi_grenade_damage(true, false), 60);
        assert_eq!(rogue_plasma_water_damage(3), 105);
        assert_eq!(rogue_plasma_direct_damage(0.0), 80.0);
        assert_eq!(hand_recovery_seconds(false, true, true), 0.25);
        assert_eq!(hand_deadline(1.0, 3.2, true), 4.2);
        assert_eq!(PROXIMITY_SENSE_RADIUS, 140.0);
        assert_eq!(mjolnir_anim_base(10), 32);
        assert_eq!(mjolnir_anim_base(30), 38);
        assert_eq!(spike_model("wizard2"), "w_spike2");
        assert_eq!(spike_model("wizard"), "w_spike");
        assert_eq!(spike_model("knight"), "k_spike");
        assert_eq!(spike_model("spike"), "spike");
        assert_eq!(spike_class("wizard"), "wizard_spike");
        assert_eq!(spike_class("knight"), "knight_spike");
        assert_eq!(spike_class("superspike"), "superspike");
        assert_eq!(spike_class("spike"), "spike");
    }

    #[test]
    fn ranks() {
        assert_eq!(weapon_rank("lightning"), 1);
        assert_eq!(weapon_rank("rocketlauncher"), 2);
        assert_eq!(weapon_rank("supernailgun"), 3);
        assert_eq!(weapon_rank("grenadelauncher"), 4);
        assert_eq!(weapon_rank("supershotgun"), 5);
        assert_eq!(weapon_rank("nailgun"), 6);
        assert_eq!(weapon_rank("axe"), 7);
        assert_eq!(weapon_rank("lightning"), 1);
    }

    #[test]
    fn spike_and_laser_kinds() {
        assert_eq!(spike_projectile("superspike"), "superspike");
        assert_eq!(spike_projectile("spike"), "spike");
        assert_eq!(spike_projectile("wizard2"), "spike");
        assert_eq!(laser_glow(false), Some(8));
        assert_eq!(laser_glow(true), None);
        assert_eq!(yaw_for([1.0, 0.0, 0.0]), 0.0);
        assert!((yaw_for([0.0, -1.0, 0.0]) - 270.0).abs() < 1e-9);
        let (pitch, yaw) = missile_angles([1.0, 0.0, 0.0]);
        assert_eq!(pitch, 0.0);
        assert_eq!(yaw, 0.0);
        let (pitch, yaw) = missile_angles([0.0, 1.0, -1.0]);
        assert!((pitch - 45.0).abs() < 1e-9);
        assert!((yaw - 90.0).abs() < 1e-9);
        assert_eq!((OGRE_GRENADE_RADIUS, ZOMBIE_GRENADE_DAMAGE), (40, 10));
        assert_eq!(VORE_BALL_ZOMBIE_DAMAGE, 110);
    }
}
