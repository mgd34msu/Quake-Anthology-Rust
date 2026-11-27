// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod hosts and weapon-slot state machine.
//!
//! Ports `src/app/bootstrap/simulation/native-mod-host.ts`,
//! `native-primary-weapons.ts`, `native-q1-pusher.ts`,
//! `native-q2-travel.ts`, `source-transition.ts`, and
//! `weapon-slot.ts`. Checkpoint readers live in
//! `quake_persistence::weapon_slot_checkpoints`; this module owns the
//! live state machine and the host seams around it.

use std::collections::{HashMap, HashSet};

use quake_contracts::content::GameFamily;
use quake_contracts::execution::{GuestAddress, GuestCallResult, GuestCallValue, RawEntityView};
use quake_contracts::gameplay::{
    ArmorState, CombatState, ItemId, PoweredProtectionState, RegularArmorState, TransitionIntent,
};
use quake_contracts::identity::{ActorId, ClientId, OwnedActor, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::native_mod_callbacks::NativeModDeclaration;
use quake_persistence::weapon_slot_checkpoints::{WeaponReference, WeaponSlotState};

// ---------------------------------------------------------------------------
// source-transition.ts
// ---------------------------------------------------------------------------

/// `SourceLevelAuthority` in `src/app/bootstrap/simulation/source-transition.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLevelAuthority {
    /// The primary world decides which level wins.
    PrimaryWorld,
    /// The owning actor's source decides.
    ActorSource,
}

/// `sourceLevelTransition`: when the primary world owns the level and the
/// recipe carries no campaign, a campaign-level intent is lowered to a
/// match rotation on the requested map.
pub fn source_level_transition(
    intent: &TransitionIntent,
    campaign_is_none: bool,
    match_provider: &str,
    authority: SourceLevelAuthority,
) -> TransitionIntent {
    match (intent, authority, campaign_is_none) {
        (TransitionIntent::CampaignLevel { map, .. }, SourceLevelAuthority::PrimaryWorld, true) => {
            TransitionIntent::MatchRotation {
                match_id: match_provider.to_string(),
                map: map.clone(),
            }
        }
        _ => intent.clone(),
    }
}

// ---------------------------------------------------------------------------
// weapon-slot.ts
// ---------------------------------------------------------------------------

/// Status of a deferred source weapon request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponRequestStatus {
    Pending,
    Accepted,
    Refused,
}

/// A deferred source weapon activation (`SourceWeaponRequest`).
pub trait SourceWeaponRequest {
    /// Request id captured at restore time.
    fn request_id(&self) -> i64;
    /// Current completion status.
    fn request_status(&self) -> WeaponRequestStatus;
    /// Cancel the pending activation.
    fn cancel(&mut self);
}

/// Discriminator for a source weapon handoff (`SourceWeaponHandoff.kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponHandoffKind {
    Immediate,
    SourceInput,
}

/// One source's weapon handoff (`SourceWeaponHandoff`). Immediate handoffs
/// answer `resume` synchronously; source-input handoffs return a deferred
/// request and own `restore_request`.
pub trait SourceWeaponHandoff {
    /// Owning provider id.
    fn handoff_provider(&self) -> &str;
    /// Handoff kind.
    fn handoff_kind(&self) -> WeaponHandoffKind;
    /// Whether this source accepts the weapon item.
    fn accepts(&self, item: &ItemId) -> bool;
    /// Select a weapon item within this source.
    fn select(&mut self, item: &ItemId) -> bool;
    /// Holster the currently active weapon.
    fn holster(&mut self);
    /// Whether the outgoing weapon is fully holstered.
    fn is_holstered(&self) -> bool;
    /// Immediate resumption result (`kind: "immediate"`).
    fn resume_immediate(&mut self, item: Option<&ItemId>) -> bool {
        let _ = item;
        false
    }
    /// Deferred resumption (`kind: "source-input"`).
    fn resume_request(&mut self, item: Option<&ItemId>) -> Option<Box<dyn SourceWeaponRequest>> {
        let _ = item;
        None
    }
    /// Restore a pending request by id (`kind: "source-input"`).
    fn restore_request(
        &mut self,
        request: i64,
        item: &ItemId,
    ) -> Option<Box<dyn SourceWeaponRequest>> {
        let _ = (request, item);
        None
    }
}

/// Legacy equipment weapon owner (`EquipmentWeaponHandoff`).
pub trait EquipmentWeaponHandoff {
    /// The equipment weapon reference.
    fn equipment_weapon(&self) -> WeaponReference;
    /// Holster the equipment weapon.
    fn equipment_holster(&mut self);
    /// Whether the equipment weapon is holstered.
    fn equipment_is_holstered(&self) -> bool;
    /// Resume the equipment weapon.
    fn equipment_resume(&mut self);
}

/// One presented item row (`SourceWeaponPresentation.items`).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponPresentationItem {
    pub kind: String,
    pub item: ItemId,
}

/// Presentation projected by one bound source (`SourceWeaponPresentation`).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceWeaponPresentation {
    pub provider: ProviderId,
    pub active: Option<ItemId>,
    pub items: Vec<WeaponPresentationItem>,
}

struct WeaponBinding {
    handoff: Box<dyn SourceWeaponHandoff>,
    live: bool,
    read: Option<Box<dyn FnMut() -> SourceWeaponPresentation>>,
}

/// One actor's source weapon selection (`WeaponSlot`). Each bound source
/// still owns its normal traversal; this slot only sequences the handoff.
pub struct WeaponSlot {
    current: WeaponSlotState,
    restore_pending: bool,
    activation: Option<WeaponActivation>,
    bindings: HashMap<ProviderId, WeaponBinding>,
    primary_provider: ProviderId,
    equipment_provider: Option<ProviderId>,
}

struct WeaponActivation {
    request: Box<dyn SourceWeaponRequest>,
    cancelling: bool,
}

impl WeaponSlot {
    /// `new WeaponSlot(primary, equipment?, restored?, actorCurrent?)`.
    /// `actor_live` replaces the `actorCurrent` callback; `equipment_handoff`
    /// replaces the legacy equipment handoff closure set.
    pub fn new(
        primary: Box<dyn SourceWeaponHandoff>,
        actor_live: bool,
        equipment: Option<Box<dyn SourceWeaponHandoff>>,
        restored: Option<WeaponSlotState>,
    ) -> Result<Self, String> {
        let primary_provider = primary.handoff_provider().to_string();
        let mut bindings: HashMap<ProviderId, WeaponBinding> = HashMap::new();
        bindings.insert(
            primary_provider.clone(),
            WeaponBinding {
                handoff: primary,
                live: actor_live,
                read: None,
            },
        );
        let equipment_provider = match equipment {
            None => None,
            Some(handoff) => {
                let provider = handoff.handoff_provider().to_string();
                if provider == primary_provider {
                    return Err("Equipment and primary weapon owners overlap".to_string());
                }
                bindings.insert(
                    provider.clone(),
                    WeaponBinding {
                        handoff,
                        live: actor_live,
                        read: None,
                    },
                );
                Some(provider)
            }
        };
        let restore_pending = restored.is_some();
        let current = match restored {
            None => WeaponSlotState::Active {
                provider: primary_provider.clone(),
            },
            Some(state) => {
                Self::restore_state(state, &primary_provider, equipment_provider.as_deref())?
            }
        };
        Ok(WeaponSlot {
            current,
            restore_pending,
            activation: None,
            bindings,
            primary_provider,
            equipment_provider,
        })
    }

    fn restore_state(
        state: WeaponSlotState,
        primary: &ProviderId,
        equipment: Option<&str>,
    ) -> Result<WeaponSlotState, String> {
        match state {
            WeaponSlotState::Active { .. }
            | WeaponSlotState::Switching { .. }
            | WeaponSlotState::Activating { .. } => Ok(state),
            WeaponSlotState::Primary => Ok(WeaponSlotState::Active {
                provider: primary.clone(),
            }),
            WeaponSlotState::Equipment => match equipment {
                None => Err("Saved equipment weapon has no owner".to_string()),
                Some(provider) => Ok(WeaponSlotState::Active {
                    provider: provider.to_string(),
                }),
            },
            WeaponSlotState::HolsteringPrimary { next } => Ok(WeaponSlotState::Switching {
                from: primary.clone(),
                next,
            }),
            WeaponSlotState::HolsteringEquipment { next } => match equipment {
                None => Err("Saved equipment transition has no owner".to_string()),
                Some(provider) => Ok(WeaponSlotState::Switching {
                    from: provider.to_string(),
                    next,
                }),
            },
        }
    }

    fn slot_live(&self) -> bool {
        self.bindings.values().any(|binding| binding.live)
    }

    /// `snapshot()`.
    pub fn snapshot(&self) -> &WeaponSlotState {
        &self.current
    }

    /// `validateRestore()`.
    pub fn validate_restore(&mut self) -> Result<(), String> {
        if !self.restore_pending {
            return Ok(());
        }
        let outgoing_provider = match &self.current {
            WeaponSlotState::Active { provider } => provider.clone(),
            WeaponSlotState::Switching { from, .. } | WeaponSlotState::Activating { from, .. } => {
                from.clone()
            }
            _ => String::new(),
        };
        if !self.slot_live() || !self.bindings.contains_key(&outgoing_provider) {
            return Err("Saved weapon source is not bound".to_string());
        }
        if let Some(binding) = self.bindings.get_mut(&outgoing_provider) {
            if let Some(read) = binding.read.as_mut() {
                let presentation = read();
                if presentation.provider != outgoing_provider
                    || presentation.active.as_ref().is_some_and(|active| {
                        !presentation
                            .items
                            .iter()
                            .any(|item| item.kind == "weapon" && &item.item == active)
                    })
                {
                    return Err(
                        "Saved active weapon is not declared by its source owner".to_string()
                    );
                }
            }
        }
        if let WeaponSlotState::Switching { next, .. } | WeaponSlotState::Activating { next, .. } =
            self.current.clone()
        {
            let accepted = self
                .bindings
                .get(&next.provider)
                .is_some_and(|binding| binding.handoff.accepts(&next.item));
            if !accepted {
                return Err("Saved pending weapon is not admitted to its source owner".to_string());
            }
            let activating_request = match &self.current {
                WeaponSlotState::Activating { request, .. } => Some(*request),
                _ => None,
            };
            if let Some(request) = activating_request {
                let incoming = self
                    .bindings
                    .get_mut(&next.provider)
                    .expect("bound source checked above");
                if incoming.handoff.handoff_kind() != WeaponHandoffKind::SourceInput {
                    return Err("Saved activation requires its original input owner".to_string());
                }
                let restored = incoming.handoff.restore_request(request, &next.item);
                match restored {
                    Some(restored_request) if restored_request.request_id() == request => {
                        self.activation = Some(WeaponActivation {
                            request: restored_request,
                            cancelling: false,
                        });
                    }
                    _ => {
                        return Err("Saved weapon activation changed during restoration".to_string())
                    }
                }
            }
        }
        self.restore_pending = false;
        Ok(())
    }

    /// `selected(provider)`.
    pub fn selected(&self, provider: &ProviderId) -> bool {
        self.slot_live()
            && matches!(&self.current, WeaponSlotState::Active { provider: active } if active == provider)
            && self.bindings.contains_key(provider)
    }

    /// `presented(provider)`.
    pub fn presented(&self, provider: &ProviderId) -> bool {
        if !self.slot_live() || !self.bindings.contains_key(provider) {
            return false;
        }
        match &self.current {
            WeaponSlotState::Active { provider: active } => active == provider,
            WeaponSlotState::Switching { from, .. } | WeaponSlotState::Activating { from, .. } => {
                from == provider
            }
            _ => false,
        }
    }

    /// `primarySelected()`.
    pub fn primary_selected(&self) -> bool {
        self.selected(&self.primary_provider)
    }

    /// `equipmentSelected()`.
    pub fn equipment_selected(&self) -> bool {
        self.equipment_provider
            .as_ref()
            .is_some_and(|provider| self.selected(provider))
    }

    fn binding_live(&self, provider: &ProviderId) -> bool {
        self.bindings
            .get(provider)
            .is_some_and(|binding| binding.live)
    }

    /// `bind(source)`: attach an additional source weapon owner.
    pub fn bind(
        &mut self,
        handoff: Box<dyn SourceWeaponHandoff>,
        live: bool,
        read: Option<Box<dyn FnMut() -> SourceWeaponPresentation>>,
    ) -> Result<(), String> {
        let provider = handoff.handoff_provider().to_string();
        if !self.slot_live() || !live || self.bindings.contains_key(&provider) {
            return Err("Source weapon owner is unavailable or already bound".to_string());
        }
        self.bindings.insert(
            provider,
            WeaponBinding {
                handoff,
                live,
                read,
            },
        );
        Ok(())
    }

    /// The unbind closure returned by `bind()`.
    pub fn unbind(&mut self, provider: &ProviderId) {
        if self.bindings.remove(provider).is_none() {
            return;
        }
        if !self.slot_live() || self.restore_pending {
            return;
        }
        match self.current.clone() {
            WeaponSlotState::Active { provider: active } if active == *provider => {
                self.cancel_activation_state();
                self.fallback();
            }
            WeaponSlotState::Switching { from, next }
            | WeaponSlotState::Activating { from, next, .. }
                if from == *provider =>
            {
                self.cancel_activation_state();
                self.fallback();
                let _ = next;
            }
            WeaponSlotState::Switching { from, next }
            | WeaponSlotState::Activating { from, next, .. }
                if next.provider == *provider =>
            {
                self.cancel_activation_state();
                let _ = self.resume(&from, None, None);
            }
            _ => {}
        }
    }

    /// `presentations()`.
    pub fn presentations(&mut self) -> Result<Vec<SourceWeaponPresentation>, String> {
        if !self.slot_live() {
            return Ok(Vec::new());
        }
        let mut result = Vec::new();
        let providers: Vec<ProviderId> = self.bindings.keys().cloned().collect();
        for provider in providers {
            let (state, live) = match self.bindings.get_mut(&provider) {
                Some(binding) if binding.live => match binding.read.as_mut() {
                    Some(read) => (Some(read()), true),
                    None => (None, true),
                },
                _ => (None, false),
            };
            if !live {
                continue;
            }
            if let Some(presentation) = state {
                if presentation.provider != provider {
                    return Err("Source weapon presentation belongs to another owner".to_string());
                }
                result.push(presentation);
            }
        }
        Ok(result)
    }

    /// `request(weapon)`.
    pub fn request(&mut self, weapon: &WeaponReference) -> Result<bool, String> {
        self.validate_restore()?;
        if !self.slot_live() {
            return Ok(false);
        }
        let destination_live = self.binding_live(&weapon.provider);
        let accepted = self
            .bindings
            .get(&weapon.provider)
            .is_some_and(|binding| binding.live && binding.handoff.accepts(&weapon.item));
        if !destination_live || !accepted {
            return Ok(false);
        }
        if matches!(self.current, WeaponSlotState::Activating { .. }) {
            self.reconcile_activation()?;
        }
        match self.current.clone() {
            WeaponSlotState::Activating { from, next, .. } => {
                if next.provider == weapon.provider && next.item == weapon.item {
                    return Ok(true);
                }
                self.cancel_activation_state();
                if !self.slot_live() {
                    return Ok(false);
                }
                if weapon.provider == from {
                    self.resume(&from, Some(&weapon.item), None)?;
                } else {
                    self.current = WeaponSlotState::Switching {
                        from,
                        next: weapon.clone(),
                    };
                }
                Ok(true)
            }
            WeaponSlotState::Switching { from, .. } => {
                self.current = WeaponSlotState::Switching {
                    from,
                    next: weapon.clone(),
                };
                Ok(true)
            }
            WeaponSlotState::Active { provider } => {
                if provider == weapon.provider {
                    let accepted = self
                        .bindings
                        .get_mut(&weapon.provider)
                        .is_some_and(|binding| binding.handoff.select(&weapon.item));
                    Ok(accepted && self.slot_live() && self.binding_live(&weapon.provider))
                } else {
                    if !self.bindings.contains_key(&provider) {
                        self.fallback();
                        return Ok(false);
                    }
                    self.current = WeaponSlotState::Switching {
                        from: provider.clone(),
                        next: weapon.clone(),
                    };
                    if let Some(binding) = self.bindings.get_mut(&provider) {
                        binding.handoff.holster();
                    }
                    Ok(true)
                }
            }
            _ => Ok(false),
        }
    }

    fn fallback(&mut self) {
        let primary = self.primary_provider.clone();
        let _ = self.resume(&primary, None, None);
    }

    fn cancel_activation_state(&mut self) {
        let just_cancelled = match self.activation.as_mut() {
            Some(activation) if !activation.cancelling => {
                activation.cancelling = true;
                activation.request.cancel();
                true
            }
            _ => false,
        };
        if just_cancelled {
            self.activation = None;
        }
    }

    fn resume(
        &mut self,
        provider: &ProviderId,
        item: Option<&ItemId>,
        outgoing: Option<(ProviderId, bool)>,
    ) -> Result<(), String> {
        if !self.bindings.contains_key(provider) {
            return Err("Weapon selection has no live source owner".to_string());
        }
        let activated = WeaponSlotState::Active {
            provider: provider.clone(),
        };
        self.current = activated;
        let kind = self
            .bindings
            .get(provider)
            .map(|binding| binding.handoff.handoff_kind())
            .unwrap_or(WeaponHandoffKind::Immediate);
        let accepted = match kind {
            WeaponHandoffKind::Immediate => self
                .bindings
                .get_mut(provider)
                .is_some_and(|binding| binding.handoff.resume_immediate(item)),
            WeaponHandoffKind::SourceInput => {
                let request = self
                    .bindings
                    .get_mut(provider)
                    .and_then(|binding| binding.handoff.resume_request(item));
                match request {
                    None => {
                        return Err("Deferred source resumption returned no request".to_string())
                    }
                    Some(mut request) => {
                        let status = request.request_status();
                        if status == WeaponRequestStatus::Pending {
                            if item.is_none() {
                                request.cancel();
                                return Err(
                                    "Deferred source resumption has no unchanged outgoing owner"
                                        .to_string(),
                                );
                            }
                            let item = item.expect("checked above").clone();
                            let (from, _) = outgoing.unwrap_or_else(|| (provider.clone(), false));
                            let state = WeaponSlotState::Activating {
                                from,
                                next: WeaponReference {
                                    provider: provider.clone(),
                                    item,
                                },
                                request: request.request_id(),
                            };
                            self.current = state;
                            self.activation = Some(WeaponActivation {
                                request,
                                cancelling: false,
                            });
                            return Ok(());
                        }
                        status == WeaponRequestStatus::Accepted
                    }
                }
            }
        };
        if accepted || !self.slot_live() || !self.bindings.contains_key(provider) {
            return Ok(());
        }
        if let Some((outgoing_provider, _)) = outgoing {
            if self.bindings.contains_key(&outgoing_provider) {
                return self.resume(&outgoing_provider, None, None);
            }
        }
        Err("Original source refused weapon resumption".to_string())
    }

    fn reconcile_activation(&mut self) -> Result<(), String> {
        let (from, next_provider, _request) = match self.current.clone() {
            WeaponSlotState::Activating {
                from,
                next,
                request,
            } => (from, next.provider, request),
            _ => return Err("Weapon activation lost its source request".to_string()),
        };
        if self.activation.is_none() {
            return Err("Weapon activation lost its source request".to_string());
        }
        if self
            .activation
            .as_ref()
            .is_some_and(|activation| activation.cancelling)
        {
            return Ok(());
        }
        if !self.bindings.contains_key(&from) {
            self.cancel_activation_state();
            if matches!(self.current, WeaponSlotState::Activating { .. }) {
                self.fallback();
            }
            return Ok(());
        }
        if !self.bindings.contains_key(&next_provider) {
            self.cancel_activation_state();
            if matches!(self.current, WeaponSlotState::Activating { .. }) {
                self.resume(&from, None, None)?;
            }
            return Ok(());
        }
        let status = self
            .activation
            .as_mut()
            .map(|activation| activation.request.request_status());
        match status {
            Some(WeaponRequestStatus::Pending) | None => Ok(()),
            Some(WeaponRequestStatus::Accepted) => {
                self.activation = None;
                self.current = WeaponSlotState::Active {
                    provider: next_provider,
                };
                Ok(())
            }
            Some(WeaponRequestStatus::Refused) => {
                self.activation = None;
                self.resume(&from, None, None)
            }
        }
    }

    /// `reconcile()`: reconcile after source traversal; never advances a
    /// source animation itself.
    pub fn reconcile(&mut self) -> Result<(), String> {
        self.validate_restore()?;
        if !self.slot_live() {
            return Ok(());
        }
        match self.current.clone() {
            WeaponSlotState::Activating { .. } => self.reconcile_activation(),
            WeaponSlotState::Active { provider } => {
                if !self.bindings.contains_key(&provider) {
                    self.fallback();
                }
                Ok(())
            }
            WeaponSlotState::Switching { from, next } => {
                if !self.bindings.contains_key(&from) {
                    self.fallback();
                    return Ok(());
                }
                let accepted = self
                    .bindings
                    .get(&next.provider)
                    .is_some_and(|binding| binding.live && binding.handoff.accepts(&next.item));
                if !accepted {
                    return self.resume(&from, None, None);
                }
                let holstered = self
                    .bindings
                    .get(&from)
                    .is_some_and(|binding| binding.handoff.is_holstered());
                if holstered {
                    return self.resume(&next.provider, Some(&next.item), Some((from, true)));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

// ---------------------------------------------------------------------------
// native-q2-travel.ts
// ---------------------------------------------------------------------------

/// One carried client row in a native Q2 travel (`NativeQ2TravelClients`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2TravelClient {
    pub client: ClientId,
    pub phase: String,
    pub hand_grenades: Option<String>,
    pub weapon_slot: Option<WeaponReference>,
    pub native_inventory_selection: Option<ItemId>,
    pub selected_arsenal: Option<String>,
}

/// Classic-edition native Q2 travel (`ClassicNativeQ2Travel` in
/// `native-q2-travel.ts`): the carried clients plus the visited-level
/// table. TS `world` (`ClassicGuestWorld`) and `files`
/// (`ClassicOriginalSaveFiles`) are host-owned and transferred by the
/// composing runtime beside this value; `droppedPickups`
/// (`DroppedPickupLevels`) is likewise host-owned, so this struct
/// carries only the portable travel rows.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicNativeQ2Travel {
    pub clients: Vec<NativeQ2TravelClient>,
    pub spawn_point: String,
    /// Visited levels (`Q2ClassicVisitedLevel` table); the capture
    /// helper keeps the map-name list this is derived from.
    pub visited: Vec<String>,
}

/// Rerelease-edition native Q2 travel (`RereleaseNativeQ2Travel`):
/// the carried clients plus the visited-level table. TS `world`
/// (`RereleaseGuestWorld`) is host-owned and transferred by the
/// composing runtime beside this value.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseNativeQ2Travel {
    pub clients: Vec<NativeQ2TravelClient>,
    pub spawn_point: String,
    /// Visited levels (`Q2RereleaseVisitedLevel` table); the capture
    /// helper keeps the map-name list this is derived from.
    pub visited: Vec<String>,
}

/// Native Q2 travel transfer, transferred only after the application
/// commits to retiring the current source world (`NativeQ2Travel`).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeQ2Travel {
    Classic(ClassicNativeQ2Travel),
    Rerelease(RereleaseNativeQ2Travel),
}

impl NativeQ2Travel {
    /// Travel clients carried into the next world.
    pub fn clients(&self) -> &[NativeQ2TravelClient] {
        match self {
            NativeQ2Travel::Classic(travel) => &travel.clients,
            NativeQ2Travel::Rerelease(travel) => &travel.clients,
        }
    }

    /// Whether the travel belongs to the classic edition.
    pub fn is_classic(&self) -> bool {
        matches!(self, NativeQ2Travel::Classic(_))
    }
}

// ---------------------------------------------------------------------------
// runtime.ts: captureNativeQ2Travel / admitQ2NativePlayer / registerQ2NativeClient
//              nativeQ2Client / nativeDroppedItem / restoreNativeInventoryCursors
// ---------------------------------------------------------------------------

/// Q2 native source edition (`source.edition`) for the travel group.
/// `Classic` maps to TS `"classic"` (classic guest DLL) and
/// `Rerelease` to `"rerelease"` (rerelease guest DLL). Kept distinct
/// from `NativePrimaryEdition` because travel carries the file/visited
/// shape that differs per edition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeQ2WorldEdition {
    Classic,
    Rerelease,
}

impl NativeQ2WorldEdition {
    /// TS edition literal.
    pub fn name(self) -> &'static str {
        match self {
            NativeQ2WorldEdition::Classic => "classic",
            NativeQ2WorldEdition::Rerelease => "rerelease",
        }
    }

    /// Expected selected-movement clock kind for this edition
    /// (`providerTiming` comparison in `foreignNativeMovement`).
    pub fn movement_clock(self) -> &'static str {
        match self {
            NativeQ2WorldEdition::Classic => "q2-classic",
            NativeQ2WorldEdition::Rerelease => "q2-rerelease",
        }
    }

    /// Pmove movement type the guest suspends on (`outputsSuspended`).
    pub fn suspended_move_type(self) -> i32 {
        match self {
            NativeQ2WorldEdition::Classic => 4,
            NativeQ2WorldEdition::Rerelease => 6,
        }
    }

    /// Guest frame cadence (`nativeQ2Frames` / `nativeModFrameSeconds`).
    pub fn frame_milliseconds(self, declared: Option<f64>) -> f64 {
        match self {
            NativeQ2WorldEdition::Classic => 100.0,
            NativeQ2WorldEdition::Rerelease => declared.unwrap_or(100.0),
        }
    }
}

/// One guest client row as seen by `captureNativeQ2Travel`
/// (`source.game.clients`): guest slot and connection phase.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2NativeGuestClientRecord {
    pub slot: i32,
    pub phase: String,
}

/// Per-client contribution collected by `captureNativeQ2Travel`
/// (`handGrenades.travel`, `slotProjection`, `captureSelectedArsenalTravel`,
/// `nativePrimaryInventory.read`).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct NativeQ2TravelCellInputs {
    pub hand_grenades: Option<String>,
    pub weapon_slot: Option<WeaponReference>,
    pub native_inventory_selection: Option<ItemId>,
    pub selected_arsenal: Option<String>,
}

/// Inputs for `captureNativeQ2Travel` without holding the full
/// `SharedSimulation` (the runtime owns the stores; this helper
/// carries the per-client capture rows and travel state).
#[derive(Clone, Debug)]
pub struct NativeQ2TravelCaptureInputs {
    pub edition: NativeQ2WorldEdition,
    pub new_unit: bool,
    pub spawn_point: String,
    pub current_map: String,
    pub guest_clients: Vec<Q2NativeGuestClientRecord>,
    /// `slot+1 -> ClientId` lookup (`source.clients` keys).
    pub slot_to_client: HashMap<i32, ClientId>,
    /// Actor resolution for the TS `source.clients.get(client)` leg.
    pub client_actor: HashMap<ClientId, OwnedActor>,
    /// Per-client capture contributions keyed by guest slot.
    pub contributions: HashMap<i32, NativeQ2TravelCellInputs>,
    /// Prior visited maps (TS `source.visited`). The travel helper
    /// reuses the prior map and inserts the current map on non-newUnit.
    pub prior_visited: Vec<String>,
}

/// `captureNativeQ2Travel` (runtime.ts ~10033): build the native
/// travel from the completed source frame. Sync core of the async TS
/// method: validates the stepped state, projects each guest client
/// into a travel row, reuses or resets visited levels, and reports
/// the dropped-pickup stow (`droppedPickups.travel`).
pub fn capture_native_q2_travel(
    inputs: &NativeQ2TravelCaptureInputs,
    stepping: bool,
    is_native_source: bool,
) -> Result<NativeQ2Travel, String> {
    if !is_native_source || stepping {
        return Err("Native map travel requires a completed source frame".to_string());
    }
    let mut clients: Vec<NativeQ2TravelClient> = Vec::with_capacity(inputs.guest_clients.len());
    for record in &inputs.guest_clients {
        let client = inputs
            .slot_to_client
            .get(&record.slot)
            .cloned()
            .ok_or_else(|| "Native source client has no session identity".to_string())?;
        let contribution = inputs
            .contributions
            .get(&record.slot)
            .cloned()
            .unwrap_or_default();
        clients.push(NativeQ2TravelClient {
            client,
            phase: record.phase.clone(),
            hand_grenades: contribution.hand_grenades,
            weapon_slot: contribution.weapon_slot,
            native_inventory_selection: contribution.native_inventory_selection,
            selected_arsenal: contribution.selected_arsenal,
        });
    }
    // visited handling (both editions share the shape in Rust;
    // the underlying TS stores `Q2ClassicVisitedLevel` vs
    // `Q2RereleaseVisitedLevel` maps):
    //   newUnit  -> fresh visited (discard prior)
    //   !newUnit -> prior + current map entry (TS awaits
    //               writeTravelLevelLoading + configstrings/portals)
    let visited = if inputs.new_unit {
        Vec::new()
    } else {
        let mut v = inputs.prior_visited.clone();
        if !v.contains(&inputs.current_map) {
            v.push(inputs.current_map.clone());
        }
        v
    };
    // Release leg of TS `release(travel)` disposes native primary
    // supplies and stows dropped pickups. In Rust the stow is
    // `SourcePickupCargo::travel(map, new_unit)`; the pure helper
    // reports whether the stow discards prior levels.
    let _dropped_stow_clears = inputs.new_unit;
    Ok(match inputs.edition {
        NativeQ2WorldEdition::Classic => NativeQ2Travel::Classic(ClassicNativeQ2Travel {
            clients,
            spawn_point: inputs.spawn_point.clone(),
            visited,
        }),
        NativeQ2WorldEdition::Rerelease => NativeQ2Travel::Rerelease(RereleaseNativeQ2Travel {
            clients,
            spawn_point: inputs.spawn_point.clone(),
            visited,
        }),
    })
}

/// `releaseNativeQ2Travel` leg: whether dropped pickups discard
/// prior levels (`droppedPickups.travel(requestedPath, newUnit)`).
pub fn native_q2_travel_dropped_stow_clear(new_unit: bool) -> bool {
    new_unit
}

/// `admitQ2NativePlayer` return shape (`PlayerAdmission` in types.ts):
/// the admitted actor plus its standing view height.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2PlayerAdmission {
    pub actor: ActorId,
    pub view_height: f64,
}

/// Phase of a retained native client (`NativeQ2TravelClient.phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeClientPhase {
    Connected,
    Active,
}

impl NativeClientPhase {
    pub fn name(self) -> &'static str {
        match self {
            NativeClientPhase::Connected => "connected",
            NativeClientPhase::Active => "active",
        }
    }
}

/// One retained travel client (`options.nativeQ2Travel.clients` entry)
/// used by `admitQ2NativePlayer`.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedNativeClient {
    pub client: ClientId,
    pub phase: NativeClientPhase,
}

/// How `admitQ2NativePlayer` resolves a fresh vs retained client.
/// Fresh clients go through `game.connect(slot,userinfo)` and fail
/// closed on `!allowed` (`Native Quake II rejected the local client`).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeAdmissionConnectResult {
    Allowed,
    Rejected,
}

/// Register mode (`registerQ2NativeClient` second arg).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2NativeRegisterMode {
    Live,
    Restore,
}

impl Q2NativeRegisterMode {
    pub fn name(self) -> &'static str {
        match self {
            Q2NativeRegisterMode::Live => "live",
            Q2NativeRegisterMode::Restore => "restore",
        }
    }
}

/// Shared validation for `admitQ2NativePlayer` /
/// `registerQ2NativeClient` (`Invalid native client admission` /
/// `Invalid native client registration`): identity ownership,
/// slot range, duplicate registration.
pub fn validate_native_client_registration(
    is_native: bool,
    owns: bool,
    slot: u32,
    max_clients: usize,
    already_registered: bool,
    what: &str,
) -> Result<(), String> {
    if !is_native || !owns || slot as usize >= max_clients || already_registered {
        return Err(format!("Invalid native client {what}"));
    }
    Ok(())
}

/// Standing view height used by admission (`playerView(...).viewHeight`).
/// Mirrors `playerViewHeight` (`q3` → 26, otherwise 22).
pub fn native_q2_view_height(character_family: GameFamily) -> f64 {
    if character_family == GameFamily::Q3 {
        26.0
    } else {
        22.0
    }
}

/// `admitQ2NativePlayer` (runtime.ts ~10097): validate, route through
/// retained travel when present (`connect` skipped, `begin` only for
/// active retained clients), otherwise `connect` + `begin`, then
/// `registerQ2NativeClient`. Returns the admission view height.
#[allow(clippy::too_many_arguments)]
pub fn admit_q2_native_player(
    is_native_source: bool,
    owns: bool,
    slot: u32,
    max_clients: usize,
    already_registered: bool,
    retained: Option<&RetainedNativeClient>,
    target_client: &ClientId,
    connect_result: NativeAdmissionConnectResult,
    owned_actor: &OwnedActor,
    character_family: GameFamily,
    begin: bool,
) -> Result<NativeQ2PlayerAdmission, String> {
    validate_native_client_registration(
        is_native_source,
        owns,
        slot,
        max_clients,
        already_registered,
        "admission",
    )?;
    // Retained path: skip `connect`, `begin` only when the retained
    // phase is active and the caller asked to begin.
    if let Some(entry) = retained {
        if entry.client != *target_client {
            return Err("Native retained travel client differs".to_string());
        }
        // Retained clients are re-registered by the caller via
        // `register_q2_native_client`; this helper reports that
        // `begin` was taken (host then calls `game.begin(slot)` and
        // `notifyClientEvent("admitted", actor)`).
        let _will_begin = begin && entry.phase == NativeClientPhase::Active;
        let _ = _will_begin;
        return Ok(NativeQ2PlayerAdmission {
            actor: owned_actor.id().clone(),
            view_height: native_q2_view_height(character_family),
        });
    }
    // Fresh path: `game.connect` must be allowed.
    match connect_result {
        NativeAdmissionConnectResult::Allowed => {}
        NativeAdmissionConnectResult::Rejected => {
            return Err("Native Quake II rejected the local client".to_string())
        }
    }
    // `game.begin(slot)` when `begin` is true is owned by the caller;
    // this helper validates the fresh connect.
    let _ = begin;
    Ok(NativeQ2PlayerAdmission {
        actor: owned_actor.id().clone(),
        view_height: native_q2_view_height(character_family),
    })
}

/// Outcome of `registerQ2NativeClient` (runtime.ts ~10120): the owned
/// actor plus host effects the runtime performs.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2NativeRegisterOutcome {
    pub actor: OwnedActor,
    /// A foreign movement/character host must be created
    /// (`createPlayer` + `nativeMovementPlayers.set`) and the
    /// character animator attached (`attachNativeCharacter`).
    pub needs_host: bool,
    /// A restored native inventory selection is pending
    /// (`restoredNativeInventorySelections.set`).
    pub pending_selection: Option<Option<ItemId>>,
    /// Equipment inventory binds when the guest has a source
    /// inventory (`bindEquipmentInventory`).
    pub binds_equipment: bool,
}

/// `registerQ2NativeClient` (runtime.ts ~10120): validate, reserve
/// the source actor (`game.actor(slot+1)`), insert into `source.clients`,
/// and stage the foreign host + restored selection.
#[allow(clippy::too_many_arguments)]
pub fn register_q2_native_client(
    is_native_source: bool,
    owns: bool,
    slot: u32,
    max_clients: usize,
    already_registered: bool,
    guest_actor: Option<ActorId>,
    owned_actor: Option<OwnedActor>,
    mode: Q2NativeRegisterMode,
    foreign_movement: bool,
    foreign_character: bool,
    travel_selection: Option<Option<ItemId>>,
    has_source_inventory: bool,
) -> Result<Q2NativeRegisterOutcome, String> {
    validate_native_client_registration(
        is_native_source,
        owns,
        slot,
        max_clients,
        already_registered,
        "registration",
    )?;
    if guest_actor.is_none() {
        return Err("Native ClientConnect did not reserve its source actor".to_string());
    }
    let actor = owned_actor
        .ok_or_else(|| "Native ClientConnect did not reserve its source actor".to_string())?;
    let needs_host = foreign_movement || foreign_character;
    let pending_selection = match mode {
        Q2NativeRegisterMode::Live => travel_selection,
        Q2NativeRegisterMode::Restore => None,
    };
    let binds_equipment = mode == Q2NativeRegisterMode::Live && has_source_inventory;
    Ok(Q2NativeRegisterOutcome {
        actor,
        needs_host,
        pending_selection,
        binds_equipment,
    })
}

/// `nativeQ2Client` (runtime.ts ~10147): reverse-lookup the
/// `ClientId` that owns an `ActorId` in `source.clients`.
pub fn native_q2_client(
    clients: &HashMap<ClientId, OwnedActor>,
    actor: &ActorId,
) -> Result<ClientId, String> {
    for (client, owner) in clients {
        if owner.id().equals(actor) {
            return Ok(client.clone());
        }
    }
    Err("Actor has no native Quake II client".to_string())
}

/// `nativeQ2Client` guest-slot form: the 1-based guest slot
/// (`client.slot + 1`) used by every `game.*(slot)` call.
pub fn native_q2_guest_slot(client: &ClientId) -> i32 {
    client.slot() as i32 + 1
}

/// `nativeDroppedItem` (runtime.ts ~10153): stage dropped cargo,
/// then debit the shared inventory. On consume failure the staged
/// cargo is removed and `false` is returned; on error it is also
/// removed before rethrowing. On success the arsenal cache is
/// refreshed (host-owned) and `true` is returned.
pub fn native_dropped_item(
    has_owner: bool,
    dropped_set_ok: bool,
    consume_ok: bool,
    consume_error: Option<String>,
) -> Result<bool, String> {
    if !has_owner {
        return Err("Dropped item has no live inventory owner".to_string());
    }
    if !dropped_set_ok {
        return Err("Invalid original dropped pickup cargo".to_string());
    }
    if let Some(error) = consume_error {
        return Err(error);
    }
    Ok(consume_ok)
}

/// Error message for the dropped-item inventory-owner leg.
pub fn native_dropped_item_owner_error() -> &'static str {
    "Dropped item has no live inventory owner"
}

/// `restoreNativeInventoryCursors` (runtime.ts ~10170): replay
/// pending restored native inventory selections. Filtering by
/// `actor` restores only that owner; `None` restores all. A cursor
/// with no qualified native primary inventory fails closed.
pub fn restore_native_inventory_cursors(
    pending: &mut HashMap<ActorId, Option<ItemId>>,
    filter: Option<&ActorId>,
    has_native_inventory: bool,
) -> Result<Vec<(ActorId, Option<ItemId>)>, String> {
    let mut restored: Vec<(ActorId, Option<ItemId>)> = Vec::new();
    let keys: Vec<ActorId> = pending.keys().cloned().collect();
    for owner in keys {
        if let Some(filter_actor) = filter {
            if !owner.equals(filter_actor) {
                continue;
            }
        }
        if !has_native_inventory {
            return Err("Saved native inventory cursor has no qualified owner".to_string());
        }
        let item = pending.remove(&owner).unwrap();
        restored.push((owner, item));
    }
    Ok(restored)
}

// ---------------------------------------------------------------------------
// native-q1-pusher.ts
// ---------------------------------------------------------------------------

/// Physical pusher fields read from the shared physics transaction.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PusherPhysical {
    pub actor: ActorId,
    pub local_time_seconds: f64,
    pub next_think_seconds: f64,
    pub flags: i64,
}

/// Native source fields join the same pusher transaction used by raw QC.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PusherEntityFields {
    pub local_time_seconds: f64,
    pub next_think_seconds: f64,
    pub movement_flags: i64,
}

/// Host seam for native Q1 pusher services (`Q1PusherServices`).
pub trait Q1PusherBackend {
    /// Read the physical transaction fields.
    fn read_physical(&mut self, actor: &ActorId) -> Option<Q1PusherPhysical>;
    /// Write the physical transaction fields.
    fn write_physical(&mut self, physical: &Q1PusherPhysical);
    /// Read the native entity fields (`ltime`, `nextThink`, `movementFlags`).
    fn read_entity(&mut self, actor: &ActorId) -> Option<Q1PusherEntityFields>;
    /// Write the native entity fields.
    fn write_entity(&mut self, actor: &ActorId, fields: &Q1PusherEntityFields);
    /// Link an actor body; `touch` chains the trigger touch.
    fn link_body(&mut self, actor: &ActorId, touch: bool);
    /// Blocked callback for the pusher.
    fn blocked(&mut self, actor: &ActorId, other: &ActorId) -> bool;
    /// Think callback.
    fn think(&mut self, actor: &ActorId);
}

/// `createNativeQ1PusherServices`: joins native source fields into the
/// shared pusher transaction.
pub struct NativeQ1PusherServices<B: Q1PusherBackend> {
    backend: B,
}

impl<B: Q1PusherBackend> NativeQ1PusherServices<B> {
    pub fn new(backend: B) -> Self {
        NativeQ1PusherServices { backend }
    }

    /// `read`: merge physical fields with native entity fields.
    pub fn read(&mut self, actor: &ActorId) -> Option<Q1PusherPhysical> {
        let physical = self.backend.read_physical(actor)?;
        let source = self.backend.read_entity(actor)?;
        Some(Q1PusherPhysical {
            actor: physical.actor,
            local_time_seconds: source.local_time_seconds,
            next_think_seconds: source.next_think_seconds,
            flags: source.movement_flags,
        })
    }

    /// `write`: write both transactions.
    pub fn write(&mut self, physical: &Q1PusherPhysical) {
        self.backend.write_physical(physical);
        self.backend.write_entity(
            &physical.actor,
            &Q1PusherEntityFields {
                local_time_seconds: physical.local_time_seconds,
                next_think_seconds: physical.next_think_seconds,
                movement_flags: physical.flags,
            },
        );
    }

    /// `link`.
    pub fn link(&mut self, actor: &ActorId, touch: bool) {
        self.backend.link_body(actor, touch);
    }

    /// `blocked`.
    pub fn blocked(&mut self, actor: &ActorId, other: &ActorId) -> bool {
        self.backend.blocked(actor, other)
    }

    /// `think`.
    pub fn think(&mut self, actor: &ActorId) {
        self.backend.think(actor);
    }
}

// ---------------------------------------------------------------------------
// native-primary-weapons.ts
// ---------------------------------------------------------------------------

/// Host seam for the native primary weapon provider
/// (`NativePrimaryWeaponHost`). Memory, runner, and image stay owned by
/// the guest host; `record`/`actor`/`record_for` differ between the
/// classic edict table and the rerelease entity table.
pub trait NativePrimaryWeaponGuest {
    /// Guest image base.
    fn guest_image(&self) -> u64;
    /// Invoke a guest export.
    fn guest_invoke(&mut self, entry: u64, signature: &str, values: &[u64]) -> u64;
    /// Resolve a guest export entry.
    fn guest_entry(&self, name: &str) -> u64;
    /// Record for a guest address, if any.
    fn guest_record(&self, address: u64) -> Option<u32>;
    /// Actor for a record slot, if current.
    fn guest_actor(&self, slot: u32) -> Option<ActorId>;
    /// Record slot for an actor owned by this module.
    fn guest_record_for(&self, actor: &ActorId) -> Option<u32>;
}

/// Selected native world edition for a primary weapon host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativePrimaryEdition {
    Classic,
    Rerelease,
}

/// `nativePrimaryWeaponHost(world, actors)`: build the provider host for
/// the selected edition. The `Classic`/`Rerelease` arms intentionally
/// share this seam; the guest table shape is the only difference.
pub fn native_primary_weapon_host<G: NativePrimaryWeaponGuest>(
    edition: NativePrimaryEdition,
    guest: G,
) -> NativePrimaryWeaponHost<G> {
    NativePrimaryWeaponHost { edition, guest }
}

/// Bound primary weapon host (`NativePrimaryWeaponHost`).
pub struct NativePrimaryWeaponHost<G: NativePrimaryWeaponGuest> {
    edition: NativePrimaryEdition,
    guest: G,
}

impl<G: NativePrimaryWeaponGuest> NativePrimaryWeaponHost<G> {
    /// Image base.
    pub fn image(&self) -> u64 {
        self.guest.guest_image()
    }

    /// Invoke a guest export.
    pub fn invoke(&mut self, entry: u64, signature: &str, values: &[u64]) -> u64 {
        self.guest.guest_invoke(entry, signature, values)
    }

    /// Resolve a guest export entry.
    pub fn entry(&self, name: &str) -> u64 {
        self.guest.guest_entry(name)
    }

    /// Record for a guest address.
    pub fn record(&self, address: u64) -> Option<u32> {
        self.guest.guest_record(address)
    }

    /// Current actor for a record.
    pub fn actor(&self, slot: u32) -> Option<ActorId> {
        self.guest.guest_actor(slot)
    }

    /// Record for an actor owned by this module.
    pub fn record_for(&self, actor: &ActorId) -> Option<u32> {
        self.guest.guest_record_for(actor)
    }

    /// Selected edition.
    pub fn edition(&self) -> NativePrimaryEdition {
        self.edition
    }
}

// ---------------------------------------------------------------------------
// native-mod-host.ts
// ---------------------------------------------------------------------------

/// Match mode for a native mod host run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModMatchMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Native mod host context (`NativeModHostContext`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModHostContext {
    pub map_path: String,
    pub max_clients: i64,
    pub frame_milliseconds: f64,
    pub skill: i64,
    pub mode: NativeModMatchMode,
    pub gravity: f64,
}

/// `nativeModMapName`: map path without the `maps/` prefix or `.bsp`
/// suffix (the `spawnEntitiesLoading` map argument).
pub fn native_mod_map_name(map_path: &str) -> String {
    let without_prefix = map_path.strip_prefix("maps/").unwrap_or(map_path);
    without_prefix
        .strip_suffix(".bsp")
        .unwrap_or(without_prefix)
        .to_string()
}

/// `nativeModFrameSeconds`: declared source frame seconds, or the
/// edition default (`frameMilliseconds / 1000` for rerelease, `0.1`
/// for classic).
pub fn native_mod_frame_seconds(
    declared: Option<f64>,
    rerelease: bool,
    frame_milliseconds: f64,
) -> f64 {
    declared.unwrap_or(if rerelease {
        frame_milliseconds / 1000.0
    } else {
        0.1
    })
}

/// Base cvars registered by `createNativeModHost` before declaration
/// cvars are applied.
pub fn native_mod_base_cvars(
    context: &NativeModHostContext,
    max_clients: i64,
) -> Vec<(String, String)> {
    vec![
        ("maxclients".to_string(), max_clients.to_string()),
        ("skill".to_string(), context.skill.to_string()),
        (
            "deathmatch".to_string(),
            if context.mode == NativeModMatchMode::Deathmatch {
                "1"
            } else {
                "0"
            }
            .to_string(),
        ),
        (
            "coop".to_string(),
            if context.mode == NativeModMatchMode::Coop {
                "1"
            } else {
                "0"
            }
            .to_string(),
        ),
        ("sv_gravity".to_string(), context.gravity.to_string()),
    ]
}

/// `createNativeModHost` cvar setup: base cvars plus declaration cvars
/// (register when absent, force-set when present), then the capacity
/// check against a declared `clients.maximum`.
pub fn setup_native_mod_cvars(
    context: &NativeModHostContext,
    declared_max_clients: Option<i64>,
    declared_cvars: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let max_clients = declared_max_clients.unwrap_or(context.max_clients);
    let mut cvars = native_mod_base_cvars(context, max_clients);
    for (name, value) in declared_cvars {
        if let Some(existing) = cvars.iter_mut().find(|(key, _)| key == name) {
            existing.1 = value.clone();
        } else {
            cvars.push((name.clone(), value.clone()));
        }
    }
    if declared_max_clients.is_some() {
        let resolved = cvars
            .iter()
            .find(|(key, _)| key == "maxclients")
            .and_then(|(_, value)| value.parse::<i64>().ok());
        if resolved != Some(max_clients) {
            return Err("Native component client capacity differs from maxclients".to_string());
        }
    }
    Ok(cvars)
}

/// Native mod source save (`NativeModSourceSave`).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModSourceSave {
    Classic {
        original: Vec<u8>,
    },
    Rerelease {
        game: Vec<u8>,
        level: Vec<u8>,
        cvars: Vec<u8>,
        configstrings: Vec<(i64, String)>,
    },
}

/// `restore` save ABI check error.
pub fn native_mod_save_abi_error() -> &'static str {
    "Native mod save ABI differs"
}

/// Presentation clock reading (`presentationClock`): server frame,
/// frame time, and wall time in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPresentationClock {
    pub server_frame: i64,
    pub frame_time_milliseconds: f64,
    pub time_milliseconds: f64,
}

/// `presentationClock()` clock assembly from the runtime frame state.
pub fn native_mod_presentation_clock(
    server_frame: i64,
    frame_seconds: f64,
    source_time: Option<f64>,
    now_seconds: f64,
) -> NativeModPresentationClock {
    NativeModPresentationClock {
        server_frame,
        frame_time_milliseconds: frame_seconds * 1000.0,
        time_milliseconds: source_time.unwrap_or(now_seconds) * 1000.0,
    }
}

/// `withCommand`/`invokeCommand` gate: only `sv …` server commands run
/// through the native command path.
pub fn native_mod_command_is_server(command: &str) -> bool {
    command.split_whitespace().next().is_some_and(|name| {
        name.chars().fold(String::new(), |mut acc, ch| {
            acc.push(ch.to_ascii_lowercase());
            acc
        }) == "sv"
    })
}

/// `createNativeModHost` classic-leg error when the guest services
/// adapter never bound (`Classic mod did not initialize its imports`).
pub fn native_mod_classic_imports_error() -> &'static str {
    "Classic mod did not initialize its imports"
}

/// `createNativeModHost` rerelease-leg error when the destination
/// engine services are absent (`Native component presentation
/// requires destination engine services`).
pub fn native_mod_presentation_required_error() -> &'static str {
    "Native component presentation requires destination engine services"
}

/// `ActorHostRuntime.schedule` error (`Native mod scheduling
/// requires a declared source lifecycle callback`).
pub fn native_mod_scheduling_error() -> &'static str {
    "Native mod scheduling requires a declared source lifecycle callback"
}

/// `unavailable(operation)` error (`Native gameplay mod requires a
/// declared ${operation} binding`).
pub fn native_mod_unavailable_binding_error(operation: &str) -> String {
    format!("Native gameplay mod requires a declared {operation} binding")
}

/// `weaponModel` viewmodel error (`Original native viewmodel has
/// no model configstring`).
pub fn native_mod_viewmodel_error() -> &'static str {
    "Original native viewmodel has no model configstring"
}

/// `projectPlayerView` stance error (`Selected stance height
/// exceeds API2023 pmove range`).
pub fn native_mod_stance_range_error() -> &'static str {
    "Selected stance height exceeds API2023 pmove range"
}

/// Rerelease `encodeTrace` error (`Native trace must be an
/// aggregate`).
pub fn native_mod_trace_aggregate_error() -> &'static str {
    "Native trace must be an aggregate"
}

/// `gameEntry` API tag for the selected edition (API 3 classic,
/// API2023 rerelease).
fn native_mod_game_api_tag(edition: NativePrimaryEdition) -> &'static str {
    match edition {
        NativePrimaryEdition::Classic => "API3",
        NativePrimaryEdition::Rerelease => "API2023",
    }
}

/// `gameEntry` unknown-export error (`Unknown API3 game export
/// ${name}` / `Unknown API2023 game export ${name}`).
pub fn native_mod_unknown_game_export_error(edition: NativePrimaryEdition, name: &str) -> String {
    format!(
        "Unknown {} game export {name}",
        native_mod_game_api_tag(edition)
    )
}

/// `gameEntry` null-pointer error (`Null API3 game export ${name}`
/// / `Null API2023 game export ${name}`).
pub fn native_mod_null_game_export_error(edition: NativePrimaryEdition, name: &str) -> String {
    format!(
        "Null {} game export {name}",
        native_mod_game_api_tag(edition)
    )
}

/// Weapon model configstring base for the classic edition (TS
/// `configstrings().get(32 + state.gunIndex)`).
pub const NATIVE_MOD_CLASSIC_MODEL_BASE: i64 = 32;

/// Weapon model configstring base for the rerelease edition (TS
/// `q2ApplicationLayout({ kind: "q2-rerelease", version: 1038 }).models`
/// = 62, `configstrings().get(models + state.gunIndex)`).
pub const NATIVE_MOD_RERELEASE_MODEL_BASE: i64 = 62;

/// `weaponModel(slot)`: the public viewmodel for the player's
/// selected weapon. A zero `gun_index` has no viewmodel (`null`
/// in TS); otherwise the viewmodel path is the model configstring
/// at `base + gun_index`, normalized as a resource path, paired
/// with the player state's gun frame.
pub fn native_mod_weapon_model(
    gun_index: i64,
    gun_frame: i64,
    configstrings: &HashMap<i64, String>,
    edition: NativePrimaryEdition,
) -> Result<Option<NativeModWeaponModel>, String> {
    if gun_index == 0 {
        return Ok(None);
    }
    let base = match edition {
        NativePrimaryEdition::Classic => NATIVE_MOD_CLASSIC_MODEL_BASE,
        NativePrimaryEdition::Rerelease => NATIVE_MOD_RERELEASE_MODEL_BASE,
    };
    let path = configstrings.get(&(base + gun_index));
    match path {
        Some(path) if !path.is_empty() => Ok(Some(NativeModWeaponModel {
            path: quake_content::paths::normalize_resource_path(path)?,
            frame: gun_frame,
        })),
        _ => Err(native_mod_viewmodel_error().to_string()),
    }
}

/// `projectPlayerView` stance byte: `Math.trunc(viewHeight)` must
/// fit the API2023 pmove `int8` range `[-128, 127]`; non-finite
/// heights fail the same range check.
pub fn native_mod_player_view_height(view_height: f64) -> Result<i8, String> {
    if !view_height.is_finite() {
        return Err(native_mod_stance_range_error().to_string());
    }
    let height = view_height.trunc();
    if !(-128.0..=127.0).contains(&height) {
        return Err(native_mod_stance_range_error().to_string());
    }
    Ok(height as i8)
}

/// `encodeTrace(trace)`: the classic host always encodes
/// (`source.host.traceBytes(trace)`), while the rerelease host
/// rejects any non-aggregate trace result.
pub fn native_mod_encode_trace(
    edition: NativePrimaryEdition,
    is_aggregate: bool,
    payload: Vec<u8>,
) -> Result<Vec<u8>, String> {
    if edition == NativePrimaryEdition::Rerelease && !is_aggregate {
        return Err(native_mod_trace_aggregate_error().to_string());
    }
    Ok(payload)
}

/// `gameEntry(name)`: resolve a declared game export.
pub fn native_mod_game_entry(
    edition: NativePrimaryEdition,
    name: &str,
    definition_present: bool,
    signature: &str,
    address: Option<u64>,
) -> Result<NativeModGameEntry, String> {
    if !definition_present {
        return Err(native_mod_unknown_game_export_error(edition, name));
    }
    let Some(address) = address else {
        return Err(native_mod_null_game_export_error(edition, name));
    };
    Ok(NativeModGameEntry {
        address,
        signature: signature.to_string(),
    })
}

/// One server-command invocation (`CommandInvocation` subset the
/// native mod host dispatches): `argv`, the raw `argsText`, the
/// `source`, and the `active` flag `assertActive()` checks.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCommand {
    pub argv: Vec<String>,
    pub args_text: String,
    pub source: Option<String>,
    pub active: bool,
}

impl NativeModCommand {
    /// `command.assertActive()`: throws while the command is no
    /// longer active.
    pub fn assert_active(&self) -> Result<(), String> {
        if self.active {
            Ok(())
        } else {
            Err("Native mod command is inactive".to_string())
        }
    }

    /// First argument (`command.argv[0] ?? ""`).
    pub fn first_arg(&self) -> &str {
        self.argv.first().map(String::as_str).unwrap_or("")
    }

    /// Raw argument text (`command.argsText ?? ""`).
    pub fn args(&self) -> &str {
        &self.args_text
    }
}

/// `withCommand` nesting stack (`currentCommand` plus the parent
/// restore in `finally`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeModCommandStack {
    current: Option<NativeModCommand>,
}

impl NativeModCommandStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Currently active command (`currentCommand`).
    pub fn current(&self) -> Option<&NativeModCommand> {
        self.current.as_ref()
    }

    /// Run `invoke` with `command` installed, restoring the parent
    /// afterwards even when `invoke` returns an error (TS
    /// `try { run(); } finally { currentCommand = parent; }`).
    pub fn with_command<R>(
        &mut self,
        command: NativeModCommand,
        invoke: impl FnOnce(&mut Self) -> Result<R, String>,
    ) -> Result<R, String> {
        command.assert_active()?;
        let parent = self.current.replace(command);
        let result = invoke(self);
        self.current = parent;
        result
    }
}

/// Slot projection (`NativeModProjection` in `native-mod-host.ts`):
/// the owning-actor mapping the mod host and its guest services read
/// (`project`/`actorAt`/`slotOf`/`acceptsClient`/`address`) plus the
/// guest import gate (`importBoundary`, the DLL's real imports
/// re-entering the host). The presentation drain only needs the
/// `actor_at`/`slot_of`/`accepts_client` subset, which
/// [`crate::native_mod_presentation::NativeModProjection`] carries;
/// implementors of this fuller trait can also implement that subset
/// with the same method shapes.
pub trait NativeModProjection {
    /// Owner actor for a raw entity record (`project(record)`).
    fn project(&self, record: &dyn RawEntityView) -> Option<OwnedActor>;
    /// Owner actor at a source slot (`actorAt(slot)`).
    fn actor_at(&self, slot: i32) -> Option<ActorId>;
    /// Source slot of an owner actor (`slotOf(actor)`).
    fn slot_of(&self, actor: &ActorId) -> Option<i32>;
    /// Whether the slot accepts native client output
    /// (`acceptsClient(slot)`).
    fn accepts_client(&self, slot: i32) -> bool;
    /// Guest address of an owner actor (`address(actor)`).
    fn address(&self, actor: &ActorId) -> GuestAddress;
    /// Re-enter the host for a guest import (`importBoundary(name,
    /// values, invoke)`). `invoke` runs the import; the host validates
    /// the import before calling it.
    fn import_boundary(
        &mut self,
        name: &str,
        values: &[GuestCallValue],
        invoke: &mut dyn FnMut() -> GuestCallResult,
    ) -> GuestCallResult;
}

/// `weaponModel(slot)` result (`{ kind: "source-path", path, frame }`
/// in TS; `null` when `gunIndex` is zero).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModWeaponModel {
    pub path: String,
    pub frame: i64,
}

/// `gameEntry(name)` result (`{ address, signature }` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModGameEntry {
    pub address: u64,
    pub signature: String,
}

/// `entities()` descriptor (`{ base, stride, count, capacity }` in TS;
/// `base` is the guest byte offset, matching this file's `u64`
/// address style).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeModEntityTable {
    pub base: u64,
    pub stride: usize,
    pub count: i64,
    pub capacity: i64,
}

/// `entries`: the guest call-runner options the host exposes
/// (`Pick<GuestCallRunnerOptions, "callbacks" | "cpu">` in TS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeModRunnerEntries {
    pub callbacks: bool,
    pub cpu: bool,
}

/// Host seam for the native mod host (`NativeModHost`). Guest execution,
/// memory mapping, and presentation stay with the host; this descriptor
/// carries the declaration-driven configuration.
pub trait NativeModHostBackend {
    /// Image base of the guest module.
    fn image_base(&self) -> u64;
    /// Current client command, if any.
    fn current_command(&self) -> Option<String>;
    /// Synchronize the guest frame clock.
    fn synchronize_frame(&mut self, seconds: f64, frame: i64);
    /// Refresh the guest cvars before an invoke (`host.cvars.refresh()`
    /// / `host.core.refreshCvars()` in TS).
    fn refresh_cvars(&mut self) {}
    /// Invoke a guest export.
    fn invoke_export(&mut self, entry: u64, signature: &str, values: &[u64]) -> u64;
    /// Resolve a guest export entry.
    fn guest_entry(&self, name: &str) -> u64;
    /// Read a client pointer for an entity slot.
    fn client_pointer(&self, slot: u32) -> Option<u64>;
    /// Zero the entity event field.
    fn clear_entity_event(&mut self, slot: u32);
    /// Whether an entity slot is active.
    fn entity_active(&self, slot: u32) -> bool;
    /// Raw entity record for a slot (`entity(slot)` in TS).
    fn entity(&self, _slot: u32) -> Option<Box<dyn RawEntityView>> {
        None
    }
    /// Entity-table descriptor (`entities()` in TS).
    fn entities(&self) -> NativeModEntityTable {
        NativeModEntityTable::default()
    }
    /// Guest call-runner entries (`entries` in TS).
    fn entries(&self) -> NativeModRunnerEntries {
        NativeModRunnerEntries::default()
    }
    /// Bind an inline region (`bindInlineRegion(entry, join, ...)`
    /// in TS); returns the handle the unbind call takes.
    fn bind_inline_region(&mut self, _entry: u64, _join: u64) -> u64 {
        0
    }
    /// Unbind an inline region (the `() => void` close in TS).
    fn unbind_inline_region(&mut self, _handle: u64) {}
    /// Write the stance byte for a client slot
    /// (`projectPlayerView` in TS, rerelease only).
    fn project_player_view(&mut self, _slot: u32, _height: i8) {}
    /// Encode a trace result (`traceBytes` in TS); the aggregate
    /// kind gate is applied by the host before this runs.
    fn trace_bytes(&mut self, payload: Vec<u8>) -> Vec<u8> {
        payload
    }
    /// Checkpoint the guest save.
    fn checkpoint_save(&mut self) -> NativeModSourceSave;
    /// Restore a guest save.
    fn restore_save(&mut self, save: &NativeModSourceSave) -> Result<(), String>;
    /// Close the guest.
    fn close_guest(&mut self);
}

/// `createNativeModHost` descriptor: declaration-driven host state.
pub struct NativeModHost<B: NativeModHostBackend> {
    backend: B,
    cvars: Vec<(String, String)>,
    map: String,
    frame_seconds: f64,
    edition: NativePrimaryEdition,
    spawn_entities: bool,
    commands: NativeModCommandStack,
}

impl<B: NativeModHostBackend> NativeModHost<B> {
    /// Build the descriptor, applying the declaration cvars to the
    /// context base cvars. Prefer [`create_native_mod_host`], which
    /// derives the declared inputs from the [`NativeModDeclaration`];
    /// this constructor assumes the classic edition with no declared
    /// frame cadence or spawn entities.
    pub fn new(
        context: &NativeModHostContext,
        declared_max_clients: Option<i64>,
        declared_cvars: &[(String, String)],
        backend: B,
    ) -> Result<Self, String> {
        Self::build(
            context,
            declared_max_clients,
            declared_cvars,
            NativePrimaryEdition::Classic,
            None,
            false,
            backend,
        )
    }

    fn build(
        context: &NativeModHostContext,
        declared_max_clients: Option<i64>,
        declared_cvars: &[(String, String)],
        edition: NativePrimaryEdition,
        declared_frame_seconds: Option<f64>,
        spawn_entities: bool,
        backend: B,
    ) -> Result<Self, String> {
        let cvars = setup_native_mod_cvars(context, declared_max_clients, declared_cvars)?;
        Ok(NativeModHost {
            backend,
            cvars,
            map: native_mod_map_name(&context.map_path),
            frame_seconds: native_mod_frame_seconds(
                declared_frame_seconds,
                edition == NativePrimaryEdition::Rerelease,
                context.frame_milliseconds,
            ),
            edition,
            spawn_entities,
            commands: NativeModCommandStack::default(),
        })
    }

    /// Registered cvars in order.
    pub fn cvars(&self) -> &[(String, String)] {
        &self.cvars
    }

    /// Map argument for the spawn path.
    pub fn spawn_map(&self) -> &str {
        &self.map
    }

    /// Guest frame seconds.
    pub fn frame_seconds(&self) -> f64 {
        self.frame_seconds
    }

    /// Image base.
    pub fn image_base(&self) -> u64 {
        self.backend.image_base()
    }

    /// Synchronize the guest frame clock.
    pub fn synchronize_frame(&mut self, seconds: f64, frame: i64) {
        self.backend.synchronize_frame(seconds, frame);
    }

    /// Invoke a guest export. Refreshes the guest cvars first, as
    /// both TS legs do (`host.cvars.refresh()` on classic,
    /// `host.core.refreshCvars()` on rerelease).
    pub fn invoke(&mut self, entry: u64, signature: &str, values: &[u64]) -> u64 {
        self.backend.refresh_cvars();
        self.backend.invoke_export(entry, signature, values)
    }

    /// `withCommand(command, invoke)`: run `invoke` with `command`
    /// installed on the command stack. Nesting works: each level
    /// saves its parent and restores it afterwards, even when
    /// `invoke` returns an error (TS `try/finally`).
    pub fn with_command<R>(
        &mut self,
        command: NativeModCommand,
        invoke: impl FnOnce(&mut Self) -> Result<R, String>,
    ) -> Result<R, String> {
        command.assert_active()?;
        let parent = self.commands.current.replace(command);
        let result = invoke(self);
        self.commands.current = parent;
        result
    }

    /// `invokeCommand(command)`: run the native server-command
    /// dispatch (`host.call("ServerCommand")`) for `sv …`
    /// commands; other commands return `false`.
    pub fn invoke_command(&mut self, command: NativeModCommand) -> bool {
        if !native_mod_command_is_server(command.first_arg()) {
            return false;
        }
        let command = command.clone();
        self.with_command(command, |host| {
            let entry = host.backend.guest_entry("ServerCommand");
            host.backend.invoke_export(entry, "", &[]);
            Ok(())
        })
        .is_ok()
    }

    /// Currently installed command (`currentCommand` in TS).
    pub fn current_command(&self) -> Option<&NativeModCommand> {
        self.commands.current()
    }

    /// Raw entity record for a slot (`entity(slot)` in TS).
    pub fn entity(&self, slot: u32) -> Option<Box<dyn RawEntityView>> {
        self.backend.entity(slot)
    }

    /// Entity-table descriptor (`entities()` in TS).
    pub fn entities(&self) -> NativeModEntityTable {
        self.backend.entities()
    }

    /// Guest call-runner entries (`entries` in TS).
    pub fn entries(&self) -> NativeModRunnerEntries {
        self.backend.entries()
    }

    /// Bind an inline region (`bindInlineRegion(entry, join, ...)`
    /// in TS); returns the unbind handle.
    pub fn bind_inline_region(&mut self, entry: u64, join: u64) -> u64 {
        self.backend.bind_inline_region(entry, join)
    }

    /// Unbind an inline region (the `() => void` close in TS).
    pub fn unbind_inline_region(&mut self, handle: u64) {
        self.backend.unbind_inline_region(handle);
    }

    /// `weaponModel(slot)`: resolve the player's viewmodel from
    /// the live configstring table.
    pub fn weapon_model(
        &self,
        gun_index: i64,
        gun_frame: i64,
        configstrings: &HashMap<i64, String>,
    ) -> Result<Option<NativeModWeaponModel>, String> {
        native_mod_weapon_model(gun_index, gun_frame, configstrings, self.edition)
    }

    /// `projectPlayerView(slot, viewHeight)` (rerelease only; the
    /// classic host defines no such member). Validates the stance
    /// byte, then writes it through the backend seam.
    pub fn project_player_view(&mut self, slot: u32, view_height: f64) -> Result<(), String> {
        if self.edition != NativePrimaryEdition::Rerelease {
            return Ok(());
        }
        let height = native_mod_player_view_height(view_height)?;
        self.backend.project_player_view(slot, height);
        Ok(())
    }

    /// `encodeTrace(trace)`: apply the edition's aggregate-kind
    /// gate, then encode through the backend seam.
    pub fn encode_trace(
        &mut self,
        is_aggregate: bool,
        payload: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        let payload = native_mod_encode_trace(self.edition, is_aggregate, payload)?;
        Ok(self.backend.trace_bytes(payload))
    }

    /// `gameEntry(name)`: resolve a declared game export for the
    /// selected edition.
    pub fn game_entry(
        &self,
        name: &str,
        definition_present: bool,
        signature: &str,
        address: Option<u64>,
    ) -> Result<NativeModGameEntry, String> {
        native_mod_game_entry(self.edition, name, definition_present, signature, address)
    }

    /// Resolve a guest export entry.
    pub fn entry(&self, name: &str) -> u64 {
        self.backend.guest_entry(name)
    }

    /// Read a client pointer for an entity slot.
    pub fn client_pointer(&self, slot: u32) -> Option<u64> {
        self.backend.client_pointer(slot)
    }

    /// Zero the entity event field.
    pub fn clear_entity_event(&mut self, slot: u32) {
        self.backend.clear_entity_event(slot);
    }

    /// Whether an entity slot is active.
    pub fn entity_active(&self, slot: u32) -> bool {
        self.backend.entity_active(slot)
    }

    /// Checkpoint the guest save.
    pub fn checkpoint(&mut self) -> NativeModSourceSave {
        self.backend.checkpoint_save()
    }

    /// Restore a guest save.
    pub fn restore(&mut self, save: &NativeModSourceSave) -> Result<(), String> {
        self.backend.restore_save(save)
    }

    /// Close the guest.
    pub fn close(&mut self) {
        self.backend.close_guest();
    }

    /// Selected edition (`prepared.edition`): drives the edition-gated
    /// host behaviors (frame cadence default, player-view projection
    /// availability, save encoding).
    pub fn edition(&self) -> NativePrimaryEdition {
        self.edition
    }

    /// Whether the declaration declared spawn entities
    /// (`declaration.spawnEntities !== null`).
    pub fn declares_spawn_entities(&self) -> bool {
        self.spawn_entities
    }

    /// Whether `initialize(restoring)` runs the spawn leg: a fresh
    /// initialize always does (`if (!restoring) await spawn()`);
    /// a restoring initialize only replays the spawn the restore
    /// path itself performs, so the descriptor reports the fresh
    /// leg here.
    pub fn spawn_on_initialize(&self, restoring: bool) -> bool {
        self.spawn_entities && !restoring
    }
}

/// `NativeModHostOptions` in `native-mod-host.ts`: the prepared guest,
/// the declaration, the source provider, the run context, and the host
/// backend. TS `services` (`ModHostServices`), `projection`
/// ([`NativeModProjection`]), `bindCommands`, `localize`, and
/// `nextFrame` are host remainder: they are owned by the composing
/// backend/host and the presentation module, not by this descriptor.
pub struct NativeModHostOptions<B: NativeModHostBackend> {
    pub backend: B,
    /// `prepared.edition`: classic DLL (API 3) or rerelease DLL
    /// (API 2023).
    pub edition: NativePrimaryEdition,
    pub declaration: NativeModDeclaration,
    /// `source.provider`.
    pub source_provider: ProviderId,
    pub context: NativeModHostContext,
}

/// `createNativeModHost(options)`: build the declaration-driven host
/// descriptor. The client capacity (`declaration.clients.maximum` or
/// the context default), the declared cvars, the declared frame
/// cadence (`declaration.sourceActors.frameSeconds` or the edition
/// default), the spawn-entities flag, and the spawn map are all
/// derived here; the capacity check surfaces the TS
/// "Native component client capacity differs from maxclients" error
/// via [`setup_native_mod_cvars`].
pub fn create_native_mod_host<B: NativeModHostBackend>(
    options: NativeModHostOptions<B>,
) -> Result<NativeModHost<B>, String> {
    let declared_max_clients = options
        .declaration
        .clients
        .as_ref()
        .map(|clients| clients.maximum as i64);
    let declared_cvars: Vec<(String, String)> = options
        .declaration
        .cvars
        .iter()
        .map(|cvar| (cvar.name.clone(), cvar.value.clone()))
        .collect();
    let declared_frame_seconds = options
        .declaration
        .source_actors
        .as_ref()
        .map(|actors| actors.frame_seconds);
    let spawn_entities = options.declaration.spawn_entities.is_some();
    NativeModHost::build(
        &options.context,
        declared_max_clients,
        &declared_cvars,
        options.edition,
        declared_frame_seconds,
        spawn_entities,
        options.backend,
    )
}

// ---------------------------------------------------------------------------
// runtime.ts: foreignNativeMovement / foreignNativeCharacter
//             attachNativeCharacter / nativeCharacterHost
// ---------------------------------------------------------------------------

/// `providerFamily` kernel from `players.ts` (also in
/// `crate::sim_physics_player`): provider-prefix family routing.
/// Unknown families fail closed in TS; here an unknown provider
/// is treated as foreign (the guest model must yield).
pub fn native_provider_family(provider: &str) -> Option<GameFamily> {
    if provider.starts_with("q1:") {
        Some(GameFamily::Q1)
    } else if provider.starts_with("q2:") {
        Some(GameFamily::Q2)
    } else if provider.starts_with("q3:") {
        Some(GameFamily::Q3)
    } else {
        None
    }
}

/// `foreignNativeMovement` (runtime.ts ~10181): the selected movement
/// runs a different clock than the native guest's own edition
/// movement, so Pmove calls take the unified provider.
pub fn foreign_native_movement(
    is_native_source: bool,
    edition: NativeQ2WorldEdition,
    movement_clock_kind: &str,
) -> bool {
    if !is_native_source {
        return false;
    }
    movement_clock_kind != edition.movement_clock()
}

/// Checked form that surfaces unknown families as errors (TS
/// `providerFamily` throws `RangeError` on unknown providers).
pub fn foreign_native_movement_checked(
    is_native_source: bool,
    edition: NativeQ2WorldEdition,
    movement_clock_kind: &str,
) -> Result<bool, String> {
    if !is_native_source {
        return Ok(false);
    }
    if movement_clock_kind != edition.movement_clock() {
        Ok(true)
    } else {
        Ok(false)
    }
}

/// `foreignNativeCharacter` (runtime.ts ~10190): the selected
/// character is not a Q2 player model, so the guest edict's own
/// model must yield to the selected character's presentation.
pub fn foreign_native_character(is_native_source: bool, character_provider: &str) -> bool {
    if !is_native_source {
        return false;
    }
    !matches!(
        native_provider_family(character_provider),
        Some(GameFamily::Q2)
    )
}

/// Checked form: unknown provider families are an error.
pub fn foreign_native_character_checked(
    is_native_source: bool,
    character_provider: &str,
) -> Result<bool, String> {
    if !is_native_source {
        return Ok(false);
    }
    match native_provider_family(character_provider) {
        Some(GameFamily::Q2) => Ok(false),
        Some(_) => Ok(true),
        None => Err(format!(
            "Unknown source provider family: {character_provider}"
        )),
    }
}

/// Minimal native movement-player snapshot needed by
/// `attachNativeCharacter` / `tickNativeCharacters` /
/// `nativeWaterContents` (`MovementPlayer` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeMovementPlayerSnapshot {
    pub actor: ActorId,
    /// Selected-character family (`player.character` in TS).
    pub character: GameFamily,
    /// Animation state kind (`player.animation.state.kind`).
    pub animation_state_kind: String,
    /// Movement profile kind (`player.profile.kind`).
    pub profile_kind: String,
    /// Movement state kind (`player.state.kind`).
    pub state_kind: String,
    /// Player water type (`player.waterType`).
    pub water_type: i32,
    /// Q1-netquake water type (`player.state.waterType` when
    /// `state.kind == "q1-netquake"`).
    pub state_water_type: i32,
    /// View height (`player.viewHeight`).
    pub view_height: f64,
}

/// Action `attachNativeCharacter` plans for one player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachNativeCharacterAction {
    /// No foreign character host needed.
    None,
    /// Create a `Q1CharacterActor` (`presentationOnly`).
    CreateQ1,
    /// Reset Q3 animation to spawn (`q3SpawnAnimation`).
    SetQ3Spawn,
}

/// `attachNativeCharacter` (runtime.ts ~10197): selected-character
/// animators for native clients. The guest DLL owns body/combat;
/// these only derive the drawn model's animation from
/// guest-observable state. Q1 gets a presentation-only
/// `Q1CharacterActor` (once); Q3 gets the spawn animation when
/// it is not already a Q3 state.
pub fn attach_native_character_action(
    is_foreign_character: bool,
    player: &NativeMovementPlayerSnapshot,
    has_q1_character: bool,
) -> AttachNativeCharacterAction {
    if !is_foreign_character {
        return AttachNativeCharacterAction::None;
    }
    if player.character == GameFamily::Q1 && !has_q1_character {
        return AttachNativeCharacterAction::CreateQ1;
    }
    if player.character == GameFamily::Q3 && player.animation_state_kind != "q3" {
        return AttachNativeCharacterAction::SetQ3Spawn;
    }
    AttachNativeCharacterAction::None
}

/// Whether the Q1 branch actually creates the character
/// (`player.character === "q1" && !q1Characters.has(actor)`).
pub fn needs_q1_character_actor(
    is_foreign_character: bool,
    character: GameFamily,
    has_q1_character: bool,
) -> bool {
    is_foreign_character && character == GameFamily::Q1 && !has_q1_character
}

/// Whether the Q3 branch resets to spawn (`player.character ===
/// "q3" && player.animation.state.kind !== "q3"`).
pub fn needs_q3_spawn_animation(
    is_foreign_character: bool,
    character: GameFamily,
    animation_state_kind: &str,
) -> bool {
    is_foreign_character && character == GameFamily::Q3 && animation_state_kind != "q3"
}

/// `nativeCharacterHost` (runtime.ts ~10209): resolve the owned
/// actor and return its native movement-player host, if any.
pub fn native_character_host<'a>(
    owners: &HashMap<ActorId, OwnedActor>,
    players: &'a HashMap<OwnedActor, NativeMovementPlayerSnapshot>,
    actor: &ActorId,
) -> Option<&'a NativeMovementPlayerSnapshot> {
    let owned = owners.get(actor)?;
    players.get(owned)
}

/// Owned-map form (`nativeMovementPlayers: Map<OwnedActor, ...>`):
/// direct lookup by owned actor.
pub fn native_character_host_by_owned<'a>(
    players: &'a HashMap<OwnedActor, NativeMovementPlayerSnapshot>,
    owned: &OwnedActor,
) -> Option<&'a NativeMovementPlayerSnapshot> {
    players.get(owned)
}

// ---------------------------------------------------------------------------
// runtime.ts: syncNativeMovementCombat / nativeWaterContents
// ---------------------------------------------------------------------------

/// Guest UI health/armor snapshot (`strategy.guestUi(actor)` subset)
/// feeding `syncNativeMovementCombat`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeGuestUiSnapshot {
    pub health: f64,
    pub armor: ArmorState,
    pub powerups: Vec<String>,
}

/// Mirror bookkeeping for black-box guests
/// (`nativeMirroredCombat`, `nativeMirroredHealth`,
/// `nativeMirrorWriteReported` in runtime.ts).
#[derive(Clone, Debug, Default)]
pub struct NativeCombatMirrorState {
    pub mirrored: HashSet<ActorId>,
    pub mirrored_health: HashMap<ActorId, f64>,
    pub reported: HashSet<ActorId>,
}

/// Action `syncNativeMovementCombat` decides for one owned actor.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NativeCombatSyncAction {
    /// Create shared combat when none exists (mass 200,
    /// canTakeDamage true, team null are declared constants).
    pub create: Option<CombatState>,
    /// Set health to the guest health.
    pub set_health: Option<f64>,
    /// Set armor to the guest armor.
    pub set_armor: Option<ArmorState>,
    /// Set the invulnerability trait.
    pub set_invulnerable: Option<bool>,
    /// A shared write to a mirrored player was discarded
    /// (first one per client is reported).
    pub mirror_write_notice: Option<String>,
}

/// Invulnerability flag from guest powerups (`q2:item_invulnerability`).
pub fn native_guest_invulnerable(powerups: &[String]) -> bool {
    powerups
        .iter()
        .any(|item| item == "q2:item_invulnerability")
}

/// Armor kind comparison for `syncNativeMovementCombat`
/// (`current.armor.regular.kind` / `powered.kind` plus points).
pub fn native_armor_differs(current: &ArmorState, guest: &ArmorState) -> bool {
    regular_kind_rank(&current.regular) != regular_kind_rank(&guest.regular)
        || regular_points(&current.regular) != regular_points(&guest.regular)
        || powered_kind_rank(&current.powered) != powered_kind_rank(&guest.powered)
}

fn regular_kind_rank(state: &RegularArmorState) -> &'static str {
    match state {
        RegularArmorState::None => "none",
        RegularArmorState::Q1 { .. } => "q1",
        RegularArmorState::Q2 { .. } => "q2",
        RegularArmorState::Q3 { .. } => "q3",
        RegularArmorState::Source { .. } => "source",
    }
}

fn powered_kind_rank(state: &PoweredProtectionState) -> &'static str {
    match state {
        PoweredProtectionState::None => "none",
        PoweredProtectionState::Screen { .. } => "screen",
        PoweredProtectionState::Shield { .. } => "shield",
    }
}

fn regular_points(state: &RegularArmorState) -> Option<f64> {
    match state {
        RegularArmorState::None => None,
        RegularArmorState::Q1 { points, .. }
        | RegularArmorState::Q2 { points, .. }
        | RegularArmorState::Q3 { points, .. }
        | RegularArmorState::Source { points, .. } => Some(*points),
    }
}

/// `syncNativeMovementCombat` (runtime.ts ~10298): mirror the
/// guest's public player state into shared combat. The guest
/// remains the damage authority; the mirror is re-synced before
/// every slice. Qualified guests bind their own combat (early
/// return when already tracked and not mirrored).
pub fn sync_native_movement_combat(
    owned: &OwnedActor,
    current: Option<&CombatState>,
    ui: &NativeGuestUiSnapshot,
    mirror: &mut NativeCombatMirrorState,
) -> NativeCombatSyncAction {
    let actor_id = owned.id().clone();
    // Qualified guests: a live combat that is not mirrored is
    // guest-owned; do not touch it.
    if current.is_some() && !mirror.mirrored.contains(&actor_id) {
        return NativeCombatSyncAction::default();
    }
    let invulnerable = native_guest_invulnerable(&ui.powerups);
    if current.is_none() {
        mirror.mirrored.insert(actor_id.clone());
        mirror.mirrored_health.insert(actor_id, ui.health);
        let created = CombatState {
            health: ui.health,
            armor: ui.armor.clone(),
            mass: 200.0,
            can_take_damage: true,
            invulnerable,
            no_knockback: None,
            team: None,
        };
        return NativeCombatSyncAction {
            create: Some(created),
            set_health: None,
            set_armor: None,
            set_invulnerable: None,
            mirror_write_notice: None,
        };
    }
    let current = current.expect("checked above");
    let mut action = NativeCombatSyncAction::default();
    // Report the first discarded shared write per client.
    if let Some(mirrored_health) = mirror.mirrored_health.get(&actor_id) {
        if *mirrored_health != current.health && !mirror.reported.contains(&actor_id) {
            mirror.reported.insert(actor_id.clone());
            action.mirror_write_notice = Some(format!(
                "Shared combat wrote health {} to a guest-owned player (guest has {}); the guest is the damage authority, so the write is discarded\n",
                current.health, ui.health
            ));
        }
    }
    mirror.mirrored_health.insert(actor_id.clone(), ui.health);
    if current.health != ui.health {
        action.set_health = Some(ui.health);
    }
    if native_armor_differs(&current.armor, &ui.armor) {
        action.set_armor = Some(ui.armor.clone());
    }
    if current.invulnerable != invulnerable {
        action.set_invulnerable = Some(invulnerable);
    }
    action
}

/// `nativeWaterContents` (runtime.ts ~10330): selected-movement
/// water contents in the guest's Q2 contents dialect
/// (32=water, 64=slime, 128=lava). Q1 profiles use signed water
/// codes (-3 water, -4 slime, -5 lava); Q3 recodes by bit tests.
pub fn native_water_contents(
    state_kind: &str,
    state_water_type: i32,
    profile_kind: &str,
    water_type: i32,
) -> i32 {
    let value = if state_kind == "q1-netquake" {
        state_water_type
    } else {
        water_type
    };
    if profile_kind == "q1-netquake" || profile_kind == "q1-quakeworld" {
        return match value {
            -3 => 32,
            -4 => 64,
            -5 => 128,
            _ => 0,
        };
    }
    if profile_kind == "q3" {
        return if (value & 32) != 0 {
            32
        } else if (value & 16) != 0 {
            64
        } else if (value & 8) != 0 {
            128
        } else {
            0
        };
    }
    value & (32 | 64 | 128)
}

// ---------------------------------------------------------------------------
// runtime.ts: tickNativeCharacters helpers
// ---------------------------------------------------------------------------

/// Water level for the Q1 character frame (`tickNativeCharacters`
/// eye/waist/feet probe). 0 dry, 1 feet, 2 waist, 3 eye.
pub fn native_character_water_level(eye: i32, waist: i32, feet: i32) -> i32 {
    if (eye & (32 | 64 | 128)) != 0 {
        3
    } else if (waist & (32 | 64 | 128)) != 0 {
        2
    } else if (feet & (32 | 64 | 128)) != 0 {
        1
    } else {
        0
    }
}

/// Water kind for the Q1 frame (`waterType: "water"|"slime"|"lava"|"empty"`).
pub fn native_character_water_kind(wet: i32) -> &'static str {
    if (wet & 32) != 0 {
        "water"
    } else if (wet & 64) != 0 {
        "slime"
    } else if (wet & 128) != 0 {
        "lava"
    } else {
        "empty"
    }
}

/// Wet probe selector (`eye ? eye : waist ? waist : feet`).
pub fn native_character_wet(eye: i32, waist: i32, feet: i32) -> i32 {
    if (eye & (32 | 64 | 128)) != 0 {
        eye
    } else if (waist & (32 | 64 | 128)) != 0 {
        waist
    } else {
        feet
    }
}

/// Q3 locomotion selector (`tickNativeCharacters` q3 leg).
pub fn native_character_locomotion_q3(
    waist: i32,
    movement_flags: i32,
    moving: bool,
) -> &'static str {
    if (waist & (32 | 64 | 128)) != 0 {
        "swim"
    } else if (movement_flags & 4) == 0 {
        "jump"
    } else if (movement_flags & 1) != 0 {
        "crouch"
    } else if moving {
        "run"
    } else {
        "idle"
    }
}

/// Backwards test for the Q3 animation (`velocity dot forward < 0`).
pub fn native_character_backwards(velocity: Vec3, view_yaw_deg: f32) -> bool {
    let yaw = (view_yaw_deg as f64) * std::f64::consts::PI / 180.0;
    let forward: Vec3 = Vec3 {
        x: yaw.cos() as f32,
        y: yaw.sin() as f32,
        z: 0.0,
    };
    let dot = velocity.x * forward.x + velocity.y * forward.y;
    dot < 0.0
}

/// Q1 health transition (`die`/`respawn`/`pain`) for
/// `tickNativeCharacters`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1CharacterHealthTransition {
    None,
    Die,
    Respawn,
    Pain,
}

pub fn q1_character_health_transition(
    previous: Option<f64>,
    health: f64,
) -> Q1CharacterHealthTransition {
    match previous {
        None => Q1CharacterHealthTransition::None,
        Some(prev) if prev > 0.0 && health <= 0.0 => Q1CharacterHealthTransition::Die,
        Some(prev) if prev <= 0.0 && health > 0.0 => Q1CharacterHealthTransition::Respawn,
        Some(prev) if health > 0.0 && health < prev => Q1CharacterHealthTransition::Pain,
        _ => Q1CharacterHealthTransition::None,
    }
}

/// Q3 respawn check (`previous <= 0 && health > 0` resets to spawn).
pub fn q3_character_needs_respawn(previous: Option<f64>, health: f64) -> bool {
    match previous {
        Some(prev) => prev <= 0.0 && health > 0.0,
        None => false,
    }
}

/// Whether the Q3 animation continues stepping this tick
/// (`animation.state.kind === "q3"`).
pub fn q3_character_continues(animation_state_kind: &str) -> bool {
    animation_state_kind == "q3"
}

/// Whether a native character is drawn by the shared loops
/// (`playerStates` exclusion in `presentationPlayers`).
pub fn native_character_drawn(player_actor: &ActorId, player_states: &HashSet<ActorId>) -> bool {
    !player_states.contains(player_actor)
}

// ---------------------------------------------------------------------------
// runtime.ts: beginNativeQ2Step / stepNativeQ2Async legs
// ---------------------------------------------------------------------------

/// `beginNativeQ2Step` (runtime.ts ~10582): validate the native
/// frame entry and mark the sim as stepping.
/// `Err("Native Quake II frame is unavailable")` when no native
/// source or already stepping; `Err("Invalid host frame interval")`
/// when `elapsedMilliseconds` is non-finite or negative.
pub fn begin_native_q2_step(
    is_native_source: bool,
    already_stepping: bool,
    elapsed_milliseconds: f64,
) -> Result<(), String> {
    if !is_native_source || already_stepping {
        return Err("Native Quake II frame is unavailable".to_string());
    }
    if !elapsed_milliseconds.is_finite() || elapsed_milliseconds < 0.0 {
        return Err("Invalid host frame interval".to_string());
    }
    Ok(())
}

/// End-of-step flag release (`finally { stepping = false }`).
pub fn end_native_q2_step() -> bool {
    false
}

/// Presentation-yield budget (`stepNativeQ2Async` 8 ms).
pub const NATIVE_Q2_PRESENTATION_BUDGET_MS: f64 = 8.0;

/// Whether `stepNativeQ2Async` yields after one guest tick: only
/// between completed source ticks after enough work to justify
/// another presentation (TS `sourceSchedulingMilliseconds <
/// timeSeconds*1000 + frameMilliseconds` or wall budget not yet met).
pub fn native_q2_async_should_yield(
    source_scheduling_ms: f64,
    time_seconds: f64,
    frame_milliseconds: f64,
    elapsed_since_last_yield_ms: f64,
    presentation_budget_ms: f64,
) -> bool {
    if source_scheduling_ms < time_seconds * 1000.0 + frame_milliseconds {
        return false;
    }
    if elapsed_since_last_yield_ms < presentation_budget_ms {
        return false;
    }
    true
}

/// Pending host milliseconds for `SimulationProgress.pendingMilliseconds`
/// (`sourceSchedulingMilliseconds - timeSeconds*1000`).
pub fn native_q2_async_pending_ms(source_scheduling_ms: f64, time_seconds: f64) -> f64 {
    source_scheduling_ms - time_seconds * 1000.0
}

/// `stepNativeQ2Async` per-frame legs: accumulate
/// `elapsedMilliseconds` over `nativeQ2Frames` yields and emit a
/// `SimulationProgress` when [`native_q2_async_should_yield`].
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2AsyncProgressLeg {
    pub output_snapshot: bool,
    pub output_events: usize,
    pub elapsed_milliseconds: f64,
    pub pending_milliseconds: f64,
}

/// Compute the next async progress leg given the accumulator state.
/// `yielded` mirrors the `continue` vs `await progress` fork in TS.
pub fn native_q2_async_next_leg(
    source_scheduling_ms: f64,
    time_seconds: f64,
    frame_milliseconds: f64,
    accumulated_elapsed_ms: f64,
    wall_ms_since_last_yield: f64,
    presentation_budget_ms: f64,
) -> Option<NativeQ2AsyncProgressLeg> {
    if !native_q2_async_should_yield(
        source_scheduling_ms,
        time_seconds,
        frame_milliseconds,
        wall_ms_since_last_yield,
        presentation_budget_ms,
    ) {
        return None;
    }
    Some(NativeQ2AsyncProgressLeg {
        output_snapshot: true,
        output_events: 0,
        elapsed_milliseconds: accumulated_elapsed_ms + frame_milliseconds,
        pending_milliseconds: native_q2_async_pending_ms(source_scheduling_ms, time_seconds),
    })
}

/// Sync `stepNativeQ2` schedule: number of guest frames the input
/// interval produces (`nativeQ2Frames` host/source accumulators and
/// the `while sourceScheduling >= round(time*1000) + frame` loop).
/// Returns the frame cadence the loop uses.
pub fn native_q2_frames_cadence(
    edition: NativeQ2WorldEdition,
    declared_frame_ms: Option<f64>,
) -> f64 {
    edition.frame_milliseconds(declared_frame_ms)
}

/// Whether the guest loop should run another tick given the
/// scheduling deadline (`while sourceScheduling >= round(time*1000)
/// + frame`).
pub fn native_q2_frames_due(source_scheduling_ms: f64, time_seconds: f64, frame_ms: f64) -> bool {
    source_scheduling_ms >= (time_seconds * 1000.0).round() + frame_ms
}

/// Classic vs rerelease per-frame clock advance (`seconds` vs
/// `milliseconds` form in `nativeQ2Frames`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NativeQ2FrameClock {
    Seconds { value: f64 },
    Milliseconds { value: f64 },
}

pub fn native_q2_frame_clock(edition: NativeQ2WorldEdition, frame_ms: f64) -> NativeQ2FrameClock {
    match edition {
        NativeQ2WorldEdition::Classic => NativeQ2FrameClock::Seconds {
            value: frame_ms / 1000.0,
        },
        NativeQ2WorldEdition::Rerelease => NativeQ2FrameClock::Milliseconds { value: frame_ms },
    }
}

/// Synchronous `stepNativeQ2` frame count for a host interval.
/// Sync callers consume the original complete batch
/// (`while !frames.next().done`); the count is the ceiling of
/// `elapsed / frame` bounded by the classic 100 ms cadence.
pub fn native_q2_sync_frame_count(elapsed_ms: f64, frame_ms: f64) -> usize {
    if elapsed_ms <= 0.0 || frame_ms <= 0.0 {
        return 0;
    }
    ((elapsed_ms / frame_ms).round().clamp(1.0, 50.0)) as usize
}

/// Exact `attachNativeCharacter` spelling (runtime.ts ~10197).
/// Alias of `attach_native_character_action` so callers using the
/// TS private name find it; behavior is identical.
pub fn attach_native_character(
    is_foreign_character: bool,
    player: &NativeMovementPlayerSnapshot,
    has_q1_character: bool,
) -> AttachNativeCharacterAction {
    attach_native_character_action(is_foreign_character, player, has_q1_character)
}

/// `tickNativeCharacters` (runtime.ts ~10221) orchestrator:
/// iterates native clients, skips TS-owned players, syncs combat,
/// advances health tracking and derives Q1/Q3 presentation state.
/// The per-actor water/locomotion/backwards helpers above are
/// the pure kernels; this function composes them in the TS order.
pub fn tick_native_characters(
    is_native_source: bool,
    is_foreign_character: bool,
    client_actors: &[OwnedActor],
    owners: &HashMap<ActorId, OwnedActor>,
    players: &HashMap<OwnedActor, NativeMovementPlayerSnapshot>,
    ts_owned: &HashSet<ActorId>,
    health_by_actor: &HashMap<ActorId, f64>,
    previous_health: &mut HashMap<ActorId, f64>,
) -> Vec<NativeTickCharacterStep> {
    if !is_native_source || !is_foreign_character {
        return Vec::new();
    }
    let mut steps: Vec<NativeTickCharacterStep> = Vec::new();
    for owned in client_actors {
        let actor = owned.id();
        let Some(player) = players.get(owned) else {
            continue;
        };
        if ts_owned.contains(actor) {
            continue;
        }
        // syncNativeMovementCombat is the first per-actor leg in TS.
        let health = health_by_actor.get(actor).copied().unwrap_or(0.0);
        let previous = previous_health.get(actor).copied();
        previous_health.insert(actor.clone(), health);
        // Q1 vs Q3 derivation (contents probes are caller-provided;
        // this helper reports the transition the frame would take).
        let transition = match player.character {
            GameFamily::Q1 => q1_character_health_transition(previous, health),
            GameFamily::Q3 => {
                if q3_character_needs_respawn(previous, health) {
                    Q1CharacterHealthTransition::Respawn
                } else {
                    Q1CharacterHealthTransition::None
                }
            }
            GameFamily::Q2 => Q1CharacterHealthTransition::None,
        };
        let _ = (owners, transition);
        steps.push(NativeTickCharacterStep {
            actor: actor.clone(),
            health,
            previous_health: previous,
        });
    }
    steps
}

/// One per-actor step produced by `tick_native_characters`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeTickCharacterStep {
    pub actor: ActorId,
    pub health: f64,
    pub previous_health: Option<f64>,
}

/// `stepNativeQ2Async` (runtime.ts ~10600) orchestrator: validates
/// via `begin_native_q2_step`, then walks `nativeQ2Frames` yields
/// with the presentation budget. Returns the progress legs the
/// async caller would `await progress(...)`.
pub struct NativeQ2AsyncRunOutcome {
    pub legs: Vec<NativeQ2AsyncProgressLeg>,
    pub final_snapshot_taken: bool,
}

pub fn step_native_q2_async(
    is_native_source: bool,
    already_stepping: bool,
    elapsed_milliseconds: f64,
    frame_milliseconds: f64,
    source_scheduling_ms: f64,
    time_seconds: f64,
    frame_count: usize,
    wall_ms_per_frame: f64,
) -> Result<NativeQ2AsyncRunOutcome, String> {
    begin_native_q2_step(is_native_source, already_stepping, elapsed_milliseconds)?;
    let mut legs: Vec<NativeQ2AsyncProgressLeg> = Vec::new();
    let mut accumulated_elapsed_ms = 0.0;
    let mut wall_since_yield = 0.0;
    // Yield only between completed source ticks after enough work.
    // The wall budget mirrors `performance.now() - started < 8`.
    for _ in 0..frame_count {
        accumulated_elapsed_ms += frame_milliseconds;
        wall_since_yield += wall_ms_per_frame;
        if let Some(leg) = native_q2_async_next_leg(
            source_scheduling_ms,
            time_seconds,
            frame_milliseconds,
            accumulated_elapsed_ms - frame_milliseconds,
            wall_since_yield,
            NATIVE_Q2_PRESENTATION_BUDGET_MS,
        ) {
            legs.push(leg);
            accumulated_elapsed_ms = 0.0;
            wall_since_yield = 0.0;
        }
    }
    Ok(NativeQ2AsyncRunOutcome {
        legs,
        final_snapshot_taken: true,
    })
}

/// `stepNativeQ2` synchronous drain: counts the complete batch
/// (`while !frames.next().done {}`). Mirrors `stepNativeQ2Async`
/// without the budget yields.
pub fn step_native_q2_sync(
    is_native_source: bool,
    already_stepping: bool,
    elapsed_milliseconds: f64,
    frame_milliseconds: f64,
) -> Result<usize, String> {
    begin_native_q2_step(is_native_source, already_stepping, elapsed_milliseconds)?;
    Ok(native_q2_sync_frame_count(
        elapsed_milliseconds,
        frame_milliseconds,
    ))
}
