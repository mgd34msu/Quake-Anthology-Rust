// SPDX-License-Identifier: GPL-2.0-or-later
//! Actor projection slots.
//! Port of `src/compat/qvm/mod-projections.ts` (`ProjectionSlots`).

use std::collections::HashMap;

/// Actor to entity slot, with the reverse lookup kept in step; the
/// earliest projection of a slot wins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectionSlots {
    by_actor: HashMap<u64, i64>,
    by_slot: HashMap<i64, u64>,
}

impl ProjectionSlots {
    /// Create an empty slot map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or overwrite a projection.
    pub fn set(&mut self, actor: u64, slot: i64) {
        let previous = self.by_actor.insert(actor, slot);
        if let Some(previous) = previous {
            if previous != slot {
                self.reindex(previous, actor);
            }
        }
        self.by_slot.entry(slot).or_insert(actor);
    }

    /// Delete an actor's projection.
    pub fn delete(&mut self, actor: u64) -> bool {
        let slot = self.by_actor.remove(&actor);
        if let Some(slot) = slot {
            self.reindex(slot, actor);
        }
        slot.is_some()
    }

    /// Remove all projections.
    pub fn clear(&mut self) {
        self.by_actor.clear();
        self.by_slot.clear();
    }

    /// Look up an actor's slot.
    pub fn get(&self, actor: u64) -> Option<i64> {
        self.by_actor.get(&actor).copied()
    }

    /// Look up the earliest actor projecting into a slot.
    pub fn by_slot(&self, slot: i64) -> Option<u64> {
        self.by_slot.get(&slot).copied()
    }

    /// Number of projections.
    pub fn len(&self) -> usize {
        self.by_actor.len()
    }

    /// Whether no projections exist.
    pub fn is_empty(&self) -> bool {
        self.by_actor.is_empty()
    }

    fn reindex(&mut self, slot: i64, actor: u64) {
        if self.by_slot.get(&slot) != Some(&actor) {
            return;
        }
        self.by_slot.remove(&slot);
        for (other, index) in self.by_actor.iter() {
            if *index == slot {
                self.by_slot.insert(slot, *other);
                break;
            }
        }
    }
}
