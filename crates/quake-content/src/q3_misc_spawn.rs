// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 misc spawn kernels. Pure core of
//! `src/content/q3/base/game/misc-spawn.ts` (g_misc.c spawn wrappers and
//! shooters): spawn classname table and shooter timing/radiation terms.

pub const SHOOTER_THINK: i32 = 500;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_PLASMAGUN: i32 = 8;

/// Spawn handler classnames in registration order.
pub const MISC_SPAWN_CLASSNAMES: &[&str] = &[
    "info_camp",
    "info_null",
    "info_notnull",
    "light",
    "misc_teleporter_dest",
    "misc_model",
    "misc_portal_surface",
    "misc_portal_camera",
    "shooter_rocket",
    "shooter_plasma",
    "shooter_grenade",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Shooter think time: time + 500 (wrapping).
pub fn shooter_think_time(time: i32) -> i32 {
    time.wrapping_add(SHOOTER_THINK)
}

/// Shooter target resolution: classname for a weapon.
pub fn shooter_weapon(classname: &str) -> Option<i32> {
    match classname {
        "shooter_rocket" => Some(WP_ROCKET_LAUNCHER),
        "shooter_plasma" => Some(WP_PLASMAGUN),
        "shooter_grenade" => Some(WP_GRENADE_LAUNCHER),
        _ => None,
    }
}

/// Shooter random default: zero becomes one before the sine.
pub fn shooter_random(random: f64) -> f64 {
    if random == 0.0 {
        1.0
    } else {
        random
    }
}

/// Shooter random radiation: sin(pi * random / 180).
pub fn shooter_radiation(random: f64) -> f64 {
    f(f(f(std::f64::consts::PI) * f(shooter_random(random))) / f(180.0)).sin()
}

#[cfg(test)]
mod q3_misc_spawn_tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(MISC_SPAWN_CLASSNAMES.len(), 11);
        assert_eq!(MISC_SPAWN_CLASSNAMES[0], "info_camp");
        assert_eq!(MISC_SPAWN_CLASSNAMES[10], "shooter_grenade");
        assert_eq!(shooter_weapon("shooter_rocket"), Some(5));
        assert_eq!(shooter_weapon("shooter_plasma"), Some(8));
        assert_eq!(shooter_weapon("shooter_grenade"), Some(4));
        assert_eq!(shooter_weapon("info_camp"), None);
        assert_eq!(SHOOTER_THINK, 500);
    }

    #[test]
    fn timing() {
        assert_eq!(shooter_think_time(1000), 1500);
        assert_eq!(shooter_random(0.0), 1.0);
        assert_eq!(shooter_random(2.5), 2.5);
        assert!((shooter_radiation(90.0) - 1.0).abs() < 1e-6);
        assert!(
            (shooter_radiation(0.0) - f(f(std::f64::consts::PI) / f(180.0)).sin()).abs() < 1e-9
        );
    }
}
