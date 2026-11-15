// SPDX-License-Identifier: GPL-2.0-or-later
//! Ranking account view mapping.
//! Pure core of `rankingAccountView` in
//! `src/ui/settings/rankings.ts`: service state mapped to the
//! account view. The async ranking lifecycle stays host-side.

/// Ranking service state (`RankingServiceState`).
#[derive(Clone, Debug, PartialEq)]
pub enum RankingServiceState {
    Disabled,
    Unavailable { reason: String },
    Starting,
    Active { game_id: u64 },
    Ending,
}

/// Ranking player state (`RankingPlayerState`).
#[derive(Clone, Debug, PartialEq)]
pub enum RankingPlayerState {
    New,
    Spectator,
    Pending,
    Active { player_id: u64, rank: f64 },
    Denied { reason: String },
}

/// Ranking account view.
#[derive(Clone, Debug, PartialEq)]
pub enum RankingAccountView {
    Disabled,
    Unavailable { message: String },
    Busy,
    Account { player: RankingPlayerState },
}

/// `rankingAccountView`.
pub fn ranking_account_view(
    service: &RankingServiceState,
    player: impl FnOnce() -> RankingPlayerState,
) -> RankingAccountView {
    match service {
        RankingServiceState::Disabled => RankingAccountView::Disabled,
        RankingServiceState::Unavailable { reason } => RankingAccountView::Unavailable { message: reason.clone() },
        RankingServiceState::Starting | RankingServiceState::Ending => RankingAccountView::Busy,
        RankingServiceState::Active { .. } => RankingAccountView::Account { player: player() },
    }
}

#[cfg(test)]
mod ranking_view_tests {
    use super::*;

    #[test]
    fn mapping() {
        let def = || RankingPlayerState::New;
        assert_eq!(ranking_account_view(&RankingServiceState::Disabled, def), RankingAccountView::Disabled);
        assert_eq!(
            ranking_account_view(&RankingServiceState::Unavailable { reason: "down".to_string() }, def),
            RankingAccountView::Unavailable { message: "down".to_string() }
        );
        assert_eq!(ranking_account_view(&RankingServiceState::Starting, def), RankingAccountView::Busy);
        assert_eq!(ranking_account_view(&RankingServiceState::Ending, def), RankingAccountView::Busy);
        assert!(matches!(
            ranking_account_view(&RankingServiceState::Active { game_id: 7 }, || RankingPlayerState::Spectator),
            RankingAccountView::Account { player: RankingPlayerState::Spectator }
        ));
    }
}
