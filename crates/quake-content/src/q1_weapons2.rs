// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon kernels. Pure core of
//! `src/content/q1/foundation/weapons.ts`: view models, best order,
//! bullet/projectile parameters, and firing delays.

/// View models by weapon.
pub const VIEW_MODELS: [(&str, &str); 8] = [
    ("axe", "progs/v_axe.mdl"),
    ("shotgun", "progs/v_shot.mdl"),
    ("supershotgun", "progs/v_shot2.mdl"),
    ("nailgun", "progs/v_nail.mdl"),
    ("supernailgun", "progs/v_nail2.mdl"),
    ("grenadelauncher", "progs/v_rock.mdl"),
    ("rocketlauncher", "progs/v_rock2.mdl"),
    ("lightning", "progs/v_light.mdl"),
];

/// Best-weapon preference order.
pub const BEST_ORDER: [&str; 6] = [
    "lightning",
    "supernailgun",
    "supershotgun",
    "nailgun",
    "shotgun",
    "axe",
];

/// Aim threshold.
pub const AIM_THRESHOLD: f64 = 0.93;
/// Bullet trace range and per-pellet damage.
pub const BULLET_RANGE: f64 = 2048.0;
pub const BULLET_DAMAGE: i32 = 4;
/// Bullet effect offset.
pub const EFFECT_OFFSET: f64 = 4.0;
/// Bullet source forward.
pub const BULLET_FORWARD: f64 = 10.0;
/// Bullet height fraction.
pub const BULLET_HEIGHT: f64 = 0.7;
/// Axe strike range/damage.
pub const AXE_RANGE: f64 = 64.0;
pub const AXE_DAMAGE: i32 = 20;
/// Axe strike delay.
pub const AXE_STRIKE_DELAY: f64 = 0.2;
/// Nail base speed.
pub const NAIL_SPEED: f64 = 1000.0;
/// Spike damage: spike 9, superspike 18.
pub const SPIKE_DAMAGE: i32 = 9;
pub const SUPER_SPIKE_DAMAGE: i32 = 18;
/// Rocket direct damage.
pub const ROCKET_DIRECT: f64 = 100.0;
pub const ROCKET_DIRECT_SPREAD: f64 = 20.0;
/// Explosion radius damage.
pub const EXPLOSION_DAMAGE: i32 = 120;
/// Explosion origin shift.
pub const EXPLOSION_SHIFT: f64 = 8.0;
/// Lightning: trace range, extension, damage, particle color.
pub const LIGHTNING_RANGE: f64 = 600.0;
pub const LIGHTNING_EXTENSION: f64 = 4.0;
pub const LIGHTNING_DAMAGE: i32 = 30;
pub const LIGHTNING_COLOR: i32 = 225;
/// Lightning water discharge per cell.
pub const DISCHARGE_PER_CELL: i32 = 35;
/// Lightning side offset factor.
pub const SIDE_FACTOR: i32 = 16;
/// Grenade launcher speed/up.
pub const GRENADE_SPEED: f64 = 600.0;
pub const GRENADE_UP: f64 = 200.0;
/// Projectile lifetimes: grenade 2.5, rocket 5, spike 6.
pub const GRENADE_FUSE: f64 = 2.5;
pub const ROCKET_FUSE: f64 = 5.0;
pub const SPIKE_FUSE: f64 = 6.0;
/// Grenade fix tick.
pub const GRENADE_FIX_TICK: f64 = 0.05;
pub const GRENADE_FIX_COUNT: i32 = 50;
/// Grenade angular velocity spin.
pub const GRENADE_SPIN: f64 = 300.0;
pub const GRENADE_REFLECT_SPIN: f64 = 400.0;
/// Shotgun parameters: normal (delay 0.5, pellets 6, spread 0.04/0.04),
/// super (delay 0.7, pellets 14, spread 0.14/0.08).
pub const SHOTGUN_DELAY: f64 = 0.5;
pub const SUPER_DELAY: f64 = 0.7;
pub const SHOTGUN_PELLETS: i32 = 6;
pub const SUPER_PELLETS: i32 = 14;
pub const SHOTGUN_SPREAD: f64 = 0.04;
pub const SUPER_SPREAD_X: f64 = 0.14;
pub const SUPER_SPREAD_Y: f64 = 0.08;
/// Hooked weapon frames.
pub const FRAME_LIGHTNING: i32 = 4;
pub const FRAME_OTHER: i32 = 8;
/// Axe animation variants by random quarter.
pub const AXE_VARIANTS: [i32; 4] = [0, 1, 2, 3];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// View model lookup.
pub fn weapon_model(weapon: &str) -> Option<&'static str> {
    VIEW_MODELS
        .iter()
        .find(|(base, _)| *base == weapon)
        .map(|(_, model)| *model)
}

/// Projectile model by kind.
pub fn projectile_model(kind: &str) -> Option<&'static str> {
    match kind {
        "rocket" => Some("progs/missile.mdl"),
        "grenade" => Some("progs/grenade.mdl"),
        "superspike" => Some("progs/s_spike.mdl"),
        "spike" => Some("progs/spike.mdl"),
        _ => None,
    }
}

/// Fuse blink by kind.
pub fn fuse_delay(kind: &str) -> f64 {
    match kind {
        "grenade" => GRENADE_FUSE,
        "rocket" => ROCKET_FUSE,
        _ => SPIKE_FUSE,
    }
}

/// Super-shotgun eligibility: >1 shell.
pub fn super_shot(shells: i32) -> bool {
    shells > 1
}

/// Super nail eligibility: >=2 nails.
pub fn super_nail(nails: i32) -> bool {
    nails >= 2
}

/// Super shells consumed.
pub fn shot_shells(super_shot: bool) -> i32 {
    if super_shot {
        2
    } else {
        1
    }
}

/// Shotgun delay by super.
pub fn shot_delay(super_shot: bool) -> f64 {
    if super_shot {
        SUPER_DELAY
    } else {
        SHOTGUN_DELAY
    }
}

/// Shotgun pellets by super.
pub fn shot_pellets(super_shot: bool) -> i32 {
    if super_shot {
        SUPER_PELLETS
    } else {
        SHOTGUN_PELLETS
    }
}

/// Shot pellets spread as (x, y).
pub fn shot_spread(super_shot: bool) -> (f64, f64) {
    if super_shot {
        (SUPER_SPREAD_X, SUPER_SPREAD_Y)
    } else {
        (SHOTGUN_SPREAD, SHOTGUN_SPREAD)
    }
}

/// Rocket direct damage: 100 + rand*20, halved for shamblers.
pub fn rocket_direct(random: f64, shambler: bool) -> f64 {
    let mut damage = f(ROCKET_DIRECT + f(ROCKET_DIRECT_SPREAD * random));
    if shambler {
        damage = f(damage * 0.5);
    }
    f(damage)
}

/// Explosion origin shift opposite the velocity.
pub fn explosion_origin(origin: [f64; 3], velocity: [f64; 3], rocket: bool) -> [f64; 3] {
    if !rocket {
        return origin;
    }
    let length =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    if length == 0.0 {
        return origin;
    }
    [
        origin[0] - (velocity[0] / length) * EXPLOSION_SHIFT,
        origin[1] - (velocity[1] / length) * EXPLOSION_SHIFT,
        origin[2] - (velocity[2] / length) * EXPLOSION_SHIFT,
    ]
}

/// Lightning end point extension.
pub fn lightning_end(end: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        end[0] + forward[0] * LIGHTNING_EXTENSION,
        end[1] + forward[1] * LIGHTNING_EXTENSION,
        end[2] + forward[2] * LIGHTNING_EXTENSION,
    ]
}

/// Lightning side offsets.
pub fn lightning_sides(delta: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let side = [
        -delta[1] * SIDE_FACTOR as f64,
        -delta[1] * SIDE_FACTOR as f64,
        0.0,
    ];
    (side, [-side[0], -side[1], -side[2]])
}

/// Water discharge damage.
pub fn discharge_damage(cells: i32) -> i32 {
    DISCHARGE_PER_CELL * cells
}

/// Grenade think count to explosion.
pub fn grenade_explodes(count: i32) -> bool {
    count == GRENADE_FIX_COUNT
}

/// Axe animation base: 5 on the odd branches.
pub fn axe_base(animation: f64) -> i32 {
    if (0.25..0.5).contains(&animation) || animation >= 0.75 {
        5
    } else {
        1
    }
}

/// Weapon frame cycle.
pub fn weapon_frame(frame: i32, lightning: bool) -> i32 {
    let cycle = if lightning {
        FRAME_LIGHTNING
    } else {
        FRAME_OTHER
    };
    (frame % cycle) + 1
}

#[cfg(test)]
mod q1_weapons_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(VIEW_MODELS.len(), 8);
        assert_eq!(weapon_model("shotgun"), Some("progs/v_shot.mdl"));
        assert_eq!(weapon_model("unknown"), None);
        assert_eq!(projectile_model("rocket"), Some("progs/missile.mdl"));
        assert_eq!(projectile_model("spike"), Some("progs/spike.mdl"));
        assert_eq!(BEST_ORDER.len(), 6);
        assert_eq!(BEST_ORDER[0], "lightning");
        assert_eq!(fuse_delay("grenade"), 2.5);
        assert_eq!(fuse_delay("rocket"), 5.0);
        assert_eq!(fuse_delay("spike"), 6.0);
        assert_eq!(AXE_VARIANTS, [0, 1, 2, 3]);
    }

    #[test]
    fn firing() {
        assert!(super_shot(2));
        assert!(!super_shot(1));
        assert!(super_nail(2));
        assert!(!super_nail(1));
        assert_eq!(shot_shells(true), 2);
        assert_eq!(shot_delay(false), 0.5);
        assert_eq!(shot_delay(true), 0.7);
        assert_eq!(shot_pellets(true), 14);
        assert_eq!(shot_spread(true), (0.14, 0.08));
        assert_eq!(shot_spread(false), (0.04, 0.04));
        assert_eq!(rocket_direct(0.5, false), 110.0);
        assert_eq!(rocket_direct(0.5, true), 55.0);
        assert_eq!(
            explosion_origin([10.0, 0.0, 0.0], [100.0, 0.0, 0.0], true),
            [2.0, 0.0, 0.0]
        );
        assert_eq!(
            explosion_origin([10.0, 0.0, 0.0], [100.0, 0.0, 0.0], false),
            [10.0, 0.0, 0.0]
        );
        assert_eq!(
            lightning_end([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [4.0, 0.0, 0.0]
        );
        let (side, neg) = lightning_sides([0.0, 10.0, 0.0]);
        assert_eq!(side, [-160.0, -160.0, 0.0]);
        assert_eq!(neg, [160.0, 160.0, -0.0]);
        assert_eq!(discharge_damage(3), 105);
        assert!(grenade_explodes(50));
        assert!(!grenade_explodes(49));
        assert_eq!(axe_base(0.3), 5);
        assert_eq!(axe_base(0.6), 1);
        assert_eq!(weapon_frame(8, false), 1);
        assert_eq!(weapon_frame(4, true), 1);
        assert_eq!(AIM_THRESHOLD, 0.93);
        assert_eq!(SPIKE_DAMAGE, 9);
        assert_eq!(SUPER_SPIKE_DAMAGE, 18);
    }
}
