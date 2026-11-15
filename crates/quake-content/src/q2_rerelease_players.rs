// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease player kernels. Pure core of
//! `src/content/q2/rerelease/players.ts`: userinfo parsing, coop lives,
//! cloak alpha, and respawn timing.

/// Userinfo slice cap.
pub const USERINFO_CAP: usize = 2047;
/// Name slice cap.
pub const NAME_CAP: usize = 31;
/// FOV clamp.
pub const FOV_MIN: i32 = 1;
pub const FOV_MAX: i32 = 160;
/// Hand clamp.
pub const HAND_MAX: i32 = 2;
/// Autoswitch clamp.
pub const AUTOSWITCH_MAX: i32 = 3;
/// Carry flags preserved across death.
pub const CARRY_FLAGS: i32 = 16 | 32 | 4096 | 0x400000 | 0x40000000;
/// Tracker death means.
pub const TRACKER_MEANS: i32 = 51;
/// Tracker death health.
pub const TRACKER_HEALTH: i32 = -100;
/// Tracker death bonus damage.
pub const TRACKER_DAMAGE: i32 = 400;
/// Nuke gib threshold.
pub const NUKE_GIB: i32 = -80;
/// Nuke gib flag.
pub const NUKE_FLAG: i32 = 0x10000;
/// Coop restart delay.
pub const COOP_RESTART_DELAY: f64 = 5.0;
/// Coop respawn delay.
pub const COOP_RESPAWN_DELAY: f64 = 3.0;
/// Weapon firing record window.
pub const FIRING_WINDOW: f64 = 2.5;
/// Invisibility fade divisor.
pub const INVIS_FADE_DIVISOR: f64 = 2.0;
/// Screen blend offset.
pub const BLEND_OFFSET: f64 = 0.3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Userinfo slice to the cap.
pub fn userinfo_slice(source: &str) -> String {
    source.chars().take(USERINFO_CAP).collect()
}

/// Name slice to the cap (falling back to badinfo when empty).
pub fn name_slice(name: &str) -> String {
    let sliced: String = name.chars().take(NAME_CAP).collect();
    if sliced.is_empty() {
        "badinfo".to_string()
    } else {
        sliced
    }
}

/// FOV clamp 1..160, NaN/0 -> 0 clamped to 1.
pub fn fov(value: i32) -> i32 {
    value.clamp(FOV_MIN, FOV_MAX)
}

/// Hand: 1 left, 2 center, else right.
pub fn hand(value: i32) -> &'static str {
    match value.clamp(0, HAND_MAX) {
        1 => "left",
        2 => "center",
        _ => "right",
    }
}

/// Autoswitch: 1..3 passthrough, else 0.
pub fn autoswitch(value: i32) -> i32 {
    let clamped = value.clamp(0, AUTOSWITCH_MAX);
    if (1..=3).contains(&clamped) {
        clamped
    } else {
        0
    }
}

/// Display name: server-flagged names keep the userinfo name.
pub fn display_name(name: &str, slot: i32, server_flagged: bool) -> String {
    if server_flagged {
        name.to_string()
    } else {
        format!("##P{slot}")
    }
}

/// Initial coop lives: coopNumLives + 1.
pub fn initial_lives(coop_num_lives: i32) -> i32 {
    coop_num_lives + 1
}

/// Cloak alpha: 0 past the fade, else 0.1..1 over 2s.
pub fn cloak_alpha(invisibility_until: f64, fade_until: f64, now: f64) -> Option<f64> {
    if invisibility_until <= now {
        None
    } else if fade_until <= now {
        Some(0.0)
    } else {
        Some(((fade_until - now) / INVIS_FADE_DIVISOR).clamp(0.1, 1.0))
    }
}

/// Screen blend alpha: 1 - (until - now - 0.3) clipped 0..1.
pub fn screen_blend(until: f64, now: f64) -> f64 {
    (1.0 - (until - now - BLEND_OFFSET)).clamp(0.0, 1.0)
}

/// Bob move rate by speed.
pub fn bob_move(frame: f64, speed: f64) -> f64 {
    frame
        / if speed > 210.0 {
            0.4
        } else if speed > 100.0 {
            0.8
        } else {
            1.6
        }
}

/// Carry flags mask.
pub fn carry_flags(flags: i32) -> i32 {
    flags & CARRY_FLAGS
}

/// Nuke gib flag grant.
pub fn nuke_gib(means: i32, health: i32) -> bool {
    means == 47 && health < NUKE_GIB
}

/// Coop restart deadline.
pub fn coop_restart_time(now: f64) -> f64 {
    now + COOP_RESTART_DELAY
}

/// Coop respawn deadline.
pub fn coop_respawn_time(now: f64) -> f64 {
    now + COOP_RESPAWN_DELAY
}

#[cfg(test)]
mod q2_rerelease_players_tests {
    use super::*;

    #[test]
    fn userinfo() {
        assert_eq!(USERINFO_CAP, 2047);
        assert_eq!(name_slice(""), "badinfo");
        assert_eq!(name_slice(&"x".repeat(50)).len(), 31);
        assert_eq!(fov(0), 1);
        assert_eq!(fov(90), 90);
        assert_eq!(fov(200), 160);
        assert_eq!(hand(1), "left");
        assert_eq!(hand(2), "center");
        assert_eq!(hand(0), "right");
        assert_eq!(hand(9), "center");
        assert_eq!(autoswitch(2), 2);
        assert_eq!(autoswitch(0), 0);
        assert_eq!(display_name("bob", 3, true), "bob");
        assert_eq!(display_name("bob", 3, false), "##P3");
    }

    #[test]
    fn lives_and_alpha() {
        assert_eq!(initial_lives(3), 4);
        assert_eq!(cloak_alpha(0.0, 0.0, 5.0), None);
        assert_eq!(cloak_alpha(10.0, 4.0, 5.0), Some(0.0));
        assert_eq!(cloak_alpha(10.0, 6.0, 5.0), Some(0.5));
        assert_eq!(screen_blend(10.0, 5.0), 0.0);
        assert!((bob_move(1.6, 300.0) - 4.0).abs() < 1e-9);
        assert!((bob_move(0.8, 150.0) - 1.0).abs() < 1e-9);
        assert!((bob_move(1.6, 50.0) - 1.0).abs() < 1e-9);
        assert_eq!(carry_flags(-1), CARRY_FLAGS);
        assert_eq!(carry_flags(0), 0);
        assert!(nuke_gib(47, -100));
        assert!(!nuke_gib(47, -80));
        assert!(!nuke_gib(21, -100));
        assert_eq!(TRACKER_HEALTH, -100);
        assert_eq!(coop_restart_time(10.0), 15.0);
        assert_eq!(coop_respawn_time(10.0), 13.0);
    }
}
