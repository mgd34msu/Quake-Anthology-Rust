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
pub const MG3_LIGHTNING_COLOR: i32 = 246;
/// Lightning impact particle palette color (`246` in MG3, `225` in base Q1).
pub fn lightning_color(mg3: bool) -> i32 {
    if mg3 {
        MG3_LIGHTNING_COLOR
    } else {
        LIGHTNING_COLOR
    }
}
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
pub const BLOODY_SHOTGUN_DELAY: f64 = 0.28;
pub const SUPER_DELAY: f64 = 0.7;
pub const SHOTGUN_PELLETS: i32 = 6;
pub const SUPER_PELLETS: i32 = 14;
pub const BLOODY_SUPER_PELLETS: i32 = 28;
pub const SHOTGUN_SPREAD: f64 = 0.04;
pub const SUPER_SPREAD_X: f64 = 0.14;
pub const BLOODY_SUPER_SPREAD_X: f64 = 0.30;
pub const SUPER_SPREAD_Y: f64 = 0.08;
pub const BLOODY_SG_BIT: i32 = 1;
pub const BLOODY_SSG_BIT: i32 = 2;
pub const BLOODY_SG_MODEL: &str = "progs/v_bloodshot.mdl";
pub const BLOODY_SSG_MODEL: &str = "progs/v_bloodshot2.mdl";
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

/// View model lookup honoring MG3 `parm15` `BLOODY_SG` / `BLOODY_SSG` overrides.
pub fn weapon_model_for_parm15(weapon: &str, parm15: i32) -> Option<&'static str> {
    if weapon == "shotgun" && (parm15 & BLOODY_SG_BIT) != 0 {
        return Some(BLOODY_SG_MODEL);
    }
    if weapon == "supershotgun" && (parm15 & BLOODY_SSG_BIT) != 0 {
        return Some(BLOODY_SSG_MODEL);
    }
    weapon_model(weapon)
}

/// Shotgun delay honoring MG3 `parm15` `BLOODY_SG` (`0.28s`).
pub fn shot_delay_for_parm15(super_shot: bool, parm15: i32) -> f64 {
    if super_shot {
        SUPER_DELAY
    } else if (parm15 & BLOODY_SG_BIT) != 0 {
        BLOODY_SHOTGUN_DELAY
    } else {
        SHOTGUN_DELAY
    }
}

/// Shotgun pellet count honoring MG3 `parm15` `BLOODY_SSG` (`28`).
pub fn shot_pellets_for_parm15(super_shot: bool, parm15: i32) -> i32 {
    if super_shot {
        if (parm15 & BLOODY_SSG_BIT) != 0 {
            BLOODY_SUPER_PELLETS
        } else {
            SUPER_PELLETS
        }
    } else {
        SHOTGUN_PELLETS
    }
}

/// Shotgun pellet spread honoring MG3 `parm15` `BLOODY_SSG` (`(0.30, 0.08)`).
pub fn shot_spread_for_parm15(super_shot: bool, parm15: i32) -> (f64, f64) {
    if super_shot {
        let sx = if (parm15 & BLOODY_SSG_BIT) != 0 {
            BLOODY_SUPER_SPREAD_X
        } else {
            SUPER_SPREAD_X
        };
        (sx, SUPER_SPREAD_Y)
    } else {
        (SHOTGUN_SPREAD, SHOTGUN_SPREAD)
    }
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
