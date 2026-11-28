// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot kernels. Pure core of
//! `src/content/q3/presentation/snapshots.ts` (cg_snapshot.c, cl_cgame.c):
//! snapshot history gates, teleport/interpolate transitions, event resets.

pub const SNAPSHOT_HISTORY_DEPTH: i32 = 32;
pub const SNAPSHOT_ENTITY_CAP: usize = 256;
pub const MAX_PARSE_ENTITIES: i32 = 2048;
pub const TELEPORT_BIT: i32 = 4;

use crate::q3_entity_shared::EntityStateFields;
use crate::PlayerStateRecord;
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

// ---------------------------------------------------------------------------
// SnapshotSource / HistorySnapshotSource
// Port of `src/content/q3/presentation/snapshots.ts` (`SnapshotSource`,
// `HistorySnapshotSource`) over the pure kernels above. The TS
// `SnapshotHistory` storage and `SourceParseEntities` ring are modelled
// locally (crate cannot depend on `quake-network`); the two constructor
// callbacks `parseEntitiesNumber` / `debugPrint` stay as closures (host
// seam), mirroring the TS registration form. Callers inspect the
// truncated branch via the `debugPrint` callback; no host effect is faked.
// ---------------------------------------------------------------------------

/// `SnapshotSource` current snapshot identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotCurrent {
    pub number: i32,
    pub server_time: i32,
}

/// Detached snapshot copy returned by `HistorySnapshotSource::read`.
/// Mirrors `Snapshot` in `network/q3/server-message.ts`.
#[derive(Clone, Debug)]
pub struct SnapshotRecord {
    pub message_number: i32,
    pub server_time: i32,
    pub delta_number: i32,
    pub flags: i32,
    pub server_command_number: i32,
    pub parse_entities_number: i32,
    pub area_mask: [u8; 32],
    pub player_state: PlayerStateRecord,
    pub entities: Vec<EntityStateFields>,
}

impl SnapshotRecord {
    /// Zero snapshot for `borrowSlot` retention (invalid).
    fn zero(product: &str) -> Self {
        Self {
            message_number: 0,
            server_time: 0,
            delta_number: 0,
            flags: 0,
            server_command_number: 0,
            parse_entities_number: 0,
            area_mask: [0u8; 32],
            player_state: PlayerStateRecord::new(product, 0, 0, 0),
            entities: Vec::new(),
        }
    }
}

/// Minimal `SourceParseEntities` ring (`MAX_PARSE_ENTITIES` cells).
#[derive(Clone, Debug)]
pub struct ParseEntitiesRing {
    cells: Vec<EntityStateFields>,
    pub number: i32,
}

impl ParseEntitiesRing {
    pub fn new() -> Self {
        Self {
            cells: vec![EntityStateFields::zero(0); MAX_PARSE_ENTITIES as usize],
            number: 0,
        }
    }

    /// Ring cell at `absolute_index & (MAX_PARSE_ENTITIES - 1)`.
    pub fn at(&self, absolute_index: i32) -> &EntityStateFields {
        &self.cells[(absolute_index & (MAX_PARSE_ENTITIES - 1)) as usize]
    }

    pub fn at_mut(&mut self, absolute_index: i32) -> &mut EntityStateFields {
        let index = (absolute_index & (MAX_PARSE_ENTITIES - 1)) as usize;
        &mut self.cells[index]
    }

    pub fn advance(&mut self) {
        self.number = self.number.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        let zero = EntityStateFields::zero(0);
        for cell in &mut self.cells {
            *cell = zero.clone();
        }
        self.number = 0;
    }
}

impl Default for ParseEntitiesRing {
    fn default() -> Self {
        Self::new()
    }
}

/// One history slot (`RetainedSnapshotEntry`).
#[derive(Clone, Debug)]
pub struct HistorySlotEntry {
    pub status_valid: bool,
    pub snapshot: SnapshotRecord,
    pub present: bool,
}

/// `SnapshotSource` trait (TS interface).
pub trait SnapshotSource {
    fn current(&self) -> SnapshotCurrent;
    fn read(&mut self, number: i32) -> Result<Option<SnapshotRecord>, String>;
}

/// `HistorySnapshotSource` implementation.
pub struct HistorySnapshotSource {
    slots: Vec<Option<HistorySlotEntry>>,
    latest: Option<SnapshotRecord>,
    retained: Option<ParseEntitiesRing>,
    parse_entities_number: Box<dyn Fn() -> i32>,
    debug_print: Box<dyn Fn(String)>,
}

impl HistorySnapshotSource {
    /// Construct with the two TS callbacks.
    pub fn new(
        parse_entities_number: impl Fn() -> i32 + 'static,
        debug_print: impl Fn(String) + 'static,
    ) -> Self {
        Self {
            slots: (0..SNAPSHOT_HISTORY_DEPTH).map(|_| None).collect(),
            latest: None,
            retained: None,
            parse_entities_number: Box::new(parse_entities_number),
            debug_print: Box::new(debug_print),
        }
    }

    /// Construct with an explicit retained ring (when `history.parseEntities` is present).
    pub fn with_retained(
        retained: ParseEntitiesRing,
        parse_entities_number: impl Fn() -> i32 + 'static,
        debug_print: impl Fn(String) + 'static,
    ) -> Self {
        let mut source = Self::new(parse_entities_number, debug_print);
        source.retained = Some(retained);
        source
    }

    pub fn set_retained(&mut self, ring: Option<ParseEntitiesRing>) {
        self.retained = ring;
    }

    pub fn retained(&self) -> Option<&ParseEntitiesRing> {
        self.retained.as_ref()
    }

    pub fn retained_mut(&mut self) -> Option<&mut ParseEntitiesRing> {
        self.retained.as_mut()
    }

    /// Publish a snapshot (minimal `SnapshotHistory::publish` over valid rows).
    pub fn publish(&mut self, snapshot: SnapshotRecord) {
        // Invalidate skipped numbers between previous latest and the new one.
        let previous_number = self.latest.as_ref().map(|s| s.message_number).unwrap_or(0);
        let new_number = snapshot.message_number;
        let mut skipped = previous_number.wrapping_add(1);
        if new_number.wrapping_sub(skipped) >= SNAPSHOT_HISTORY_DEPTH {
            skipped = new_number.wrapping_sub(SNAPSHOT_HISTORY_DEPTH - 1);
        }
        let mut cleared = 0;
        while skipped < new_number && cleared < SNAPSHOT_HISTORY_DEPTH {
            let index = (skipped as usize) & (SNAPSHOT_HISTORY_DEPTH as usize - 1);
            if let Some(entry) = self.slots[index].as_mut() {
                if entry.present {
                    entry.status_valid = false;
                }
            }
            skipped = skipped.wrapping_add(1);
            cleared += 1;
        }
        let snapshot_clone = snapshot.clone();
        self.latest = Some(snapshot_clone.clone());
        let index =
            (snapshot_clone.message_number as usize) & (SNAPSHOT_HISTORY_DEPTH as usize - 1);
        if self.slots[index].is_none() {
            // Fresh slot.
            self.slots[index] = Some(HistorySlotEntry {
                status_valid: true,
                snapshot: snapshot_clone,
                present: true,
            });
        } else {
            let entry = self.slots[index].as_mut().unwrap();
            entry.snapshot = snapshot_clone;
            entry.status_valid = true;
            entry.present = true;
        }
    }

    /// Detached `latest` copy (`SnapshotHistory::latest`).
    pub fn latest_snapshot(&self) -> Option<SnapshotRecord> {
        self.latest.clone()
    }

    /// Borrowed slot retention (`SnapshotHistory::borrowSlot`): creates a zero
    /// invalid record when the slot was never published, matching the TS.
    fn borrow_slot(&mut self, number: i32, product: &str) -> Result<&mut HistorySlotEntry, String> {
        // i32-typed sequences satisfy the int32 check by construction, as in
        // the TS `checkMessageNumber` RangeError branch.
        let index = (number as usize) & (SNAPSHOT_HISTORY_DEPTH as usize - 1);
        if self.slots[index].is_none() {
            self.slots[index] = Some(HistorySlotEntry {
                status_valid: false,
                snapshot: SnapshotRecord::zero(product),
                present: false,
            });
        } else {
            let entry = self.slots[index].as_mut().unwrap();
            if !entry.present && entry.snapshot.player_state.product != product {
                entry.snapshot.player_state = PlayerStateRecord::new(product, 0, 0, 0);
            }
        }
        Ok(self.slots[index].as_mut().unwrap())
    }

    /// `current()` in `snapshots.ts`.
    pub fn current_number(&self) -> SnapshotCurrent {
        match &self.latest {
            None => SnapshotCurrent {
                number: 0,
                server_time: 0,
            },
            Some(snap) => SnapshotCurrent {
                number: snap.message_number,
                server_time: snap.server_time,
            },
        }
    }
}

impl SnapshotSource for HistorySnapshotSource {
    fn current(&self) -> SnapshotCurrent {
        self.current_number()
    }

    fn read(&mut self, number: i32) -> Result<Option<SnapshotRecord>, String> {
        // `number` is i32 by construction; the TS int32 range test is vacuous.
        let latest = self.latest.clone();
        let latest_number = latest.as_ref().map(|s| s.message_number).unwrap_or(0);
        if number > latest_number {
            return Err("CL_GetSnapshot: snapshotNumber > cl.snapshot.messageNum".to_string());
        }
        let latest_snapshot = match latest {
            Some(s) => s,
            None => return Ok(None),
        };
        if latest_number.wrapping_sub(number) >= SNAPSHOT_HISTORY_DEPTH {
            return Ok(None);
        }
        // `borrowSlot(number, latest.playerState.product)`
        let entry = self.borrow_slot(number, &latest_snapshot.player_state.product)?;
        if !entry.status_valid {
            return Ok(None);
        }
        let snapshot = entry.snapshot.clone();
        // `parseEntitiesNumber` fallback vs retained number.
        let parse_number = match &self.retained {
            Some(ring) => ring.number,
            None => (self.parse_entities_number)(),
        };
        if parse_number.wrapping_sub(snapshot.parse_entities_number) >= MAX_PARSE_ENTITIES {
            return Ok(None);
        }
        let mut area_mask = [0u8; 32];
        let copy_len = snapshot.area_mask.len().min(32);
        area_mask[..copy_len].copy_from_slice(&snapshot.area_mask[..copy_len]);
        let mut count = snapshot.entities.len();
        if count > SNAPSHOT_ENTITY_CAP {
            (self.debug_print)(format!(
                "CL_GetSnapshot: truncated {count} entities to 256\n"
            ));
            count = SNAPSHOT_ENTITY_CAP;
        }
        let entities: Vec<EntityStateFields> = match &self.retained {
            None => snapshot.entities[..count]
                .iter()
                .map(|e| e.copy())
                .collect(),
            Some(ring) => (0..count)
                .map(|i| {
                    ring.at(snapshot.parse_entities_number.wrapping_add(i as i32))
                        .copy()
                })
                .collect(),
        };
        Ok(Some(SnapshotRecord {
            message_number: snapshot.message_number,
            server_time: snapshot.server_time,
            delta_number: snapshot.delta_number,
            flags: snapshot.flags,
            server_command_number: snapshot.server_command_number,
            parse_entities_number: snapshot.parse_entities_number,
            area_mask,
            player_state: snapshot.player_state.clone(),
            entities,
        }))
    }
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
    pub fn reset_entity(
        time: i32,
        current_snapshot_time: i32,
        new_server_time: i32,
    ) -> (bool, i32) {
        let reset_event = event_reset(current_snapshot_time, time);
        (reset_event, new_server_time)
    }

    /// `setInitialSnapshot` (guarded).
    pub fn initial_snapshot<H: SnapshotHost>(
        &mut self,
        host: &mut H,
        input: SnapshotMeta,
    ) -> Result<(), String> {
        self.exclusive()?;
        let result = self.initial_snapshot_inner(host, input);
        self.release();
        result
    }

    fn initial_snapshot_inner<H: SnapshotHost>(
        &mut self,
        host: &mut H,
        input: SnapshotMeta,
    ) -> Result<(), String> {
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
        Ok(())
    }

    /// `setNextSnapshot` (guarded when transitioning).
    pub fn next_snapshot(&mut self, input: SnapshotMeta) -> Result<(), String> {
        if self.transitioning {
            return Err("Snapshot transition already in progress".to_string());
        }
        self.next_snapshot_inner(input)
    }

    fn next_snapshot_inner(&mut self, input: SnapshotMeta) -> Result<(), String> {
        let previous = self
            .snap
            .ok_or("CG_SetNextSnap requires cg.snap".to_string())?;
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
        let result = self.transition_inner(host);
        self.release();
        result
    }

    fn transition_inner<H: SnapshotHost>(&mut self, host: &mut H) -> Result<(), String> {
        let previous = self
            .snap
            .ok_or("CG_TransitionSnapshot: NULL cg.snap".to_string())?;
        let next = self
            .next_snap
            .ok_or("CG_TransitionSnapshot: NULL cg.nextSnap".to_string())?;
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
        Ok(())
    }

    /// `readNextSnapshot` — range warn + history walk.
    pub fn read_next<H: SnapshotHost>(
        &mut self,
        host: &mut H,
        latest_number: i32,
    ) -> Option<SnapshotSourceRow> {
        if latest_number > self.processed_number.wrapping_add(WAY_OUT_OF_RANGE) {
            host.warn(&format!(
                "WARNING: CG_ReadNextSnapshot: way out of range, {} > {}\n",
                latest_number, self.processed_number
            ));
        }
        while self.processed_number < latest_number {
            self.processed_number = self.processed_number.wrapping_add(1);
            let row = host.read(self.processed_number);
            host.lagometer_snapshot(row.is_none());
            if let Some(row) = row {
                return Some(row);
            }
        }
        None
    }

    /// `process` — initial fill then catch-up transitions.
    pub fn process<H: SnapshotHost>(
        &mut self,
        host: &mut H,
        latest: SnapshotMeta,
    ) -> Result<(), String> {
        self.exclusive()?;
        let result = self.process_inner(host, latest);
        self.release();
        result
    }

    fn process_inner<H: SnapshotHost>(
        &mut self,
        host: &mut H,
        latest: SnapshotMeta,
    ) -> Result<(), String> {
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
                    if !is_delta_snapshot(meta.flags) {
                        continue;
                    }
                    self.initial_snapshot_inner(host, meta)?;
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
                        self.next_snapshot_inner(meta)?;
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
            self.transition_inner(host)?;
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
            Some(meta) => !is_delta_snapshot(meta.flags),
            None => false,
        }
    }
}
