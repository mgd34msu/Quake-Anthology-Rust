// SPDX-License-Identifier: GPL-2.0-or-later
//! Session actor registry with generational ids.
//! Port of `src/world/actors/registry.ts`.

use std::collections::HashMap;

use quake_contracts::identity::{
    create_identity_owner, ActorId, IdentityOwner, OwnedActor, ProviderId, SessionId,
};

/// Next generation for a slot. The session map outlives level registries,
/// matching the TS `sessionGenerations` WeakMap. Here callers hold the
/// map explicitly so `Send`-friendly ownership stays simple.
pub fn next_actor_generation(generations: &mut HashMap<u32, u32>, slot: u32, minimum: u32) -> u32 {
    let generation = std::cmp::max(minimum, generations.get(&slot).copied().unwrap_or(0));
    assert!(generation < u32::MAX, "Actor generation is exhausted");
    generations.insert(slot, generation + 1);
    generation
}

struct Slot {
    generation: u32,
    actor: Option<OwnedActor>,
    definition: String,
    source: Option<(ProviderId, u32)>,
}

/// Level registry: slots come and go while seats/clients retain session identity.
pub struct SessionActorRegistry {
    pub session: SessionId,
    slots: Vec<Slot>,
    source_slots: HashMap<(ProviderId, u32), ActorId>,
    generations: HashMap<u32, u32>,
    capacity: usize,
    lowest_free: usize,
    revision: u64,
    closed: bool,
    identities: IdentityOwner,
}

impl SessionActorRegistry {
    pub fn new(capacity: usize) -> Self {
        assert!(
            capacity > 0,
            "Actor capacity must be a positive safe integer"
        );
        let identities = create_identity_owner("world");
        Self {
            session: identities.session().clone(),
            slots: Vec::new(),
            source_slots: HashMap::new(),
            generations: HashMap::new(),
            capacity,
            lowest_free: 0,
            revision: 0,
            closed: false,
            identities,
        }
    }

    pub fn with_identity(capacity: usize, identities: IdentityOwner) -> Self {
        assert!(
            capacity > 0,
            "Actor capacity must be a positive safe integer"
        );
        Self {
            session: identities.session().clone(),
            slots: Vec::new(),
            source_slots: HashMap::new(),
            generations: HashMap::new(),
            capacity,
            lowest_free: 0,
            revision: 0,
            closed: false,
            identities,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn allocate(&mut self, owner: &str, definition: &str) -> OwnedActor {
        assert!(!self.closed, "Actor registry is closed");
        let mut index: Option<usize> = None;
        for candidate in self.lowest_free..self.slots.len() {
            if self.slots[candidate].actor.is_none() {
                index = Some(candidate);
                break;
            }
        }
        let index = match index {
            Some(i) => i,
            None => {
                let i = self.slots.len();
                assert!(i < self.capacity, "Actor registry is full");
                self.slots.push(Slot {
                    generation: 0,
                    actor: None,
                    definition: definition.to_string(),
                    source: None,
                });
                i
            }
        };
        let generation = next_actor_generation(
            &mut self.generations,
            index as u32,
            self.slots[index].generation,
        );
        let actor = self.identities.owned_actor(
            self.identities.actor(index as u32, generation),
            owner.to_string(),
        );
        let slot = &mut self.slots[index];
        slot.generation = generation;
        slot.actor = Some(actor.clone());
        slot.definition = definition.to_string();
        slot.source = None;
        self.lowest_free = index + 1;
        self.revision += 1;
        actor
    }

    pub fn allocate_at_source(
        &mut self,
        owner: &str,
        source_slot: u32,
        definition: &str,
    ) -> OwnedActor {
        let actor = self.allocate(owner, definition);
        self.bind_source(&actor, owner, source_slot);
        actor
    }

    pub fn bind_source(&mut self, actor: &OwnedActor, provider: &str, source_slot: u32) {
        assert!(!self.closed, "Actor registry is closed");
        let id = actor.id().clone();
        let slot = &mut self.slots[id.slot() as usize];
        assert!(slot.source.is_none(), "Actor already has a source binding");
        assert!(
            !self
                .source_slots
                .contains_key(&(provider.to_string(), source_slot)),
            "Source slot occupied"
        );
        slot.source = Some((provider.to_string(), source_slot));
        self.source_slots
            .insert((provider.to_string(), source_slot), id);
        self.revision += 1;
    }

    pub fn at_source(&self, provider: &str, slot: u32) -> Option<ActorId> {
        self.source_slots
            .get(&(provider.to_string(), slot))
            .cloned()
    }

    pub fn source_of(&self, actor: &ActorId) -> Option<(ProviderId, u32)> {
        if !self.is_live(actor) {
            return None;
        }
        self.slots[actor.slot() as usize].source.clone()
    }

    pub fn release(&mut self, actor: &OwnedActor) {
        let id = actor.id().clone();
        assert!(self.is_live(&id), "Release of a stale actor");
        let slot = &mut self.slots[id.slot() as usize];
        let source = slot.source.take();
        slot.actor = None;
        slot.generation = slot.generation.wrapping_add(1);
        if let Some((provider, sslot)) = source {
            self.source_slots.remove(&(provider, sslot));
        }
        self.lowest_free = std::cmp::min(self.lowest_free, id.slot() as usize);
        self.revision += 1;
    }

    pub fn is_live(&self, actor: &ActorId) -> bool {
        self.slots
            .get(actor.slot() as usize)
            .is_some_and(|s| s.actor.is_some() && s.generation == actor.generation())
    }

    pub fn observe(&self, actor: &ActorId) -> Option<(ProviderId, String)> {
        if !self.is_live(actor) {
            return None;
        }
        let slot = &self.slots[actor.slot() as usize];
        let actor = slot.actor.as_ref().unwrap();
        Some((actor.owner().to_string(), slot.definition.clone()))
    }

    /// `resolveOwned`: the live owner record for an id, if any.
    pub fn resolve_owned(&self, actor: &ActorId) -> Option<OwnedActor> {
        if !self.is_live(actor) {
            return None;
        }
        self.slots.get(actor.slot() as usize)?.actor.clone()
    }

    /// `resolveSaved`: map a saved slot+generation to its live owner.
    pub fn resolve_saved(&self, slot: u32, generation: u32) -> Option<OwnedActor> {
        let entry = self.slots.get(slot as usize)?;
        if entry.actor.is_none() || entry.generation != generation {
            return None;
        }
        entry.actor.clone()
    }

    /// `assertOwned` (`requireSlot`): the registry must still hold this
    /// exact owner record for the id.
    pub fn assert_owned(&self, actor: &OwnedActor) -> Result<(), String> {
        let id = actor.id();
        let slot = self
            .slots
            .get(id.slot() as usize)
            .ok_or_else(|| "Stale or foreign actor authority".to_string())?;
        if !self.is_live(id) || slot.actor.as_ref() != Some(actor) {
            return Err("Stale or foreign actor authority".to_string());
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|s| s.actor.is_some()).count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generations_advance() {
        let mut generations = HashMap::new();
        assert_eq!(next_actor_generation(&mut generations, 1, 0), 0);
        assert_eq!(next_actor_generation(&mut generations, 1, 0), 1);
    }

    #[test]
    fn allocate_release_reuse() {
        let mut registry = SessionActorRegistry::new(8);
        let a = registry.allocate("q1", "q1:monster_ogre");
        assert!(registry.is_live(a.id()));
        registry.bind_source(&a, "q1", 5);
        assert_eq!(registry.at_source("q1", 5), Some(a.id().clone()));
        registry.release(&a);
        assert!(!registry.is_live(a.id()));
        assert_eq!(registry.at_source("q1", 5), None);
        let b = registry.allocate("q1", "q1:monster_shambler");
        assert_ne!(b.id(), a.id());
        assert!(registry.is_live(b.id()));
    }
}
