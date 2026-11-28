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
