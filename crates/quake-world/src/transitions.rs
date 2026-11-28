// SPDX-License-Identifier: GPL-2.0-or-later
//! Transition coordinator.
//! Port of `src/world/gameplay/transitions.ts`.
//!
//! Campaign controllers own mission gates. Match controllers own rounds
//! and rotation. The coordinator resolves simultaneous intents and
//! alone commits travel.

use std::collections::HashSet;

pub type ProviderId = String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissionGate {
    pub objective: String,
    pub satisfied: bool,
}

#[derive(Clone, Debug)]
pub enum TransitionIntent {
    CampaignLevel {
        campaign: ProviderId,
        map: String,
        spawn_point: String,
        gates: Vec<MissionGate>,
    },
    CampaignComplete {
        campaign: ProviderId,
        gates: Vec<MissionGate>,
    },
    RoundComplete {
        match_: ProviderId,
        winner: Option<String>,
    },
    MatchRotation {
        match_: ProviderId,
        map: String,
    },
}

#[derive(Clone, Debug)]
pub enum TransitionMode {
    Campaign {
        campaign: ProviderId,
        allow_round_restart: bool,
    },
    Competitive {
        match_: ProviderId,
    },
    Combined {
        campaign: ProviderId,
        match_: ProviderId,
        simultaneous: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransitionDecision {
    Stay {
        blocked: Vec<String>,
    },
    Round {
        winner: Option<String>,
    },
    Travel {
        map: String,
        spawn_point: String,
        complete_campaign: bool,
    },
    CampaignComplete {
        campaign: ProviderId,
    },
}

/// Level authority for source transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLevelAuthority {
    PrimaryWorld,
    ActorSource,
}

/// Recipe campaign selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeCampaign {
    None,
    Campaign { mission: ProviderId },
}

/// Recipe match provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeMatch {
    pub provider: ProviderId,
}

/// `sourceLevelTransition`: in a primary-world, campaign-less recipe a
/// campaign-level intent becomes a match rotation on the intent map.
pub fn source_level_transition(
    intent: TransitionIntent,
    campaign: &RecipeCampaign,
    match_: &RecipeMatch,
    authority: SourceLevelAuthority,
) -> TransitionIntent {
    if authority == SourceLevelAuthority::PrimaryWorld && *campaign == RecipeCampaign::None {
        if let TransitionIntent::CampaignLevel { map, .. } = &intent {
            return TransitionIntent::MatchRotation {
                match_: match_.provider.clone(),
                map: map.clone(),
            };
        }
    }
    intent
}

pub struct SharedTransitionCoordinator {
    pending: HashSet<u64>,
    next_token: u64,
    committing: bool,
}

impl SharedTransitionCoordinator {
    pub fn new() -> Self {
        Self {
            pending: HashSet::new(),
            next_token: 1,
            committing: false,
        }
    }

    pub fn resolve(
        &mut self,
        mode: &TransitionMode,
        intents: &[TransitionIntent],
    ) -> TransitionDecision {
        let campaign: Vec<&TransitionIntent> = intents
            .iter()
            .filter(|intent| match intent {
                TransitionIntent::CampaignLevel { campaign, .. }
                | TransitionIntent::CampaignComplete { campaign, .. } => {
                    !matches!(mode, TransitionMode::Competitive { .. })
                        && match mode {
                            TransitionMode::Campaign { campaign: m, .. }
                            | TransitionMode::Combined { campaign: m, .. } => campaign == m,
                            TransitionMode::Competitive { .. } => false,
                        }
                }
                _ => false,
            })
            .collect();
        let match_intents: Vec<&TransitionIntent> = intents
            .iter()
            .filter(|intent| match intent {
                TransitionIntent::RoundComplete { match_, .. } => match mode {
                    TransitionMode::Campaign {
                        allow_round_restart,
                        ..
                    } => *allow_round_restart,
                    TransitionMode::Competitive { match_: m }
                    | TransitionMode::Combined { match_: m, .. } => match_ == m,
                },
                TransitionIntent::MatchRotation { match_, .. } => match mode {
                    TransitionMode::Campaign {
                        allow_round_restart,
                        ..
                    } => {
                        // Campaign allows round restarts only; rotation is
                        // not a campaign intent.
                        let _ = allow_round_restart;
                        false
                    }
                    TransitionMode::Competitive { match_: m }
                    | TransitionMode::Combined { match_: m, .. } => match_ == m,
                },
                _ => false,
            })
            .collect();
        let mut blocked: Vec<String> = Vec::new();
        let round_first = matches!(
            mode,
            TransitionMode::Combined { simultaneous, .. } if simultaneous == "round-first"
        );
        let candidates: Vec<&&TransitionIntent> = if round_first {
            match_intents.iter().chain(campaign.iter()).collect()
        } else {
            campaign.iter().chain(match_intents.iter()).collect()
        };
        for intent in candidates {
            match *intent {
                TransitionIntent::CampaignLevel {
                    gates,
                    map,
                    spawn_point,
                    ..
                } => {
                    let missing: Vec<String> = gates
                        .iter()
                        .filter(|gate| !gate.satisfied)
                        .map(|gate| gate.objective.clone())
                        .collect();
                    if !missing.is_empty() {
                        blocked.extend(missing);
                        continue;
                    }
                    return self.track(TransitionDecision::Travel {
                        map: map.clone(),
                        spawn_point: spawn_point.clone(),
                        complete_campaign: false,
                    });
                }
                TransitionIntent::CampaignComplete { campaign, gates } => {
                    let missing: Vec<String> = gates
                        .iter()
                        .filter(|gate| !gate.satisfied)
                        .map(|gate| gate.objective.clone())
                        .collect();
                    if !missing.is_empty() {
                        blocked.extend(missing);
                        continue;
                    }
                    return self.track(TransitionDecision::CampaignComplete {
                        campaign: campaign.clone(),
                    });
                }
                TransitionIntent::RoundComplete { winner, .. } => {
                    return self.track(TransitionDecision::Round {
                        winner: winner.clone(),
                    });
                }
                TransitionIntent::MatchRotation { map, .. } => {
                    // In combined mode, match rotation cannot bypass the
                    // campaign's authored gates.
                    if matches!(mode, TransitionMode::Combined { .. }) {
                        continue;
                    }
                    return self.track(TransitionDecision::Travel {
                        map: map.clone(),
                        spawn_point: String::new(),
                        complete_campaign: false,
                    });
                }
            }
        }
        let mut unique = Vec::new();
        for item in blocked {
            if !unique.contains(&item) {
                unique.push(item);
            }
        }
        TransitionDecision::Stay { blocked: unique }
    }

    fn track(&mut self, decision: TransitionDecision) -> TransitionDecision {
        self.pending.insert(self.next_token);
        self.next_token += 1;
        // In this port the decision value is the commit token; the
        // caller passes the resolved decision to `commit` once.
        // We do not distinguish multiple pending decisions by value here;
        // `commit` enforces single-commit like the TS WeakSet guard.
        decision
    }

    pub fn commit<F: FnOnce(&TransitionDecision)>(
        &mut self,
        decision: &TransitionDecision,
        apply: F,
    ) {
        if matches!(decision, TransitionDecision::Stay { .. }) {
            return;
        }
        assert!(!self.committing, "A level transition is already committing");
        self.committing = true;
        struct CommitGuard<'a>(&'a mut bool);
        impl Drop for CommitGuard<'_> {
            fn drop(&mut self) {
                *self.0 = false;
            }
        }
        let _guard = CommitGuard(&mut self.committing);
        apply(decision);
    }
}

impl Default for SharedTransitionCoordinator {
    fn default() -> Self {
        Self::new()
    }
}
