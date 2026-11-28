// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack shooter + spawn kernels. Pure core of
//! `src/content/q1/missionpacks/world/shooters.ts` and `hipnotic-spawn.ts`.

/// Shooter projectile kind by pack + spawnflags.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShooterKind {
    Spike,
    SuperSpike,
    Laser,
    DragonFireball,
    LavaSpike,
    LavaBall,
    Rocket,
}

/// Rogue shooter pick: flag 1 or 0 -> spike (superspike with flag 1),
/// 2 -> laser, 32 -> dragon fireball, else lava spike.
pub fn rogue_shooter(spawnflags: i32) -> ShooterKind {
    if spawnflags & 1 != 0 || spawnflags == 0 {
        if spawnflags & 1 != 0 {
            ShooterKind::SuperSpike
        } else {
            ShooterKind::Spike
        }
    } else if spawnflags & 2 != 0 {
        ShooterKind::Laser
    } else if spawnflags & 32 != 0 {
        ShooterKind::DragonFireball
    } else {
        ShooterKind::LavaSpike
    }
}

/// Lava spike super variant: flag 8, or flag 16 with skill > 1.
pub fn lava_spike_super(spawnflags: i32, skill: i32) -> bool {
    spawnflags & 8 != 0 || (spawnflags & 16 != 0 && skill > 1)
}

/// Hipnotic shooter pick: 2 laser, 4 lavaball, 8 rocket, else spike.
pub fn hip_shooter(spawnflags: i32) -> ShooterKind {
    if spawnflags & 2 != 0 {
        ShooterKind::Laser
    } else if spawnflags & 4 != 0 {
        ShooterKind::LavaBall
    } else if spawnflags & 8 != 0 {
        ShooterKind::Rocket
    } else if spawnflags & 1 != 0 {
        ShooterKind::SuperSpike
    } else {
        ShooterKind::Spike
    }
}

/// Spike speed (500).
pub const SPIKE_SPEED: f64 = 500.0;
/// Lavaball speed (300).
pub const LAVABALL_SPEED: f64 = 300.0;
/// Rocket speed (1000).
pub const ROCKET_SPEED: f64 = 1000.0;
/// Rocket spawn offset along movedir (8).
pub const ROCKET_OFFSET: f64 = 8.0;
/// Laser touch damage (15) and blood count.
pub const LASER_TOUCH_DAMAGE: f64 = 15.0;
/// Laser impact origin offset back along velocity (8).
pub const LASER_IMPACT_OFFSET: f64 = 8.0;
/// Lavaball spin (z 400) and bounds extent (4).
pub const LAVABALL_SPIN: f64 = 400.0;
pub const LAVABALL_BOUNDS: f64 = 4.0;
/// Shootable laser audibility: silent with flag 16.
pub fn shooter_audible(spawnflags: i32) -> bool {
    spawnflags & 16 == 0
}

/// Random func_spawn template pick: dog/ogre/demon/zombie/shambler.
pub fn random_spawn_template(chance: f64) -> &'static str {
    if chance < 0.5 {
        "monster_dog"
    } else if chance < 0.8 {
        "monster_ogre"
    } else if chance < 0.92 {
        "monster_demon1"
    } else if chance < 0.97 {
        "monster_zombie"
    } else {
        "monster_shambler"
    }
}

/// func_spawn template cadence (think every 1s).
pub const SPAWN_THINK_DELAY: f64 = 1.0;
