// SPDX-License-Identifier: GPL-2.0-or-later
//! Damage pipeline event chain.
//! Port of the `afterHealth`/`matchRules.onDamage` stages in
//! `src/world/gameplay/authority.ts`.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;

use crate::authority::{DamageOutcome, DamageRequest};
use crate::gameplay::{ArmorState, Reaction};

/// Damage preparation: cancel the hit, or continue (optionally adjusted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preparation {
    Cancel,
    Continue(f32),
}

/// Runs the canonical admission chain: `admitDamage` (`"handled"` →
/// zero decision), `damageAllowed` (false → cancel), then prepare.
pub fn admit_damage(handled: bool, allowed: bool, prepared: Option<Preparation>) -> Preparation {
    if handled || !allowed {
        return Preparation::Cancel;
    }
    prepared.unwrap_or(Preparation::Continue(0.0))
}

/// Zero-damage committed outcome for handled/cancelled admissions.
/// `survived` follows the target's current health.
pub fn handled_outcome(survived: bool) -> DamageOutcome {
    DamageOutcome::Committed {
        applied_damage: 0.0,
        reaction: Reaction::None,
        new_health: if survived { 1.0 } else { 0.0 },
        new_armor: ArmorState::none(),
        knockback_velocity: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        survived,
    }
}

/// Events emitted by the authority in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DamageEvent {
    Committed { target: ActorId },
    Reaction { reaction: Reaction },
    MatchRules { survived: bool },
}

/// `afterHealth`: the policy's reaction override wins when a health
/// mutation was committed; otherwise the decided reaction stands.
pub fn after_health(
    decided: Reaction,
    has_health_mutation: bool,
    policy: Option<Reaction>,
) -> Reaction {
    if has_health_mutation {
        policy.unwrap_or(decided)
    } else {
        decided
    }
}

/// Runs the post-commit chain: feedback, reaction, match rules.
/// Returns the ordered events (top-level callbacks are not yet ported).
pub fn run_pipeline(outcome: &DamageOutcome, request: &DamageRequest) -> Vec<DamageEvent> {
    match outcome {
        DamageOutcome::StaleTarget { target, .. } => vec![DamageEvent::Committed {
            target: target.clone(),
        }],
        DamageOutcome::Committed {
            reaction, survived, ..
        } => vec![
            DamageEvent::Committed {
                target: request.target.clone(),
            },
            DamageEvent::Reaction {
                reaction: *reaction,
            },
            DamageEvent::MatchRules {
                survived: *survived,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn chain_includes_match_rules() {
        let owner = create_identity_owner("test");
        let id = owner.actor(0, 0);
        let request = crate::authority::DamageRequest {
            target: id.clone(),
            amount: 10.0,
            knockback: 0.0,
            direction: quake_contracts::math::vec3(0.0, 0.0, 0.0),
            point: quake_contracts::math::vec3(0.0, 0.0, 0.0),
            normal: quake_contracts::math::vec3(0.0, 0.0, 0.0),
        };
        let outcome = DamageOutcome::Committed {
            applied_damage: 10.0,
            reaction: Reaction::Pain,
            new_health: 90.0,
            new_armor: crate::gameplay::ArmorState::none(),
            knockback_velocity: quake_contracts::math::vec3(0.0, 0.0, 0.0),
            survived: true,
        };
        let events = run_pipeline(&outcome, &request);
        assert_eq!(events.len(), 3);
        assert!(matches!(
            events[2],
            DamageEvent::MatchRules { survived: true }
        ));
    }

    #[test]
    fn after_health_override() {
        assert_eq!(
            after_health(Reaction::Pain, true, Some(Reaction::Death)),
            Reaction::Death
        );
        assert_eq!(after_health(Reaction::Pain, true, None), Reaction::Pain);
        assert_eq!(
            after_health(Reaction::Pain, false, Some(Reaction::Death)),
            Reaction::Pain
        );
    }

    #[test]
    fn admission_chain() {
        assert_eq!(admit_damage(true, true, None), Preparation::Cancel);
        assert_eq!(admit_damage(false, false, None), Preparation::Cancel);
        assert_eq!(
            admit_damage(false, true, Some(Preparation::Continue(5.0))),
            Preparation::Continue(5.0)
        );
        assert_eq!(
            admit_damage(false, true, Some(Preparation::Cancel)),
            Preparation::Cancel
        );
        match handled_outcome(true) {
            DamageOutcome::Committed {
                applied_damage,
                survived,
                ..
            } => {
                assert_eq!(applied_damage, 0.0);
                assert!(survived);
            }
            _ => panic!("expected committed"),
        }
    }
}
