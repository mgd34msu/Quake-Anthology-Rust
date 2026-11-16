// SPDX-License-Identifier: GPL-2.0-or-later
//! Pickup supply contracts. Port of `src/contracts/pickups.ts`
//! (interface contracts; trait behaviour stays in adapters).

use crate::gameplay::ItemId;
use crate::identity::{ActorId, OwnedActor};

#[derive(Clone, Debug, PartialEq)]
pub struct PickupAmmoGrant {
    pub item: ItemId,
    pub amount: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupSelection {
    Never,
    Always,
    Better,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AmmoWeaponSelection {
    pub mode: PickupSelection,
    pub when: AmmoWhen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmmoWhen {
    Always,
    EmptyAmmo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickupSupplyOffer {
    Ammo { offer: PickupAmmoGrant },
    AmmoWeapon { offer: PickupAmmoWeaponGrant },
    Weapon { offer: PickupWeaponGrant },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupAmmoWeaponGrant {
    pub grant: PickupAmmoGrant,
    pub weapon: ItemId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupWeaponGrant {
    pub item: ItemId,
    pub ammo: Vec<PickupAmmoGrant>,
}

/// Availability belongs to the source pickup.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupSupplyAvailability {
    Ready { eligible: bool },
    Respawning { at_seconds: f64 },
    Inactive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyObservation {
    pub actor: ActorId,
    pub offer: PickupSupplyOffer,
    pub availability: PickupSupplyAvailability,
}

/// Supply acceptance only; source touch eligibility and
/// lifecycle remain with the pickup owner.
#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyPreview {
    pub accepted: bool,
    pub ammo: Vec<PickupAmmoReceipt>,
    pub weapons: Vec<PickupAmmoReceipt>,
}

/// Source touch callbacks retain targets, placement,
/// retention, and respawn.
pub trait PickupAdmission {
    fn maps(&self, kind: &str, item: &ItemId) -> bool;
    fn preview(&self, actor: &ActorId, offer: &PickupSupplyOffer) -> PickupSupplyPreview;
    fn owns(&self, actor: &ActorId, source_weapon: &ItemId) -> bool;
    fn ammo(&self, actor: &OwnedActor, offer: &PickupAmmoGrant, auto_switch: bool) -> bool;
    fn ammo_weapon(
        &self,
        actor: &OwnedActor,
        offer: &PickupAmmoWeaponGrant,
        selection: AmmoWeaponSelection,
    ) -> bool;
    fn weapon(
        &self,
        actor: &OwnedActor,
        offer: &PickupWeaponGrant,
        selection: PickupSelection,
    ) -> bool;
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupSupplyProfile {
    pub id: ItemId,
    pub ammo: Vec<PickupAmmoDestination>,
    pub weapon_owners: Vec<PickupOwnerPair>,
    pub ammo_owners: Vec<PickupOwnerPair>,
    pub weapons: Vec<PickupAmmoDestination>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupAmmoDestination {
    pub source: ItemId,
    pub destinations: Vec<ItemId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupOwnerPair {
    pub item: ItemId,
    pub source: ItemId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupAmmoReceipt {
    pub item: ItemId,
    pub before: f64,
    pub given: f64,
}

/// The original pickup function owns both the signed counter
/// change and acceptance.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePickupQuantity {
    pub amount: f64,
    pub accepted: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct AcceptAll;

    impl PickupAdmission for AcceptAll {
        fn maps(&self, _kind: &str, _item: &ItemId) -> bool {
            true
        }
        fn preview(&self, _actor: &ActorId, offer: &PickupSupplyOffer) -> PickupSupplyPreview {
            PickupSupplyPreview {
                accepted: true,
                ammo: match offer {
                    PickupSupplyOffer::Ammo { offer } => {
                        vec![PickupAmmoReceipt {
                            item: offer.item.clone(),
                            before: 0.0,
                            given: offer.amount,
                        }]
                    }
                    _ => Vec::new(),
                },
                weapons: Vec::new(),
            }
        }
        fn owns(&self, _actor: &ActorId, _source_weapon: &ItemId) -> bool {
            true
        }
        fn ammo(&self, _actor: &OwnedActor, _offer: &PickupAmmoGrant, _auto: bool) -> bool {
            true
        }
        fn ammo_weapon(
            &self,
            _actor: &OwnedActor,
            _offer: &PickupAmmoWeaponGrant,
            _sel: AmmoWeaponSelection,
        ) -> bool {
            true
        }
        fn weapon(
            &self,
            _actor: &OwnedActor,
            _offer: &PickupWeaponGrant,
            _sel: PickupSelection,
        ) -> bool {
            true
        }
    }

    #[test]
    fn supply_availability_marks_respawning() {
        // `PickupSupplyAvailability` in `contracts/pickups.ts` reports
        // the respawn time for a respawning supply.
        let availability = PickupSupplyAvailability::Respawning { at_seconds: 30.0 };
        assert!(matches!(
            availability,
            PickupSupplyAvailability::Respawning { at_seconds } if at_seconds == 30.0
        ));
    }

    #[test]
    fn preview_reports_accepted_ammo_receipt() {
        // `PickupAdmission::preview` returns supply acceptance only; the
        // ammo receipt records the signed counter change.
        let admission = AcceptAll;
        let offer = PickupSupplyOffer::Ammo {
            offer: PickupAmmoGrant {
                item: "shells".to_string(),
                amount: 20.0,
            },
        };
        let owner = crate::identity::create_identity_owner("test");
        let preview = admission.preview(&owner.actor(1, 1), &offer);
        assert!(preview.accepted);
        assert_eq!(preview.ammo.len(), 1);
        assert_eq!(preview.ammo[0].given, 20.0);
    }

    #[test]
    fn quantity_carries_signed_change_and_acceptance() {
        // `SourcePickupQuantity` in `contracts/pickups.ts`: the original
        // pickup function owns both the change and acceptance.
        let quantity = SourcePickupQuantity {
            amount: -5.0,
            accepted: false,
        };
        assert_eq!(quantity.amount, -5.0);
        assert!(!quantity.accepted);
    }

    #[test]
    fn selection_modes_cover_never_always_better() {
        // `PickupSelection` in `contracts/pickups.ts`.
        assert_ne!(PickupSelection::Never, PickupSelection::Always);
        assert_ne!(PickupSelection::Better, PickupSelection::Never);
        let when_empty = AmmoWhen::EmptyAmmo;
        assert_ne!(when_empty, AmmoWhen::Always);
    }
}
