// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot history (`cl_parse.c` publication).
//! Port of `src/network/q3/snapshot-history.ts`.
//!
//! Divergence: the `parseEntities` back-reference is not ported
//! (stored but unread inside the source class).

use crate::q3_snapshot::Snapshot;
use crate::q3_state::{EntityState, PlayerState, Product};

pub const SNAPSHOT_BACKUP: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntryStatus {
    Valid,
    Invalid,
}

#[derive(Clone, Debug)]
pub struct HistorySlot {
    pub status: EntryStatus,
    pub snapshot: Snapshot,
}

pub struct RetainedEntry {
    pub status: EntryStatus,
    pub snapshot: Snapshot,
    pub present: bool,
}

fn zero_snapshot(product: Product) -> Snapshot {
    Snapshot {
        message_number: 0,
        server_time: 0,
        delta_number: 0,
        flags: 0,
        server_command_number: 0,
        parse_entities_number: 0,
        area_mask: vec![0; 32],
        player_state: PlayerState::zero(product, 0, 0, 0),
        entities: Vec::new(),
    }
}

fn copy_into(destination: &mut Snapshot, source: &Snapshot) {
    destination.message_number = source.message_number;
    destination.server_time = source.server_time;
    destination.delta_number = source.delta_number;
    destination.flags = source.flags;
    destination.server_command_number = source.server_command_number;
    destination.parse_entities_number = source.parse_entities_number;
    destination.area_mask = vec![0; source.area_mask.len()];
    destination.area_mask.copy_from_slice(&source.area_mask);
    destination.player_state = source.player_state.clone();
    destination.entities = source.entities.clone();
}

fn check_message_number(_number: i32) -> std::result::Result<(), String> {
    // i32-typed sequences satisfy the source int32 check by construction.
    Ok(())
}

/// Client-side snapshot history ring.
pub struct SnapshotHistory {
    slots: Vec<Option<RetainedEntry>>,
    current: Option<Snapshot>,
}

impl SnapshotHistory {
    pub fn new() -> Self {
        SnapshotHistory {
            slots: (0..SNAPSHOT_BACKUP).map(|_| None).collect(),
            current: None,
        }
    }

    pub fn latest(&self) -> Option<Snapshot> {
        self.current.clone()
    }

    pub fn read_current_player_state(&self) -> Option<PlayerState> {
        self.current
            .as_ref()
            .map(|snapshot| snapshot.player_state.clone())
    }

    pub fn read_slot(
        &self,
        message_number: i32,
    ) -> std::result::Result<Option<HistorySlot>, String> {
        check_message_number(message_number)?;
        let index = (message_number as usize) & (SNAPSHOT_BACKUP - 1);
        let Some(entry) = self.slots[index].as_ref() else {
            return Ok(None);
        };
        if !entry.present {
            return Ok(None);
        }
        Ok(Some(HistorySlot {
            status: entry.status,
            snapshot: entry.snapshot.clone(),
        }))
    }

    /// Borrowed retained record (decoder target).
    pub fn borrow_slot(
        &mut self,
        message_number: i32,
        product: Product,
    ) -> std::result::Result<&mut RetainedEntry, String> {
        check_message_number(message_number)?;
        let index = (message_number as usize) & (SNAPSHOT_BACKUP - 1);
        if self.slots[index].is_none() {
            self.slots[index] = Some(RetainedEntry {
                status: EntryStatus::Invalid,
                snapshot: zero_snapshot(product),
                present: false,
            });
        } else {
            let entry = self.slots[index].as_mut().unwrap();
            if !entry.present && entry.snapshot.player_state.product != product {
                entry.snapshot.player_state = PlayerState::zero(product, 0, 0, 0);
            }
        }
        Ok(self.slots[index].as_mut().unwrap())
    }

    pub fn publish(
        &mut self,
        validity_valid: bool,
        snapshot: &Snapshot,
    ) -> std::result::Result<bool, String> {
        if !validity_valid {
            return Ok(false);
        }
        check_message_number(snapshot.message_number)?;
        let previous_number = self
            .current
            .as_ref()
            .map(|current| current.message_number)
            .unwrap_or(0);
        let snapshot_clone = snapshot.clone();
        let mut skipped = previous_number.wrapping_add(1);
        if snapshot_clone.message_number.wrapping_sub(skipped) >= SNAPSHOT_BACKUP as i32 {
            skipped = snapshot_clone
                .message_number
                .wrapping_sub(SNAPSHOT_BACKUP as i32 - 1);
        }
        // Once every masked slot is invalid, additional iterations have no effect.
        let mut cleared = 0;
        while skipped < snapshot_clone.message_number && cleared < SNAPSHOT_BACKUP as i32 {
            let index = (skipped as usize) & (SNAPSHOT_BACKUP - 1);
            if self.slots[index].is_none() {
                // `undefined` slot: matches entries being null — skipped safely.
            } else if let Some(entry) = self.slots[index].as_mut() {
                entry.status = EntryStatus::Invalid;
            }
            skipped = skipped.wrapping_add(1);
            cleared += 1;
        }
        self.current = Some(snapshot_clone.clone());
        let index = (snapshot_clone.message_number as usize) & (SNAPSHOT_BACKUP - 1);
        if self.slots[index].is_none() {
            let mut retained = zero_snapshot(snapshot_clone.player_state.product);
            copy_into(&mut retained, &snapshot_clone);
            self.slots[index] = Some(RetainedEntry {
                status: EntryStatus::Valid,
                snapshot: retained,
                present: true,
            });
        } else {
            let entry = self.slots[index].as_mut().unwrap();
            copy_into(&mut entry.snapshot, &snapshot_clone);
            entry.status = EntryStatus::Valid;
            entry.present = true;
        }
        Ok(true)
    }

    pub fn clear(&mut self) {
        for entry in self.slots.iter_mut().flatten() {
            let product = entry.snapshot.player_state.product;
            copy_into(&mut entry.snapshot, &zero_snapshot(product));
            entry.status = EntryStatus::Invalid;
            entry.present = false;
        }
        self.current = None;
    }
}

fn entity(number: i32, x: f32) -> EntityState {
    let mut state = EntityState::zero(0);
    state.number = number;
    state.origin = quake_contracts::math::Vec3 { x, y: 0.0, z: 0.0 };
    state
}

fn player(command_time: i32) -> PlayerState {
    let mut state = PlayerState::zero(Product::Baseq3, 0, 0, 0);
    state.command_time = command_time;
    state
}

fn snapshot(message_number: i32) -> Snapshot {
    Snapshot {
        message_number,
        server_time: message_number * 100,
        delta_number: message_number - 1,
        flags: 7,
        server_command_number: 9,
        parse_entities_number: message_number * 2,
        area_mask: vec![(message_number & 0xff) as u8],
        player_state: player(message_number),
        entities: vec![
            entity(1, message_number as f32),
            entity(2, message_number as f32 * 2.0),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_and_slots_match_oracle() {
        let mut history = SnapshotHistory::new();
        assert!(history.publish(true, &snapshot(10)).unwrap());
        assert_eq!(history.latest().unwrap().message_number, 10);
        assert_eq!(
            history
                .latest()
                .unwrap()
                .entities
                .iter()
                .map(|e| e.origin.x)
                .collect::<Vec<_>>(),
            vec![10.0, 20.0]
        );
        assert_eq!(
            history.read_slot(10).unwrap().unwrap().status,
            EntryStatus::Valid
        );
        assert!(history.read_slot(11).unwrap().is_none());
        assert!(history.publish(true, &snapshot(20)).unwrap());
        assert_eq!(
            history.read_slot(10).unwrap().unwrap().status,
            EntryStatus::Valid
        );
        assert!(history.read_slot(19).unwrap().is_none());
        assert_eq!(
            history.read_slot(20).unwrap().unwrap().status,
            EntryStatus::Valid
        );
        assert!(!history.publish(false, &snapshot(25)).unwrap());
        assert_eq!(history.latest().unwrap().message_number, 20);
        assert!(history.publish(true, &snapshot(21)).unwrap());
        assert_eq!(
            history.read_slot(20).unwrap().unwrap().status,
            EntryStatus::Valid
        );
    }

    #[test]
    fn clear_and_borrow() {
        let mut history = SnapshotHistory::new();
        history.publish(true, &snapshot(21)).unwrap();
        history.clear();
        assert!(history.latest().is_none());
        assert!(history.read_slot(21).unwrap().is_none());
        assert!(history.read_slot(5).unwrap().is_none());
        let entry = history.borrow_slot(5, Product::Baseq3).unwrap();
        assert_eq!(entry.status, EntryStatus::Invalid);
        let entry = history.borrow_slot(7, Product::Baseq3).unwrap();
        assert_eq!(entry.snapshot.player_state.product, Product::Baseq3);
    }
}
