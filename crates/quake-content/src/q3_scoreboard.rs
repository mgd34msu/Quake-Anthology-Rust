// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 scoreboard kernels. Pure core of
//! `src/content/q3/presentation/scoreboard.ts` (cg_scoreboard.c): layout
//! grid, rank highlight colors, and team-lead text rules.

pub const HEADER: i32 = 86;
pub const TOP: i32 = 118;
pub const NORMAL_HEIGHT: i32 = 40;
pub const INTER_HEIGHT: i32 = 16;
pub const MAX_NORMAL: i32 = 7;
pub const MAX_INTER: i32 = 17;
pub const ICON_X: i32 = 80;
pub const HEAD_X: i32 = 112;
pub const HIGHLIGHT_X: i32 = 176;
pub const HIGHLIGHT_WIDTH: i32 = 512;
pub const HIGHLIGHT_HEIGHT: i32 = 17;
pub const HIGHLIGHT_ALPHA: f64 = 0.7;
pub const TEAM_BG_ALPHA: f64 = 0.33;
pub const DEFERRED_LOAD_AFTER: i32 = 10;
pub const TOURNEY_REQUEST_INTERVAL: i32 = 2000;
pub const GT_TEAM: i32 = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Compact layout when scores exceed the normal row count.
pub fn compact_layout(num_scores: i32) -> bool {
    num_scores > MAX_NORMAL
}

/// Line height for the layout.
pub fn line_height(num_scores: i32) -> i32 {
    if compact_layout(num_scores) {
        INTER_HEIGHT
    } else {
        NORMAL_HEIGHT
    }
}

/// Row budget for the layout.
pub fn row_budget(num_scores: i32) -> i32 {
    if compact_layout(num_scores) {
        MAX_INTER
    } else {
        MAX_NORMAL
    }
}

/// Rank highlight color by rank (blue/red/gold/silver).
pub fn rank_color(rank: i32) -> [f64; 3] {
    match rank {
        0 => [0.0, 0.0, f(0.7)],
        1 => [f(0.7), 0.0, 0.0],
        2 => [f(0.7), f(0.7), 0.0],
        _ => [f(0.7), f(0.7), f(0.7)],
    }
}

/// Highlight fill alpha: fade times 0.7.
pub fn highlight_alpha(fade: f64) -> f64 {
    f(fade * f(HIGHLIGHT_ALPHA))
}

/// Team-lead text kind: tied, red, or blue.
pub fn team_lead_text(red: i32, blue: i32) -> u8 {
    if red == blue {
        0
    } else if red >= blue {
        1
    } else {
        2
    }
}

/// Deferred player loading due after 10 draws.
pub fn deferred_load_due(count: i32) -> bool {
    count > DEFERRED_LOAD_AFTER
}

/// Scoreboard request due after 2000 ms.
pub fn scoreboard_request_due(request_time: i32, time: i32) -> bool {
    request_time.wrapping_add(TOURNEY_REQUEST_INTERVAL) < time
}

#[cfg(test)]
mod q3_scoreboard_tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(HEADER, 86);
        assert_eq!(TOP, 118);
        assert_eq!(NORMAL_HEIGHT, 40);
        assert_eq!(INTER_HEIGHT, 16);
        assert_eq!(MAX_NORMAL, 7);
        assert_eq!(MAX_INTER, 17);
        assert!(!compact_layout(7));
        assert!(compact_layout(8));
        assert_eq!(line_height(7), 40);
        assert_eq!(line_height(8), 16);
        assert_eq!(row_budget(7), 7);
        assert_eq!(row_budget(8), 17);
        assert_eq!(ICON_X, 80);
        assert_eq!(HEAD_X, 112);
    }

    #[test]
    fn colors_and_text() {
        assert_eq!(rank_color(0), [0.0, 0.0, f(0.7)]);
        assert_eq!(rank_color(1), [f(0.7), 0.0, 0.0]);
        assert_eq!(rank_color(2), [f(0.7), f(0.7), 0.0]);
        assert_eq!(rank_color(9), [f(0.7), f(0.7), f(0.7)]);
        assert_eq!(highlight_alpha(1.0), f(0.7));
        assert_eq!(team_lead_text(5, 5), 0);
        assert_eq!(team_lead_text(6, 5), 1);
        assert_eq!(team_lead_text(4, 5), 2);
        assert!(!deferred_load_due(10));
        assert!(deferred_load_due(11));
        assert!(!scoreboard_request_due(1000, 3000));
        assert!(scoreboard_request_due(1000, 3001));
        assert_eq!(TEAM_BG_ALPHA, 0.33);
        assert_eq!(HIGHLIGHT_HEIGHT, 17);
        assert_eq!(HIGHLIGHT_WIDTH, 512);
    }
}
