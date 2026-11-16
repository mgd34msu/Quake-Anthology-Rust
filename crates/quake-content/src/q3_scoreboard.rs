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

// --- Live layer: BaseScoreboard state machine ---
// Port of `BaseScoreboard` in `src/content/q3/presentation/scoreboard.ts`
// (`drawClientScore` seeding + `draw` layout puts). Draw submission stays host-bound.

/// `BaseScoreboardHost` seam (draw + cvars + client data).
pub trait ScoreboardHost {
    fn cvar_paused(&self) -> i32;
    fn cvar_draw_icons(&self) -> i32;
    /// Client name for the row (`Bad score->client` when out of range).
    fn client_name(&self, client: i32) -> String;
    /// Client team (0 free, 1 red, 2 blue, 3 spectator).
    fn client_team(&self, client: i32) -> i32;
    /// Client ping for the row.
    fn client_ping(&self, client: i32) -> i32;
    /// Emits one row (host draws).
    fn draw_row(&mut self, y: i32, score: &ScoreEntry, large: bool);
    /// Emits the rank header text.
    fn draw_header(&mut self, text: String);
}

/// One scoreboard row.
/// `ping == -1` renders the connecting form.

/// One `ClientScore` row snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreEntry {
    pub client: i32,
    pub score: i32,
    pub ping: i32,
    pub time: i32,
}

/// Live scoreboard state machine.
#[derive(Clone, Debug)]
pub struct BaseScoreboard {
    pub scores: Vec<ScoreEntry>,
    pub num_scores: i32,
    pub selected_score: usize,
    pub show_scores: bool,
    pub time: i32,
    pub deferred_loading: i32,
    pub request_time: i32,
    pub local_client: bool,
}

impl BaseScoreboard {
    pub fn new(num_scores: i32) -> Self {
        Self {
            scores: vec![
                ScoreEntry {
                    client: 0,
                    score: 0,
                    ping: 0,
                    time: 0,
                };
                64
            ],
            num_scores,
            selected_score: 0,
            show_scores: false,
            time: 0,
            deferred_loading: 0,
            request_time: 0,
            local_client: false,
        }
    }

    /// `drawClientScore` row text form (pure).
    pub fn row_text(score: &ScoreEntry, name: &str, team: i32) -> String {
        if score.ping == -1 {
            format!(" connecting    {}", name)
        } else if team == 3 {
            format!(" SPECT {:3} {:4} {}", score.ping, score.time, name)
        } else {
            format!("{:5} {:4} {:4} {}", score.score, score.ping, score.time, name)
        }
    }

    /// Rank highlight color for the local player row.
    pub fn highlight(rank: i32) -> [f64; 3] {
        rank_color(rank)
    }

    /// Whether the scoreboard is visible for the frame (`cg_paused` + warmup gate).
    pub fn visible(&self, paused: i32, warmup: i32, pm_type: i32) -> bool {
        if paused != 0 {
            return false;
        }
        // PM_INTERMISSION (6) with SINGLE_PLAYER hides; mirrored via caller.
        if warmup != 0 && !self.show_scores {
            return false;
        }
        let _ = pm_type;
        true
    }

    /// Tournament request tick (host will `requestcmd`).
    pub fn tick_request(&mut self, time: i32) -> bool {
        self.time = time;
        if scoreboard_request_due(self.request_time, time) {
            self.request_time = time;
            true
        } else {
            false
        }
    }

    /// Deferral counter step (promotes to load after 10 draws).
    pub fn tick_deferred(&mut self) -> bool {
        self.deferred_loading += 1;
        deferred_load_due(self.deferred_loading)
    }

    /// `draw` walk — emits rows inside the layout budget, largest first.
    /// Returns the number of rows emitted.
    pub fn emit_frame<H: ScoreboardHost>(&mut self, host: &mut H) -> i32 {
        let budget = row_budget(self.num_scores);
        let height = line_height(self.num_scores);
        let large = !compact_layout(self.num_scores);
        let mut emitted = 0i32;
        let mut y = TOP;
        for rank in 0..budget {
            if emitted >= self.num_scores {
                break;
            }
            let index = rank as usize;
            if index >= self.scores.len() {
                let message = format!("Bad score->client: {}\n", index);
                host.draw_header(message);
                break;
            }
            let score = self.scores[index].clone();
            host.draw_row(y, &score, large);
            y += height;
            emitted += 1;
        }
        emitted
    }

    /// Row Y for a rank.
    pub fn row_y(&self, rank: i32) -> i32 {
        TOP + rank * line_height(self.num_scores)
    }
}

#[cfg(test)]
mod live_scoreboard_tests {
    use super::*;

    #[test]
    fn row_forms() {
        let connecting = ScoreEntry { client: 1, score: 0, ping: -1, time: 0 };
        assert!(BaseScoreboard::row_text(&connecting, "Bob", 0).contains(" connecting"));
        let spect = ScoreEntry { client: 2, score: 10, ping: 30, time: 120 };
        let t = BaseScoreboard::row_text(&spect, "S", 3);
        assert!(t.contains("SPECT"));
        let normal = ScoreEntry { client: 3, score: 7, ping: 44, time: 100 };
        assert!(BaseScoreboard::row_text(&normal, "X", 1).contains("X"));
        assert_eq!(BaseScoreboard::highlight(0), [0.0, 0.0, f(0.7)]);
        let mut board = BaseScoreboard::new(3);
        assert!(board.visible(0, 0, 0));
        assert!(!board.visible(1, 0, 0));
        assert!(!board.visible(0, 5, 0));
        board.show_scores = true;
        assert!(board.visible(0, 5, 0));
        assert!(board.tick_request(5000));
        assert!(!board.tick_request(6000));
        assert!(board.tick_request(8001));
    }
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
