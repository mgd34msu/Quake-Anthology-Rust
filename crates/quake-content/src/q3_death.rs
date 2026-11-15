// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 death kernels. Pure core of
//! `src/content/q3/base/game/death.ts` (g_combat.c): MOD name tables,
//! scoring gates, tosses, awards, and corpse terms.

pub const CONTENTS_CORPSE: i32 = 0x400_0000;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const EF_TICKING: i32 = 2;
pub const EF_NODRAW: i32 = 0x80;
pub const AWARD_MASK: i32 = 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000;
pub const MOD_GAUNTLET: i32 = 2;
pub const MOD_SUICIDE: i32 = 20;
pub const GIB_HEALTH: i32 = -40;
pub const DROP_ANGLE_STEP: f64 = 45.0;
pub const CUBE_SPEED: f64 = 150.0;
pub const CUBE_UP_BASE: f64 = 200.0;
pub const CUBE_UP_SPREAD: f64 = 50.0;
pub const CUBE_UP_OFFSET: f64 = 44.0;
pub const ALMOST_RADIUS: f64 = 200.0;
pub const EXCELLENT_WINDOW: i32 = 3000;
pub const AWARD_TIME: i32 = 2000;
pub const RESPAWN_DELAY: i32 = 1700;
pub const KAMIKAZE_TIMER: i32 = 5000;
pub const CORPSE_MAX_Z: f64 = -8.0;

/// Common death MOD names (23 entries).
pub const COMMON_MOD_NAMES: &[&str] = &[
    "MOD_UNKNOWN",
    "MOD_SHOTGUN",
    "MOD_GAUNTLET",
    "MOD_MACHINEGUN",
    "MOD_GRENADE",
    "MOD_GRENADE_SPLASH",
    "MOD_ROCKET",
    "MOD_ROCKET_SPLASH",
    "MOD_PLASMA",
    "MOD_PLASMA_SPLASH",
    "MOD_RAILGUN",
    "MOD_LIGHTNING",
    "MOD_BFG",
    "MOD_BFG_SPLASH",
    "MOD_WATER",
    "MOD_SLIME",
    "MOD_LAVA",
    "MOD_CRUSH",
    "MOD_TELEFRAG",
    "MOD_FALLING",
    "MOD_SUICIDE",
    "MOD_TARGET_LASER",
    "MOD_TRIGGER_HURT",
];
/// Missionpack MOD names inserted before MOD_GRAPPLE.
pub const MISSIONPACK_MOD_NAMES: &[&str] = &[
    "MOD_NAIL",
    "MOD_CHAINGUN",
    "MOD_PROXIMITY_MINE",
    "MOD_KAMIKAZE",
    "MOD_JUICED",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Obituary name lookup for a means of death in a product.
pub fn mod_name(means_of_death: i32, missionpack: bool) -> Option<&'static str> {
    if (0..COMMON_MOD_NAMES.len() as i32).contains(&means_of_death) {
        return COMMON_MOD_NAMES.get(means_of_death as usize).copied();
    }
    let base = COMMON_MOD_NAMES.len() as i32;
    if missionpack && (base..base + MISSIONPACK_MOD_NAMES.len() as i32).contains(&means_of_death) {
        return MISSIONPACK_MOD_NAMES
            .get((means_of_death - base) as usize)
            .copied();
    }
    let grapple = base
        + if missionpack {
            MISSIONPACK_MOD_NAMES.len() as i32
        } else {
            0
        };
    if means_of_death == grapple {
        return Some("MOD_GRAPPLE");
    }
    None
}

/// Ranking MOD remap under missionpack: grapple codes map to 23/0.
pub fn ranking_mod(means_of_death: i32, missionpack: bool) -> i32 {
    if missionpack && means_of_death >= 23 {
        if means_of_death == 28 {
            23
        } else {
            0
        }
    } else {
        means_of_death
    }
}

/// Drop count from remaining powerup time: max(1, whole seconds).
pub fn drop_count(expires: i32, time: i32) -> i32 {
    (expires.wrapping_sub(time) / 1000).max(1)
}

/// Cube toss up velocity: 200 + crandom * 50.
pub fn cube_up(crandom: f64) -> f64 {
    f(CUBE_UP_BASE + f(crandom * CUBE_UP_SPREAD))
}

/// Almost-capture within radius 200.
pub fn almost_in_range(distance: f64) -> bool {
    distance < ALMOST_RADIUS
}

/// Excellent window: within 3000 ms of the previous kill.
pub fn excellent_due(elapsed: i32) -> bool {
    elapsed < EXCELLENT_WINDOW
}

/// Award expiry time (wrapping).
pub fn award_time(time: i32) -> i32 {
    time.wrapping_add(AWARD_TIME)
}

/// Respawn time after death (wrapping).
pub fn respawn_time(time: i32) -> i32 {
    time.wrapping_add(RESPAWN_DELAY)
}

pub const CLAMPED_HEALTH: i32 = GIB_HEALTH + 1;
pub const MAX_CLIENTS: i32 = 64;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;
pub const GAUNTLET_AWARD: i32 = 0x40;
pub const EXCELLENT_AWARD: i32 = 0x8;
pub const PW_REDFLAG: i32 = 7;
pub const PW_BLUEFLAG: i32 = 8;
pub const PW_NEUTRALFLAG: i32 = 9;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_FREE: i32 = 0;

/// `bodyDie` in `death.ts`: above gib health nothing happens, at or below
/// without gore the health clamps to -39, otherwise the body gibs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BodyDie {
    Keep,
    Clamp,
    Gib,
}

pub fn body_die(health: i32, blood: bool) -> BodyDie {
    if health > GIB_HEALTH {
        BodyDie::Keep
    } else if !blood {
        BodyDie::Clamp
    } else {
        BodyDie::Gib
    }
}

/// `playerDie` gib gate: low health plus gore and a droppable corpse, or
/// suicide regardless of contents.
pub fn gib_on_death(health: i32, nodrop: bool, blood: bool, method: i32) -> bool {
    (health <= GIB_HEALTH && !nodrop && blood) || method == MOD_SUICIDE
}

/// Award flag application: `(eflags & ~AWARD_MASK) | bit`.
pub fn apply_award(eflags: i32, bit: i32) -> i32 {
    (eflags & !AWARD_MASK) | bit
}

/// Kill score in `playerDie` when the attacker is present.
pub fn score_for_kill(attacker_is_self: bool, same_team: bool) -> i32 {
    if attacker_is_self || same_team {
        -1
    } else {
        1
    }
}

/// Next drop angle in `tossClientItems` (`Math.fround(angle + 45)`).
pub fn next_drop_angle(angle: f64) -> f64 {
    f(angle + DROP_ANGLE_STEP)
}

/// `lookAtKiller` dead yaw: integer storage with the QVM range check.
pub fn dead_yaw(yaw: f64) -> i32 {
    if (-2147483648.0..2147483648.0).contains(&yaw) {
        yaw.trunc() as i32
    } else {
        i32::MIN
    }
}

/// Killer clamp in `playerDie`: outside the client range becomes world.
pub fn clamp_killer(killer: i32) -> i32 {
    if killer < 0 || killer >= MAX_CLIENTS {
        ENTITYNUM_WORLD
    } else {
        killer
    }
}

/// `carriedFlag` in `death.ts`: neutral beats red beats blue; the returned
/// flag is the powerup id.
pub fn carried_flag(red: i32, blue: i32, neutral: i32) -> Option<i32> {
    if neutral != 0 {
        Some(PW_NEUTRALFLAG)
    } else if red != 0 {
        Some(PW_REDFLAG)
    } else if blue != 0 {
        Some(PW_BLUEFLAG)
    } else {
        None
    }
}

/// Wrapping milliseconds since a previous kill (excellent window input).
pub fn kill_elapsed(time: i32, last_kill_time: i32) -> i32 {
    time.wrapping_sub(last_kill_time)
}

#[cfg(test)]
mod q3_death_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(CONTENTS_CORPSE, 0x4000000);
        assert_eq!(CONTENTS_TRIGGER, 0x40000000);
        assert_eq!(EF_KAMIKAZE, 0x200);
        assert_eq!(EF_TICKING, 2);
        assert_eq!(EF_NODRAW, 0x80);
        assert_eq!(AWARD_MASK, 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000);
        assert_eq!(MOD_GAUNTLET, 2);
        assert_eq!(MOD_SUICIDE, 20);
        assert_eq!(COMMON_MOD_NAMES.len(), 23);
        assert_eq!(MISSIONPACK_MOD_NAMES.len(), 5);
    }

    #[test]
    fn mod_names() {
        assert_eq!(mod_name(0, false), Some("MOD_UNKNOWN"));
        assert_eq!(mod_name(2, false), Some("MOD_GAUNTLET"));
        assert_eq!(mod_name(20, false), Some("MOD_SUICIDE"));
        assert_eq!(mod_name(22, false), Some("MOD_TRIGGER_HURT"));
        assert_eq!(mod_name(23, false), Some("MOD_GRAPPLE"));
        assert_eq!(mod_name(23, true), Some("MOD_NAIL"));
        assert_eq!(mod_name(24, true), Some("MOD_CHAINGUN"));
        assert_eq!(mod_name(27, true), Some("MOD_JUICED"));
        assert_eq!(mod_name(28, true), Some("MOD_GRAPPLE"));
        assert_eq!(mod_name(99, false), None);
        assert_eq!(ranking_mod(28, true), 23);
        assert_eq!(ranking_mod(25, true), 0);
        assert_eq!(ranking_mod(2, true), 2);
        assert_eq!(ranking_mod(28, false), 28);
    }

    #[test]
    fn death_math() {
        assert_eq!(drop_count(30000, 10000), 20);
        assert_eq!(drop_count(10500, 10000), 1);
        assert_eq!(drop_count(9000, 10000), 1);
        assert_eq!(cube_up(0.5), 225.0);
        assert_eq!(cube_up(-1.0), 150.0);
        assert!(almost_in_range(199.0));
        assert!(!almost_in_range(200.0));
        assert!(excellent_due(2999));
        assert!(!excellent_due(3000));
        assert_eq!(award_time(1000), 3000);
        assert_eq!(respawn_time(1000), 2700);
        assert_eq!(KAMIKAZE_TIMER, 5000);
        assert_eq!(CORPSE_MAX_Z, -8.0);
    }

    #[test]
    fn death_kernels() {
        assert_eq!(body_die(-30, true), BodyDie::Keep);
        assert_eq!(body_die(GIB_HEALTH + 1, true), BodyDie::Keep);
        assert_eq!(body_die(GIB_HEALTH, false), BodyDie::Clamp);
        assert_eq!(body_die(-100, false), BodyDie::Clamp);
        assert_eq!(body_die(GIB_HEALTH, true), BodyDie::Gib);
        assert_eq!(CLAMPED_HEALTH, -39);
        assert!(gib_on_death(GIB_HEALTH, false, true, 0));
        assert!(!gib_on_death(GIB_HEALTH, true, true, 0));
        assert!(!gib_on_death(GIB_HEALTH, false, false, 0));
        assert!(gib_on_death(50, true, false, MOD_SUICIDE));
        assert!(!gib_on_death(50, false, true, 0));
        assert_eq!(apply_award(0x8, GAUNTLET_AWARD), GAUNTLET_AWARD);
        assert_eq!(apply_award(-1, GAUNTLET_AWARD), (-1 & !AWARD_MASK) | GAUNTLET_AWARD);
        assert_eq!(apply_award(0, EXCELLENT_AWARD), EXCELLENT_AWARD);
        assert_eq!(score_for_kill(true, false), -1);
        assert_eq!(score_for_kill(false, true), -1);
        assert_eq!(score_for_kill(false, false), 1);
        assert_eq!(next_drop_angle(45.0), 90.0);
        assert_eq!(dead_yaw(12.9), 12);
        assert_eq!(dead_yaw(-3.2), -3);
        assert_eq!(dead_yaw(3.0e9), i32::MIN);
        assert_eq!(clamp_killer(0), 0);
        assert_eq!(clamp_killer(63), 63);
        assert_eq!(clamp_killer(64), ENTITYNUM_WORLD);
        assert_eq!(clamp_killer(-1), ENTITYNUM_WORLD);
        assert_eq!(carried_flag(1, 1, 1), Some(PW_NEUTRALFLAG));
        assert_eq!(carried_flag(1, 1, 0), Some(PW_REDFLAG));
        assert_eq!(carried_flag(0, 1, 0), Some(PW_BLUEFLAG));
        assert_eq!(carried_flag(0, 0, 0), None);
        assert_eq!(kill_elapsed(5000, 2100), 2900);
        assert!(excellent_due(kill_elapsed(5000, 2100)));
    }
}
