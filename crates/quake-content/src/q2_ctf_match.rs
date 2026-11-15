// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF match kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/match.ts`: ghost codes, elections,
//! ready gating, capture limits, and admin settings.

/// Ghost code base and range.
pub const GHOST_BASE: i32 = 10000;
pub const GHOST_SPAN: i32 = 90000;
/// Election duration.
pub const ELECTION_DURATION: f64 = 20.0;
/// Match respawn stagger.
pub const RESPAWN_STAGGER: i32 = 30;
pub const RESPAWN_DIVISOR: f64 = 10.0;
/// Match respawn base.
pub const RESPAWN_BASE: f64 = 1.0;
/// DM flags: weaponsStay 4, instantItems 16, quadDrop 16384.
pub const DM_WEAPONS_STAY: i32 = 4;
pub const DM_INSTANT_ITEMS: i32 = 16;
pub const DM_QUAD_DROP: i32 = 16384;

/// Ghost code from a random roll.
pub fn ghost_code(random: f64) -> i32 {
    GHOST_BASE + ((random * GHOST_SPAN as f64).floor() as i32)
}

/// Ghost code probe past collisions.
pub fn ghost_probe(code: i32) -> i32 {
    GHOST_BASE + ((code - 9999) % GHOST_SPAN)
}

/// Vote threshold: max(1, trunc(count * percentage / 100)).
pub fn election_needed(count: usize, percentage: i32) -> i32 {
    ((count as i64 * percentage as i64) / 100).max(1) as i32
}

/// Election deadline.
pub fn election_deadline(now: f64) -> f64 {
    now + ELECTION_DURATION
}

/// Election eligibility: no live election, percentage > 0, at least 2.
pub fn election_eligible(live: bool, percentage: i32, count: usize) -> bool {
    !live && percentage > 0 && count >= 2
}

/// All-ready gate: every participant ready and both teams present.
pub fn all_ready_gate(all_ready: bool, has_red: bool, has_blue: bool) -> bool {
    all_ready && has_red && has_blue
}

/// Readiness transition: ready locks during play; unready only pregame.
pub fn ready_transition(ready: bool, phase: &str, current: bool) -> Option<bool> {
    if ready && phase != "setup" {
        return None;
    }
    if !ready && phase != "setup" && phase != "pregame" {
        return None;
    }
    if current == ready {
        return None;
    }
    Some(ready)
}

/// Match respawn deadline.
pub fn match_respawn(now: f64, random: f64) -> f64 {
    now + RESPAWN_BASE + (random * RESPAWN_STAGGER as f64).floor() as i32 as f64 / RESPAWN_DIVISOR
}

/// Setup time: now + setup minutes in seconds.
pub fn setup_time(now: f64, setup_minutes: f64) -> f64 {
    now + setup_minutes * 60.0
}

/// Pregame time: now + start seconds.
pub fn pregame_time(now: f64, start_seconds: f64) -> f64 {
    now + start_seconds
}

/// Capture-limit check on the none phase.
pub fn capture_limit_hit(team1: i32, team2: i32, limit: i32) -> bool {
    limit > 0 && team1.max(team2) >= limit
}

/// Winner difference: captures first, then points.
pub fn win_difference(captures: i32, points: i32) -> i32 {
    if captures != 0 {
        captures
    } else {
        points
    }
}

/// Configure durations must be finite and positive.
pub fn valid_duration(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Admin dmflags composition.
pub fn admin_flags(current: i32, weapons_stay: bool, instant_items: bool, quad_drop: bool) -> i32 {
    (current & !(DM_WEAPONS_STAY | DM_INSTANT_ITEMS | DM_QUAD_DROP))
        | (if weapons_stay { DM_WEAPONS_STAY } else { 0 })
        | (if instant_items { DM_INSTANT_ITEMS } else { 0 })
        | (if quad_drop { DM_QUAD_DROP } else { 0 })
}

/// Clock text mm:ss.
pub fn clock_text(remaining: i64) -> String {
    let minutes = remaining / 60;
    let seconds = remaining % 60;
    format!("{minutes:>02}:{seconds:>02}")
}

/// Setup status text.
pub fn setup_status(clock: &str, competition: i32, waiting: usize) -> String {
    if competition < 3 {
        format!("{clock} SETUP: {waiting} not ready")
    } else {
        format!("SETUP: {waiting} not ready")
    }
}

/// Boot target slot from a user string.
pub fn boot_slot(number: &str) -> Option<i32> {
    if number.chars().all(|c| c.is_ascii_digit()) && !number.is_empty() {
        number.parse::<i32>().ok().map(|value| value - 1)
    } else {
        None
    }
}

#[cfg(test)]
mod q2_ctf_match_tests {
    use super::*;

    #[test]
    fn ghosts_and_elections() {
        assert_eq!(ghost_code(0.0), 10000);
        assert_eq!(ghost_code(0.999), 10000 + 89910);
        assert_eq!(GHOST_SPAN, 90000);
        assert_eq!(election_needed(4, 50), 2);
        assert_eq!(election_needed(3, 30), 1);
        assert_eq!(election_needed(2, 99), 1);
        assert!(election_eligible(false, 50, 4));
        assert!(!election_eligible(true, 50, 4));
        assert!(!election_eligible(false, 0, 4));
        assert!(!election_eligible(false, 50, 1));
        assert_eq!(election_deadline(100.0), 120.0);
    }

    #[test]
    fn phases_and_limits() {
        assert!(all_ready_gate(true, true, true));
        assert!(!all_ready_gate(true, true, false));
        assert_eq!(ready_transition(true, "setup", false), Some(true));
        assert_eq!(ready_transition(true, "game", false), None);
        assert_eq!(ready_transition(false, "game", true), None);
        assert_eq!(ready_transition(false, "pregame", true), Some(false));
        assert!(capture_limit_hit(5, 3, 5));
        assert!(!capture_limit_hit(5, 3, 0));
        assert!(!capture_limit_hit(4, 3, 5));
        assert_eq!(win_difference(2, -5), 2);
        assert_eq!(win_difference(0, -5), -5);
        assert!(valid_duration(5.0));
        assert!(!valid_duration(0.0));
        assert!(!valid_duration(-1.0));
        assert!(!valid_duration(f64::INFINITY));
        assert_eq!(admin_flags(0, true, false, true), 4 | 16384);
        assert_eq!(
            admin_flags(0xffff, false, true, false),
            0xffffu32 as i32 & !(4 | 16 | 16384) | 16
        );
        assert_eq!(clock_text(125), "02:05");
        assert_eq!(setup_status("05:00", 2, 3), "05:00 SETUP: 3 not ready");
        assert_eq!(setup_status("05:00", 3, 3), "SETUP: 3 not ready");
        assert_eq!(boot_slot("3"), Some(2));
        assert_eq!(boot_slot("x"), None);
        assert_eq!(match_respawn(10.0, 0.5), 12.5);
        assert_eq!(setup_time(0.0, 5.0), 300.0);
        assert_eq!(pregame_time(0.0, 30.0), 30.0);
    }
}
