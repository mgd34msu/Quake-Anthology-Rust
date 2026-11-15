// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot history: 32-slot validity ring.
//! Port of `src/network/q3/snapshot-history.ts` (`SnapshotHistory`).
//!
//! Published snapshots never alias: reads return detached copies.

use crate::snapshot::SnapshotEntity;

pub const SNAPSHOT_BACKUP: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryStatus {
    Valid,
    Invalid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistorySnapshot {
    pub message_number: i32,
    pub entities: Vec<SnapshotEntity>,
}

/// 32-slot ring with per-slot validity.
pub struct SnapshotHistory {
    slots: Vec<Option<HistoryEntry>>,
    current: Option<HistorySnapshot>,
}

struct HistoryEntry {
    status: HistoryStatus,
    snapshot: HistorySnapshot,
}

impl SnapshotHistory {
    pub fn new() -> Self {
        let mut slots = Vec::with_capacity(SNAPSHOT_BACKUP);
        for _ in 0..SNAPSHOT_BACKUP {
            slots.push(None);
        }
        Self {
            slots,
            current: None,
        }
    }

    fn index(number: i32) -> usize {
        (number as usize) & (SNAPSHOT_BACKUP - 1)
    }

    /// Detached copy of the latest published snapshot.
    pub fn latest(&self) -> Option<HistorySnapshot> {
        self.current.clone()
    }

    /// Detached read of one slot. Slots that were never published,
    /// or were invalidated, return None.
    pub fn read_slot(&self, message_number: i32) -> Option<HistorySnapshot> {
        let entry = self.slots[Self::index(message_number)].as_ref()?;
        if entry.status != HistoryStatus::Valid {
            return None;
        }
        Some(entry.snapshot.clone())
    }

    /// Publishes a snapshot, invalidating skipped message numbers.
    /// Returns false when the operation is invalid.
    pub fn publish(
        &mut self,
        valid: bool,
        message_number: i32,
        entities: Vec<SnapshotEntity>,
    ) -> bool {
        if !valid {
            return false;
        }
        let snapshot = HistorySnapshot {
            message_number,
            entities,
        };
        let previous = self.current.as_ref().map(|c| c.message_number).unwrap_or(0);
        let mut skipped = previous + 1;
        if snapshot.message_number - skipped >= SNAPSHOT_BACKUP as i32 {
            skipped = snapshot.message_number - (SNAPSHOT_BACKUP as i32 - 1);
        }
        let mut cleared = 0;
        while skipped < snapshot.message_number && cleared < SNAPSHOT_BACKUP {
            if let Some(entry) = self.slots[Self::index(skipped)].as_mut() {
                entry.status = HistoryStatus::Invalid;
            }
            skipped += 1;
            cleared += 1;
        }
        self.current = Some(snapshot.clone());
        let index = Self::index(message_number);
        self.slots[index] = Some(HistoryEntry {
            status: HistoryStatus::Valid,
            snapshot,
        });
        true
    }

    /// Invalidates every slot and drops the current snapshot.
    pub fn clear(&mut self) {
        for entry in self.slots.iter_mut().flatten() {
            entry.status = HistoryStatus::Invalid;
        }
        self.current = None;
    }
}

impl Default for SnapshotHistory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(number: u32) -> SnapshotEntity {
        SnapshotEntity {
            number,
            delta_bits: 0,
        }
    }

    #[test]
    fn publishes_and_reads_slot() {
        let mut history = SnapshotHistory::new();
        assert!(history.publish(true, 10, vec![entity(1)]));
        let read = history.read_slot(10).unwrap();
        assert_eq!(read.message_number, 10);
        assert!(history.read_slot(11).is_none());
        assert_eq!(history.latest().unwrap().message_number, 10);
    }

    #[test]
    fn rejects_invalid_and_skips() {
        let mut history = SnapshotHistory::new();
        assert!(!history.publish(false, 1, vec![]));
        assert!(history.latest().is_none());
        history.publish(true, 5, vec![entity(2)]);
        history.publish(true, 100, vec![entity(3)]);
        // Skipped numbers between 5 and 100 are invalid.
        assert!(history.read_slot(50).is_none());
        let read = history.read_slot(100).unwrap();
        assert_eq!(read.entities[0].number, 3);
    }

    #[test]
    fn clear_invalidates() {
        let mut history = SnapshotHistory::new();
        history.publish(true, 7, vec![entity(1)]);
        history.clear();
        assert!(history.latest().is_none());
        assert!(history.read_slot(7).is_none());
    }
}
