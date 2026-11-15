// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 hipnotic weapon kernels. Pure core of
//! `src/content/q1/missionpacks/hipnotic-weapons.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Hipnotic laser damage.
pub const LASER_DAMAGE: usize = 18;
/// Hipnotic laser light damage.
pub const LASER_LIGHT_DAMAGE: usize = 25;
/// Hipnotic laser speed.
pub const LASER_SPEED: f64 = 1000.0;
/// Mjolnir base damage.
pub const MJOLNIR_DAMAGE: usize = 50;
/// Mjolnir zombie damage.
pub const MJOLNIR_ZOMBIE_DAMAGE: usize = 70;

/// Laser damage: light ? 25 : 18.
pub fn laser_damage(light: bool) -> usize {
    if light {
        LASER_LIGHT_DAMAGE
    } else {
        LASER_DAMAGE
    }
}
/// Activator self-hit halves laser damage.
pub fn laser_halved(damage: f64) -> f64 {
    f(damage / 2.0)
}
/// Bounce decay: *0.9.
pub fn laser_bounce(damage: f64) -> f64 {
    f(damage * 0.9)
}
/// Mjolnir melee damage: zombie 70 else 50.
pub fn mjolnir_damage(zombie: bool) -> usize {
    if zombie {
        MJOLNIR_ZOMBIE_DAMAGE
    } else {
        MJOLNIR_DAMAGE
    }
}
/// Hammer strike particle burst: damage*4.
pub fn hammer_particles(damage: usize) -> usize {
    damage * 4
}
/// Hammer particle color.
pub const HAMMER_PARTICLE_COLOR: i32 = 225;

#[cfg(test)]
mod q1_hipnotic_tests {
    use super::*;

    #[test]
    fn laser() {
        assert_eq!(LASER_DAMAGE, 18);
        assert_eq!(LASER_LIGHT_DAMAGE, 25);
        assert_eq!(LASER_SPEED, 1000.0);
        assert_eq!(laser_damage(true), 25);
        assert_eq!(laser_damage(false), 18);
        assert_eq!(laser_halved(18.0), 9.0);
        assert!((laser_bounce(18.0) - 16.2).abs() < 1e-6);
    }

    #[test]
    fn mjolnir() {
        assert_eq!(MJOLNIR_DAMAGE, 50);
        assert_eq!(MJOLNIR_ZOMBIE_DAMAGE, 70);
        assert_eq!(mjolnir_damage(true), 70);
        assert_eq!(mjolnir_damage(false), 50);
        assert_eq!(hammer_particles(25), 100);
        assert_eq!(HAMMER_PARTICLE_COLOR, 225);
    }
}
