// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot source windows.
//! Port of the bounds logic in
//! `src/content/q3/presentation/snapshots.ts`
//! (`HistorySnapshotSource.read`): int32 request validation, the
//! 32-slot history window, the 2048-cell parse-entity window, and
//! the 256-entity truncation.

/// Snapshot history window slots.
pub const SNAPSHOT_WINDOW: i64 = 32;

/// Parse-entity cells.
pub const MAX_PARSE_ENTITIES: i64 = 2048;

/// Maximum entities per snapshot.
pub const MAX_SNAPSHOT_ENTITIES: usize = 256;

/// Snapshot read outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapshotRead {
    Available { message_number: i64, server_time: i64 },
    HistoryWindowExceeded,
    ParseEntitiesExceeded,
}

/// `HistorySnapshotSource.read` number checks.
pub fn check_snapshot_number(number: i64, latest: i64) -> Result<(), String> {
    if number < -0x8000_0000i64 || number > 0x7fff_ffff {
        return Err("Snapshot request number must be int32".to_string());
    }
    if number > latest {
        return Err(
            "CL_GetSnapshot: snapshotNumber > cl.snapshot.messageNum".to_string(),
        );
    }
    Ok(())
}

/// Window test: `((latest - number) | 0) >= 32`.
pub fn in_history_window(number: i64, latest: i64) -> bool {
    (latest - number) < SNAPSHOT_WINDOW
}

/// Parse-entity window test:
/// `((parse_number - snapshot_number) | 0) >= 2048`.
pub fn in_parse_window(parse_number: i64, snapshot_number: i64) -> bool {
    (parse_number - snapshot_number) < MAX_PARSE_ENTITIES
}

/// Truncate to 256 entities.
pub fn truncate_entities(count: usize) -> usize {
    count.min(MAX_SNAPSHOT_ENTITIES)
}

/// Full read classification.
pub fn classify_read(
    number: i64,
    latest: i64,
    parse_number: i64,
    snapshot_parse_number: i64,
    server_time: i64,
) -> Result<SnapshotRead, String> {
    check_snapshot_number(number, latest)?;
    if !in_history_window(number, latest) {
        return Ok(SnapshotRead::HistoryWindowExceeded);
    }
    if !in_parse_window(parse_number, snapshot_parse_number) {
        return Ok(SnapshotRead::ParseEntitiesExceeded);
    }
    Ok(SnapshotRead::Available {
        message_number: number,
        server_time,
    })
}

// ---------------------------------------------------------------------------
// Live layer: HistorySnapshotSource history lookup.
// Ports `src/content/q3/presentation/snapshots.ts` (`HistorySnapshotSource`)
// `current()` / `read()` over the 32-slot history: int32 validation, the
// history window, the 2048-cell parse window, the 256 truncation with the
// `CL_GetSnapshot: truncated ...` debug print, and dense entity re-material.
// ---------------------------------------------------------------------------

/// One history entry (validated slot for `borrowSlot`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistorySlot {
    pub message_number: i64,
    pub server_time: i64,
    pub parse_entities_number: i64,
    pub area_mask: [u8; 32],
    pub entity_count: usize,
    pub valid: bool,
}

/// How `read` materialized the entities for one snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotEntityMode {
    /// `retained === null`: copy `snapshot.entities[..count]`.
    DenseCopy,
    /// Retained present: `retained.at(parse + index)`.
    RetainedWindow,
}

/// Full `read` outcome (see `classify_read` plus the resolved slot).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryReadOutcome {
    Empty,
    Invalid,
    OutOfWindow,
    ParseExceeded,
    Available {
        message_number: i64,
        server_time: i64,
        entities: usize,
        mode: SnapshotEntityMode,
        truncated: bool,
    },
}

/// `HistorySnapshotSource` over a 32-slot history window. The TS
/// `SnapshotHistory` borrow/parse ownership stays host-bound; this struct
/// owns the pure lookup/orchestration over an in-memory slice.
#[derive(Clone, Debug)]
pub struct HistorySnapshotSource {
    slots: Vec<HistorySlot>,
    latest_number: i64,
    latest_time: i64,
    parse_number: i64,
    pub debug_log: Vec<String>,
}

impl HistorySnapshotSource {
    pub fn new(slots: Vec<HistorySlot>, latest_number: i64, latest_time: i64, parse_number: i64) -> Self {
        Self { slots, latest_number, latest_time, parse_number, debug_log: Vec::new() }
    }

    pub fn empty() -> Self {
        Self { slots: Vec::new(), latest_number: 0, latest_time: 0, parse_number: 0, debug_log: Vec::new() }
    }

    /// `current()` in `snapshots.ts`.
    pub fn current(&self) -> (i64, i64) {
        if self.slots.is_empty() {
            (0, 0)
        } else {
            (self.latest_number, self.latest_time)
        }
    }

    fn slot_for(&self, number: i64) -> Option<&HistorySlot> {
        self.slots.iter().find(|s| s.message_number == number)
    }

    /// `read(number)` in `snapshots.ts`: validate, window, parse-gate,
    /// truncate to 256, and report the entity mode.
    pub fn read(&mut self, number: i64) -> Result<HistoryReadOutcome, String> {
        if number < -0x8000_0000i64 || number > 0x7fff_ffff {
            return Err("Snapshot request number must be int32".to_string());
        }
        if self.slots.is_empty() {
            return Ok(HistoryReadOutcome::Empty);
        }
        let latest = self.latest_number;
        if number > latest {
            return Err("CL_GetSnapshot: snapshotNumber > cl.snapshot.messageNum".to_string());
        }
        if !in_history_window(number, latest) {
            return Ok(HistoryReadOutcome::OutOfWindow);
        }
        let slot = match self.slot_for(number) {
            Some(s) => s.clone(),
            None => return Ok(HistoryReadOutcome::Invalid),
        };
        if !slot.valid {
            return Ok(HistoryReadOutcome::Invalid);
        }
        if !in_parse_window(self.parse_number, slot.parse_entities_number) {
            return Ok(HistoryReadOutcome::ParseExceeded);
        }
        let mut count = slot.entity_count;
        let truncated = count > MAX_SNAPSHOT_ENTITIES;
        if truncated {
            self.debug_log
                .push(format!("CL_GetSnapshot: truncated {count} entities to 256\n"));
            count = MAX_SNAPSHOT_ENTITIES;
        }
        Ok(HistoryReadOutcome::Available {
            message_number: slot.message_number,
            server_time: slot.server_time,
            entities: count.min(MAX_SNAPSHOT_ENTITIES),
            mode: SnapshotEntityMode::RetainedWindow,
            truncated,
        })
    }

    pub fn debug_log(&self) -> &[String] {
        &self.debug_log
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        assert!(check_snapshot_number(5, 5).is_ok());
        assert!(check_snapshot_number(6, 5).is_err());
        assert!(check_snapshot_number(0x8000_0001, 0x7fff_ffff).is_err());
        assert!(in_history_window(0, 31));
        assert!(!in_history_window(0, 32));
        assert!(in_parse_window(2047, 0));
        assert!(!in_parse_window(2048, 0));
        assert_eq!(truncate_entities(300), 256);
        assert_eq!(truncate_entities(10), 10);
        let outcome = classify_read(3, 10, 100, 99, 500).unwrap();
        assert_eq!(
            outcome,
            SnapshotRead::Available { message_number: 3, server_time: 500 }
        );
        assert_eq!(
            classify_read(0, 100, 100, 99, 500).unwrap(),
            SnapshotRead::HistoryWindowExceeded
        );
        assert_eq!(
            classify_read(3, 10, 3000, 99, 500).unwrap(),
            SnapshotRead::ParseEntitiesExceeded
        );
    }
}
