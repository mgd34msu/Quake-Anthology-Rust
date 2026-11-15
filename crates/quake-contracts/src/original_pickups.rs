// SPDX-License-Identifier: GPL-2.0-or-later
//! Original pickup data contracts.
//! Port of `src/contracts/original-pickups.ts` (data subset; host
//! executor traits with method surfaces stay host-bound).

use crate::gameplay::{ItemId, ProtectionChannel};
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
}
