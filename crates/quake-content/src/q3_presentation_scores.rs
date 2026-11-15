// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation scores.
//! Port of the score structures in
//! `src/content/q3/presentation/state.ts`
//! (`ClientScore`, `createClientScore`, `ClientReward`).

/// `ClientScore` in `src/content/q3/presentation/state.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientScore {
    pub client: i32,
    pub score: i32,
    pub ping: i32,
    pub time: i32,
    pub score_flags: i32,
    pub accuracy: i32,
    pub impressive_count: i32,
    pub excellent_count: i32,
    pub guantlet_count: i32,
    pub defend_count: i32,
    pub assist_count: i32,
    pub perfect: i32,
    pub captures: i32,
    pub team: i32,
}

impl ClientScore {
    pub fn new() -> Self {
        Self::default()
    }
}

/// `ClientReward` in `src/content/q3/presentation/state.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientReward {
    pub sound: Option<String>,
    pub shader: Option<String>,
    pub count: i32,
}

impl ClientReward {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Rank-ordered score index (`numSortedTeamPlayers` support).
#[derive(Clone, Debug, Default)]
pub struct Scoreboard {
    pub scores: Vec<ClientScore>,
    pub selected_score: usize,
    pub show_scores: bool,
    pub sorted_team_players: Vec<i32>,
    pub num_sorted_team_players: usize,
}

impl Scoreboard {
    pub fn new() -> Self {
        Self {
            scores: vec![ClientScore::new(); 64],
            selected_score: 0,
            show_scores: false,
            sorted_team_players: vec![0; 32],
            num_sorted_team_players: 0,
        }
    }

    pub fn player_count(&self) -> usize {
        self.num_sorted_team_players.min(self.sorted_team_players.len())
    }

    pub fn score_for(&self, client: usize) -> Option<&ClientScore> {
        self.scores.get(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_shapes() {
        let score = ClientScore::new();
        assert_eq!(score.score, 0);
        assert_eq!(score.team, 0);
        let reward = ClientReward::new();
        assert_eq!(reward.count, 0);
        assert_eq!(reward.sound, None);
        let board = Scoreboard::new();
        assert_eq!(board.scores.len(), 64);
        assert_eq!(board.sorted_team_players.len(), 32);
        assert_eq!(board.player_count(), 0);
        assert!(board.score_for(63).is_some());
        assert!(board.score_for(64).is_none());
    }
}
