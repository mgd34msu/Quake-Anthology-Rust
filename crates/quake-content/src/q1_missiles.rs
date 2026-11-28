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
        if player {
            90
        } else {
            60
        }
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
    if cells < 30 {
        MJOLNIR_ANIM_LOW
    } else {
        MJOLNIR_ANIM_HIGH
    }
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
