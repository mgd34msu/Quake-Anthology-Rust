// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 personal portal kernels. Pure core of
//! `src/content/q3/base/game/personal-portal.ts`: portal constants,
//! classnames, lifetimes, and carried-flag ordering.

pub const CONTENTS_CORPSE: i32 = 0x400_0000;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const MOD_TELEFRAG: i32 = 18;
pub const PORTAL_HEALTH: i32 = 200;
pub const PORTAL_ENABLE_DELAY: i32 = 1000;
pub const PORTAL_LIFETIME: i32 = 120_000;
pub const PORTAL_DESTINATION: &str = "hi_portal destination";
pub const PORTAL_SOURCE: &str = "hi_portal source";
pub const PW_NEUTRALFLAG: i32 = 9;
pub const PW_REDFLAG: i32 = 7;
pub const PW_BLUEFLAG: i32 = 8;
pub const PW_NONE: i32 = 0;
pub const TELEFRAG_DAMAGE: i32 = 100_000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Portal expiry: time + lifetime (wrapping).
pub fn portal_expiry(time: i32) -> i32 {
    time.wrapping_add(PORTAL_LIFETIME)
}

/// Portal enable time: time + delay (wrapping).
pub fn portal_enable_time(time: i32) -> i32 {
    time.wrapping_add(PORTAL_ENABLE_DELAY)
}

/// Portal sequence increment (wrapping).
pub fn next_sequence(sequence: i32) -> i32 {
    sequence.wrapping_add(1)
}

/// Carried flag powerup priority: neutral, red, blue.
pub fn carried_flag(neutral: bool, red: bool, blue: bool) -> i32 {
    if neutral {
        PW_NEUTRALFLAG
    } else if red {
        PW_REDFLAG
    } else if blue {
        PW_BLUEFLAG
    } else {
        PW_NONE
    }
}

/// Destination contents: corpse; source adds trigger.
pub fn destination_contents() -> i32 {
    CONTENTS_CORPSE
}
pub fn source_contents() -> i32 {
    CONTENTS_CORPSE | CONTENTS_TRIGGER
}
