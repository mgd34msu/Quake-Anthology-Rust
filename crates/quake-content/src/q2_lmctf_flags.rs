// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF flag kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/flags.ts`: home checks, frame
//! waves, assist windows, and defense points.

/// At-home distance.
pub const AT_HOME_DISTANCE: f64 = 32.0;
/// Wave return seconds.
pub const RETURN_SECONDS: f64 = 30.0;
/// Stolen sound throttle.
pub const STOLEN_THROTTLE: f64 = 8.0;
/// Wave sound volume.
pub const WAVE_VOLUME: f64 = 0.8;
/// Pickup sound volume.
pub const PICKUP_VOLUME: f64 = 0.7;
/// Flag capacity.
pub const FLAG_CAPACITY: i32 = 32767;
/// Flag frame base.
pub const FLAG_FRAME_BASE: i32 = 173;
/// Flag frame cycle.
pub const FLAG_FRAME_CYCLE: i32 = 16;
/// Suppress-spawn flag.
pub const SUPPRESS_FLAG: i32 = 256;
/// Suppress removal radius.
pub const SUPPRESS_RADIUS: f64 = 256.0;
/// Capture score.
pub const SCORE_CAPTURE: i32 = 5;
/// Return score / assist score.
pub const SCORE_RETURN: i32 = 1;
/// Team bonus base.
pub const BONUS_BASE: i32 = 10;
/// Bonus scaling flag.
pub const BONUS_FLAG: i32 = 512;
/// Assist windows: kill-carrier 6, return 3, defend 2 (return assist 6).
pub const ASSIST_KILL_WINDOW: f64 = 6.0;
pub const ASSIST_RETURN_WINDOW: f64 = 3.0;
pub const ASSIST_DEFEND_WINDOW: f64 = 2.0;
/// Defense radii: flag 800, base 600, flag-body 400, carrier 500.
pub const DEF_FLAG_RADIUS: f64 = 800.0;
pub const DEF_BASE_RADIUS: f64 = 600.0;
pub const DEF_FLAG_BODY_RADIUS: f64 = 400.0;
pub const DEF_CARRIER_RADIUS: f64 = 500.0;
/// Carrier-defense aggression window.
pub const DEF_AGGRESSION_WINDOW: f64 = 2.0;
/// Defense points: flag 2, base 1, carrier 3 (aggressive) / 2 (near).
pub const POINTS_FLAG_DEF: i32 = 2;
pub const POINTS_BASE_DEF: i32 = 1;
pub const POINTS_CARRIER_AGGRO: i32 = 3;
pub const POINTS_CARRIER_NEAR: i32 = 2;
pub const POINTS_CARRIER_FRAG: i32 = 2;

/// At home: distance from pos1 <= 32.
pub fn at_home(distance: f64) -> bool {
    distance <= AT_HOME_DISTANCE
}

/// Flag state: base at home and solid, taken solid-none, else dropped.
pub fn flag_state(at_home_flag: bool, solid_none: bool, null_flag: bool) -> &'static str {
    if null_flag || (at_home_flag && !solid_none) {
        "base"
    } else if solid_none {
        "taken"
    } else {
        "dropped"
    }
}

/// Wave frame: 173 + ((frame - 172) % 16).
pub fn wave_frame(frame: i32) -> i32 {
    FLAG_FRAME_BASE + ((frame - 172) % FLAG_FRAME_CYCLE)
}

/// Return due: timestamped and past 30s with an inactive/no owner.
pub fn return_due(timestamp: f64, now: f64) -> bool {
    timestamp != 0.0 && now > timestamp + RETURN_SECONDS
}

/// Stolen sound due.
pub fn stolen_due(last: f64, now: f64) -> bool {
    now > last + STOLEN_THROTTLE
}

/// Assist due within a window.
pub fn assist_due(event: f64, now: f64, window: f64) -> bool {
    now < event + window
}

/// Team bonus: 10 scaled by enemies/allies with the bonus flag.
pub fn team_bonus(allies: i32, enemies: i32, scaling: bool) -> i32 {
    if scaling {
        ((BONUS_BASE as i64 * enemies as i64) / allies as i64) as i32
    } else {
        BONUS_BASE
    }
}

/// Defense near check.
pub fn defense_near(distance: f64, radius: f64) -> bool {
    distance < radius
}

/// Carrier-defense points: aggressive 3, near 2.
pub fn carrier_defense_points(aggressive: bool) -> i32 {
    if aggressive {
        POINTS_CARRIER_AGGRO
    } else {
        POINTS_CARRIER_NEAR
    }
}

/// Flag spawn suppress radius.
pub fn suppress_in(radius_ok: bool) -> bool {
    radius_ok
}

#[cfg(test)]
mod q2_lmctf_flags_tests {
    use super::*;

    #[test]
    fn home_and_wave() {
        assert!(at_home(32.0));
        assert!(!at_home(33.0));
        assert_eq!(flag_state(true, false, false), "base");
        assert_eq!(flag_state(false, true, false), "taken");
        assert_eq!(flag_state(false, false, false), "dropped");
        assert_eq!(flag_state(false, false, true), "base");
        assert_eq!(wave_frame(173), 174);
        assert_eq!(wave_frame(188), 173);
        assert!(return_due(10.0, 41.0));
        assert!(!return_due(10.0, 40.0));
        assert!(!return_due(0.0, 100.0));
        assert!(stolen_due(10.0, 19.0));
        assert!(!stolen_due(10.0, 18.0));
    }

    #[test]
    fn assists_and_defense() {
        assert!(assist_due(10.0, 15.0, ASSIST_KILL_WINDOW));
        assert!(!assist_due(10.0, 17.0, ASSIST_KILL_WINDOW));
        assert!(assist_due(10.0, 12.5, ASSIST_RETURN_WINDOW));
        assert_eq!(team_bonus(4, 4, false), 10);
        assert_eq!(team_bonus(4, 8, true), 20);
        assert_eq!(team_bonus(8, 4, true), 5);
        assert!(defense_near(799.0, DEF_FLAG_RADIUS));
        assert!(!defense_near(800.0, DEF_FLAG_RADIUS));
        assert_eq!(carrier_defense_points(true), 3);
        assert_eq!(carrier_defense_points(false), 2);
        assert_eq!(SCORE_CAPTURE, 5);
        assert_eq!(SCORE_RETURN, 1);
        assert_eq!(BONUS_FLAG, 512);
        assert_eq!(FLAG_CAPACITY, 32767);
        assert_eq!(WAVE_VOLUME, 0.8);
    }
}
