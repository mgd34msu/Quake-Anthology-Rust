// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM projection slots.
//! Port of `src/compat/qvm/mod-projections.ts`
//! (`ProjectionSlots`): actor to entity slot, with the reverse
//! lookup kept in step; the earliest projection of a slot wins.

/// Actor to entity slot map.
#[derive(Clone, Debug, Default)]
pub struct ProjectionSlots {
    forward: Vec<(u64, usize)>,
    by_slot: Vec<(usize, u64)>,
}

impl ProjectionSlots {
    pub fn new() -> Self {
        Self::default()
    }

    fn find(&self, actor: u64) -> Option<usize> {
        self.forward.iter().find(|(a, _)| *a == actor).map(|(_, slot)| *slot)
    }

    fn slot_owner(&self, slot: usize) -> Option<u64> {
        self.by_slot.iter().find(|(s, _)| *s == slot).map(|(_, actor)| *actor)
    }

    fn reindex(&mut self, slot: usize, actor: u64) {
        if self.slot_owner(slot) != Some(actor) {
            return;
        }
        self.by_slot.retain(|(s, _)| *s != slot);
        let replacement = self.forward.iter().find(|(_, index)| *index == slot).map(|(a, _)| *a);
        if let Some(replacement) = replacement {
            self.by_slot.push((slot, replacement));
        }
    }

    /// `set`: earliest projection of a slot wins.
    pub fn set(&mut self, actor: u64, slot: usize) {
        let previous = self.find(actor);
        if let Some(entry) = self.forward.iter_mut().find(|(a, _)| *a == actor) {
            if entry.1 != slot {
                let old = entry.1;
                entry.1 = slot;
                self.reindex(old, actor);
            }
        } else {
            self.forward.push((actor, slot));
        }
        let _ = previous;
        if self.slot_owner(slot).is_none() {
            self.by_slot.push((slot, actor));
        }
    }

    /// `delete`.
    pub fn delete(&mut self, actor: u64) -> bool {
        let position = self.forward.iter().position(|(a, _)| *a == actor);
        let Some(position) = position else {
            return false;
        };
        let slot = self.forward[position].1;
        self.forward.remove(position);
        self.reindex(slot, actor);
        true
    }

    pub fn clear(&mut self) {
        self.forward.clear();
        self.by_slot.clear();
    }

    pub fn slot(&self, actor: u64) -> Option<usize> {
        self.find(actor)
    }

    pub fn actor_at(&self, slot: usize) -> Option<u64> {
        self.slot_owner(slot)
    }

    pub fn is_empty(&self) -> bool {
        self.forward.is_empty()
    }

    pub fn len(&self) -> usize {
        self.forward.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_slots() {
        let mut slots = ProjectionSlots::new();
        slots.set(1, 5);
        assert_eq!(slots.slot(1), Some(5));
        assert_eq!(slots.actor_at(5), Some(1));
        // Earliest projection of a slot wins.
        slots.set(2, 5);
        assert_eq!(slots.actor_at(5), Some(1));
        // Moving the owner re-indexes to the next projection.
        slots.set(1, 6);
        assert_eq!(slots.actor_at(5), Some(2));
        assert_eq!(slots.actor_at(6), Some(1));
        // Delete re-indexes too.
        assert!(slots.delete(2));
        assert_eq!(slots.actor_at(5), None);
        assert!(!slots.delete(2));
        slots.clear();
        assert!(slots.is_empty());
    }
}
