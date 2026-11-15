// SPDX-License-Identifier: GPL-2.0-or-later
//! Gameplay intent contracts.
//! Port of `src/contracts/gameplay.ts` (arsenal subset + completion).

use crate::identity::{ActorId, OwnedActor, ProviderId};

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

// --- Completion: remaining `gameplay.ts` contracts ---

/// `ActivePowerupTimer` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivePowerupTimer {
    pub item: ItemId,
    pub label: String,
    pub remaining_seconds: f64,
}

/// `SourceDamageModifier` in `src/contracts/gameplay.ts`.
///
/// Original attacker damage policy evaluated at hit time.
pub trait SourceDamageModifier {
    fn owner(&self) -> &ProviderId;
    fn transform(&self, attacker: Option<ActorId>, amount: f64) -> f64;
}

/// `ArmorDamageFlags` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorDamageFlags {
    pub stage: Option<ArmorStageKind>,
    pub no_armor: bool,
    pub no_power_armor: bool,
    pub no_regular_armor: bool,
    pub energy: bool,
    pub regular_protection_scale: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorStageKind {
    Power,
    Regular,
}

/// `ArmorResult` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorResult {
    pub armor: ArmorState,
    pub power_saved: f64,
    pub regular_saved: f64,
}

/// Geometry subset of `DamageRequest` used by armor stages.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageGeometry {
    pub direction: crate::math::Vec3,
    pub point: crate::math::Vec3,
    pub normal: crate::math::Vec3,
}

/// `ArmorStageInput` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorStageInput {
    pub request: DamageRequest,
    pub geometry: DamageGeometry,
    pub amount: f64,
    pub flags: ArmorDamageFlags,
}

/// `ArmorStageResult` in `src/contracts/gameplay.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorStageResult {
    pub saved: f64,
}

/// `ProtectionChange` per channel.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionChangeRegular {
    pub before: RegularArmorState,
    pub after: RegularArmorState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionChangePowered {
    pub before: PoweredProtectionState,
    pub after: PoweredProtectionState,
}

/// `ProtectionStore` in `src/contracts/gameplay.ts`: one committed store
/// across the component's owned channels; never repeats the write.
#[derive(Clone, Debug, PartialEq)]
pub enum ProtectionStore {
    Both {
        regular: ProtectionChangeRegular,
        powered: ProtectionChangePowered,
    },
    RegularOnly {
        regular: ProtectionChangeRegular,
    },
    PoweredOnly {
        powered: ProtectionChangePowered,
    },
}

/// `ProtectionObserver` in `src/contracts/gameplay.ts`.
pub trait ProtectionObserver {
    fn stored(&mut self, change: &ProtectionStore);
}

/// `CombatState` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatState {
    pub health: f64,
    pub armor: ArmorState,
    pub mass: f64,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub no_knockback: Option<bool>,
    pub team: Option<String>,
}

/// `CurrentCombatState` in `src/contracts/gameplay.ts`.
pub trait CurrentCombatState {
    fn target(&self) -> Option<CombatState>;
    fn attacker(&self) -> Option<CombatState>;
}

/// `CombatResult` (`Pick<DamageDecision, "appliedDamage"|"reaction"|"feedback">`).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatResult {
    pub applied_damage: f64,
    pub reaction: String,
    pub feedback: Option<DamageDecisionFeedback>,
}

/// `CombatProgress` in `src/contracts/gameplay.ts` (synchronous only).
#[derive(Clone, Debug, PartialEq)]
pub enum CombatProgress {
    Complete { request: DamageRequest, mutations: Vec<DamageMutation>, result: CombatResult },
    ArmorStage { request: DamageRequest, mutations: Vec<DamageMutation>, channel: ProtectionChannel, input: ArmorStageInput },
    SourceContinuation { request: DamageRequest, mutations: Vec<DamageMutation> },
}

/// `DamagePreparation` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum DamagePreparation {
    Continue { amount: f64 },
    Cancel,
}

/// `CombatPolicy` in `src/contracts/gameplay.ts`.
pub trait CombatPolicy {
    fn id(&self) -> &ProviderId;
    fn prepare(&self, _request: &DamageRequest, _target: &CombatState, _attacker: Option<&CombatState>) -> Option<DamagePreparation> { None }
    fn decide(&self, request: &DamageRequest, target: &CombatState, attacker: Option<&CombatState>, prepared: Option<f64>) -> CombatProgress;
    fn after_health(&self, _decision: &DamageDecision, _current: &dyn CurrentCombatState) -> Option<String> { None }
}

/// `DamageAuthority` in `src/contracts/gameplay.ts`.
pub trait DamageAuthority {
    fn apply(&mut self, request: DamageRequest) -> DamageOutcome;
}

/// `InventoryTable` in `src/contracts/gameplay.ts`.
pub trait InventoryTable {
    fn entries(&self, actor: ActorId) -> Vec<InventoryEntry>;
    fn count(&self, actor: ActorId, item: &ItemId) -> i32;
    fn consume(&mut self, actor: OwnedActor, item: &ItemId, count: i32) -> bool;
    fn give(&mut self, actor: OwnedActor, item: &ItemId, count: i32) -> i32;
}

/// `TransitionIntent` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TransitionIntent {
    CampaignLevel { campaign: ProviderId, map: String, spawn_point: String, gates: Vec<MissionGate>, cause: Option<ActorId> },
    CampaignComplete { campaign: ProviderId, gates: Vec<MissionGate> },
    RoundComplete { match_id: ProviderId, winner: Option<String> },
    MatchRotation { match_id: ProviderId, map: String },
}

/// `TransitionMode` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TransitionMode {
    Campaign { campaign: ProviderId, allow_round_restart: bool },
    Competitive { match_id: ProviderId },
    Combined { campaign: ProviderId, match_id: ProviderId, level_authority: String, simultaneous: String },
}

/// `TransitionCoordinator` in `src/contracts/gameplay.ts`.
pub trait TransitionCoordinator {
    fn resolve(&self, mode: &TransitionMode, intents: &[TransitionIntent]) -> TransitionDecision;
    fn commit(&mut self, decision: TransitionDecision);
}

/// Helpers mirroring TS validations for the arsenal subset.
/// `ArsenalIntent` impulse absence means "no impulse"; negative impulse is
/// rejected by contract owners (TS validates at policy layer).
pub fn arsenal_intent_is_noop(intent: &ArsenalIntent) -> bool {
    intent.weapon.is_none() && !intent.use_holdable && intent.impulse.is_none()
}

/// `InventoryEntry.countPolicy` absence selects a stack; present source-counter
/// retains signed arithmetic.
pub fn inventory_entry_is_stack(entry: &InventoryEntry) -> bool {
    entry.count_policy.is_none() || matches!(entry.count_policy, Some(InventoryCountPolicy::Stack))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_powerup_timer_shape() {
        let timer = ActivePowerupTimer { item: "q1:item_health".to_string(), label: "Health".to_string(), remaining_seconds: 30.0 };
        assert_eq!(timer.remaining_seconds, 30.0);
        assert!(timer.item.contains(':'));
    }

    #[test]
    fn armor_flags_defaults() {
        let flags = ArmorDamageFlags { stage: None, no_armor: false, no_power_armor: false, no_regular_armor: false, energy: false, regular_protection_scale: None };
        assert!(!flags.no_armor);
        assert_eq!(flags.stage, None);
    }

    #[test]
    fn armor_result_fields() {
        let state = ArmorState { regular: RegularArmorState::None, powered: PoweredProtectionState::None };
        let result = ArmorResult { armor: state.clone(), power_saved: 5.0, regular_saved: 10.0 };
        assert_eq!(result.power_saved + result.regular_saved, 15.0);
    }

    #[test]
    fn combat_state_no_knockback() {
        let mut state = CombatState { health: 100.0, armor: ArmorState { regular: RegularArmorState::None, powered: PoweredProtectionState::None }, mass: 80.0, can_take_damage: true, invulnerable: false, no_knockback: Some(true), team: None };
        assert_eq!(state.no_knockback, Some(true));
        state.team = Some("red".to_string());
        assert_eq!(state.team.as_deref(), Some("red"));
    }

    #[test]
    fn damage_preparation_variants() {
        let cont = DamagePreparation::Continue { amount: 42.0 };
        assert!(matches!(cont, DamagePreparation::Continue { amount } if amount == 42.0));
        let cancel = DamagePreparation::Cancel;
        assert!(matches!(cancel, DamagePreparation::Cancel));
    }

    #[test]
    fn combat_result_pick() {
        let result = CombatResult { applied_damage: 25.0, reaction: "pain".to_string(), feedback: None };
        assert_eq!(result.reaction, "pain");
    }

    #[test]
    fn transition_intent_round() {
        let intent = TransitionIntent::RoundComplete { match_id: "prov:match".to_string(), winner: Some("red".to_string()) };
        assert!(matches!(intent, TransitionIntent::RoundComplete { winner: Some(ref w), .. } if w == "red"));
    }

    #[test]
    fn arsenal_intent_noop_detection() {
        let empty = ArsenalIntent { provider: "p".to_string(), weapon: None, use_holdable: false, impulse: None };
        assert!(arsenal_intent_is_noop(&empty));
        let active = ArsenalIntent { provider: "p".to_string(), weapon: Some("q1:weapon".to_string()), use_holdable: false, impulse: None };
        assert!(!arsenal_intent_is_noop(&active));
        let holdable = ArsenalIntent { provider: "p".to_string(), weapon: None, use_holdable: true, impulse: None };
        assert!(!arsenal_intent_is_noop(&holdable));
    }

    #[test]
    fn inventory_stack_detection() {
        let entry = InventoryEntry { item: "q1:ammo".to_string(), count: 5, capacity: 100, count_policy: None };
        assert!(inventory_entry_is_stack(&entry));
        let counter = InventoryEntry { item: "q1:ammo".to_string(), count: -5, capacity: 100, count_policy: Some(InventoryCountPolicy::SourceCounter { arithmetic: SourceArithmetic::Int32 }) };
        assert!(!inventory_entry_is_stack(&counter));
    }

    #[test]
    fn combat_progress_shapes() {
        let req = DamageRequest {
            attack: AttackProvenance {
                sequence: 1,
                time: crate::time::SourceTime::Seconds(0.0),
                attacker: None,
                inflictor: None,
                originating_projectile: None,
                weapon: None,
                weapon_provider: "p".to_string(),
                damage_powerup_owner: None,
                combat_provider: "p".to_string(),
                inventory_provider: "p".to_string(),
                movement_provider: "p".to_string(),
                cause: AttackProvenanceCause::Q1 { death_type: "death".to_string(), armor_effect: None },
            },
            target: {
                let owner = crate::identity::create_identity_owner("t");
                owner.actor(0, 1)
            },
            amount: 10.0,
            knockback: 0.0,
            direction: crate::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            point: crate::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            normal: crate::math::Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            delivery: "direct".to_string(),
        };
        let complete = CombatProgress::Complete { request: req.clone(), mutations: vec![], result: CombatResult { applied_damage: 10.0, reaction: "none".to_string(), feedback: None } };
        assert!(matches!(complete, CombatProgress::Complete { result, .. } if result.applied_damage == 10.0));
        let geometry = DamageGeometry { direction: req.direction, point: req.point, normal: req.normal };
        let flags = ArmorDamageFlags { stage: None, no_armor: false, no_power_armor: false, no_regular_armor: false, energy: false, regular_protection_scale: None };
        let input = ArmorStageInput { request: req.clone(), geometry, amount: 10.0, flags };
        let stage = CombatProgress::ArmorStage { request: req, mutations: vec![], channel: ProtectionChannel::Regular, input };
        assert!(matches!(stage, CombatProgress::ArmorStage { channel: ProtectionChannel::Regular, .. }));
    }
}
