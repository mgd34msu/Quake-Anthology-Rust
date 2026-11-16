// NEEDS-LIB-REGISTRATION: pub mod q3_rankings; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 ranking report metadata and frame rules.
//!
//! Ports the pure metadata of `src/app/bootstrap/q3-rankings.ts`:
//! the `gameOver` report key tables and the `frame` timelimit
//! clamp. The report-ring / lifecycle wiring (the
//! `ApplicationQ3Rankings` class) stays behind the ranking
//! service; the game-id / cvar kernels are in `scores.rs`.

/// Report key sent to each peer already active when a player joins.
pub const RANK_JOIN_REPORT_KEY: i64 = 1210000002;

/// String keys submitted at game over: `(cvar name, report key)`.
pub const RANK_GAMEOVER_STRING_KEYS: [(&str, i64); 4] = [
    ("sv_hostname", 1000010000),
    ("mapname", 1000010001),
    ("fs_game", 1000010002),
    ("version", 1000010011),
];

/// Integer keys submitted at game over: `(cvar name, report key)`.
pub const RANK_GAMEOVER_INTEGER_KEYS: [(&str, i64); 8] = [
    ("g_gametype", 1010010003),
    ("fraglimit", 1010010004),
    ("timelimit", 1010010005),
    ("sv_maxclients", 1010010006),
    ("sv_maxRate", 1010010007),
    ("sv_minPing", 1010010008),
    ("sv_maxPing", 1010010009),
    ("dedicated", 1010010010),
];

/// `frame` timelimit clamp: when both limits are unset, force 1000.
pub fn ranking_timelimit(fraglimit: i64, timelimit: i64) -> i64 {
    if (fraglimit == 0 || fraglimit > 100) && (timelimit == 0 || timelimit > 1000) {
        1000
    } else {
        timelimit
    }
}

/// Weapon time submitted on a weapon switch, in whole seconds.
pub fn ranking_weapon_time_seconds(now_ms: i64, since_ms: i64) -> i64 {
    (now_ms - since_ms) / 1000
}
