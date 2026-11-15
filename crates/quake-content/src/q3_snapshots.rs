// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot kernels. Pure core of
//! `src/content/q3/presentation/snapshots.ts` (cg_snapshot.c, cl_cgame.c):
//! snapshot history gates, teleport/interpolate transitions, event resets.

pub const SNAPSHOT_HISTORY_DEPTH: i32 = 32;
pub const SNAPSHOT_ENTITY_CAP: usize = 256;
pub const TELEPORT_BIT: i32 = 4;
pub const RESET_EVENT_WINDOW: i32 = 300;
pub const PMOVE_FLAG: i32 = 4096;
pub const WAY_OUT_OF_RANGE: i32 = 1000;
pub const ET_PLAYER: i32 = 1;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Snapshot request validation: must be a whole int32.
pub fn valid_snapshot_request(number: f64) -> bool {
    number.fract() == 0.0 && (-2147483648.0..=2147483647.0).contains(&number)
}

/// Snapshot age within history depth.
pub fn within_history(latest_number: i32, number: i32) -> bool {
    (latest_number.wrapping_sub(number)) < SNAPSHOT_HISTORY_DEPTH
}

/// Entity count truncation for old snapshots.
pub fn truncate_entities(count: usize) -> usize {
    count.min(SNAPSHOT_ENTITY_CAP)
}

/// Teleport transition when the teleport bit changed.
pub fn teleport_transition(old_flags: i32, new_flags: i32) -> bool {
    ((old_flags ^ new_flags) & TELEPORT_BIT) != 0
}

/// Interpolate continuation while the teleport bit is stable.
pub fn interpolate_stable(old_flags: i32, new_flags: i32) -> bool {
    ((old_flags ^ new_flags) & TELEPORT_BIT) == 0
}

/// Event reset when the entity snapshot is older than 300 ms.
pub fn event_reset(snapshot_time: i32, time: i32) -> bool {
    snapshot_time < time.wrapping_sub(RESET_EVENT_WINDOW)
}

/// Player-state transition needed for the pmove flag.
pub fn needs_pm_transition(pm_flags: i32) -> bool {
    (pm_flags & PMOVE_FLAG) != 0
}

/// Way-out-of-range warning past 1000 snapshots.
pub fn way_out_of_range(latest: i32, processed: i32) -> bool {
    latest > processed.wrapping_add(WAY_OUT_OF_RANGE)
}

/// Snapshot flag: bit 1 marks the delta snapshot.
pub fn is_delta_snapshot(flags: i32) -> bool {
    (flags & 2) == 0
}

#[cfg(test)]
mod q3_snapshots_tests {
    use super::*;

    #[test]
    fn history() {
        assert_eq!(SNAPSHOT_HISTORY_DEPTH, 32);
        assert_eq!(SNAPSHOT_ENTITY_CAP, 256);
        assert!(valid_snapshot_request(5.0));
        assert!(!valid_snapshot_request(5.5));
        assert!(!valid_snapshot_request(3.0e9));
        assert!(within_history(100, 69));
        assert!(!within_history(100, 68));
        assert_eq!(truncate_entities(300), 256);
        assert_eq!(truncate_entities(10), 10);
    }

    #[test]
    fn transitions() {
        assert!(teleport_transition(0, 4));
        assert!(!teleport_transition(4, 5));
        assert!(interpolate_stable(4, 5));
        assert!(!interpolate_stable(0, 4));
        assert!(event_reset(1000, 2000));
        assert!(!event_reset(1900, 2000));
        assert!(!event_reset(1700, 2000));
        assert!(needs_pm_transition(4096));
        assert!(!needs_pm_transition(0));
        assert!(!way_out_of_range(1000, 0));
        assert!(way_out_of_range(1001, 0));
        assert!(is_delta_snapshot(0));
        assert!(!is_delta_snapshot(2));
        assert_eq!(TELEPORT_BIT, 4);
        assert_eq!(RESET_EVENT_WINDOW, 300);
        assert_eq!(PMOVE_FLAG, 4096);
    }
}
