// SPDX-License-Identifier: GPL-2.0-or-later
//! QC borrowed actors.
//! Port of `src/compat/qc/borrowed-actors.ts` (table subset).

use std::collections::HashMap;

/// Borrowed actor row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowedActor {
    pub slot: usize,
    pub classname: Option<String>,
}

/// `QcBorrowedActors` shell: slot table.
#[derive(Clone, Debug, Default)]
pub struct QcBorrowedActors {
    by_slot: HashMap<usize, BorrowedActor>,
    by_actor: HashMap<u32, usize>,
}

impl QcBorrowedActors {
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrow a slot for an actor.
    pub fn borrow(&mut self, actor_id: u32, slot: usize, classname: Option<String>) -> Result<(), String> {
        if self.by_slot.contains_key(&slot) {
            return Err("QC actor slot is already borrowed".to_string());
        }
        self.by_slot.insert(
            slot,
            BorrowedActor { slot, classname },
        );
        self.by_actor.insert(actor_id, slot);
        Ok(())
    }

    pub fn actor(&self, slot: usize) -> Option<usize> {
        self.by_slot.get(&slot).map(|_| slot)
    }

    /// Release an actor and its slot.
    pub fn release(&mut self, actor_id: u32) {
        if let Some(slot) = self.by_actor.remove(&actor_id) {
            self.by_slot.remove(&slot);
        }
    }

    pub fn borrowed(&self, slot: usize) -> Option<&BorrowedActor> {
        self.by_slot.get(&slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrow_release() {
        let mut actors = QcBorrowedActors::new();
        assert!(actors.borrow(1, 7, Some("monster_ogre".to_string())).is_ok());
        assert!(actors.borrow(2, 7, None).is_err());
        assert!(actors.borrowed(7).is_some());
        actors.release(1);
        assert!(actors.borrowed(7).is_none());
    }
}
