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
        HandAction::Preparing { next_at } => HandAction::Preparing {
            next_at: next_at + delta,
        },
        HandAction::Cooking { expires_at } => HandAction::Cooking {
            expires_at: expires_at + delta,
        },
        HandAction::Releasing {
            expires_at,
            throw_at,
        } => HandAction::Releasing {
            expires_at: expires_at + delta,
            throw_at: throw_at + delta,
        },
        HandAction::Recovering { ready_at } => HandAction::Recovering {
            ready_at: ready_at + delta,
        },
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
        HandAction::Releasing {
            expires_at,
            throw_at,
        } => (now - expires_at).max(now - throw_at),
        HandAction::Recovering { ready_at } => now - ready_at,
    }
}
