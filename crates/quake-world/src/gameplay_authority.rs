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

use crate::authority::{
    apply_damage, capture_request, DamageOutcome, DamageRequest, PolicyRegistry,
};
use crate::gameplay::{
    ArmorDamageFlags, ArmorState, CombatState, PoweredProtectionState, RegularArmorState,
    VictimArmorContext,
};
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
    /// Whether this binding already carries admission logic
    /// (`admitDamage` in `authority.ts`); the authority checks this
    /// before layering another admission hook onto the binding.
    fn has_admit_damage(&self) -> bool {
        false
    }
    /// Whether this binding already carries a source damage
    /// adjustment (`adjustDamage` in `authority.ts`); the authority
    /// checks this before layering another adjustment onto the
    /// binding.
    fn has_adjust_damage(&self) -> bool {
        false
    }
    /// Legacy armor view normalizer (`normalizeLegacyArmor` in
    /// `authority.ts`): the source representation maps into the
    /// authority's armor shape; the default is pass-through.
    fn normalize_legacy_armor(&self, armor: &ArmorState) -> ArmorState {
        armor.clone()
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
        OwnedCombatBinding { state, admit: None }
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

    fn has_admit_damage(&self) -> bool {
        self.admit.is_some()
    }
}

/// Placeholder installed for the duration of a hook-layering swap;
/// it never serves a read because the replacement lands inside the
/// same borrow.
struct EmptyBinding;

impl CombatStateBinding for EmptyBinding {
    fn read(&self) -> CombatState {
        CombatState::new(0.0, ArmorState::none(), 0.0, false, false, None)
    }

    fn write_health(&mut self, _health: f32) {}

    fn write_armor(&mut self, _armor: ArmorState) {}

    fn write_traits(&mut self, _traits: CombatTraits) {}
}

/// Admission/adjustment layer (`bindDamageAdmission` /
/// `bindDamageAdjustment` in `authority.ts`): wraps the live
/// binding with one or both source hooks. The wrapped binding
/// keeps answering the canonical path, so a layered hook observes
/// exactly the same admission, then adjustment, ordering as a
/// binding that declared them natively.
struct HookedBinding {
    inner: Box<dyn CombatStateBinding>,
    admit: Option<Box<dyn Fn(&DamageRequest) -> DamageAdmission>>,
    adjust: Option<Box<dyn Fn(&DamageRequest) -> Option<DamageAdjustment>>>,
}

impl CombatStateBinding for HookedBinding {
    fn read(&self) -> CombatState {
        self.inner.read()
    }

    fn write_health(&mut self, health: f32) {
        self.inner.write_health(health);
    }

    fn write_armor(&mut self, armor: ArmorState) {
        self.inner.write_armor(armor);
    }

    fn write_traits(&mut self, traits: CombatTraits) {
        self.inner.write_traits(traits);
    }

    fn admit_damage(&self, request: &DamageRequest) -> DamageAdmission {
        match &self.admit {
            Some(admit) => admit(request),
            None => self.inner.admit_damage(request),
        }
    }

    fn adjust_damage(&self, request: &DamageRequest) -> Option<DamageAdjustment> {
        match &self.adjust {
            Some(adjust) => adjust(request),
            None => self.inner.adjust_damage(request),
        }
    }

    fn has_admit_damage(&self) -> bool {
        self.admit.is_some() || self.inner.has_admit_damage()
    }

    fn has_adjust_damage(&self) -> bool {
        self.adjust.is_some() || self.inner.has_adjust_damage()
    }

    fn normalize_legacy_armor(&self, armor: &ArmorState) -> ArmorState {
        self.inner.normalize_legacy_armor(armor)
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

fn index_of<T: ?Sized>(entries: &[(OwnedActor, Box<T>)], actor: &ActorId) -> Option<usize> {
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

/// `setRegularPoints` in `authority.ts`: the selected armor with
/// its points replaced; `None` carries no points to replace.
fn with_points(regular: &RegularArmorState, points: f32) -> RegularArmorState {
    match regular {
        RegularArmorState::None => RegularArmorState::None,
        RegularArmorState::Q1 {
            absorption, item, ..
        } => RegularArmorState::Q1 {
            points,
            absorption: *absorption,
            item: item.clone(),
        },
        RegularArmorState::Q2 {
            normal_protection,
            energy_protection,
            item,
            ..
        } => RegularArmorState::Q2 {
            points,
            normal_protection: *normal_protection,
            energy_protection: *energy_protection,
            item: item.clone(),
        },
        RegularArmorState::Q3 { protection, .. } => RegularArmorState::Q3 {
            points,
            protection: *protection,
        },
        RegularArmorState::Source { item, .. } => RegularArmorState::Source {
            points,
            item: item.clone(),
        },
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
        if self.protection.iter().any(|(owned, slots)| {
            owned.id().equals(actor.id()) && slots.iter().any(Option::is_some)
        }) {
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
    pub fn create(&mut self, actor: OwnedActor, initial: CombatState) -> Result<(), String> {
        if matches!(initial.armor.regular, RegularArmorState::Source { .. }) {
            return Err("Copied primary armor cannot own a source formula".to_string());
        }
        self.bind(actor, Box::new(OwnedCombatBinding::new(initial)))
    }

    /// `create` in `authority.ts` with its `admitDamage` argument:
    /// install a copied combat state that also owns admission.
    pub fn create_with_admit(
        &mut self,
        actor: OwnedActor,
        initial: CombatState,
        admit: impl Fn(&DamageRequest) -> DamageAdmission + 'static,
    ) -> Result<(), String> {
        if matches!(initial.armor.regular, RegularArmorState::Source { .. }) {
            return Err("Copied primary armor cannot own a source formula".to_string());
        }
        self.bind(
            actor,
            Box::new(OwnedCombatBinding::new(initial).with_admit(admit)),
        )
    }

    /// `read` in `authority.ts`.
    pub fn read(&self, actor: &ActorId) -> Option<CombatState> {
        let index = index_of(&self.bindings.borrow(), actor)?;
        Some(self.bindings.borrow()[index].1.read())
    }

    /// `bindDamageAdjustment` in `authority.ts`: layer a source
    /// damage adjustment onto the live binding. Errors when the
    /// actor has no binding or already carries an adjustment.
    pub fn bind_damage_adjustment(
        &mut self,
        actor: &ActorId,
        adjust: impl Fn(&DamageRequest) -> Option<DamageAdjustment> + 'static,
    ) -> Result<(), String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        if self.bindings.borrow()[index].1.has_adjust_damage() {
            return Err("Actor already has source damage adjustment".to_string());
        }
        {
            let mut bindings = self.bindings.borrow_mut();
            let old = std::mem::replace(
                &mut bindings[index].1,
                Box::new(EmptyBinding) as Box<dyn CombatStateBinding>,
            );
            bindings[index].1 = Box::new(HookedBinding {
                inner: old,
                admit: None,
                adjust: Some(Box::new(adjust)),
            });
        }
        Ok(())
    }

    /// `bindDamageAdmission` in `authority.ts`: layer damage
    /// admission onto the live binding. Errors when the actor has
    /// no binding or already carries admission.
    pub fn bind_damage_admission(
        &mut self,
        actor: &ActorId,
        admit: impl Fn(&DamageRequest) -> DamageAdmission + 'static,
    ) -> Result<(), String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        if self.bindings.borrow()[index].1.has_admit_damage() {
            return Err("Actor already has source damage admission".to_string());
        }
        {
            let mut bindings = self.bindings.borrow_mut();
            let old = std::mem::replace(
                &mut bindings[index].1,
                Box::new(EmptyBinding) as Box<dyn CombatStateBinding>,
            );
            bindings[index].1 = Box::new(HookedBinding {
                inner: old,
                admit: Some(Box::new(admit)),
                adjust: None,
            });
        }
        Ok(())
    }

    /// `setHealth` in `authority.ts`. The source cursor
    /// observation (`observePublicWrite`) is host-only; without an
    /// active source hit the store alone is the observable effect.
    pub fn set_health(&mut self, actor: &ActorId, health: f32) -> Result<(), String> {
        if !health.is_finite() {
            return Err("Health must be finite".to_string());
        }
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        self.bindings.borrow_mut()[index].1.write_health(health);
        Ok(())
    }

    /// `setArmor` in `authority.ts`. The bound power-armor cell
    /// inventory tracks the powered channel when no protection
    /// component owns it; component protection writes stay
    /// host-only (reservations carry bookkeeping only).
    pub fn set_armor(&mut self, actor: &ActorId, armor: ArmorState) -> Result<(), String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        self.bindings.borrow_mut()[index]
            .1
            .write_armor(armor.clone());
        let protected = self
            .protection
            .iter()
            .find(|(owned, _)| owned.id().equals(actor))
            .map(|(_, slots)| slots[channel_index(ProtectionChannel::Powered)].is_some())
            .unwrap_or(false);
        if !protected {
            if let Some(cells_index) = index_of(&self.power_cells, actor) {
                let cells = match &armor.powered {
                    PoweredProtectionState::None => None,
                    PoweredProtectionState::Screen { cells }
                    | PoweredProtectionState::Shield { cells } => Some(*cells),
                };
                if let Some(cells) = cells {
                    if self.power_cells[cells_index].1.read() != cells {
                        self.power_cells[cells_index].1.write(cells);
                    }
                }
            }
        }
        Ok(())
    }

    /// `setRegularPoints` in `authority.ts`: grant points on the
    /// selected regular armor, or select `initial` when none is
    /// selected. A zero grant on none is a no-op.
    pub fn set_regular_points(
        &mut self,
        actor: &ActorId,
        points: f32,
        initial: Option<RegularArmorState>,
    ) -> Result<(), String> {
        if !points.is_finite() {
            return Err("Armor points must be finite".to_string());
        }
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        let armor = self.bindings.borrow()[index].1.read().armor;
        let regular = match armor.regular {
            RegularArmorState::None => {
                if points == 0.0 {
                    return Ok(());
                }
                match initial {
                    Some(selected) => with_points(&selected, points),
                    None => {
                        return Err(
                            "Armor points require an explicit regular armor selection".to_string()
                        )
                    }
                }
            }
            selected => with_points(&selected, points),
        };
        self.set_armor(
            actor,
            ArmorState {
                regular,
                powered: armor.powered,
            },
        )
    }

    /// `setRegularArmor` in `authority.ts`: replace the regular
    /// channel, keeping the powered channel.
    pub fn set_regular_armor(
        &mut self,
        actor: &ActorId,
        regular: RegularArmorState,
    ) -> Result<(), String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        let armor = self.bindings.borrow()[index].1.read().armor;
        self.set_armor(
            actor,
            ArmorState {
                regular,
                powered: armor.powered,
            },
        )
    }

    /// `setPoweredProtection` in `authority.ts`: replace the
    /// powered channel, keeping the regular channel.
    pub fn set_powered_protection(
        &mut self,
        actor: &ActorId,
        powered: PoweredProtectionState,
    ) -> Result<(), String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        let armor = self.bindings.borrow()[index].1.read().armor;
        self.set_armor(
            actor,
            ArmorState {
                regular: armor.regular,
                powered,
            },
        )
    }

    /// `setTraits` in `authority.ts`. The merged traits land on
    /// the binding's trait store; mass must be finite.
    pub fn set_traits(&mut self, actor: &ActorId, traits: CombatTraits) -> Result<(), String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        if !traits.mass.is_finite() {
            return Err("Actor mass must be finite".to_string());
        }
        self.bindings.borrow_mut()[index].1.write_traits(traits);
        Ok(())
    }

    /// `normalizeLegacyArmor` in `authority.ts`: the binding's
    /// legacy view normalizer, or pass-through when the binding
    /// declares none.
    pub fn normalize_legacy_armor(
        &self,
        actor: &ActorId,
        armor: &ArmorState,
    ) -> Result<ArmorState, String> {
        let index = index_of(&self.bindings.borrow(), actor)
            .ok_or_else(|| "Actor has no combat binding".to_string())?;
        Ok(self.bindings.borrow()[index]
            .1
            .normalize_legacy_armor(armor))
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
        slots[channel_index(channel)] = Some(ProtectionSlot {
            claim,
            bound: binding,
        });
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
    pub fn close_protection(&mut self, actor: &OwnedActor, channel: ProtectionChannel) {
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
        if let Some(adjustment) = self.bindings.borrow()[index].1.adjust_damage(&captured) {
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
                let zero = Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                };
                if *knockback_velocity != zero && !state.no_knockback {
                    self.hooks.borrow_mut().impulse(&actor, *knockback_velocity);
                }
                self.hooks.borrow_mut().confirmed(&outcome);
                outcome
            }
        }
    }
}
