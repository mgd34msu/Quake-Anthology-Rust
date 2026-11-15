// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state presentation kernels. Pure core of
//! `src/content/q3/presentation/player-state.ts` (cg_playerstate.c):
//! ammo scoring, damage kicks, reward stack, and warning thresholds.

pub const LOCAL_SOUND: i32 = 6;
pub const ANNOUNCER: i32 = 7;
pub const AMMO_SLOW_WEIGHT: i32 = 1000;
pub const AMMO_FAST_WEIGHT: i32 = 200;
pub const AMMO_SUFFICIENT: i32 = 5000;
pub const KICK_HEALTH_SCALE: f64 = 40.0;
pub const KICK_MIN: f64 = 5.0;
pub const KICK_MAX: f64 = 10.0;
pub const KICK_DURATION: i32 = 500;
pub const DAMAGE_LANES: i32 = 1;
pub const REWARD_STACK_CAP: i32 = 9;
pub const RANK_TIE: i32 = 0x4000;
pub const EVENT_BACKTRACE: i32 = 16;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Ammo reservoir score across owned weapons, short-circuiting past 5000.
pub fn ammo_score(ammos: &[(i32, bool)]) -> i32 {
    let mut total = 0i32;
    for (ammo, slow) in ammos {
        total = total.wrapping_add(ammo.wrapping_mul(if *slow {
            AMMO_SLOW_WEIGHT
        } else {
            AMMO_FAST_WEIGHT
        }));
        if total >= AMMO_SUFFICIENT {
            return total;
        }
    }
    total
}

/// Damage kick: health-scaled, clamped to [5, 10].
pub fn damage_kick(damage: i32, health: i32) -> f64 {
    let scale = if health < 40 {
        1.0
    } else {
        f(KICK_HEALTH_SCALE / health as f64)
    };
    f(f(damage as f64) * scale).clamp(KICK_MIN, KICK_MAX)
}

/// Damage X/Y clamped into [-1, 1].
pub fn clamp_damage(value: f64) -> f64 {
    value.clamp(-1.0, 1.0)
}

/// Damage kick end time: time + 500.
pub fn kick_end_time(time: i32) -> i32 {
    time.wrapping_add(KICK_DURATION)
}

/// Attackee armor/health packed bytes.
pub fn attackee_packed(armor: i32, health: i32) -> (i32, i32) {
    (armor & 255, health >> 8)
}

/// High-armor hit sound gate.
pub fn high_armor_hit(armor: i32) -> bool {
    armor > 50
}

/// Reward stack full past 9 entries.
pub fn reward_full(stack: i32) -> bool {
    stack >= REWARD_STACK_CAP
}

/// Timelimit warning thresholds in ms (sudden death, 1-minute, 5-minute).
pub fn timelimit_msec(warning: u8, limit_minutes: i32) -> i32 {
    match warning {
        4 => limit_minutes
            .wrapping_add(2)
            .wrapping_mul(60)
            .wrapping_mul(1000),
        2 => (limit_minutes - 1).wrapping_mul(60).wrapping_mul(1000),
        _ => (limit_minutes - 5).wrapping_mul(60).wrapping_mul(1000),
    }
}

/// Fraglimit warning scores (1/2/3 frags remaining).
pub fn fraglimit_score(warning: u8, fraglimit: i32) -> i32 {
    match warning {
        4 => fraglimit - 1,
        2 => fraglimit - 2,
        _ => fraglimit - 3,
    }
}

#[cfg(test)]
mod q3_presentation_player_state_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(LOCAL_SOUND, 6);
        assert_eq!(ANNOUNCER, 7);
        assert_eq!(AMMO_SLOW_WEIGHT, 1000);
        assert_eq!(AMMO_FAST_WEIGHT, 200);
        assert_eq!(AMMO_SUFFICIENT, 5000);
        assert_eq!(KICK_DURATION, 500);
        assert_eq!(REWARD_STACK_CAP, 9);
        assert_eq!(RANK_TIE, 0x4000);
        assert_eq!(EVENT_BACKTRACE, 16);
    }

    #[test]
    fn ammo_and_kicks() {
        assert_eq!(ammo_score(&[(5, true)]), 5000);
        assert_eq!(ammo_score(&[(5, true), (0, false)]), 5000);
        assert_eq!(ammo_score(&[(4, true), (4, false)]), 4800);
        assert_eq!(ammo_score(&[]), 0);
        assert_eq!(damage_kick(10, 100), 5.0);
        assert_eq!(damage_kick(100, 100), 10.0);
        assert_eq!(damage_kick(1, 10), 5.0);
        assert_eq!(clamp_damage(2.5), 1.0);
        assert_eq!(clamp_damage(-2.5), -1.0);
        assert_eq!(clamp_damage(0.5), 0.5);
        assert_eq!(kick_end_time(1000), 1500);
        assert_eq!(attackee_packed(52, 256), (52, 1));
        assert!(high_armor_hit(51));
        assert!(!high_armor_hit(50));
        assert!(!reward_full(8));
        assert!(reward_full(9));
    }

    #[test]
    fn warnings() {
        assert_eq!(timelimit_msec(4, 10), 12 * 60000);
        assert_eq!(timelimit_msec(2, 10), 9 * 60000);
        assert_eq!(timelimit_msec(1, 10), 5 * 60000);
        assert_eq!(fraglimit_score(4, 20), 19);
        assert_eq!(fraglimit_score(2, 20), 18);
        assert_eq!(fraglimit_score(1, 20), 17);
    }
}
