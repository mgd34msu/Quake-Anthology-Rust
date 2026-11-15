// SPDX-License-Identifier: GPL-2.0-or-later
//! Original pickup data contracts.
//! Port of `src/contracts/original-pickups.ts`.
//!
//! Data shapes (`PickupResource`, `PickupWrite`, `ModPickupRule`,
//! …) stay structs/enums; the method-bearing surfaces
//! (`OriginalPickupRule::take`, `OriginalPickupExecution`,
//! `SourcePickupLifetime`, `OriginalPickupAdmission`) are ported as
//! traits, since a method cannot be carried as data.

use crate::gameplay::{ItemId, ProtectionChannel, ProtectionObserver};
use crate::identity::{ActorId, ProviderId};
use crate::time::SourceTime;

/// `PickupResource` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupResource {
    Protection { channel: ProtectionChannel },
    Inventory { item: ItemId },
}

/// `PickupWrite` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupWrite {
    Protection { channel: ProtectionChannel },
    Inventory {
        item: ItemId,
        fields: PickupWriteField,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupWriteField {
    Count,
    Capacity,
    CountAndCapacity,
}

/// `PickupWrites`: non-empty write list.
#[derive(Clone, Debug, PartialEq)]
pub struct PickupWrites {
    pub writes: Vec<PickupWrite>,
}

impl PickupWrites {
    pub fn new(writes: Vec<PickupWrite>) -> Option<Self> {
        if writes.is_empty() {
            None
        } else {
            Some(Self { writes })
        }
    }
}

/// `PickupCount` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PickupCount {
    Default,
    Override { amount: f64 },
}

/// `PickupCargoEntry` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PickupCargoEntry {
    pub kind: PickupCargoKind,
    pub item: ItemId,
    pub count: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupCargoKind {
    Counter,
    Weapon,
}

/// `OriginalPickupOffer` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalPickupOffer {
    pub recipient: ActorId,
    pub pickup: ActorId,
    pub source: ProviderId,
    pub item: ItemId,
    pub default_resource: Option<PickupResource>,
    pub count: PickupCount,
    pub dropped: bool,
    pub time: SourceTime,
    pub cargo: Vec<PickupCargoEntry>,
    pub grant: Option<PickupGrant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupGrant {
    MapCoupled,
    SourceEffect,
}

/// `OriginalPickupDecision` / `OriginalPickupOutcome`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalPickupOutcome {
    Accepted,
    Refused,
    Stale,
}

/// `OriginalPickupOperation<Call>` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum OriginalPickupOperation<Call> {
    BooleanGrant { grant: Call },
    GateThenGrant {
        gate: Call,
        grant: Call,
        grant_accepts: GrantAcceptance,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantAcceptance {
    Nonzero,
    Always,
}

/// `ModPickupRule<Call>` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModPickupRule<Call> {
    pub id: String,
    pub writes: PickupWrites,
    pub offered: Vec<ItemId>,
    pub operation: OriginalPickupOperation<Call>,
}

/// `OriginalPickupDecision` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalPickupDecision {
    Accepted,
    Refused,
}

impl OriginalPickupDecision {
    pub fn name(self) -> &'static str {
        match self {
            OriginalPickupDecision::Accepted => "accepted",
            OriginalPickupDecision::Refused => "refused",
        }
    }

    pub fn from_name(name: &str) -> Option<OriginalPickupDecision> {
        match name {
            "accepted" => Some(OriginalPickupDecision::Accepted),
            "refused" => Some(OriginalPickupDecision::Refused),
            _ => None,
        }
    }

    pub fn is_accepted(self) -> bool {
        matches!(self, OriginalPickupDecision::Accepted)
    }
}

impl From<OriginalPickupDecision> for OriginalPickupOutcome {
    fn from(decision: OriginalPickupDecision) -> OriginalPickupOutcome {
        match decision {
            OriginalPickupDecision::Accepted => OriginalPickupOutcome::Accepted,
            OriginalPickupDecision::Refused => OriginalPickupOutcome::Refused,
        }
    }
}

/// `OriginalPickupOutcome.name` (`"accepted" | "refused" | "stale"`).
impl OriginalPickupOutcome {
    pub fn name(self) -> &'static str {
        match self {
            OriginalPickupOutcome::Accepted => "accepted",
            OriginalPickupOutcome::Refused => "refused",
            OriginalPickupOutcome::Stale => "stale",
        }
    }
}

/// `OriginalPickupExecution` in `src/contracts/original-pickups.ts`
/// (extends `ProtectionObserver` in TS).
pub trait OriginalPickupExecution: ProtectionObserver {
    fn writes(&self) -> &PickupWrites;
    fn current(&self) -> bool;
}

/// `OriginalPickupRule` in `src/contracts/original-pickups.ts` ("The
/// resource binding owns these rules; source descriptors and call
/// layouts stay in its adapter.").
pub trait OriginalPickupRule {
    fn id(&self) -> &str;
    fn offered(&self) -> &[ItemId];
    fn writes(&self) -> &PickupWrites;
    fn take(
        &mut self,
        offer: &OriginalPickupOffer,
        execution: &mut dyn OriginalPickupExecution,
    ) -> OriginalPickupDecision;
}

/// `CurrentOriginalPickup` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CurrentOriginalPickup<Rule> {
    pub owner: ProviderId,
    pub operation: Rule,
    pub captured: Rule,
    pub write: PickupWrite,
}

/// `CurrentOriginalPickup.current()` in
/// `src/contracts/original-pickups.ts`, as a trait so closures are
/// not stored as data.
pub trait OriginalPickupCurrent {
    fn current(&self) -> bool;
}

/// `OriginalPickupResolution` in `src/contracts/original-pickups.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalPickupResolution<Rule> {
    pub matches: Vec<CurrentOriginalPickup<Rule>>,
    pub blocks_primary: bool,
}

/// `OriginalPickupContinuation` in
/// `src/contracts/original-pickups.ts` ("Map touch eligibility can
/// mutate its own attempt state and must share the same item scope";
/// "Map feedback, targets and lifecycle run for a settled attempt
/// while its touch scope is held.").
pub trait OriginalPickupContinuation {
    fn eligible(&mut self) -> bool {
        true
    }
    fn original(&mut self) -> bool;
    fn complete(&mut self, taken: bool);
}

/// `SourcePickupSelection` in `src/contracts/original-pickups.ts`.
/// The `replacement` variant carries its `current`/`grant` callbacks
/// via [`SourcePickupReplacement`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourcePickupSelection {
    Original,
    Blocked,
    Stale,
    Replacement,
}

/// `SourcePickupSelection` replacement callbacks in
/// `src/contracts/original-pickups.ts`.
pub trait SourcePickupReplacement {
    fn current(&self) -> bool;
    fn grant(&self) -> OriginalPickupOutcome;
}

/// `SourcePickupLifetime` in `src/contracts/original-pickups.ts`
/// ("Only the qualified map executor can retire its pickup and
/// continue with the recipient.").
pub trait SourcePickupLifetime {
    fn consume_pickup(&mut self, remove: &mut dyn FnMut());
}

/// `OriginalPickupAdmission` in `src/contracts/original-pickups.ts`
/// ("Keep the current grant owner and item scope until the complete
/// original caller unwinds.").
pub trait OriginalPickupAdmission {
    fn run_source<Result, Execute>(
        &mut self,
        offer: &OriginalPickupOffer,
        execute: Execute,
    ) -> Result
    where
        Execute: FnOnce(SourcePickupSelection, &mut dyn SourcePickupLifetime) -> Result;

    fn touch(
        &mut self,
        offer: &OriginalPickupOffer,
        continuation: &mut dyn OriginalPickupContinuation,
    ) -> OriginalPickupOutcome;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::create_identity_owner;

    #[test]
    fn pickup_contract_shapes() {
        assert_eq!(PickupWrites::new(vec![]), None);
        assert!(PickupWrites::new(vec![PickupWrite::Protection {
            channel: ProtectionChannel::Regular,
        }])
        .is_some());
        let owner = create_identity_owner("test");
        let offer = OriginalPickupOffer {
            recipient: owner.actor(1, 0),
            pickup: owner.actor(2, 0),
            source: "provider".to_string(),
            item: "q1:armor".to_string(),
            default_resource: Some(PickupResource::Inventory {
                item: "q1:armor".to_string(),
            }),
            count: PickupCount::Default,
            dropped: false,
            time: SourceTime::seconds(0.0),
            cargo: vec![],
            grant: None,
        };
        assert_eq!(offer.count, PickupCount::Default);
        assert_eq!(offer.grant, None);
        let rule = ModPickupRule {
            id: "r".to_string(),
            writes: PickupWrites::new(vec![PickupWrite::Inventory {
                item: "q1:armor".to_string(),
                fields: PickupWriteField::Count,
            }])
            .unwrap(),
            offered: vec!["q1:armor".to_string()],
            operation: OriginalPickupOperation::BooleanGrant { grant: "grant".to_string() },
        };
        assert_eq!(rule.offered.len(), 1);
    }

    #[test]
    fn decision_names_and_outcome_conversion() {
        assert_eq!(OriginalPickupDecision::Accepted.name(), "accepted");
        assert_eq!(OriginalPickupDecision::from_name("refused"), Some(OriginalPickupDecision::Refused));
        assert_eq!(OriginalPickupDecision::from_name("stale"), None);
        assert!(OriginalPickupDecision::Accepted.is_accepted());
        assert!(!OriginalPickupDecision::Refused.is_accepted());
        assert_eq!(OriginalPickupOutcome::from(OriginalPickupDecision::Accepted), OriginalPickupOutcome::Accepted);
        assert_eq!(OriginalPickupOutcome::Stale.name(), "stale");
    }

    #[test]
    fn resolution_shape() {
        let resolution: OriginalPickupResolution<String> = OriginalPickupResolution {
            matches: vec![],
            blocks_primary: true,
        };
        assert!(resolution.blocks_primary);
        let current = CurrentOriginalPickup {
            owner: "prov".to_string(),
            operation: "rule".to_string(),
            captured: "rule".to_string(),
            write: PickupWrite::Protection { channel: ProtectionChannel::Regular },
        };
        assert_eq!(current.owner, "prov");
    }
}
