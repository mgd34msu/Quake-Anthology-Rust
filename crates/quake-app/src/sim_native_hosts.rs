// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod hosts and weapon-slot state machine.
//!
//! Ports `src/app/bootstrap/simulation/native-mod-host.ts`,
//! `native-primary-weapons.ts`, `native-q1-pusher.ts`,
//! `native-q2-travel.ts`, `source-transition.ts`, and
//! `weapon-slot.ts`. Checkpoint readers live in
//! `quake_persistence::weapon_slot_checkpoints`; this module owns the
//! live state machine and the host seams around it.

use std::collections::HashMap;

use quake_contracts::gameplay::{ItemId, TransitionIntent};
use quake_contracts::identity::{ActorId, ClientId, ProviderId};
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

/// Native Q2 travel transfer, transferred only after the application
/// commits to retiring the current source world.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeQ2Travel {
    Classic {
        clients: Vec<NativeQ2TravelClient>,
        spawn_point: String,
        visited: Vec<String>,
    },
    Rerelease {
        clients: Vec<NativeQ2TravelClient>,
        spawn_point: String,
        visited: Vec<String>,
    },
}

impl NativeQ2Travel {
    /// Travel clients carried into the next world.
    pub fn clients(&self) -> &[NativeQ2TravelClient] {
        match self {
            NativeQ2Travel::Classic { clients, .. } | NativeQ2Travel::Rerelease { clients, .. } => {
                clients
            }
        }
    }

    /// Whether the travel belongs to the classic edition.
    pub fn is_classic(&self) -> bool {
        matches!(self, NativeQ2Travel::Classic { .. })
    }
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
    command.split_whitespace().next().map_or(false, |name| {
        name.chars().fold(String::new(), |mut acc, ch| {
            acc.push(ch.to_ascii_lowercase());
            acc
        }) == "sv"
    })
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
}

impl<B: NativeModHostBackend> NativeModHost<B> {
    /// Build the descriptor, applying the declaration cvars to the
    /// context base cvars.
    pub fn new(
        context: &NativeModHostContext,
        declared_max_clients: Option<i64>,
        declared_cvars: &[(String, String)],
        backend: B,
    ) -> Result<Self, String> {
        let cvars = setup_native_mod_cvars(context, declared_max_clients, declared_cvars)?;
        Ok(NativeModHost {
            backend,
            cvars,
            map: native_mod_map_name(&context.map_path),
            frame_seconds: native_mod_frame_seconds(None, false, context.frame_milliseconds),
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

    /// Invoke a guest export.
    pub fn invoke(&mut self, entry: u64, signature: &str, values: &[u64]) -> u64 {
        self.backend.invoke_export(entry, signature, values)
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
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ImmediateHandoff {
        provider: ProviderId,
        accepted: Vec<ItemId>,
        selected_items: Vec<ItemId>,
        holstered: bool,
    }

    impl SourceWeaponHandoff for ImmediateHandoff {
        fn handoff_provider(&self) -> &str {
            &self.provider
        }
        fn handoff_kind(&self) -> WeaponHandoffKind {
            WeaponHandoffKind::Immediate
        }
        fn accepts(&self, item: &ItemId) -> bool {
            self.accepted.contains(item)
        }
        fn select(&mut self, item: &ItemId) -> bool {
            if self.accepts(item) {
                self.selected_items.push(item.clone());
                true
            } else {
                false
            }
        }
        fn holster(&mut self) {
            self.holstered = true;
        }
        fn is_holstered(&self) -> bool {
            self.holstered
        }
        fn resume_immediate(&mut self, _item: Option<&ItemId>) -> bool {
            true
        }
    }

    struct DeferredRequest {
        id: i64,
        status: WeaponRequestStatus,
        cancelled: bool,
    }

    impl SourceWeaponRequest for DeferredRequest {
        fn request_id(&self) -> i64 {
            self.id
        }
        fn request_status(&self) -> WeaponRequestStatus {
            self.status
        }
        fn cancel(&mut self) {
            self.cancelled = true;
        }
    }

    struct DeferredHandoff {
        provider: ProviderId,
        status: WeaponRequestStatus,
        next_id: i64,
    }

    impl SourceWeaponHandoff for DeferredHandoff {
        fn handoff_provider(&self) -> &str {
            &self.provider
        }
        fn handoff_kind(&self) -> WeaponHandoffKind {
            WeaponHandoffKind::SourceInput
        }
        fn accepts(&self, _item: &ItemId) -> bool {
            true
        }
        fn select(&mut self, _item: &ItemId) -> bool {
            true
        }
        fn holster(&mut self) {}
        fn is_holstered(&self) -> bool {
            false
        }
        fn resume_request(
            &mut self,
            _item: Option<&ItemId>,
        ) -> Option<Box<dyn SourceWeaponRequest>> {
            let id = self.next_id;
            self.next_id += 1;
            Some(Box::new(DeferredRequest {
                id,
                status: self.status,
                cancelled: false,
            }))
        }
        fn restore_request(
            &mut self,
            request: i64,
            _item: &ItemId,
        ) -> Option<Box<dyn SourceWeaponRequest>> {
            Some(Box::new(DeferredRequest {
                id: request,
                status: self.status,
                cancelled: false,
            }))
        }
    }

    fn slot(primary_accepted: &[&str], restored: Option<WeaponSlotState>) -> WeaponSlot {
        WeaponSlot::new(
            Box::new(ImmediateHandoff {
                provider: "q1:primary".to_string(),
                accepted: primary_accepted
                    .iter()
                    .map(|item| item.to_string())
                    .collect(),
                selected_items: Vec::new(),
                holstered: false,
            }),
            true,
            None,
            restored,
        )
        .expect("slot builds")
    }

    #[test]
    fn transition_lowers_campaign_without_campaign() {
        let intent = TransitionIntent::CampaignLevel {
            campaign: "c".to_string(),
            map: "m.bsp".to_string(),
            spawn_point: String::new(),
            gates: Vec::new(),
            cause: None,
        };
        let lowered =
            source_level_transition(&intent, true, "match:1", SourceLevelAuthority::PrimaryWorld);
        assert!(
            matches!(lowered, TransitionIntent::MatchRotation { ref map, .. } if map == "m.bsp")
        );
        let kept = source_level_transition(
            &intent,
            false,
            "match:1",
            SourceLevelAuthority::PrimaryWorld,
        );
        assert_eq!(kept, intent);
    }

    #[test]
    fn legacy_primary_restore_maps_to_primary_active() {
        let mut slot = slot(&["a"], Some(WeaponSlotState::Primary));
        assert!(matches!(slot.snapshot(), WeaponSlotState::Active { .. }));
        slot.validate_restore().expect("restore validates");
    }

    #[test]
    fn request_selects_within_primary() {
        let mut slot = slot(&["a"], None);
        let weapon = WeaponReference {
            provider: "q1:primary".to_string(),
            item: "a".to_string(),
        };
        assert!(slot.request(&weapon).expect("request runs"));
        assert!(slot.primary_selected());
    }

    #[test]
    fn request_rejects_unaccepted_item() {
        let mut slot = slot(&["a"], None);
        let weapon = WeaponReference {
            provider: "q1:primary".to_string(),
            item: "b".to_string(),
        };
        assert!(!slot.request(&weapon).expect("request runs"));
    }

    #[test]
    fn deferred_resume_enters_activation() {
        let mut slot = WeaponSlot::new(
            Box::new(ImmediateHandoff {
                provider: "p".to_string(),
                accepted: vec![],
                selected_items: Vec::new(),
                holstered: false,
            }),
            true,
            Some(Box::new(DeferredHandoff {
                provider: "q".to_string(),
                status: WeaponRequestStatus::Pending,
                next_id: 7,
            })),
            None,
        )
        .expect("slot builds");
        let weapon = WeaponReference {
            provider: "q".to_string(),
            item: "w".to_string(),
        };
        assert!(slot.request(&weapon).expect("request runs"));
        assert!(matches!(slot.snapshot(), WeaponSlotState::Switching { .. }));
        slot.reconcile().expect("reconcile runs");
        assert!(matches!(
            slot.snapshot(),
            WeaponSlotState::Activating { request: 7, .. }
        ));
    }

    #[test]
    fn native_mod_cvars_apply_declaration() {
        let context = NativeModHostContext {
            map_path: "maps/dm6.bsp".to_string(),
            max_clients: 8,
            frame_milliseconds: 100.0,
            skill: 2,
            mode: NativeModMatchMode::Deathmatch,
            gravity: 800.0,
        };
        let cvars = setup_native_mod_cvars(
            &context,
            Some(12),
            &[("skill".to_string(), "3".to_string())],
        )
        .expect("cvars apply");
        assert_eq!(native_mod_map_name(&context.map_path), "dm6");
        assert!(cvars
            .iter()
            .any(|(name, value)| name == "maxclients" && value == "12"));
        assert!(cvars
            .iter()
            .any(|(name, value)| name == "skill" && value == "3"));
        assert!(cvars
            .iter()
            .any(|(name, value)| name == "deathmatch" && value == "1"));
        assert!((native_mod_frame_seconds(None, false, 100.0) - 0.1).abs() < f64::EPSILON);
        assert!((native_mod_frame_seconds(None, true, 100.0) - 0.1).abs() < f64::EPSILON);
    }
}
