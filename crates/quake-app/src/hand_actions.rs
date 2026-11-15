// SPDX-License-Identifier: GPL-2.0-or-later
//! Hand grenade actions.
//! Port of `src/app/bootstrap/simulation/equipment-runtime.ts`:
//! `rebase`, shifting action timers by a delta.

/// Hand action.
#[derive(Clone, Debug, PartialEq)]
pub enum HandAction {
    Idle,
    Disarmed,
    Preparing { next_at: f64 },
    Cooking { expires_at: f64 },
    Releasing { expires_at: f64, throw_at: f64 },
    Recovering { ready_at: f64 },
}

/// `rebase`: shift action timers by `delta`.
pub fn rebase(action: &HandAction, delta: f64) -> HandAction {
    match action {
        HandAction::Idle | HandAction::Disarmed => action.clone(),
        HandAction::Preparing { next_at } => HandAction::Preparing { next_at: next_at + delta },
        HandAction::Cooking { expires_at } => HandAction::Cooking { expires_at: expires_at + delta },
        HandAction::Releasing { expires_at, throw_at } => HandAction::Releasing {
            expires_at: expires_at + delta,
            throw_at: throw_at + delta,
        },
        HandAction::Recovering { ready_at } => HandAction::Recovering { ready_at: ready_at + delta },
    }
}

/// `HandGrenadeEquipmentState`: action and input edges share the session's
/// selected equipment state.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeEquipmentState {
    pub config: quake_content::q2_hand_grenade::HandGrenadeLoadout,
    pub action: HandAction,
}

/// `HandGrenadeTravel`: transferred hand-grenade state and ammo.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeTravel {
    pub state: HandGrenadeEquipmentState,
    pub ammo: quake_contracts::gameplay::InventoryEntry,
    pub seconds: f64,
}

/// Elapsed action time.
pub fn action_elapsed(now: f64, action: &HandAction) -> f64 {
    match action {
        HandAction::Idle | HandAction::Disarmed => 0.0,
        HandAction::Preparing { next_at } => now - next_at,
        HandAction::Cooking { expires_at } => now - expires_at,
        HandAction::Releasing { expires_at, throw_at } => (now - expires_at).max(now - throw_at),
        HandAction::Recovering { ready_at } => now - ready_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_rebase() {
        assert_eq!(rebase(&HandAction::Idle, 5.0), HandAction::Idle);
        assert_eq!(
            rebase(&HandAction::Cooking { expires_at: 1.0 }, 2.0),
            HandAction::Cooking { expires_at: 3.0 }
        );
        assert_eq!(
            rebase(&HandAction::Releasing { expires_at: 1.0, throw_at: 2.0 }, 3.0),
            HandAction::Releasing { expires_at: 4.0, throw_at: 5.0 }
        );
        assert_eq!(action_elapsed(3.0, &HandAction::Preparing { next_at: 1.0 }), 2.0);
        assert_eq!(action_elapsed(3.0, &HandAction::Idle), 0.0);
        let travel = HandGrenadeTravel {
            state: HandGrenadeEquipmentState {
                config: quake_content::q2_hand_grenade::HandGrenadeLoadout {
                    enabled: true,
                    initial_ammo: 5,
                    capacity: 10,
                    infinite_ammo: false,
                },
                action: HandAction::Cooking { expires_at: 2.5 },
            },
            ammo: quake_contracts::gameplay::InventoryEntry {
                item: "q2:ammo_grenades".to_string(),
                count: 7,
                capacity: 10,
                count_policy: None,
            },
            seconds: 5.0,
        };
        assert_eq!(travel.seconds, 5.0);
        assert_eq!(travel.ammo.count, 7);
        assert_eq!(
            rebase(&travel.state.action, -1.0),
            HandAction::Cooking { expires_at: 1.5 }
        );
    }
}
