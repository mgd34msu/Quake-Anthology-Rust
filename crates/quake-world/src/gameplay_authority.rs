// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Gameplay authority live class.
//! Port of the `GameplayAuthority` class in
//! `src/world/gameplay/authority.ts` over the existing in-crate
//! kernels and traits: the [`PolicyRegistry`] (`register` in
//! `authority.ts`), the [`ModOperation`] damage table
//! (`mod-composition.ts`), the [`apply_damage`] canonical commit
//! (`authority.ts` apply subset), the [`admit_damage`] /
//! [`handled_outcome`] admission chain (`pipeline.rs`), and the
//! armor kernels in [`crate::gameplay`].
//!
//! The class binds combat state per actor ([`CombatStateBinding`]),
//! dispatches damage through the mod-composed damage operation, and
//! books protection reservations per channel. Bindings and hooks
//! sit behind interior mutability so the canonical path stays a
//! `Fn` continuation for the operation table. Source-shape host
//! seams stay behind traits and are documented as host-only:
//!
//! * source damage cursors and the `SourceDamageObserver` store
//!   reconciliation (nested stores during a source hit),
//! * source armor stage attachment (`SourceArmorStage::bind`),
//! * pickup protection reentry (`withPickupProtection`) and the
//!   copied-primary armor view,
//! * actor-release detachment is explicit: the host calls
//!   [`GameplayAuthority::release`] when the registry releases an
//!   actor (TS wires `actors.onRelease`).

use crate::authority::{apply_damage, capture_request, DamageOutcome, DamageRequest, PolicyRegistry};
use crate::gameplay::{ArmorDamageFlags, ArmorState, CombatState, RegularArmorState, VictimArmorContext};
use crate::mod_operation::ModOperation;
use crate::pipeline::{admit_damage, handled_outcome, Preparation};
use quake_contracts::gameplay::ItemId;
use quake_contracts::identity::{ActorId, OwnedActor, ProviderId};
use quake_contracts::math::Vec3;
use std::cell::{Cell, RefCell};

/// Combat traits (`CombatTraits` in `authority.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatTraits {
    pub can_take_damage: bool,
    pub mass: f32,
    pub invulnerable: bool,
    pub team: Option<String>,
    pub no_knockback: bool,
}

/// Damage admission (`admitDamage` in `authority.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageAdmission {
    Continue,
    Handled,
}

/// Source damage adjustment (`adjustDamage` in `authority.ts`):
/// the replacement amount and knockback, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageAdjustment {
    pub amount: f32,
    pub knockback: f32,
}

/// Source combat state (`CombatStateBinding` in `authority.ts`).
/// `read`/`write_health`/`write_armor`/`write_traits` are the
/// source stores; the optional admission/adjustment hooks ride the
/// canonical path.
pub trait CombatStateBinding {
    fn read(&self) -> CombatState;
    fn write_health(&mut self, health: f32);
    fn write_armor(&mut self, armor: ArmorState);
    fn write_traits(&mut self, traits: CombatTraits);
    fn admit_damage(&self, _request: &DamageRequest) -> DamageAdmission {
        DamageAdmission::Continue
    }
    fn adjust_damage(&self, _request: &DamageRequest) -> Option<DamageAdjustment> {
        None
    }
}

/// Power-armor cell inventory (`PowerArmorCellBinding` in
/// `authority.ts`): the shared energy-weapon/power-armor field.
pub trait PowerArmorCellBinding {
    fn read(&self) -> f32;
    fn write(&mut self, count: f32);
}

/// Host hooks (`GameplayHooks` in `authority.ts`). Team identity,
/// damage permission, impulse routing, reaction feedback, and
/// confirmed-outcome observation all default to pass-through; the
/// host overrides the ones its providers need. The movement
/// provider id TS passes to `impulse` is host-only here (the
/// reduced request carries no movement provenance).
pub trait GameplayHooks {
    fn team(&self, _actor: &ActorId) -> Option<String> {
        None
    }
    fn damage_allowed(&self, _request: &DamageRequest) -> bool {
        true
    }
    fn impulse(&mut self, _actor: &OwnedActor, _impulse: Vec3) {}
    fn before_reaction(&mut self, _actor: &OwnedActor, _outcome: &DamageOutcome) {}
    fn confirmed(&mut self, _outcome: &DamageOutcome) {}
}

/// Owned combat state for [`GameplayAuthority::create`]: the copied
/// binding the authority writes through.
pub struct OwnedCombatBinding {
    state: CombatState,
    admit: Option<Box<dyn Fn(&DamageRequest) -> DamageAdmission>>,
}

impl OwnedCombatBinding {
    /// Copied combat state (`create` in `authority.ts` with no
    /// admission hook).
    pub fn new(state: CombatState) -> Self {
        OwnedCombatBinding {
            state,
            admit: None,
        }
    }

    /// Copy plus an admission hook.
    pub fn with_admit(
        mut self,
        admit: impl Fn(&DamageRequest) -> DamageAdmission + 'static,
    ) -> Self {
        self.admit = Some(Box::new(admit));
        self
    }
}

impl CombatStateBinding for OwnedCombatBinding {
    fn read(&self) -> CombatState {
        self.state.clone()
    }

    fn write_health(&mut self, health: f32) {
        self.state.health = health;
    }

    fn write_armor(&mut self, armor: ArmorState) {
        self.state.armor = armor;
    }

    fn write_traits(&mut self, traits: CombatTraits) {
        self.state.can_take_damage = traits.can_take_damage;
        self.state.mass = traits.mass;
        self.state.invulnerable = traits.invulnerable;
        self.state.team = traits.team;
        self.state.no_knockback = traits.no_knockback;
    }

    fn admit_damage(&self, request: &DamageRequest) -> DamageAdmission {
        match &self.admit {
            Some(admit) => admit(request),
            None => DamageAdmission::Continue,
        }
    }
}

/// Protection channel (`ProtectionChannel` in `authority.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProtectionChannel {
    Regular,
    Powered,
}

/// Protection admission (`ProtectionAdmission` in `authority.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum ProtectionAdmission {
    Claim,
    ReplacePrimary { owner: ProviderId },
    ReplaceCurrentPrimary,
}

/// Protection claim (`ProtectionClaim` in `authority.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionClaim {
    pub owner: ProviderId,
    pub rule: String,
    pub admission: ProtectionAdmission,
}

/// Protection binding (`ProtectionBinding` in `authority.ts`):
/// the absorbed source armor stage identity plus the inventory
/// items it owns. The absorb itself runs in the host's source
/// armor (host-only stage attachment); inventory items report
/// after `bind_protection`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionBinding {
    pub owner: ProviderId,
    pub rule: String,
    pub admission: ProtectionAdmission,
    pub channel: ProtectionChannel,
    pub inventory_items: Vec<ItemId>,
}

struct ProtectionSlot {
    claim: ProtectionClaim,
    bound: ProtectionBinding,
}

/// `GameplayAuthority` in `src/world/gameplay/authority.ts`.
pub struct GameplayAuthority {
    policies: PolicyRegistry,
    damage_operation: ModOperation<DamageRequest, DamageOutcome>,
    bindings: RefCell<Vec<(OwnedActor, Box<dyn CombatStateBinding>)>>,
    power_cells: Vec<(OwnedActor, Box<dyn PowerArmorCellBinding>)>,
    protection: Vec<(OwnedActor, [Option<ProtectionSlot>; 2])>,
    hooks: RefCell<Box<dyn GameplayHooks>>,
    active_hits: Cell<usize>,
    active_pickups: Cell<usize>,
}

fn index_of<T: ?Sized>(
    entries: &[(OwnedActor, Box<T>)],
    actor: &ActorId,
) -> Option<usize> {
    entries
        .iter()
        .position(|(owned, _)| owned.id().equals(actor))
}

fn channel_index(channel: ProtectionChannel) -> usize {
    match channel {
        ProtectionChannel::Regular => 0,
        ProtectionChannel::Powered => 1,
    }
}

impl GameplayAuthority {
    /// `new GameplayAuthority` in `authority.ts`: the actor
    /// registry, callbacks table, and hooks are the host seams;
    /// this class owns the policy registry, the damage operation,
    /// and the per-actor bindings.
    pub fn new(hooks: Box<dyn GameplayHooks>) -> Self {
        GameplayAuthority {
            policies: PolicyRegistry::new(),
            damage_operation: ModOperation::new("damage"),
            bindings: RefCell::new(Vec::new()),
            power_cells: Vec::new(),
            protection: Vec::new(),
            hooks: RefCell::new(hooks),
            active_hits: Cell::new(0),
            active_pickups: Cell::new(0),
        }
    }

    /// Combat policy table (`register` in `authority.ts`).
    pub fn policies(&self) -> &PolicyRegistry {
        &self.policies
    }

    /// The mod-composed damage operation (`damageOperation` in
    /// `authority.ts`): hosts register transform/replace/observe
    /// contributions here.
    pub fn damage_operation(&mut self) -> &mut ModOperation<DamageRequest, DamageOutcome> {
        &mut self.damage_operation
    }

    /// `register` in `authority.ts`.
    pub fn register_policy(&mut self, policy_id: &str) -> Result<u64, String> {
        self.policies.register(policy_id)
    }

    /// `unregister` in `authority.ts` (token-checked).
    pub fn unregister_policy(&mut self, policy_id: &str, token: u64) -> bool {
        self.policies.unregister(policy_id, token)
    }

    /// `bind` in `authority.ts`.
    pub fn bind(
        &mut self,
        actor: OwnedActor,
        binding: Box<dyn CombatStateBinding>,
    ) -> Result<(), String> {
        if index_of(&self.bindings.borrow(), actor.id()).is_some() {
            return Err("Actor already has a combat binding".to_string());
        }
        self.bindings.borrow_mut().push((actor, binding));
        Ok(())
    }

    /// `rebind` in `authority.ts`.
    pub fn rebind(
        &mut self,
        actor: OwnedActor,
        binding: Box<dyn CombatStateBinding>,
    ) -> Result<(), String> {
        if self
            .protection
            .iter()
            .any(|(owned, slots)| owned.id().equals(actor.id()) && slots.iter().any(Option::is_some))
        {
            return Err(
                "Cannot replace a combat binding with a reserved protection owner".to_string(),
            );
        }
        if let Some(index) = index_of(&self.bindings.borrow(), actor.id()) {
            self.bindings.borrow_mut()[index].1 = binding;
        } else {
            self.bindings.borrow_mut().push((actor, binding));
        }
        Ok(())
    }

    /// `create` in `authority.ts`: install a copied combat state.
    pub fn create(
        &mut self,
        actor: OwnedActor,
        initial: CombatState,
    ) -> Result<(), String> {
        if matches!(initial.armor.regular, RegularArmorState::Source { .. }) {
            return Err("Copied primary armor cannot own a source formula".to_string());
        }
        self.bind(actor, Box::new(OwnedCombatBinding::new(initial)))
    }

    /// `read` in `authority.ts`.
    pub fn read(&self, actor: &ActorId) -> Option<CombatState> {
        let index = index_of(&self.bindings.borrow(), actor)?;
        Some(self.bindings.borrow()[index].1.read())
    }

    /// `bindPowerArmorCells` in `authority.ts`.
    pub fn bind_power_armor_cells(
        &mut self,
        actor: OwnedActor,
        cells: Box<dyn PowerArmorCellBinding>,
    ) -> Result<(), String> {
        if index_of(&self.power_cells, actor.id()).is_some() {
            return Err("Power armor cells already have an inventory binding".to_string());
        }
        if let Some((_, slots)) = self
            .protection
            .iter()
            .find(|(owned, _)| owned.id().equals(actor.id()))
        {
            if slots[channel_index(ProtectionChannel::Powered)].is_some() {
                return Err(
                    "Cannot replace primary power ownership after a component reserved it"
                        .to_string(),
                );
            }
        }
        self.power_cells.push((actor, cells));
        Ok(())
    }

    fn protection_slots(&mut self, actor: &OwnedActor) -> &mut [Option<ProtectionSlot>; 2] {
        if let Some(position) = self
            .protection
            .iter()
            .position(|(owned, _)| owned.id().equals(actor.id()))
        {
            &mut self.protection[position].1
        } else {
            self.protection.push((actor.clone(), [None, None]));
            let position = self.protection.len() - 1;
            &mut self.protection[position].1
        }
    }

    /// `reserveProtection` in `authority.ts` (claim bookkeeping;
    /// source stage attachment is host-only).
    pub fn reserve_protection(
        &mut self,
        actor: &OwnedActor,
        channel: ProtectionChannel,
        claim: ProtectionClaim,
    ) -> Result<(), String> {
        if self.active_hits.get() != 0 {
            return Err("Cannot reserve protection during combat execution".to_string());
        }
        if index_of(&self.bindings.borrow(), actor.id()).is_none() {
            return Err("Actor has no combat binding".to_string());
        }
        let slots = self.protection_slots(actor);
        if slots[channel_index(channel)].is_some() {
            return Err("Protection channel already has a component owner".to_string());
        }
        let binding = ProtectionBinding {
            owner: claim.owner.clone(),
            rule: claim.rule.clone(),
            admission: claim.admission.clone(),
            channel,
            inventory_items: Vec::new(),
        };
        slots[channel_index(channel)] = Some(ProtectionSlot { claim, bound: binding });
        Ok(())
    }

    /// `bindProtection` in `authority.ts`.
    pub fn bind_protection(
        &mut self,
        actor: &OwnedActor,
        binding: ProtectionBinding,
    ) -> Result<(), String> {
        if self.active_hits.get() != 0 {
            return Err("Cannot attach protection during combat execution".to_string());
        }
        let slots = self.protection_slots(actor);
        let slot = slots[channel_index(binding.channel)]
            .as_mut()
            .ok_or_else(|| "Protection reservation is closed".to_string())?;
        if slot.claim.owner != binding.owner
            || slot.claim.rule != binding.rule
            || std::mem::discriminant(&slot.claim.admission)
                != std::mem::discriminant(&binding.admission)
        {
            return Err("Protection binding differs from its reservation".to_string());
        }
        slot.bound = binding;
        Ok(())
    }

    /// `closeProtection` counterpart: drop a reservation (the
    /// source stage detach is host-only).
    pub fn close_protection(
        &mut self,
        actor: &OwnedActor,
        channel: ProtectionChannel,
    ) {
        if let Some((_, slots)) = self
            .protection
            .iter_mut()
            .find(|(owned, _)| owned.id().equals(actor.id()))
        {
            slots[channel_index(channel)] = None;
        }
    }

    /// `protectionOwner` in `authority.ts`.
    pub fn protection_owner(
        &self,
        actor: &ActorId,
        channel: ProtectionChannel,
    ) -> Option<ProviderId> {
        self.protection
            .iter()
            .find(|(owned, _)| owned.id().equals(actor))
            .and_then(|(_, slots)| slots[channel_index(channel)].as_ref())
            .map(|slot| slot.claim.owner.clone())
    }

    /// `protectionInventoryItems` in `authority.ts`.
    pub fn protection_inventory_items(
        &self,
        actor: &ActorId,
        channel: ProtectionChannel,
    ) -> Vec<ItemId> {
        self.protection
            .iter()
            .find(|(owned, _)| owned.id().equals(actor))
            .and_then(|(_, slots)| slots[channel_index(channel)].as_ref())
            .map(|slot| slot.bound.inventory_items.clone())
            .unwrap_or_default()
    }

    /// `assertIdle` in `authority.ts`.
    pub fn assert_idle(&self) -> Result<(), String> {
        if self.active_hits.get() != 0 || self.active_pickups.get() != 0 {
            return Err("Cannot checkpoint during combat or pickup execution".to_string());
        }
        Ok(())
    }

    /// Actor release (`actors.onRelease` in `authority.ts`):
    /// detach protection slots, bindings, and power-armor cells.
    pub fn release(&mut self, actor: &OwnedActor) {
        self.protection
            .retain(|(owned, _)| !owned.id().equals(actor.id()));
        self.bindings
            .borrow_mut()
            .retain(|(owned, _)| !owned.id().equals(actor.id()));
        self.power_cells
            .retain(|(owned, _)| !owned.id().equals(actor.id()));
    }

    /// `apply` in `authority.ts`: dispatch the canonical damage
    /// path through the mod-composed damage operation.
    pub fn apply(
        &mut self,
        request: DamageRequest,
        flags: &ArmorDamageFlags,
        context: &VictimArmorContext,
    ) -> DamageOutcome {
        let operation = std::mem::replace(&mut self.damage_operation, ModOperation::new("damage"));
        let result = operation.dispatch(
            request,
            &|request: DamageRequest| self.apply_canonical(&request, flags, context),
            None,
        );
        self.damage_operation = operation;
        result
    }

    /// The canonical path behind the operation (`applyCanonical` in
    /// `authority.ts`): admission, source adjustments, armor
    /// stages, health commit, and the reaction/impulse/confirmed
    /// callbacks. The host dispatches this through
    /// [`Self::damage_operation`] when it needs a different
    /// composition than [`Self::apply`].
    pub fn apply_canonical(
        &self,
        request: &DamageRequest,
        flags: &ArmorDamageFlags,
        context: &VictimArmorContext,
    ) -> DamageOutcome {
        let target = request.target.clone();
        let captured = capture_request(request).unwrap_or_else(|_| request.clone());
        let index = match index_of(&self.bindings.borrow(), &target) {
            Some(index) => index,
            None => {
                return DamageOutcome::StaleTarget {
                    target,
                    amount: captured.amount,
                };
            }
        };
        let state = self.bindings.borrow()[index].1.read();
        let prepared = Preparation::Continue(captured.amount);
        let handled = {
            let bindings = self.bindings.borrow();
            bindings[index].1.admit_damage(&captured) == DamageAdmission::Handled
        };
        let allowed = self.hooks.borrow().damage_allowed(&captured);
        match admit_damage(handled, allowed, Some(prepared)) {
            Preparation::Cancel => {
                let outcome = handled_outcome(state.health > 0.0);
                self.hooks.borrow_mut().confirmed(&outcome);
                return outcome;
            }
            Preparation::Continue(_) => {}
        }
        let mut adjusted = captured.clone();
        if let Some(adjustment) = self.bindings.borrow()[index]
            .1
            .adjust_damage(&captured)
        {
            adjusted.amount = adjustment.amount;
            adjusted.knockback = adjustment.knockback;
        }
        let outcome = apply_damage(Some(&state), &target, &adjusted, flags, context);
        match &outcome {
            DamageOutcome::StaleTarget { .. } => outcome,
            DamageOutcome::Committed {
                new_health,
                new_armor,
                knockback_velocity,
                ..
            } => {
                let actor = self.bindings.borrow()[index].0.clone();
                {
                    let mut bindings = self.bindings.borrow_mut();
                    bindings[index].1.write_health(*new_health);
                    bindings[index].1.write_armor(new_armor.clone());
                }
                self.hooks.borrow_mut().before_reaction(&actor, &outcome);
                let zero = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
                if *knockback_velocity != zero && !state.no_knockback {
                    self.hooks.borrow_mut().impulse(&actor, *knockback_velocity);
                }
                self.hooks.borrow_mut().confirmed(&outcome);
                outcome
            }
        }
    }
}
