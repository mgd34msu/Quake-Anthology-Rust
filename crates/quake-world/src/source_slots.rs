// SPDX-License-Identifier: GPL-2.0-or-later
//! Source actor slot allocation with edict lifetime policies.
//! Port of `src/world/actors/source-slots.ts`.
//!
//! Source allocation order comes from Quake `pr_edict.c`, Quake II
//! `g_utils.c`, and Quake III `g_utils.c`: the first free slot at or
//! after `firstDynamicSlot` wins; reused slots observe a cooldown unless
//! the policy allows immediate reuse; the QuakeWorld exhaustion variant
//! unlinks and overwrites the final edict instead of failing.

use quake_contracts::identity::{OwnedActor, ProviderId};
use quake_contracts::time::SourceTime;

use crate::registry::SessionActorRegistry;

/// Slot lifetime state (`SourceSlotState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceSlotState {
    pub free: bool,
    pub freed_at: SourceTime,
}

/// Slot storage (`SourceSlotStorage`): accesses source-owned fields
/// directly, including guest bytes when applicable.
pub trait SourceSlotStorage {
    fn count(&self) -> usize;
    fn set_count(&mut self, count: usize) -> Result<(), String>;
    fn read(&self, slot: usize) -> SourceSlotState;
    fn initialize(&mut self, slot: usize, actor: &OwnedActor);
    fn clear_freed(&mut self, slot: usize, now: SourceTime) -> Result<(), String>;
    /// Q2 reserved corpse/client slots and Q3 neverFree entities return
    /// false after unlinking.
    fn can_free(&self, slot: usize) -> bool;
}

/// Slot reuse policy (`ActorLifetimePolicy.reuse`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LifetimeReuse {
    Immediate,
    SourceCooldown,
}

/// Slot clearing marker (`ActorLifetimePolicy.clear`, literal-only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LifetimeClear {
    SourceEdict,
}

/// Exhaustion policy (`ActorLifetimePolicy.exhaustion`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LifetimeExhaustion {
    Fatal,
    QwLastSlot,
}

/// Slot lifetime policy (`ActorLifetimePolicy`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorLifetimePolicy {
    pub first_dynamic_slot: u32,
    pub reuse: LifetimeReuse,
    pub clear: LifetimeClear,
    pub exhaustion: LifetimeExhaustion,
}

impl ActorLifetimePolicy {
    /// `reusableAfter`: classic edict lifetime uses seconds; a slot freed
    /// before time 2 is always reusable, otherwise reuse requires a gap
    /// of more than 0.5 seconds.
    pub fn reusable_after(&self, freed_at: SourceTime, now: SourceTime) -> Result<bool, String> {
        match (freed_at, now) {
            (SourceTime::Seconds(freed), SourceTime::Seconds(current)) => {
                Ok(freed < 2.0 || current - freed > 0.5)
            }
            _ => Err("Q1/Q2 classic edict lifetime uses seconds".to_string()),
        }
    }
}

/// `quakeEdictLifetime`: source-edict clearing, source-cooldown reuse.
pub fn quake_edict_lifetime(
    first_dynamic_slot: u32,
    exhaustion: LifetimeExhaustion,
) -> ActorLifetimePolicy {
    ActorLifetimePolicy {
        first_dynamic_slot,
        reuse: LifetimeReuse::SourceCooldown,
        clear: LifetimeClear::SourceEdict,
        exhaustion,
    }
}

/// Slot manager options (`SourceActorSlotsOptions`).
pub struct SourceActorSlotsOptions<S> {
    pub provider: ProviderId,
    pub capacity: u32,
    pub lifetime: ActorLifetimePolicy,
    pub storage: S,
    pub now: Box<dyn FnMut() -> SourceTime>,
    pub unlink: Box<dyn FnMut(&OwnedActor)>,
    pub exhausted: Box<dyn FnMut(u32)>,
}

/// Raw pointers use `at_source` on each access. Only built-in host
/// references carry generations.
pub struct SourceActorSlots<S> {
    actors: SessionActorRegistry,
    options: SourceActorSlotsOptions<S>,
}

impl<S: SourceSlotStorage> SourceActorSlots<S> {
    /// `new`: validates the dynamic slot range, then the high-water count.
    pub fn new(
        actors: SessionActorRegistry,
        options: SourceActorSlotsOptions<S>,
    ) -> Result<Self, String> {
        let first = options.lifetime.first_dynamic_slot;
        if options.capacity <= first {
            return Err("Invalid source actor slot range".to_string());
        }
        let slots = Self { actors, options };
        slots.count()?;
        Ok(slots)
    }

    pub fn actors(&self) -> &SessionActorRegistry {
        &self.actors
    }

    pub fn actors_mut(&mut self) -> &mut SessionActorRegistry {
        &mut self.actors
    }

    pub fn options(&self) -> &SourceActorSlotsOptions<S> {
        &self.options
    }

    pub fn options_mut(&mut self) -> &mut SourceActorSlotsOptions<S> {
        &mut self.options
    }

    /// `at`.
    pub fn at(&self, slot: u32) -> Option<OwnedActor> {
        let id = self.actors.at_source(&self.options.provider, slot)?;
        self.actors.resolve_owned(&id)
    }

    /// `bindExisting`: map/world/client slots initialized by the source
    /// host already own their original record contents.
    pub fn bind_existing(&mut self, slot: u32, definition: &str) -> Result<OwnedActor, String> {
        let count = self.count()? as u32;
        if slot >= count {
            return Err("Source slot is outside the opened table".to_string());
        }
        if let Some(existing) = self.at(slot) {
            return Ok(existing);
        }
        Ok(self
            .actors
            .allocate_at_source(&self.options.provider, slot, definition))
    }

    /// `allocate(definition)`.
    pub fn allocate(&mut self, definition: &str) -> Result<OwnedActor, String> {
        let now = (self.options.now)();
        let count = self.count()? as u32;
        let mut selected = count;
        for slot in self.options.lifetime.first_dynamic_slot..count {
            let state = self.options.storage.read(slot as usize);
            if state.free
                && (self.options.lifetime.reuse == LifetimeReuse::Immediate
                    || self.options.lifetime.reusable_after(state.freed_at, now)?)
            {
                selected = slot;
                break;
            }
        }
        if selected == self.options.capacity {
            (self.options.exhausted)(selected);
            if self.options.lifetime.exhaustion == LifetimeExhaustion::Fatal {
                return Err(format!("{}: no free source actors", self.options.provider));
            }
            // QW deliberately unlinks and overwrites the final edict when
            // its table is full.
            selected -= 1;
            if let Some(previous) = self.at(selected) {
                (self.options.unlink)(&previous);
                self.actors.release(&previous);
            }
        } else if selected == count {
            self.options.storage.set_count(count as usize + 1)?;
        }
        if let Some(previous) = self.at(selected) {
            self.actors.release(&previous);
        }
        let actor = self
            .actors
            .allocate_at_source(&self.options.provider, selected, definition);
        self.options.storage.initialize(selected as usize, &actor);
        Ok(actor)
    }

    /// `free`.
    pub fn free(&mut self, actor: &OwnedActor) -> Result<bool, String> {
        self.actors.assert_owned(actor)?;
        let (_, source_slot) = self
            .actors
            .source_of(actor.id())
            .filter(|(provider, _)| *provider == self.options.provider)
            .ok_or_else(|| "Actor is outside this source table".to_string())?;
        (self.options.unlink)(actor);
        if !self.options.storage.can_free(source_slot as usize) {
            return Ok(false);
        }
        let now = (self.options.now)();
        self.options
            .storage
            .clear_freed(source_slot as usize, now)?;
        self.actors.release(actor);
        Ok(true)
    }

    fn count(&self) -> Result<usize, String> {
        let count = self.options.storage.count();
        if count < self.options.lifetime.first_dynamic_slot as usize
            || count > self.options.capacity as usize
        {
            return Err("Invalid source actor high-water count".to_string());
        }
        Ok(count)
    }
}
