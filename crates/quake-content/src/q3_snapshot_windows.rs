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
