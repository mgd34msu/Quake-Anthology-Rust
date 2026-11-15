// SPDX-License-Identifier: GPL-2.0-or-later
//! Gameplay intent contracts.
//! Port of `src/contracts/gameplay.ts` (arsenal subset).

use crate::identity::ProviderId;

pub type ItemId = ProviderId;

pub type ObjectiveId = ProviderId;

#[derive(Clone, Debug, PartialEq)]
pub struct MissionGate {
    pub objective: ObjectiveId,
    pub satisfied: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArsenalIntent {
    pub provider: ProviderId,
    /// Null retains the current selection; the arsenal owner validates named weapons.
    pub weapon: Option<ItemId>,
    pub use_holdable: bool,
    pub impulse: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InventoryCountPolicy {
    Stack,
    SourceCounter { arithmetic: SourceArithmetic },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SourceArithmetic {
    Binary32,
    Binary64,
    Int32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InventoryEntry {
    pub item: ItemId,
    pub count: i32,
    pub capacity: i32,
    pub count_policy: Option<InventoryCountPolicy>,
}

/// Q2 native cause (`Q2NativeCause` in `src/contracts/gameplay.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2NativeCause {
    Classic { game: String, value: f64 },
    Rerelease { id: i64, friendly_fire: bool, no_point_loss: bool },
}

/// Damage cause (`AttackProvenance.cause`).
#[derive(Clone, Debug, PartialEq)]
pub enum AttackProvenanceCause {
    Q1 { death_type: String, armor_effect: Option<String> },
    Q2 { means_of_death: i32, damage_flags: i32, native: Option<Q2NativeCause> },
    Q3 { means_of_death: i32, damage_flags: i32 },
    Environment { hazard: String },
}

/// `AttackProvenance` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct AttackProvenance {
    pub sequence: i64,
    pub time: crate::time::SourceTime,
    pub attacker: Option<crate::identity::ActorId>,
    pub inflictor: Option<crate::identity::ActorId>,
    pub originating_projectile: Option<crate::identity::ActorId>,
    pub weapon: Option<ItemId>,
    pub weapon_provider: ProviderId,
    pub damage_powerup_owner: Option<ProviderId>,
    pub combat_provider: ProviderId,
    pub inventory_provider: ProviderId,
    pub movement_provider: ProviderId,
    pub cause: AttackProvenanceCause,
}

/// `DamageRequest` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageRequest {
    pub attack: AttackProvenance,
    pub target: crate::identity::ActorId,
    pub amount: f64,
    pub knockback: f64,
    pub direction: crate::math::Vec3,
    pub point: crate::math::Vec3,
    pub normal: crate::math::Vec3,
    pub delivery: String,
}

/// Regular armor state.
#[derive(Clone, Debug, PartialEq)]
pub enum RegularArmorState {
    None,
    Q1 { points: f64, absorption: f64, item: ItemId },
    Q2 { points: f64, normal_protection: f64, energy_protection: f64, item: ItemId },
    Q3 { points: f64, protection: f64 },
    Source { points: f64, item: Option<ItemId> },
}

/// Powered protection state.
#[derive(Clone, Debug, PartialEq)]
pub enum PoweredProtectionState {
    None,
    Screen { cells: f64 },
    Shield { cells: f64 },
}

/// `ProtectionChannel` (`keyof ArmorState`) in `src/contracts/gameplay.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectionChannel {
    Regular,
    Powered,
}

/// `ArmorState` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorState {
    pub regular: RegularArmorState,
    pub powered: PoweredProtectionState,
}

/// One committed damage mutation.
#[derive(Clone, Debug, PartialEq)]
pub enum DamageMutation {
    Health { before: f64, after: f64 },
    Armor { before: ArmorState, after: ArmorState },
    SourceVelocity { before: crate::math::Vec3, after: crate::math::Vec3, movement_provider: ProviderId },
    Impulse { impulse: crate::math::Vec3, movement_provider: ProviderId },
}

/// Decision feedback for the Q2/Q3 damage reports.
#[derive(Clone, Debug, PartialEq)]
pub enum DamageDecisionFeedback {
    Q2 { power_armor: f64, armor: f64, blood: f64, knockback: f64 },
    Q3 { knockback: f64, battlesuit: bool },
}

/// `DamageDecision` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageDecision {
    pub request: DamageRequest,
    pub mutations: Vec<DamageMutation>,
    pub applied_damage: f64,
    pub reaction: String,
    pub feedback: Option<DamageDecisionFeedback>,
}

/// `DamageOutcome` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum DamageOutcome {
    StaleTarget { request: DamageRequest },
    Committed { decision: DamageDecision, survived: bool },
}

/// `TransitionDecision` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TransitionDecision {
    Stay { blocked: Vec<ObjectiveId> },
    Round { winner: Option<String> },
    Travel { map: String, spawn_point: String, complete_campaign: bool },
    CampaignComplete { campaign: ProviderId },
}
