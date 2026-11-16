// NEEDS-LIB-REGISTRATION: pub mod actors; in crates/quake-world/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! World actors live legs. Port of `src/world/actors/*.ts` execution that
//! the shape-only modules leave out:
//!
//! - `registry.ts` (`SessionActorRegistry`): checkpoint / source
//!   checkpoint, `restore`, saved-reference resolution
//!   (`resolveSaved` / `referenceSaved` / `rebindRestoredSource`),
//!   release callbacks (`onRelease`) and `close`, plus
//!   `ownedBy` / `observations`. [`crate::registry`] keeps the basic
//!   slot allocator; [`LiveActorRegistry`] here owns its
//!   `IdentityOwner` so historical references can be minted.
//! - `callbacks.ts` (`ActorCallbackTable`): invocation dispatch for
//!   think / touch / use / pain / die and the `source*` variants,
//!   composed through [`crate::mod_operation::ModOperation`] when a
//!   mod operation is active, tracking the current
//!   [`ActorInvocation`] parent chain.
//! - `body.ts` (`SharedBodyTable`): body bind/rebind/create/read/write
//!   with external [`BodyStateBinding`] storage, attachment cycle
//!   checks and `transportAttachments`, and link-state execution
//!   (`link` / `unlink` / `linkState` / `restoreLinkState`) over
//!   [`crate::body::BodyTable`] storage, calling the provider
//!   [`BodyLinkHooks`].
//!
//! TS throws become `Err(String)` with the TS message, matching the
//! `source_slots` port. The one exception is inside a
//! `ModOperation` canonical continuation, whose signature returns
//! only `bool`; a stale-authority failure there panics with the TS
//! message, the way the TS `assertOwned` throw would unwind.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::identity::{
    create_identity_owner, same_actor, ActorId, IdentityOwner, OwnedActor, ProviderId, SessionId,
};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::session::{ActorSlotCheckpoint, ActorSlotLifetime, SavedActorId};
use quake_contracts::time::FrameContext;
use quake_contracts::world::{
    ActorObservation, DeathReaction, PainReaction, TouchContact, TouchContactSourceTrace,
};
use quake_core::numeric::NumericOperations;

use crate::actor_callbacks::ActorCallbackKind;
use crate::body::{
    copy_body, copy_bounds, translated_body_bounds, BodyAttachment, BodyState, BodyStateBinding,
    BodyTable, FollowKind, LinkedBody,
};
use crate::mod_operation::ModOperation;
use crate::registry::SessionActorRegistry;
use crate::session_barrels::actors::{
    ActorInvocation, BodyLinkHooks, BodyLinkState, LinkedBodySnapshot, SourceActorCheckpoint,
};

// ---------------------------------------------------------------------------
// Actor registry execution (`src/world/actors/registry.ts`).
// ---------------------------------------------------------------------------

type ReleaseCallback = Box<dyn FnMut(&OwnedActor) -> Result<(), String>>;

struct LiveSlot {
    generation: u32,
    actor: Option<OwnedActor>,
    observation: Option<ActorObservation>,
    definition: String,
    source: Option<(ProviderId, u32)>,
}

struct RestoredActor {
    saved_generation: u32,
    actor: OwnedActor,
}

struct RestoredHistory {
    checkpoint: ActorSlotCheckpoint,
    generation_base: u32,
}

/// `referenceSaved` domain (`"checkpoint" | "current"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedReferenceDomain {
    Checkpoint,
    Current,
}

/// Host generations invalidate observations; a source slot deliberately
/// resolves its current occupant (`SessionActorRegistry` in
/// `registry.ts`, live execution).
pub struct LiveActorRegistry {
    pub session: SessionId,
    identities: IdentityOwner,
    slots: Vec<LiveSlot>,
    source_slots: HashMap<(ProviderId, u32), OwnedActor>,
    releases: Vec<(u64, ReleaseCallback)>,
    next_release_token: u64,
    generations: HashMap<u32, u32>,
    restored_actors: HashMap<u32, RestoredActor>,
    restored_actor_slots: HashMap<OwnedActor, u32>,
    restored_sources: HashMap<ProviderId, Vec<SourceActorCheckpoint>>,
    restored_history: Vec<RestoredHistory>,
    saved_references: HashMap<String, ActorId>,
    closed: bool,
    ordering_revision: u64,
    /// Every slot below this index is occupied, so allocation still
    /// takes the lowest free slot.
    lowest_free: usize,
    capacity: usize,
}

impl LiveActorRegistry {
    pub const DEFAULT_CAPACITY: usize = 65536;

    /// TS constructor: `new SessionActorRegistry(identities, capacity)`.
    pub fn new(identities: IdentityOwner, capacity: usize) -> Result<Self, String> {
        if capacity == 0 {
            return Err("Actor capacity must be a positive safe integer".to_string());
        }
        Ok(Self {
            session: identities.session().clone(),
            identities,
            slots: Vec::new(),
            source_slots: HashMap::new(),
            releases: Vec::new(),
            next_release_token: 0,
            generations: HashMap::new(),
            restored_actors: HashMap::new(),
            restored_actor_slots: HashMap::new(),
            restored_sources: HashMap::new(),
            restored_history: Vec::new(),
            saved_references: HashMap::new(),
            closed: false,
            ordering_revision: 0,
            lowest_free: 0,
            capacity,
        })
    }

    /// Fresh session identities, mirroring `crate::registry`'s `new`.
    pub fn fresh(capacity: usize) -> Result<Self, String> {
        Self::new(create_identity_owner("world"), capacity)
    }

    pub fn revision(&self) -> u64 {
        self.ordering_revision
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|s| s.actor.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `nextActorGeneration` over this session's generation map.
    fn reserve_generation(&mut self, slot: u32, minimum: u32) -> Result<u32, String> {
        let generation = std::cmp::max(minimum, self.generations.get(&slot).copied().unwrap_or(0));
        if generation >= u32::MAX {
            return Err("Actor generation is exhausted".to_string());
        }
        self.generations.insert(slot, generation + 1);
        Ok(generation)
    }

    fn require_slot(&self, actor: &OwnedActor) -> Result<usize, String> {
        let index = actor.id().slot() as usize;
        let slot = self.slots.get(index);
        if !self.is_live(actor.id())
            || slot.is_none()
            || slot.and_then(|s| s.actor.as_ref()) != Some(actor)
        {
            return Err("Stale or foreign actor authority".to_string());
        }
        Ok(index)
    }

    /// `allocate`.
    pub fn allocate(&mut self, owner: &str, definition: &str) -> Result<OwnedActor, String> {
        if self.closed {
            return Err("Actor registry is closed".to_string());
        }
        let mut index: Option<usize> = None;
        for candidate in self.lowest_free..self.slots.len() {
            if self.slots[candidate].actor.is_none() {
                index = Some(candidate);
                break;
            }
        }
        let index = match index {
            Some(found) => found,
            None => {
                let next = self.slots.len();
                if next >= self.capacity {
                    return Err("Actor registry is full".to_string());
                }
                self.slots.push(LiveSlot {
                    generation: 0,
                    actor: None,
                    observation: None,
                    definition: definition.to_string(),
                    source: None,
                });
                next
            }
        };
        let generation = self.reserve_generation(index as u32, self.slots[index].generation)?;
        let actor = self.identities.owned_actor(
            self.identities.actor(index as u32, generation),
            owner.to_string(),
        );
        let slot = &mut self.slots[index];
        slot.generation = generation;
        slot.actor = Some(actor.clone());
        slot.definition = definition.to_string();
        slot.observation = Some(ActorObservation {
            id: actor.id().clone(),
            owner: actor.owner().to_string(),
            definition: definition.to_string(),
        });
        self.lowest_free = index + 1;
        self.ordering_revision += 1;
        Ok(actor)
    }

    /// `allocateAtSource`.
    pub fn allocate_at_source(
        &mut self,
        owner: &str,
        source_slot: u32,
        definition: &str,
    ) -> Result<OwnedActor, String> {
        let actor = self.allocate(owner, definition)?;
        self.bind_source(&actor, owner, source_slot)?;
        Ok(actor)
    }

    /// Bind an existing actor to a source slot, e.g. when a restored
    /// actor is projected into a source address space that was rebuilt
    /// around it (`bindSource`).
    pub fn bind_source(
        &mut self,
        actor: &OwnedActor,
        provider: &str,
        source_slot: u32,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Actor registry is closed".to_string());
        }
        let index = self.require_slot(actor)?;
        if self.slots[index].source.is_some() {
            return Err("Actor already has a source binding".to_string());
        }
        if self
            .source_slots
            .contains_key(&(provider.to_string(), source_slot))
        {
            return Err(format!("Source slot {provider}/{source_slot} is occupied"));
        }
        self.slots[index].source = Some((provider.to_string(), source_slot));
        self.source_slots
            .insert((provider.to_string(), source_slot), actor.clone());
        self.ordering_revision += 1;
        Ok(())
    }

    /// `atSource`.
    pub fn at_source(&self, owner: &str, slot: u32) -> Option<OwnedActor> {
        self.source_slots.get(&(owner.to_string(), slot)).cloned()
    }

    /// `sourceOf`.
    pub fn source_of(&self, actor: &ActorId) -> Option<(ProviderId, u32)> {
        if !self.is_live(actor) {
            return None;
        }
        self.slots.get(actor.slot() as usize)?.source.clone()
    }

    /// `release`: invalidate the old generation before notifying
    /// tables (reentrant callbacks may allocate this slot in TS).
    pub fn release(&mut self, actor: &OwnedActor) -> Result<(), String> {
        let index = self.require_slot(actor)?;
        let source = self.slots[index].source.take();
        let slot = &mut self.slots[index];
        slot.actor = None;
        slot.observation = None;
        slot.generation += 1;
        self.lowest_free = std::cmp::min(self.lowest_free, index);
        self.ordering_revision += 1;
        if let Some(restored_slot) = self.restored_actor_slots.remove(actor) {
            self.restored_actors.remove(&restored_slot);
        }
        if let Some((provider, source_slot)) = source {
            self.source_slots.remove(&(provider, source_slot));
        }
        let mut releases = std::mem::take(&mut self.releases);
        let mut errors: Vec<String> = Vec::new();
        for (_, callback) in releases.iter_mut() {
            if let Err(error) = callback(actor) {
                errors.push(error);
            }
        }
        self.releases = releases;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Actor release callbacks failed: {}",
                errors.join("; ")
            ))
        }
    }

    /// `isLive`.
    pub fn is_live(&self, actor: &ActorId) -> bool {
        if !self.identities.owns_actor(actor) {
            return false;
        }
        match self
            .slots
            .get(actor.slot() as usize)
            .and_then(|s| s.actor.as_ref())
        {
            Some(current) => same_actor(current.id(), actor),
            None => false,
        }
    }

    /// `observe`.
    pub fn observe(&self, actor: &ActorId) -> Option<ActorObservation> {
        if !self.is_live(actor) {
            return None;
        }
        let slot = self.slots.get(actor.slot() as usize)?;
        if slot.actor.is_none() {
            return None;
        }
        slot.observation.clone()
    }

    /// `resolveOwned`.
    pub fn resolve_owned(&self, actor: &ActorId) -> Option<OwnedActor> {
        if !self.is_live(actor) {
            return None;
        }
        self.slots.get(actor.slot() as usize)?.actor.clone()
    }

    /// `ownedBy`.
    pub fn owned_by(&self, owner: &str) -> Vec<OwnedActor> {
        self.slots
            .iter()
            .filter_map(|slot| slot.actor.as_ref())
            .filter(|actor| actor.owner() == owner)
            .cloned()
            .collect()
    }

    /// `observations`.
    pub fn observations(&self) -> Vec<ActorObservation> {
        self.slots
            .iter()
            .filter_map(|slot| slot.observation.clone())
            .collect()
    }

    /// `checkpoint`.
    pub fn checkpoint(&self) -> Vec<ActorSlotCheckpoint> {
        let mut length = self.slots.len();
        for index in self.generations.keys() {
            length = std::cmp::max(length, *index as usize + 1);
        }
        (0..length)
            .map(|index| {
                let slot = self.slots.get(index);
                match slot.and_then(|s| s.actor.as_ref().map(|a| (s, a))) {
                    Some((slot, actor)) => ActorSlotCheckpoint {
                        slot: index as u32,
                        generation: slot.generation,
                        lifetime: ActorSlotLifetime::Active {
                            owner: actor.owner().to_string(),
                            definition: slot.definition.clone(),
                        },
                    },
                    None => ActorSlotCheckpoint {
                        slot: index as u32,
                        generation: std::cmp::max(
                            slot.map(|s| s.generation).unwrap_or(0),
                            self.generations.get(&(index as u32)).copied().unwrap_or(0),
                        ),
                        lifetime: ActorSlotLifetime::Free { freed_at: None },
                    },
                }
            })
            .collect()
    }

    /// `sourceCheckpoint`.
    pub fn source_checkpoint(&self) -> Vec<SourceActorCheckpoint> {
        self.slots
            .iter()
            .filter_map(|slot| {
                let actor = slot.actor.as_ref()?;
                let (provider, source_slot) = slot.source.as_ref()?;
                Some(SourceActorCheckpoint {
                    provider: provider.clone(),
                    source_slot: *source_slot,
                    actor: SavedActorId {
                        slot: actor.id().slot(),
                        generation: actor.id().generation(),
                    },
                })
            })
            .collect()
    }

    /// `resolveSaved`.
    pub fn resolve_saved(&self, saved: &SavedActorId) -> Option<OwnedActor> {
        if let Some(restored) = self.restored_actors.get(&saved.slot) {
            return if restored.saved_generation == saved.generation
                && self.is_live(restored.actor.id())
            {
                Some(restored.actor.clone())
            } else {
                None
            };
        }
        let actor = self.slots.get(saved.slot as usize)?.actor.as_ref()?;
        if actor.id().generation() == saved.generation {
            Some(actor.clone())
        } else {
            None
        }
    }

    /// Original game save callbacks can reconstruct source slots in a
    /// different host allocation order (`rebindRestoredSource`).
    pub fn rebind_restored_source(&mut self, provider: &str) -> Result<(), String> {
        if self.closed {
            return Err("Actor registry is closed".to_string());
        }
        let sources = self
            .restored_sources
            .get(provider)
            .cloned()
            .ok_or_else(|| "Source has no pending checkpoint reconstruction".to_string())?;
        let mut replacements: Vec<(SourceActorCheckpoint, OwnedActor)> = Vec::new();
        for source in &sources {
            if self.restored_actors.contains_key(&source.actor.slot) {
                return Err(
                    "Saved source actor has not been retired before reconstruction".to_string(),
                );
            }
            let actor = self
                .at_source(provider, source.source_slot)
                .ok_or_else(|| {
                    format!(
                        "Reconstructed source is missing saved slot {provider}/{}",
                        source.source_slot
                    )
                })?;
            if self.restored_actor_slots.contains_key(&actor) {
                return Err("Reconstructed actor already has a saved identity".to_string());
            }
            replacements.push((source.clone(), actor));
        }
        for (source, actor) in replacements {
            self.saved_references.insert(
                format!("{}/{}", source.actor.slot, source.actor.generation),
                actor.id().clone(),
            );
            self.restored_actor_slots
                .insert(actor.clone(), source.actor.slot);
            self.restored_actors.insert(
                source.actor.slot,
                RestoredActor {
                    saved_generation: source.actor.generation,
                    actor,
                },
            );
        }
        self.restored_sources.remove(provider);
        Ok(())
    }

    /// Resolves provenance in checkpoint or current-registry
    /// generations without granting actor authority (`referenceSaved`).
    pub fn reference_saved(
        &mut self,
        saved: &SavedActorId,
        domain: SavedReferenceDomain,
    ) -> Result<ActorId, String> {
        if domain == SavedReferenceDomain::Current {
            let slot = self.slots.get(saved.slot as usize);
            let invalid = match slot {
                None => true,
                Some(slot) => {
                    saved.generation > slot.generation
                        || (slot.actor.is_none() && saved.generation == slot.generation)
                }
            };
            if invalid {
                return Err("Invalid current actor history reference".to_string());
            }
            let slot = slot.expect("validated slot");
            if let Some(actor) = &slot.actor {
                if actor.id().generation() == saved.generation {
                    return Ok(actor.id().clone());
                }
            }
            let key = format!("current:{}/{}", saved.slot, saved.generation);
            if let Some(existing) = self.saved_references.get(&key) {
                return Ok(existing.clone());
            }
            let reference = self.identities.actor(saved.slot, saved.generation);
            self.saved_references.insert(key, reference.clone());
            return Ok(reference);
        }
        let key = format!("{}/{}", saved.slot, saved.generation);
        if let Some(existing) = self.saved_references.get(&key) {
            return Ok(existing.clone());
        }
        let history = self.restored_history.get(saved.slot as usize);
        let invalid = match history {
            None => true,
            Some(history) => {
                saved.generation > history.checkpoint.generation
                    || (matches!(history.checkpoint.lifetime, ActorSlotLifetime::Free { .. })
                        && saved.generation == history.checkpoint.generation)
            }
        };
        if invalid {
            return Err("Invalid historical actor checkpoint reference".to_string());
        }
        let history = history.expect("validated history");
        let generation = history
            .generation_base
            .checked_add(saved.generation)
            .ok_or_else(|| "Invalid historical actor checkpoint reference".to_string())?;
        let reference = self.identities.actor(saved.slot, generation);
        self.saved_references.insert(key, reference.clone());
        Ok(reference)
    }

    /// `static restore`.
    pub fn restore(
        identities: IdentityOwner,
        checkpoints: &[ActorSlotCheckpoint],
        sources: &[SourceActorCheckpoint],
        capacity: usize,
    ) -> Result<Self, String> {
        let mut registry = Self::new(identities, capacity)?;
        if checkpoints.len() > capacity {
            return Err("Actor checkpoint exceeds capacity".to_string());
        }
        for (index, checkpoint) in checkpoints.iter().enumerate() {
            if checkpoint.slot != index as u32 {
                return Err("Invalid actor slot checkpoint".to_string());
            }
            let generation_base = registry
                .generations
                .get(&(index as u32))
                .copied()
                .unwrap_or(0);
            let restored_generation = generation_base
                .checked_add(checkpoint.generation)
                .filter(|generation| *generation < u32::MAX)
                .ok_or_else(|| "Restored actor generation is exhausted".to_string())?;
            registry.restored_history.push(RestoredHistory {
                checkpoint: checkpoint.clone(),
                generation_base,
            });
            // Reserve the complete saved lifetime interval, including
            // references to freed actors.
            let (generation, actor, definition) = match &checkpoint.lifetime {
                ActorSlotLifetime::Free { .. } => {
                    (restored_generation, None, "world:free".to_string())
                }
                ActorSlotLifetime::Active { owner, definition } => {
                    let generation =
                        registry.reserve_generation(index as u32, restored_generation)?;
                    let actor = registry.identities.owned_actor(
                        registry.identities.actor(index as u32, generation),
                        owner.clone(),
                    );
                    (generation, Some(actor), definition.clone())
                }
            };
            let observation = actor.as_ref().map(|actor| ActorObservation {
                id: actor.id().clone(),
                owner: actor.owner().to_string(),
                definition: definition.clone(),
            });
            registry.slots.push(LiveSlot {
                generation,
                actor: actor.clone(),
                observation,
                definition,
                source: None,
            });
            if let Some(actor) = actor {
                registry.ordering_revision += 1;
                registry.saved_references.insert(
                    format!("{index}/{}", checkpoint.generation),
                    actor.id().clone(),
                );
                registry
                    .restored_actor_slots
                    .insert(actor.clone(), index as u32);
                registry.restored_actors.insert(
                    index as u32,
                    RestoredActor {
                        saved_generation: checkpoint.generation,
                        actor,
                    },
                );
            } else {
                registry.generations.insert(index as u32, generation);
            }
        }
        for source in sources {
            let actor = registry
                .restored_actors
                .get(&source.actor.slot)
                .filter(|restored| restored.saved_generation == source.actor.generation)
                .map(|restored| restored.actor.clone());
            let actor = match actor {
                Some(actor) if actor.owner() == source.provider => actor,
                _ => return Err("Invalid source actor checkpoint".to_string()),
            };
            let index = registry.require_slot(&actor)?;
            if registry
                .source_slots
                .contains_key(&(source.provider.clone(), source.source_slot))
                || registry.slots[index].source.is_some()
            {
                return Err("Duplicate source actor binding".to_string());
            }
            registry.slots[index].source = Some((source.provider.clone(), source.source_slot));
            registry
                .source_slots
                .insert((source.provider.clone(), source.source_slot), actor);
            registry
                .restored_sources
                .entry(source.provider.clone())
                .or_default()
                .push(source.clone());
            registry.ordering_revision += 1;
        }
        Ok(registry)
    }

    /// `onRelease`: register a release callback; the returned token
    /// unregisters it via [`Self::remove_release`].
    pub fn on_release(&mut self, callback: ReleaseCallback) -> u64 {
        let token = self.next_release_token;
        self.next_release_token += 1;
        self.releases.push((token, callback));
        token
    }

    pub fn remove_release(&mut self, token: u64) -> bool {
        let before = self.releases.len();
        self.releases.retain(|(held, _)| *held != token);
        self.releases.len() != before
    }

    /// `assertOwned`.
    pub fn assert_owned(&self, actor: &OwnedActor) -> Result<(), String> {
        self.require_slot(actor)?;
        Ok(())
    }

    /// `close`.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let actors: Vec<OwnedActor> = self
            .slots
            .iter()
            .filter_map(|slot| slot.actor.clone())
            .collect();
        let mut errors: Vec<String> = Vec::new();
        for actor in &actors {
            if let Err(error) = self.release(actor) {
                errors.push(error);
            }
        }
        self.releases.clear();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Actor registry shutdown failed: {}",
                errors.join("; ")
            ))
        }
    }
}

// ---------------------------------------------------------------------------
// Invocation dispatch (`src/world/actors/callbacks.ts`).
// ---------------------------------------------------------------------------

/// The registry surface dispatch needs: `isLive` and `assertOwned`.
pub trait ActorAuthority {
    fn is_live(&self, actor: &ActorId) -> bool;
    fn assert_owned(&self, actor: &OwnedActor) -> Result<(), String>;
}

impl ActorAuthority for LiveActorRegistry {
    fn is_live(&self, actor: &ActorId) -> bool {
        LiveActorRegistry::is_live(self, actor)
    }

    fn assert_owned(&self, actor: &OwnedActor) -> Result<(), String> {
        LiveActorRegistry::assert_owned(self, actor)
    }
}

impl ActorAuthority for SessionActorRegistry {
    fn is_live(&self, actor: &ActorId) -> bool {
        SessionActorRegistry::is_live(self, actor)
    }

    fn assert_owned(&self, actor: &OwnedActor) -> Result<(), String> {
        SessionActorRegistry::assert_owned(self, actor)
    }
}

/// `Parameters<ActorCallbacks["think"]>`: `(self, frame)`.
pub type ThinkRequest = (OwnedActor, FrameContext);

/// `Parameters<ActorCallbacks["use"]>`: `(self, other, activator)`.
pub type UseRequest = (OwnedActor, Option<ActorId>, Option<ActorId>);

/// A touch contact plus its optional `sourceTrace` envelope (the Rust
/// contracts keep the trace beside [`TouchContact`]).
#[derive(Clone, Debug, PartialEq)]
pub struct TouchRequest {
    pub contact: TouchContact,
    pub source_trace: Option<TouchContactSourceTrace>,
}

impl TouchRequest {
    pub fn new(contact: TouchContact) -> Self {
        Self {
            contact,
            source_trace: None,
        }
    }

    fn inverted(&self) -> bool {
        self.source_trace
            .as_ref()
            .is_some_and(|trace| trace.inverted)
    }
}

pub type ThinkCallback = Rc<RefCell<dyn FnMut(&OwnedActor, &FrameContext)>>;
pub type TouchCallback = Rc<RefCell<dyn FnMut(&TouchRequest)>>;
pub type UseCallback = Rc<RefCell<dyn FnMut(&OwnedActor, Option<&ActorId>, Option<&ActorId>)>>;
pub type PainCallback = Rc<RefCell<dyn FnMut(&PainReaction)>>;
pub type DieCallback = Rc<RefCell<dyn FnMut(&DeathReaction)>>;

/// Per-actor callback registrations (`ActorCallbacks`): every kind is
/// optional, as in TS; a missing kind makes dispatch return `false`.
#[derive(Clone, Default)]
pub struct ActorCallbackSet {
    pub think: Option<ThinkCallback>,
    pub touch: Option<TouchCallback>,
    pub use_: Option<UseCallback>,
    pub pain: Option<PainCallback>,
    pub die: Option<DieCallback>,
}

impl ActorCallbackSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_think(
        mut self,
        callback: impl FnMut(&OwnedActor, &FrameContext) + 'static,
    ) -> Self {
        self.think = Some(Rc::new(RefCell::new(callback)));
        self
    }

    pub fn with_touch(mut self, callback: impl FnMut(&TouchRequest) + 'static) -> Self {
        self.touch = Some(Rc::new(RefCell::new(callback)));
        self
    }

    pub fn with_use(
        mut self,
        callback: impl FnMut(&OwnedActor, Option<&ActorId>, Option<&ActorId>) + 'static,
    ) -> Self {
        self.use_ = Some(Rc::new(RefCell::new(callback)));
        self
    }

    pub fn with_pain(mut self, callback: impl FnMut(&PainReaction) + 'static) -> Self {
        self.pain = Some(Rc::new(RefCell::new(callback)));
        self
    }

    pub fn with_die(mut self, callback: impl FnMut(&DeathReaction) + 'static) -> Self {
        self.die = Some(Rc::new(RefCell::new(callback)));
        self
    }
}

/// The five mod-composed operations (`ActorCallbackTable.operations`).
pub struct ActorOperations {
    pub think: ModOperation<ThinkRequest, bool>,
    pub touch: ModOperation<TouchRequest, bool>,
    pub use_: ModOperation<UseRequest, bool>,
    pub pain: ModOperation<PainReaction, bool>,
    pub die: ModOperation<DeathReaction, bool>,
}

impl ActorOperations {
    fn new() -> Self {
        Self {
            think: ModOperation::new(ActorCallbackKind::Think.name()),
            touch: ModOperation::new(ActorCallbackKind::Touch.name()),
            use_: ModOperation::new(ActorCallbackKind::Use.name()),
            pain: ModOperation::new(ActorCallbackKind::Pain.name()),
            die: ModOperation::new(ActorCallbackKind::Die.name()),
        }
    }
}

/// Live `ActorCallbackTable`: bindings plus the current invocation.
/// The TS constructor subscribes to registry release; call
/// [`Self::on_release`] for that leg (or use [`LiveActorWorld`]).
pub struct ActorDispatchTable {
    pub operations: ActorOperations,
    bindings: RefCell<HashMap<OwnedActor, ActorCallbackSet>>,
    invocation: RefCell<Option<ActorInvocation>>,
}

impl Default for ActorDispatchTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ActorDispatchTable {
    pub fn new() -> Self {
        Self {
            operations: ActorOperations::new(),
            bindings: RefCell::new(HashMap::new()),
            invocation: RefCell::new(None),
        }
    }

    /// `get current`.
    pub fn current(&self) -> Option<ActorInvocation> {
        self.invocation.borrow().clone()
    }

    /// `bind`.
    pub fn bind<A: ActorAuthority>(
        &self,
        actors: &A,
        actor: &OwnedActor,
        callbacks: ActorCallbackSet,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        self.bindings.borrow_mut().insert(actor.clone(), callbacks);
        Ok(())
    }

    /// Constructor `onRelease` subscription leg: drop the binding.
    pub fn on_release(&self, actor: &OwnedActor) {
        self.bindings.borrow_mut().remove(actor);
    }

    pub fn is_bound(&self, actor: &OwnedActor) -> bool {
        self.bindings.borrow().contains_key(actor)
    }

    /// Liveness + authority gate shared by `invoke` / `invokeSource` /
    /// `compose`: `Ok(false)` means skip and report `false`.
    fn prepare<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
    ) -> Result<bool, String> {
        if !actors.is_live(self_actor.id()) {
            return Ok(false);
        }
        actors.assert_owned(self_actor)?;
        Ok(true)
    }

    /// Push the invocation frame, run `call`, restore the parent frame.
    fn with_invocation(
        &self,
        self_actor: &OwnedActor,
        kind: ActorCallbackKind,
        call: impl FnOnce(),
    ) {
        {
            let mut invocation = self.invocation.borrow_mut();
            let parent = invocation.take();
            *invocation = Some(ActorInvocation {
                actor: self_actor.clone(),
                kind,
                parent: parent.map(Box::new),
            });
        }
        call();
        let mut invocation = self.invocation.borrow_mut();
        let finished = invocation.take();
        *invocation = finished.and_then(|frame| frame.parent.map(|parent| *parent));
    }

    /// `compose`: route through a mod operation when active.
    fn compose<A: ActorAuthority, Request: Clone>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        operation: &ModOperation<Request, bool>,
        request: Request,
        canonical: &dyn Fn(Request) -> bool,
    ) -> Result<bool, String> {
        if !actors.is_live(self_actor.id()) {
            return Ok(false);
        }
        actors.assert_owned(self_actor)?;
        Ok(operation.dispatch(request, canonical, None))
    }

    fn binding(&self, actor: &OwnedActor) -> Option<ActorCallbackSet> {
        self.bindings.borrow().get(actor).cloned()
    }

    /// Canonical continuation used inside `ModOperation::dispatch`,
    /// whose result channel is only `bool`.
    fn canonical_bool(result: Result<bool, String>) -> bool {
        result.unwrap_or_else(|error| panic!("{error}"))
    }

    fn think_canonical<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        frame: &FrameContext,
    ) -> Result<bool, String> {
        if !self.prepare(actors, self_actor)? {
            return Ok(false);
        }
        let Some(callback) = self.binding(self_actor).and_then(|set| set.think) else {
            return Ok(false);
        };
        self.with_invocation(self_actor, ActorCallbackKind::Think, || {
            callback.borrow_mut()(self_actor, frame);
        });
        Ok(true)
    }

    fn touch_canonical<A: ActorAuthority>(
        &self,
        actors: &A,
        request: &TouchRequest,
    ) -> Result<bool, String> {
        if !actors.is_live(&request.contact.other) && !request.inverted() {
            return Ok(false);
        }
        let self_actor = &request.contact.self_actor;
        if !self.prepare(actors, self_actor)? {
            return Ok(false);
        }
        let Some(callback) = self.binding(self_actor).and_then(|set| set.touch) else {
            return Ok(false);
        };
        self.with_invocation(self_actor, ActorCallbackKind::Touch, || {
            callback.borrow_mut()(request);
        });
        Ok(true)
    }

    fn use_canonical<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
    ) -> Result<bool, String> {
        if !self.prepare(actors, self_actor)? {
            return Ok(false);
        }
        let Some(callback) = self.binding(self_actor).and_then(|set| set.use_) else {
            return Ok(false);
        };
        self.with_invocation(self_actor, ActorCallbackKind::Use, || {
            callback.borrow_mut()(self_actor, other, activator);
        });
        Ok(true)
    }

    fn pain_canonical<A: ActorAuthority>(
        &self,
        actors: &A,
        reaction: &PainReaction,
    ) -> Result<bool, String> {
        let self_actor = &reaction.self_actor;
        if !self.prepare(actors, self_actor)? {
            return Ok(false);
        }
        let Some(callback) = self.binding(self_actor).and_then(|set| set.pain) else {
            return Ok(false);
        };
        self.with_invocation(self_actor, ActorCallbackKind::Pain, || {
            callback.borrow_mut()(reaction);
        });
        Ok(true)
    }

    fn die_canonical<A: ActorAuthority>(
        &self,
        actors: &A,
        reaction: &DeathReaction,
    ) -> Result<bool, String> {
        let self_actor = &reaction.self_actor;
        if !self.prepare(actors, self_actor)? {
            return Ok(false);
        }
        let Some(callback) = self.binding(self_actor).and_then(|set| set.die) else {
            return Ok(false);
        };
        self.with_invocation(self_actor, ActorCallbackKind::Die, || {
            callback.borrow_mut()(reaction);
        });
        Ok(true)
    }

    fn invoke_source<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        kind: ActorCallbackKind,
        execute: &mut dyn FnMut(),
    ) -> Result<bool, String> {
        if !self.prepare(actors, self_actor)? {
            return Ok(false);
        }
        self.with_invocation(self_actor, kind, execute);
        Ok(true)
    }

    /// `think`.
    pub fn think<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        frame: &FrameContext,
    ) -> Result<bool, String> {
        if self.operations.think.is_active() {
            self.compose(
                actors,
                self_actor,
                &self.operations.think,
                (self_actor.clone(), frame.clone()),
                &|args: ThinkRequest| {
                    Self::canonical_bool(self.think_canonical(actors, &args.0, &args.1))
                },
            )
        } else {
            self.think_canonical(actors, self_actor, frame)
        }
    }

    /// `touch`.
    pub fn touch<A: ActorAuthority>(
        &self,
        actors: &A,
        request: &TouchRequest,
    ) -> Result<bool, String> {
        if self.operations.touch.is_active() {
            self.compose(
                actors,
                &request.contact.self_actor,
                &self.operations.touch,
                request.clone(),
                &|args: TouchRequest| Self::canonical_bool(self.touch_canonical(actors, &args)),
            )
        } else {
            self.touch_canonical(actors, request)
        }
    }

    /// `use`.
    pub fn use_actor<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
    ) -> Result<bool, String> {
        if self.operations.use_.is_active() {
            self.compose(
                actors,
                self_actor,
                &self.operations.use_,
                (self_actor.clone(), other.cloned(), activator.cloned()),
                &|args: UseRequest| {
                    Self::canonical_bool(self.use_canonical(
                        actors,
                        &args.0,
                        args.1.as_ref(),
                        args.2.as_ref(),
                    ))
                },
            )
        } else {
            self.use_canonical(actors, self_actor, other, activator)
        }
    }

    /// `pain`.
    pub fn pain<A: ActorAuthority>(
        &self,
        actors: &A,
        reaction: &PainReaction,
    ) -> Result<bool, String> {
        if self.operations.pain.is_active() {
            self.compose(
                actors,
                &reaction.self_actor,
                &self.operations.pain,
                reaction.clone(),
                &|args: PainReaction| Self::canonical_bool(self.pain_canonical(actors, &args)),
            )
        } else {
            self.pain_canonical(actors, reaction)
        }
    }

    /// `die`.
    pub fn die<A: ActorAuthority>(
        &self,
        actors: &A,
        reaction: &DeathReaction,
    ) -> Result<bool, String> {
        if self.operations.die.is_active() {
            self.compose(
                actors,
                &reaction.self_actor,
                &self.operations.die,
                reaction.clone(),
                &|args: DeathReaction| Self::canonical_bool(self.die_canonical(actors, &args)),
            )
        } else {
            self.die_canonical(actors, reaction)
        }
    }

    /// `sourcePain`.
    pub fn source_pain<A: ActorAuthority>(
        &self,
        actors: &A,
        reaction: &PainReaction,
        execute: &mut dyn FnMut(&PainReaction),
    ) -> Result<bool, String> {
        if self.operations.pain.is_active() {
            let execute = RefCell::new(execute);
            self.compose(
                actors,
                &reaction.self_actor,
                &self.operations.pain,
                reaction.clone(),
                &|args: PainReaction| {
                    Self::canonical_bool(self.invoke_source(
                        actors,
                        &args.self_actor,
                        ActorCallbackKind::Pain,
                        &mut || {
                            let mut guard = execute.borrow_mut();
                            let callback: &mut dyn FnMut(&PainReaction) = &mut **guard;
                            callback(&args);
                        },
                    ))
                },
            )
        } else {
            self.invoke_source(
                actors,
                &reaction.self_actor,
                ActorCallbackKind::Pain,
                &mut || execute(reaction),
            )
        }
    }

    /// `sourceDie`.
    pub fn source_die<A: ActorAuthority>(
        &self,
        actors: &A,
        reaction: &DeathReaction,
        execute: &mut dyn FnMut(&DeathReaction),
    ) -> Result<bool, String> {
        if self.operations.die.is_active() {
            let execute = RefCell::new(execute);
            self.compose(
                actors,
                &reaction.self_actor,
                &self.operations.die,
                reaction.clone(),
                &|args: DeathReaction| {
                    Self::canonical_bool(self.invoke_source(
                        actors,
                        &args.self_actor,
                        ActorCallbackKind::Die,
                        &mut || {
                            let mut guard = execute.borrow_mut();
                            let callback: &mut dyn FnMut(&DeathReaction) = &mut **guard;
                            callback(&args);
                        },
                    ))
                },
            )
        } else {
            self.invoke_source(
                actors,
                &reaction.self_actor,
                ActorCallbackKind::Die,
                &mut || execute(reaction),
            )
        }
    }

    /// `sourceUse`.
    pub fn source_use<A: ActorAuthority>(
        &self,
        actors: &A,
        self_actor: &OwnedActor,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
        execute: &mut dyn FnMut(&OwnedActor, Option<&ActorId>, Option<&ActorId>),
    ) -> Result<bool, String> {
        if self.operations.use_.is_active() {
            let execute = RefCell::new(execute);
            self.compose(
                actors,
                self_actor,
                &self.operations.use_,
                (self_actor.clone(), other.cloned(), activator.cloned()),
                &|args: UseRequest| {
                    Self::canonical_bool(self.invoke_source(
                        actors,
                        &args.0,
                        ActorCallbackKind::Use,
                        &mut || {
                            let mut guard = execute.borrow_mut();
                            let callback: &mut dyn FnMut(
                                &OwnedActor,
                                Option<&ActorId>,
                                Option<&ActorId>,
                            ) = &mut **guard;
                            callback(&args.0, args.1.as_ref(), args.2.as_ref());
                        },
                    ))
                },
            )
        } else {
            self.invoke_source(actors, self_actor, ActorCallbackKind::Use, &mut || {
                execute(self_actor, other, activator)
            })
        }
    }

    /// `sourceTouch`.
    pub fn source_touch<A: ActorAuthority>(
        &self,
        actors: &A,
        request: &TouchRequest,
        execute: &mut dyn FnMut(&TouchRequest),
    ) -> Result<bool, String> {
        if self.operations.touch.is_active() {
            let execute = RefCell::new(execute);
            self.compose(
                actors,
                &request.contact.self_actor,
                &self.operations.touch,
                request.clone(),
                &|args: TouchRequest| {
                    if !actors.is_live(&args.contact.other) && !args.inverted() {
                        return false;
                    }
                    Self::canonical_bool(self.invoke_source(
                        actors,
                        &args.contact.self_actor,
                        ActorCallbackKind::Touch,
                        &mut || {
                            let mut guard = execute.borrow_mut();
                            let callback: &mut dyn FnMut(&TouchRequest) = &mut **guard;
                            callback(&args);
                        },
                    ))
                },
            )
        } else {
            if !actors.is_live(&request.contact.other) && !request.inverted() {
                return Ok(false);
            }
            self.invoke_source(
                actors,
                &request.contact.self_actor,
                ActorCallbackKind::Touch,
                &mut || execute(request),
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Link-state execution (`src/world/actors/body.ts`, `SharedBodyTable`)
// over [`BodyTable`] body/attachment storage.
// ---------------------------------------------------------------------------

/// `sameVector` (`Object.is` per component).
fn same_vector(left: &Vec3, right: &Vec3) -> bool {
    left.x.to_bits() == right.x.to_bits()
        && left.y.to_bits() == right.y.to_bits()
        && left.z.to_bits() == right.z.to_bits()
}

/// `updateBodySnapshot`: TS reuses unchanged vector/bounds objects;
/// that sharing is unobservable through the Rust clone-out read API,
/// so this keeps the value semantics (previous wins when bit-equal).
fn update_body_snapshot(previous: Option<&BodyState>, current: &BodyState) -> BodyState {
    let Some(previous) = previous else {
        return copy_body(current);
    };
    if same_vector(&previous.origin, &current.origin)
        && same_vector(&previous.angles, &current.angles)
        && same_vector(&previous.velocity, &current.velocity)
        && same_vector(&previous.bounds.min, &current.bounds.min)
        && same_vector(&previous.bounds.max, &current.bounds.max)
        && previous.ground == current.ground
    {
        return previous.clone();
    }
    copy_body(current)
}

fn axis(vector: &Vec3, index: usize) -> f32 {
    match index {
        0 => vector.x,
        1 => vector.y,
        _ => vector.z,
    }
}

/// `BodyStorage`: local state lives in the inner [`BodyTable`];
/// external state reads/writes through its binding.
enum BodyStorageLive {
    Local,
    External {
        binding: Box<dyn BodyStateBinding>,
        snapshot: Option<BodyState>,
    },
}

struct BodyRecordLive {
    actor: OwnedActor,
    storage: BodyStorageLive,
    linked: Option<LinkedBody>,
    link_count: u32,
}

/// Live `SharedBodyTable`: record/link state here, body and
/// attachment rows in [`BodyTable`].
pub struct LiveBodyTable {
    table: BodyTable,
    records: HashMap<ActorId, BodyRecordLive>,
    /// Attached actors in attachment insertion order (`attachments`
    /// map key order in TS).
    attached_order: Vec<OwnedActor>,
}

impl Default for LiveBodyTable {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveBodyTable {
    pub fn new() -> Self {
        Self {
            table: BodyTable::new(),
            records: HashMap::new(),
            attached_order: Vec::new(),
        }
    }

    pub fn table(&self) -> &BodyTable {
        &self.table
    }

    pub fn table_mut(&mut self) -> &mut BodyTable {
        &mut self.table
    }

    /// `private record(actor)`: live actors only.
    fn has_record<A: ActorAuthority>(&self, actors: &A, actor: &ActorId) -> bool {
        actors.is_live(actor) && self.records.contains_key(actor)
    }

    /// `bind`.
    pub fn bind<A: ActorAuthority>(
        &mut self,
        actors: &A,
        actor: &OwnedActor,
        binding: Box<dyn BodyStateBinding>,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        if self.records.contains_key(actor.id()) {
            return Err("Actor already has a body binding".to_string());
        }
        self.records.insert(
            actor.id().clone(),
            BodyRecordLive {
                actor: actor.clone(),
                storage: BodyStorageLive::External {
                    binding,
                    snapshot: None,
                },
                linked: None,
                link_count: 0,
            },
        );
        Ok(())
    }

    /// `rebind`.
    pub fn rebind<A: ActorAuthority>(
        &mut self,
        actors: &A,
        actor: &OwnedActor,
        binding: Box<dyn BodyStateBinding>,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        if !self.has_record(actors, actor.id()) {
            return self.bind(actors, actor, binding);
        }
        if let Some(record) = self.records.get_mut(actor.id()) {
            record.storage = BodyStorageLive::External {
                binding,
                snapshot: None,
            };
        }
        Ok(())
    }

    /// `create`.
    pub fn create<A: ActorAuthority>(
        &mut self,
        actors: &A,
        actor: &OwnedActor,
        initial: &BodyState,
    ) -> Result<(), String> {
        let state = copy_body(initial);
        actors.assert_owned(actor)?;
        if self.records.contains_key(actor.id()) {
            return Err("Actor already has a body binding".to_string());
        }
        self.table.write(actor, state);
        self.records.insert(
            actor.id().clone(),
            BodyRecordLive {
                actor: actor.clone(),
                storage: BodyStorageLive::Local,
                linked: None,
                link_count: 0,
            },
        );
        Ok(())
    }

    /// `read`.
    pub fn read<A: ActorAuthority>(&mut self, actors: &A, actor: &ActorId) -> Option<BodyState> {
        if !self.has_record(actors, actor) {
            return None;
        }
        let record = self.records.get_mut(actor)?;
        match &mut record.storage {
            BodyStorageLive::Local => self.table.read(actor),
            BodyStorageLive::External { binding, snapshot } => {
                let current = binding.read();
                *snapshot = Some(update_body_snapshot(snapshot.as_ref(), &current));
                snapshot.clone()
            }
        }
    }

    /// `write`.
    pub fn write<A: ActorAuthority>(
        &mut self,
        actors: &A,
        actor: &OwnedActor,
        state: &BodyState,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        if !self.has_record(actors, actor.id()) {
            return self.create(actors, actor, state);
        }
        let copied = copy_body(state);
        let record = self
            .records
            .get_mut(actor.id())
            .expect("record validated by has_record");
        match &mut record.storage {
            BodyStorageLive::External { binding, .. } => binding.write(copied),
            BodyStorageLive::Local => {
                let updated = update_body_snapshot(self.table.read(actor.id()).as_ref(), &copied);
                self.table.write(actor, updated);
                Ok(())
            }
        }
    }

    /// `attach`, with the anchor-chain cycle check.
    pub fn attach<A: ActorAuthority>(
        &mut self,
        actors: &A,
        actor: &OwnedActor,
        attachment: BodyAttachment,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        if !self.has_record(actors, actor.id()) {
            return Err("Cannot attach an actor without a body".to_string());
        }
        if !self.has_record(actors, &attachment.anchor) {
            return Err("Cannot attach to a missing anchor body".to_string());
        }
        let mut ancestor = self
            .records
            .get(&attachment.anchor)
            .map(|record| record.actor.clone());
        while let Some(current) = ancestor {
            if current == *actor {
                return Err("Body attachment cycle".to_string());
            }
            ancestor = self.table.attachment(current.id()).and_then(|parent| {
                if self.has_record(actors, &parent.anchor) {
                    self.records.get(&parent.anchor).map(|r| r.actor.clone())
                } else {
                    None
                }
            });
        }
        if !self.attached_order.iter().any(|held| held == actor) {
            self.attached_order.push(actor.clone());
        }
        self.table.attach(actor, attachment);
        Ok(())
    }

    /// `detach`.
    pub fn detach<A: ActorAuthority>(
        &mut self,
        actors: &A,
        actor: &OwnedActor,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        self.attached_order.retain(|held| held != actor);
        self.table.detach(actor);
        Ok(())
    }

    /// `attachment`.
    pub fn attachment<A: ActorAuthority>(
        &self,
        actors: &A,
        actor: &ActorId,
    ) -> Option<BodyAttachment> {
        if !self.has_record(actors, actor) {
            return None;
        }
        self.table.attachment(actor)
    }

    /// Run at a committed execution boundary; spatial publication
    /// never invokes source touches (`transportAttachments`).
    pub fn transport_attachments<A: ActorAuthority>(
        &mut self,
        actors: &A,
        hooks: &mut dyn BodyLinkHooks,
        numeric: &NumericOperations,
    ) -> Result<(), String> {
        let mut transported: HashSet<OwnedActor> = HashSet::new();
        for actor in self.attached_order.clone() {
            self.transport_one(actors, hooks, numeric, &actor, &mut transported)?;
        }
        Ok(())
    }

    fn transport_one<A: ActorAuthority>(
        &mut self,
        actors: &A,
        hooks: &mut dyn BodyLinkHooks,
        numeric: &NumericOperations,
        actor: &OwnedActor,
        transported: &mut HashSet<OwnedActor>,
    ) -> Result<(), String> {
        if !transported.insert(actor.clone()) {
            return Ok(());
        }
        let Some(attachment) = self.table.attachment(actor.id()) else {
            return Ok(());
        };
        if !self.has_record(actors, &attachment.anchor) {
            return Ok(());
        }
        let Some(anchor_actor) = self
            .records
            .get(&attachment.anchor)
            .map(|record| record.actor.clone())
        else {
            return Ok(());
        };
        self.transport_one(actors, hooks, numeric, &anchor_actor, transported)?;
        let (Some(anchor), Some(body)) = (
            self.read(actors, &attachment.anchor),
            self.read(actors, actor.id()),
        ) else {
            return Ok(());
        };
        let component = |index: usize| -> f32 {
            let offset = match &attachment.follow {
                FollowKind::Center => numeric.multiply(
                    numeric.add(
                        axis(&anchor.bounds.min, index),
                        axis(&anchor.bounds.max, index),
                    ),
                    0.5,
                ),
                FollowKind::BoundsMin { offset } => {
                    numeric.add(axis(&anchor.bounds.min, index), axis(offset, index))
                }
                FollowKind::Translation { offset } => axis(offset, index),
            };
            numeric.store(numeric.add(axis(&anchor.origin, index), offset) as f64)
        };
        let origin = Vec3 {
            x: component(0),
            y: component(1),
            z: component(2),
        };
        if origin.x.to_bits() == body.origin.x.to_bits()
            && origin.y.to_bits() == body.origin.y.to_bits()
            && origin.z.to_bits() == body.origin.z.to_bits()
        {
            return Ok(());
        }
        self.write(
            actors,
            actor,
            &BodyState {
                origin,
                ..body.clone()
            },
        )?;
        self.link(actors, hooks, actor, None)?;
        Ok(())
    }

    /// `linked`.
    pub fn linked<A: ActorAuthority>(&self, actors: &A, actor: &ActorId) -> Option<LinkedBody> {
        if !self.has_record(actors, actor) {
            return None;
        }
        self.records.get(actor)?.linked.clone()
    }

    /// `linkState`.
    pub fn link_state<A: ActorAuthority>(
        &self,
        actors: &A,
        actor: &ActorId,
    ) -> Option<BodyLinkState> {
        if !self.has_record(actors, actor) {
            return None;
        }
        let record = self.records.get(actor)?;
        Some(BodyLinkState {
            link_count: record.link_count,
            linked: record.linked.as_ref().map(|linked| LinkedBodySnapshot {
                state: linked.state.clone(),
                absolute_bounds: linked.absolute_bounds.clone(),
            }),
        })
    }

    /// Current body for linking: local table state or a fresh
    /// external binding read (TS reads the binding directly in `link`).
    fn current_for_link(&self, actor: &OwnedActor) -> Option<BodyState> {
        let record = self.records.get(actor.id())?;
        match &record.storage {
            BodyStorageLive::Local => self.table.read(actor.id()),
            BodyStorageLive::External { binding, .. } => Some(binding.read()),
        }
    }

    /// `link`.
    pub fn link<A: ActorAuthority>(
        &mut self,
        actors: &A,
        hooks: &mut dyn BodyLinkHooks,
        actor: &OwnedActor,
        origin: Option<Vec3>,
    ) -> Result<LinkedBody, String> {
        actors.assert_owned(actor)?;
        if !self.has_record(actors, actor.id()) {
            return Err("Cannot link an actor without a body".to_string());
        }
        let current = self
            .current_for_link(actor)
            .ok_or_else(|| "Cannot link an actor without a body".to_string())?;
        let state = copy_body(&match origin {
            Some(origin) => BodyState {
                origin,
                ..current.clone()
            },
            None => current,
        });
        let absolute_bounds = copy_bounds(&hooks.absolute_bounds(actor, &state));
        let record = self
            .records
            .get_mut(actor.id())
            .expect("record validated by has_record");
        record.link_count += 1;
        let linked = LinkedBody {
            actor: actor.id().clone(),
            state,
            absolute_bounds,
            link_count: record.link_count,
        };
        record.linked = Some(linked.clone());
        if let BodyStorageLive::External { binding, .. } = &mut record.storage {
            binding.linked(&linked)?;
        }
        hooks.on_link(&linked);
        Ok(linked)
    }

    /// `unlink`.
    pub fn unlink<A: ActorAuthority>(
        &mut self,
        actors: &A,
        hooks: &mut dyn BodyLinkHooks,
        actor: &OwnedActor,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        if !self.has_record(actors, actor.id()) {
            return Ok(());
        }
        let record = self
            .records
            .get_mut(actor.id())
            .expect("record validated by has_record");
        if record.linked.is_none() {
            return Ok(());
        }
        record.linked = None;
        hooks.on_unlink(actor.id());
        Ok(())
    }

    /// Installs saved spatial state directly, without source link
    /// callbacks, bounds recomputation or a new link count
    /// (`restoreLinkState`).
    pub fn restore_link_state<A: ActorAuthority>(
        &mut self,
        actors: &A,
        hooks: &mut dyn BodyLinkHooks,
        actor: &OwnedActor,
        saved: &BodyLinkState,
    ) -> Result<(), String> {
        actors.assert_owned(actor)?;
        if !self.has_record(actors, actor.id()) {
            return Err("Cannot restore links without an actor body".to_string());
        }
        if saved.linked.is_some() && saved.link_count == 0 {
            return Err("Invalid saved body link count".to_string());
        }
        let record = self
            .records
            .get_mut(actor.id())
            .expect("record validated by has_record");
        record.link_count = saved.link_count;
        record.linked = saved.linked.as_ref().map(|linked| LinkedBody {
            actor: actor.id().clone(),
            state: copy_body(&linked.state),
            absolute_bounds: copy_bounds(&linked.absolute_bounds),
            link_count: saved.link_count,
        });
        let Some(linked) = record.linked.clone() else {
            hooks.on_unlink(actor.id());
            return Ok(());
        };
        if let BodyStorageLive::External { binding, .. } = &mut record.storage {
            binding.linked(&linked)?;
        }
        hooks.on_link(&linked);
        Ok(())
    }

    /// Constructor `onRelease` cleanup leg, minus releasing attached
    /// children: drops this actor's attachment, every attachment
    /// anchored on it, and its record (unlinking first), and returns
    /// the attached children for the caller to release.
    pub fn detach_for_release(
        &mut self,
        hooks: &mut dyn BodyLinkHooks,
        actor: &OwnedActor,
    ) -> Vec<OwnedActor> {
        self.table.detach(actor);
        self.attached_order.retain(|held| held != actor);
        let children: Vec<OwnedActor> = self
            .attached_order
            .iter()
            .filter(|child| {
                self.table
                    .attachment(child.id())
                    .is_some_and(|attachment| attachment.anchor.equals(actor.id()))
            })
            .cloned()
            .collect();
        for child in &children {
            self.table.detach(child);
            self.attached_order.retain(|held| held != child);
        }
        let record = self.records.remove(actor.id());
        self.table.remove(actor.id());
        if record.is_some_and(|record| record.linked.is_some()) {
            hooks.on_unlink(actor.id());
        }
        children
    }

    /// Full constructor `onRelease` leg: cleanup, then release every
    /// still-live attached child through `release_child`, collecting
    /// failures the way the TS `AggregateError` does.
    pub fn on_actor_release(
        &mut self,
        hooks: &mut dyn BodyLinkHooks,
        actor: &OwnedActor,
        is_live: &dyn Fn(&ActorId) -> bool,
        release_child: &mut dyn FnMut(&OwnedActor) -> Result<(), String>,
    ) -> Result<(), String> {
        let children = self.detach_for_release(hooks, actor);
        let mut errors: Vec<String> = Vec::new();
        for child in &children {
            if is_live(child.id()) {
                if let Err(error) = release_child(child) {
                    errors.push(error);
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Attached body release failed: {}",
                errors.join("; ")
            ))
        }
    }
}

/// Untranslated-box link hooks (`translatedBodyBounds` policy):
/// absolute bounds are the body bounds translated by origin, and
/// linked bodies are simply recorded for spatial consumers. BSP
/// rotation and family link padding stay with the provider hooks.
#[derive(Clone, Debug, Default)]
pub struct TranslatedBodyLinkHooks {
    linked: HashMap<ActorId, LinkedBody>,
}

impl TranslatedBodyLinkHooks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn linked(&self, actor: &ActorId) -> Option<LinkedBody> {
        self.linked.get(actor).cloned()
    }
}

impl BodyLinkHooks for TranslatedBodyLinkHooks {
    fn absolute_bounds(&mut self, _actor: &OwnedActor, state: &BodyState) -> Bounds {
        translated_body_bounds(state)
    }

    fn on_link(&mut self, body: &LinkedBody) {
        self.linked.insert(body.actor.clone(), body.clone());
    }

    fn on_unlink(&mut self, actor: &ActorId) {
        self.linked.remove(actor);
    }
}

// ---------------------------------------------------------------------------
// Combined live tables: the TS constructors wire release cleanup by
// subscription; here [`LiveActorWorld::release`] runs that wiring.
// ---------------------------------------------------------------------------

/// Registry + dispatch + bodies + link hooks with TS constructor
/// release wiring: releasing an actor drops its callback binding,
/// unlinks and drops its body, and releases its attached children.
pub struct LiveActorWorld<H: BodyLinkHooks> {
    pub actors: LiveActorRegistry,
    pub dispatch: ActorDispatchTable,
    pub bodies: LiveBodyTable,
    pub hooks: H,
}

impl<H: BodyLinkHooks> LiveActorWorld<H> {
    pub fn new(actors: LiveActorRegistry, hooks: H) -> Self {
        Self {
            actors,
            dispatch: ActorDispatchTable::new(),
            bodies: LiveBodyTable::new(),
            hooks,
        }
    }

    /// Registry `release` plus the tables' release subscriptions.
    pub fn release(&mut self, actor: &OwnedActor) -> Result<(), String> {
        self.actors.assert_owned(actor)?;
        let mut errors: Vec<String> = Vec::new();
        if let Err(error) = self.actors.release(actor) {
            errors.push(error);
        }
        self.dispatch.on_release(actor);
        let children = {
            let Self { bodies, hooks, .. } = self;
            bodies.detach_for_release(hooks, actor)
        };
        for child in &children {
            if self.actors.is_live(child.id()) {
                if let Err(error) = self.release(child) {
                    errors.push(error);
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// [`LiveBodyTable::link`] through the owned hooks.
    pub fn link_body(
        &mut self,
        actor: &OwnedActor,
        origin: Option<Vec3>,
    ) -> Result<LinkedBody, String> {
        let Self {
            actors,
            bodies,
            hooks,
            ..
        } = self;
        bodies.link(actors, hooks, actor, origin)
    }

    /// [`LiveBodyTable::unlink`] through the owned hooks.
    pub fn unlink_body(&mut self, actor: &OwnedActor) -> Result<(), String> {
        let Self {
            actors,
            bodies,
            hooks,
            ..
        } = self;
        bodies.unlink(actors, hooks, actor)
    }

    /// [`LiveBodyTable::transport_attachments`] through the owned hooks.
    pub fn transport_attachments(&mut self, numeric: &NumericOperations) -> Result<(), String> {
        let Self {
            actors,
            bodies,
            hooks,
            ..
        } = self;
        bodies.transport_attachments(actors, hooks, numeric)
    }
}
