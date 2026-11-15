// SPDX-License-Identifier: GPL-2.0-or-later
//! Team Arena results text.
//! Port of `src/app/bootstrap/team-arena-results.ts` title and label
//! strings (`TeamArenaResults` menu).

/// A team arena match result.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamArenaResult {
    pub title: String,
    pub won: bool,
    pub score: i64,
    pub opponent: i64,
    pub points: i64,
    pub time: String,
}

/// Menu title for a result.
pub fn team_arena_results_title(result: &TeamArenaResult) -> String {
    match result.won {
        true => format!("Victory: {} ({} - {})", result.title, result.score, result.opponent),
        false => format!("Defeat: {} ({} - {})", result.title, result.score, result.opponent),
    }
}

/// Title when no result is present.
pub fn team_arena_results_empty_title() -> &'static str {
    "Match complete"
}

/// Score label for a result.
pub fn team_arena_results_score_label(result: &TeamArenaResult) -> String {
    format!("Score {} · Time {}", result.points, result.time)
}

/// Whether the demo action is offered.
pub fn team_arena_results_demo_offered(demo_available: bool) -> bool {
    demo_available
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result() -> TeamArenaResult {
        TeamArenaResult {
            title: "Q3DM1".to_string(),
            won: true,
            score: 12,
            opponent: 8,
            points: 100,
            time: "03:12".to_string(),
        }
    }

    #[test]
    fn titles() {
        assert_eq!(team_arena_results_title(&result()), "Victory: Q3DM1 (12 - 8)");
        let mut loss = result();
        loss.won = false;
        assert_eq!(team_arena_results_title(&loss), "Defeat: Q3DM1 (12 - 8)");
        assert_eq!(team_arena_results_empty_title(), "Match complete");
    }

    #[test]
    fn labels() {
        assert_eq!(team_arena_results_score_label(&result()), "Score 100 · Time 03:12");
        assert!(team_arena_results_demo_offered(true));
        assert!(!team_arena_results_demo_offered(false));
    }
}
