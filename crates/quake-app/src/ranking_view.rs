// SPDX-License-Identifier: GPL-2.0-or-later
//! Ranking account view dispatch.
//! Pure core of `rankingAccountView` from `src/ui/settings/rankings.ts`:
//! account UI actions stay bound to an admitted source slot; the view
//! projects the service state.

/// Service state.
#[derive(Clone, Debug, PartialEq)]
pub enum ServiceState {
    Disabled,
    Unavailable { reason: String },
    Starting,
    Ending,
    Active,
}

/// Player state (source-slot bound).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub slot: String,
}

/// Account view.
#[derive(Clone, Debug, PartialEq)]
pub enum AccountView {
    Disabled,
    Unavailable { message: String },
    Busy,
    Account { player: PlayerState },
}

/// `rankingAccountView`.
pub fn ranking_account_view(service: &ServiceState, provided_player: Option<&PlayerState>) -> AccountView {
    match service {
        ServiceState::Disabled => AccountView::Disabled,
        ServiceState::Unavailable { reason } => AccountView::Unavailable { message: reason.clone() },
        ServiceState::Starting | ServiceState::Ending => AccountView::Busy,
        ServiceState::Active => match provided_player {
            Some(player) => AccountView::Account { player: player.clone() },
            None => AccountView::Busy,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_states_project() {
        let player = PlayerState { slot: "slot-1".to_string() };
        assert_eq!(ranking_account_view(&ServiceState::Disabled, None), AccountView::Disabled);
        assert_eq!(
            ranking_account_view(&ServiceState::Unavailable { reason: "no service".to_string() }, None),
            AccountView::Unavailable { message: "no service".to_string() }
        );
        assert_eq!(ranking_account_view(&ServiceState::Starting, None), AccountView::Busy);
        assert_eq!(ranking_account_view(&ServiceState::Ending, None), AccountView::Busy);
        assert_eq!(
            ranking_account_view(&ServiceState::Active, Some(&player)),
            AccountView::Account { player }
        );
    }
}
