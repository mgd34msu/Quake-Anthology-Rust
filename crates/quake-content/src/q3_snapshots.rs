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

// --- Live layer: SnapshotRuntime ---
// Port of `SnapshotRuntime` in `src/content/q3/presentation/snapshots.ts`:
// the exclusively-guarded initial/next/transition/process chain over the
// history source and the per-frame host callbacks.

/// Snapshot metadata carried through the transition chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotMeta {
    pub number: i32,
    pub server_time: i32,
    pub flags: i32,
    pub server_command_number: i32,
    pub parse_entities_number: i32,
    pub player_eflags: i32,
    pub player_pm_flags: i32,
    pub client_num: i32,
    pub entity_count: usize,
}

/// `SnapshotHost` seam.
pub trait SnapshotHost {
    fn read(&self, number: i32) -> Option<SnapshotSourceRow>;
    fn execute_server_commands(&mut self, sequence: i32);
    fn respawn(&mut self);
    fn reset_player_entity(&mut self, client_num: i32);
    fn check_events(&mut self, entity_number: i32);
    fn transition_player_state(&mut self, pm_flags: i32, previous_pm_flags: i32) -> bool;
    fn lagometer_snapshot(&mut self, empty: bool);
    fn warn(&mut self, text: &str);
    fn demo_playback(&self) -> bool;
    fn no_predict(&self) -> bool;
    fn synchronous_clients(&self) -> bool;
}

/// One history row (validated int32 number + dense entities).
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotSourceRow {
    pub number: i32,
    pub server_time: i32,
    pub entity_count: usize,
}

/// `SnapshotRuntime` live state.
#[derive(Debug, Default)]
pub struct SnapshotRuntime {
    pub transitioning: bool,
    pub snap: Option<SnapshotMeta>,
    pub next_snap: Option<SnapshotMeta>,
    pub processed_number: i32,
    pub latest_number: i32,
    pub latest_time: i32,
    pub time: i32,
    pub this_frame_teleport: bool,
    pub next_frame_teleport: bool,
}

impl SnapshotRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    fn exclusive(&mut self) -> Result<(), String> {
        if self.transitioning {
            return Err("Snapshot transition already in progress".to_string());
        }
        self.transitioning = true;
        Ok(())
    }

    fn release(&mut self) {
        self.transitioning = false;
    }

    pub fn is_transitioning(&self) -> bool {
        self.transitioning
    }

    /// `resetEntity` — stale-event reset + trail bookkeeping.
    pub fn reset_entity(time: i32, current_snapshot_time: i32, new_server_time: i32) -> (bool, i32) {
        let reset_event = event_reset(current_snapshot_time, time);
        (reset_event, new_server_time)
    }

    /// `setInitialSnapshot` (guarded).
    pub fn initial_snapshot<H: SnapshotHost>(&mut self, host: &mut H, input: SnapshotMeta) -> Result<(), String> {
        self.exclusive()?;
        let count = truncate_entities(input.entity_count);
        self.snap = Some(SnapshotMeta {
            entity_count: count,
            ..input
        });
        host.execute_server_commands(input.server_command_number);
        host.respawn();
        let _ = Self::reset_entity(self.time, self.time, input.server_time);
        host.reset_player_entity(input.client_num);
        for number in 0..count as i32 {
            host.check_events(number);
        }
        self.release();
        Ok(())
    }

    /// `setNextSnapshot` (guarded when transitioning).
    pub fn next_snapshot(&mut self, input: SnapshotMeta) -> Result<(), String> {
        if self.transitioning {
            return Err("Snapshot transition already in progress".to_string());
        }
        let previous = self.snap.ok_or("CG_SetNextSnap requires cg.snap".to_string())?;
        let teleport = teleport_transition(previous.player_eflags, input.player_eflags)
            || input.client_num != previous.client_num
            || ((input.flags ^ previous.flags) & TELEPORT_BIT) != 0;
        self.next_frame_teleport = teleport;
        self.next_snap = Some(input);
        Ok(())
    }

    /// `transition` (guarded) — promotes next into current.
    pub fn transition<H: SnapshotHost>(&mut self, host: &mut H) -> Result<(), String> {
        self.exclusive()?;
        let previous = self.snap.ok_or("CG_TransitionSnapshot: NULL cg.snap".to_string())?;
        let next = self.next_snap.ok_or("CG_TransitionSnapshot: NULL cg.nextSnap".to_string())?;
        host.execute_server_commands(next.server_command_number);
        let teleported = ((next.player_eflags ^ previous.player_eflags) & TELEPORT_BIT) != 0;
        if teleported {
            self.this_frame_teleport = true;
        }
        self.snap = Some(next);
        self.next_snap = None;
        if host.demo_playback()
            || needs_pm_transition(next.player_pm_flags)
            || host.no_predict()
            || host.synchronous_clients()
        {
            host.transition_player_state(next.player_pm_flags, previous.player_pm_flags);
        }
        self.release();
        Ok(())
    }

    /// `readNextSnapshot` — range warn + history walk.
    pub fn read_next<H: SnapshotHost>(&mut self, host: &mut H, latest_number: i32) -> Option<SnapshotSourceRow> {
        if latest_number > self.processed_number.wrapping_add(WAY_OUT_OF_RANGE) {
            host.warn(&format!(
                "WARNING: CG_ReadNextSnapshot: way out of range, {} > {}\n",
                latest_number, self.processed_number
            ));
        }
        self.latest_number = latest_number;
        while self.processed_number < latest_number {
            self.processed_number = self.processed_number.wrapping_add(1);
            let row = host.read(self.processed_number);
            host.lagometer_snapshot(row.is_none());
            if let Some(row) = row {
                if !valid_snapshot_request(row.number as f64) || !within_history(latest_number, row.number) {
                    continue;
                }
                return Some(row);
            }
        }
        None
    }

    /// `process` — initial fill then catch-up transitions.
    pub fn process<H: SnapshotHost>(&mut self, host: &mut H, latest: SnapshotMeta) -> Result<(), String> {
        self.latest_time = latest.server_time;
        if latest.number < self.latest_number {
            return Err("CG_ProcessSnapshots: n < cg.latestSnapshotNum".to_string());
        }
        self.latest_number = latest.number;
        while self.snap.is_none() {
            match self.read_next(host, latest.number) {
                None => return Ok(()),
                Some(row) => {
                    let meta = SnapshotMeta {
                        number: row.number,
                        server_time: row.server_time,
                        flags: 0,
                        server_command_number: 0,
                        parse_entities_number: 0,
                        player_eflags: 0,
                        player_pm_flags: 0,
                        client_num: 0,
                        entity_count: row.entity_count,
                    };
                    // Source seeds only from non-delta rows.
                    if is_delta_snapshot(meta.flags) {
                        continue;
                    }
                    self.initial_snapshot(host, meta)?;
                }
            }
        }
        // Catch-up: promote through next snapshots until the frame
        // time sits inside the [snap, next) window.
        loop {
            if self.next_snap.is_none() {
                match self.read_next(host, latest.number) {
                    None => break,
                    Some(row) => {
                        let meta = SnapshotMeta {
                            number: row.number,
                            server_time: row.server_time,
                            flags: 0,
                            server_command_number: 0,
                            parse_entities_number: 0,
                            player_eflags: 0,
                            player_pm_flags: 0,
                            client_num: 0,
                            entity_count: row.entity_count,
                        };
                        self.next_snapshot(meta)?;
                    }
                }
            }
            let snap_time = self.snap.map(|s| s.server_time).unwrap_or(0);
            let next_time = self.next_snap.map(|s| s.server_time).unwrap_or(0);
            if self.time >= snap_time && self.time < next_time {
                break;
            }
            if next_time < snap_time {
                return Err("CG_ProcessSnapshots: Server time went backwards".to_string());
            }
            self.transition(host)?;
        }
        if let Some(snap) = self.snap {
            if self.time < snap.server_time {
                self.time = snap.server_time;
            }
        }
        if let Some(next) = self.next_snap {
            if next.server_time <= self.time {
                return Err("CG_ProcessSnapshots: cg.nextSnap->serverTime <= cg.time".to_string());
            }
        }
        Ok(())
    }

    pub fn delta_snapshot(&self) -> bool {
        match self.snap {
            Some(meta) => is_delta_snapshot(meta.flags),
            None => false,
        }
    }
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
