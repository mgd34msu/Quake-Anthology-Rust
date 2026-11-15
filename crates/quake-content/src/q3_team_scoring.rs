// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 team scoring kernels. Pure core of the scoring half of
//! `src/content/q3/team-arena/team.ts` (g_team.c): CTF status remaps,
//! team score sounds, frag/defense/capture bonuses and windows.

pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_FREE: i32 = 0;
pub const AT_BASE: i32 = 0;
pub const TAKEN: i32 = 1;
pub const TAKEN_RED: i32 = 2;
pub const TAKEN_BLUE: i32 = 3;
pub const DROPPED: i32 = 4;
pub const CS_FLAGSTATUS: i32 = 23;
pub const RED_SCORED: i32 = 8;
pub const BLUE_SCORED: i32 = 9;
pub const RED_TOOK_LEAD: i32 = 10;
pub const BLUE_TOOK_LEAD: i32 = 11;
pub const TIED: i32 = 12;
pub const AWARD_TIME: i32 = 2000;
pub const FLAG_SOUND_WINDOW: i32 = 10000;
pub const HURT_CARRIER_WINDOW: i32 = 8000;
pub const ASSIST_WINDOW: i32 = 10000;
pub const DEFENSE_RADIUS: f64 = 1000.0;
pub const FLAG_POWERUP_TIME: i32 = 2147483647;
pub const PRINT_MAX: usize = 1024;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// CTF status remap digit: -1 is the transient NUL byte, TAKEN_RED and
/// TAKEN_BLUE share '*'.
pub fn ctf_status(status: i32) -> char {
    match status {
        -1 => '\0',
        AT_BASE => '0',
        TAKEN => '1',
        TAKEN_RED | TAKEN_BLUE => '*',
        DROPPED => '2',
        _ => '\0',
    }
}

/// Team score sound: TIED on equal, TOOK_LEAD when crossing, else SCORED.
pub fn score_sound(red: i32, blue: i32, team_red: bool, score: i32) -> i32 {
    if team_red {
        if red + score == blue {
            TIED
        } else if red <= blue && red + score > blue {
            RED_TOOK_LEAD
        } else {
            RED_SCORED
        }
    } else if blue + score == red {
        TIED
    } else if blue <= red && blue + score > red {
        BLUE_TOOK_LEAD
    } else {
        BLUE_SCORED
    }
}

/// Award expiry time: time + 2000 (wrapping).
pub fn award_time(time: i32) -> i32 {
    time.wrapping_add(AWARD_TIME)
}

/// Carrier-frag score: flag bonus or squared tokens (missionpack 20, base 2).
pub fn carrier_frag_score(has_flag: bool, tokens: i32, missionpack: bool) -> i32 {
    if has_flag {
        if missionpack {
            20
        } else {
            2
        }
    } else {
        let base = if missionpack { 20 } else { 2 };
        base * tokens * tokens
    }
}

/// Danger-protect score (missionpack 5, base 2).
pub fn danger_score(missionpack: bool) -> i32 {
    if missionpack {
        5
    } else {
        2
    }
}

/// Base-defense score (missionpack 10, base 1).
pub fn base_defense_score(missionpack: bool) -> i32 {
    if missionpack {
        10
    } else {
        1
    }
}

/// Carrier-defense score (missionpack 2, base 1).
pub fn carrier_defense_score(missionpack: bool) -> i32 {
    if missionpack {
        2
    } else {
        1
    }
}

/// Capture score (missionpack 100, base 5).
pub fn capture_score(missionpack: bool) -> i32 {
    if missionpack {
        100
    } else {
        5
    }
}

/// Teammate capture share (missionpack 25, base 0).
pub fn teammate_share(missionpack: bool) -> i32 {
    if missionpack {
        25
    } else {
        0
    }
}

/// Assist bonus from a recent return (missionpack 10, base 1).
pub fn return_assist_score(missionpack: bool) -> i32 {
    if missionpack {
        10
    } else {
        1
    }
}

/// Assist bonus from a recent carrier frag (missionpack 10, base 2).
pub fn frag_assist_score(missionpack: bool) -> i32 {
    if missionpack {
        10
    } else {
        2
    }
}

/// Whether an assist window is still open (strictly newer than now).
pub fn assist_open(stamp: f64, now: f64) -> bool {
    f(stamp + 10000.0) > f(now)
}

/// Whether a hurt-carrier window is still open (< 8000 ms).
pub fn hurt_open(stamp: f64, now: f64) -> bool {
    f(f(now) - stamp) < 8000.0
}

/// Print message: cut at the first NUL, replace quotes, cap at 1024.
pub fn print_message(text: &str) -> String {
    let end = text.find('\0').unwrap_or(text.len());
    let message: String = text[..end]
        .chars()
        .map(|c| if c == '"' { '\'' } else { c })
        .collect();
    message.chars().take(PRINT_MAX).collect()
}

#[cfg(test)]
mod q3_team_scoring_tests {
    use super::*;

    #[test]
    fn status_and_sounds() {
        assert_eq!(CS_FLAGSTATUS, 23);
        assert_eq!(ctf_status(-1), '\0');
        assert_eq!(ctf_status(AT_BASE), '0');
        assert_eq!(ctf_status(TAKEN), '1');
        assert_eq!(ctf_status(TAKEN_RED), '*');
        assert_eq!(ctf_status(TAKEN_BLUE), '*');
        assert_eq!(ctf_status(DROPPED), '2');
        assert_eq!(score_sound(5, 5, true, 1), RED_TOOK_LEAD);
        assert_eq!(score_sound(4, 5, true, 1), TIED);
        assert_eq!(score_sound(0, 5, true, 1), RED_SCORED);
        assert_eq!(score_sound(5, 4, false, 2), BLUE_TOOK_LEAD);
        assert_eq!(score_sound(5, 4, false, 1), TIED);
        assert_eq!(score_sound(5, 4, false, 0), BLUE_SCORED);
        assert_eq!(award_time(1000), 3000);
    }

    #[test]
    fn bonuses_and_windows() {
        assert_eq!(carrier_frag_score(true, 0, true), 20);
        assert_eq!(carrier_frag_score(true, 9, false), 2);
        assert_eq!(carrier_frag_score(false, 3, true), 180);
        assert_eq!(carrier_frag_score(false, 3, false), 18);
        assert_eq!(danger_score(true), 5);
        assert_eq!(danger_score(false), 2);
        assert_eq!(base_defense_score(true), 10);
        assert_eq!(base_defense_score(false), 1);
        assert_eq!(carrier_defense_score(true), 2);
        assert_eq!(capture_score(true), 100);
        assert_eq!(capture_score(false), 5);
        assert_eq!(teammate_share(true), 25);
        assert_eq!(teammate_share(false), 0);
        assert_eq!(return_assist_score(false), 1);
        assert_eq!(frag_assist_score(false), 2);
        assert!(assist_open(1000.0, 5000.0));
        assert!(!assist_open(1000.0, 11000.0));
        assert!(!assist_open(1000.0, 11001.0));
        assert!(hurt_open(1000.0, 5000.0));
        assert!(!hurt_open(1000.0, 9000.0));
        assert_eq!(DEFENSE_RADIUS, 1000.0);
        assert_eq!(FLAG_SOUND_WINDOW, 10000);
        assert_eq!(FLAG_POWERUP_TIME, 2147483647);
    }

    #[test]
    fn messages() {
        assert_eq!(print_message("hello\n"), "hello\n");
        assert_eq!(print_message("a\"b\0cut"), "a'b");
        let long = "y".repeat(2000);
        assert_eq!(print_message(&long).len(), 1024);
    }
}
