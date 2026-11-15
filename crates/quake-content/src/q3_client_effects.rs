// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client effects kernels. Pure core of
//! `src/content/q3/team-arena/client-effects.ts` (g_active.c): damage
//! feedback, water/air timers, ammo regeneration rules, and regen/decay.

pub const CONTENTS_LAVA: i32 = 8;
pub const CONTENTS_SLIME: i32 = 16;
pub const EF_TICKING: i32 = 2;
pub const EF_CONNECTION: i32 = 0x2000;
pub const EF_PLAYER_EVENT: i32 = 0x10;
pub const CHAN_VOICE: i32 = 3;
pub const DAMAGE_FEEDBACK_CAP: i32 = 255;
pub const PAIN_DEBOUNCE: i32 = 700;
pub const AIR_OUT_TIME: i32 = 12000;
pub const AIR_OUT_SUIT: i32 = 10000;
pub const AIR_OUT_PULSE: i32 = 1000;
pub const DROWN_DAMAGE_CAP: i32 = 15;
pub const DROWN_DAMAGE_STEP: i32 = 2;
pub const DROWN_DEBOUNCE: i32 = 200;
pub const LAVA_DAMAGE: i32 = 30;
pub const SLIME_DAMAGE: i32 = 10;
pub const CONNECTION_TIMEOUT: i32 = 1000;
pub const REGEN_RATE: i32 = 15;
pub const REGEN_SLOW_RATE: i32 = 5;
pub const REGEN_CAP_FACTOR: f64 = 1.1;
pub const SPEED_SCOUT: f64 = 1.5;
pub const SPEED_HASTE: f64 = 1.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmmoRule {
    pub weapon: i32,
    pub max: i32,
    pub increment: i32,
    pub time: i32,
}

/// Original ammo-regeneration rules (weapon, max, increment, time ms).
pub const AMMO_REGEN_RULES: &[AmmoRule] = &[
    AmmoRule {
        weapon: 2,
        max: 50,
        increment: 4,
        time: 1000,
    },
    AmmoRule {
        weapon: 3,
        max: 10,
        increment: 1,
        time: 1500,
    },
    AmmoRule {
        weapon: 4,
        max: 10,
        increment: 1,
        time: 2000,
    },
    AmmoRule {
        weapon: 5,
        max: 10,
        increment: 1,
        time: 1750,
    },
    AmmoRule {
        weapon: 6,
        max: 50,
        increment: 5,
        time: 1500,
    },
    AmmoRule {
        weapon: 7,
        max: 10,
        increment: 1,
        time: 1750,
    },
    AmmoRule {
        weapon: 8,
        max: 50,
        increment: 5,
        time: 1500,
    },
    AmmoRule {
        weapon: 9,
        max: 10,
        increment: 1,
        time: 4000,
    },
    AmmoRule {
        weapon: 11,
        max: 10,
        increment: 1,
        time: 1250,
    },
    AmmoRule {
        weapon: 12,
        max: 5,
        increment: 1,
        time: 2000,
    },
    AmmoRule {
        weapon: 13,
        max: 100,
        increment: 5,
        time: 1000,
    },
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Damage feedback count: blood + armor capped at 255.
pub fn damage_feedback(blood: f64, armor: f64) -> i32 {
    let count = f(blood + armor) as i32;
    count.min(DAMAGE_FEEDBACK_CAP)
}

/// Damage direction byte from an angle: trunc((angle / 360) * 256).
pub fn damage_byte(angle_degrees: f64) -> i32 {
    f(f(angle_degrees / 360.0) * 256.0) as i32
}

/// Drown ramp: min(15, damage + 2).
pub fn drown_damage(damage: i32) -> i32 {
    (damage + DROWN_DAMAGE_STEP).min(DROWN_DAMAGE_CAP)
}

/// Hazard damage per water level (lava 30, slime 10).
pub fn hazard_damage(lava: bool, waterlevel: i32) -> i32 {
    if lava {
        LAVA_DAMAGE * waterlevel
    } else {
        SLIME_DAMAGE * waterlevel
    }
}

/// Ammo rule lookup by weapon.
pub fn ammo_rule(weapon: i32) -> Option<AmmoRule> {
    AMMO_REGEN_RULES
        .iter()
        .find(|rule| rule.weapon == weapon)
        .copied()
}

/// One ammo-regen step: full ammo resets the timer, otherwise accumulate
/// msec and grant increments per whole rule period.
pub fn step_ammo_regen(
    rule: &AmmoRule,
    count: i32,
    milliseconds: i32,
    msec: i32,
) -> (i32, Option<i32>) {
    let mut elapsed = milliseconds.wrapping_add(msec);
    if count >= rule.max {
        elapsed = 0;
    }
    if elapsed < rule.time {
        return (elapsed, None);
    }
    while elapsed >= rule.time {
        elapsed -= rule.time;
    }
    (elapsed, Some((count + rule.increment).min(rule.max)))
}

/// Regen cap: max health scaled by 1.1 (float32 chained).
pub fn regen_cap(max_health: i32) -> i32 {
    f(f(max_health as f64) * f(REGEN_CAP_FACTOR)) as i32
}

/// Speed multiplier: scout 1.5 wins, then haste 1.3, else 1.
pub fn speed_multiplier(scout: bool, haste: bool) -> f64 {
    if scout {
        SPEED_SCOUT
    } else if haste {
        SPEED_HASTE
    } else {
        1.0
    }
}

#[cfg(test)]
mod q3_client_effects_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(CONTENTS_LAVA, 8);
        assert_eq!(CONTENTS_SLIME, 16);
        assert_eq!(EF_TICKING, 2);
        assert_eq!(EF_CONNECTION, 0x2000);
        assert_eq!(EF_PLAYER_EVENT, 0x10);
        assert_eq!(CHAN_VOICE, 3);
        assert_eq!(DAMAGE_FEEDBACK_CAP, 255);
        assert_eq!(PAIN_DEBOUNCE, 700);
        assert_eq!(AIR_OUT_TIME, 12000);
        assert_eq!(AIR_OUT_SUIT, 10000);
        assert_eq!(AMMO_REGEN_RULES.len(), 11);
    }

    #[test]
    fn feedback() {
        assert_eq!(damage_feedback(100.0, 50.0), 150);
        assert_eq!(damage_feedback(300.0, 100.0), 255);
        assert_eq!(damage_feedback(0.0, 0.0), 0);
        assert_eq!(damage_byte(90.0), 64);
        assert_eq!(damage_byte(180.0), 128);
        assert_eq!(damage_byte(0.0), 0);
        assert_eq!(drown_damage(2), 4);
        assert_eq!(drown_damage(14), 15);
        assert_eq!(drown_damage(20), 15);
        assert_eq!(hazard_damage(true, 3), 90);
        assert_eq!(hazard_damage(false, 2), 20);
    }

    #[test]
    fn regen_rules() {
        assert_eq!(
            ammo_rule(2),
            Some(AmmoRule {
                weapon: 2,
                max: 50,
                increment: 4,
                time: 1000
            })
        );
        assert_eq!(
            ammo_rule(13),
            Some(AmmoRule {
                weapon: 13,
                max: 100,
                increment: 5,
                time: 1000
            })
        );
        assert_eq!(ammo_rule(1), None);
        let rule = ammo_rule(3).unwrap();
        assert_eq!(step_ammo_regen(&rule, 5, 0, 500), (500, None));
        assert_eq!(step_ammo_regen(&rule, 5, 1000, 600), (100, Some(6)));
        assert_eq!(step_ammo_regen(&rule, 10, 900, 900), (0, None));
        assert_eq!(step_ammo_regen(&rule, 9, 1400, 200), (100, Some(10)));
        assert_eq!(regen_cap(100), 110);
        assert_eq!(speed_multiplier(true, true), 1.5);
        assert_eq!(speed_multiplier(false, true), 1.3);
        assert_eq!(speed_multiplier(false, false), 1.0);
        assert_eq!(REGEN_RATE, 15);
        assert_eq!(REGEN_SLOW_RATE, 5);
        assert_eq!(CONNECTION_TIMEOUT, 1000);
    }
}
