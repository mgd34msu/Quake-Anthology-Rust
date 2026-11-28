// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM player event cursors.
//! Port of the cursor model in
//! `src/compat/qvm/mod-player-events.ts` (`readQvmPlayerEvents`):
//! event publication order, per-client cursor uniqueness, and
//! predictable-cursor windows. Event observation hooks stay
//! host-bound.

/// Player event offsets in a player-state record.
pub const EVENT_SEQUENCE_OFFSET: usize = 108;
pub const EXTERNAL_EVENT_OFFSET: usize = 128;
pub const EXTERNAL_EVENT_TIME_OFFSET: usize = 136;

/// A saved predictable entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PredictableEntry {
    pub sequence: i32,
    pub order: i64,
}

/// A saved per-client cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerEventCursor {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub external: i32,
    pub external_time: i32,
    pub sequence: i32,
    pub observed_sequence: i32,
    pub external_order: Option<i64>,
    pub predictable: Vec<PredictableEntry>,
}

/// `int32` range check.
pub fn check_int32(value: i64) -> Result<i32, String> {
    if !(-0x8000_0000..=0x7fff_ffff).contains(&value) {
        return Err("expected a source int32".to_string());
    }
    Ok(value as i32)
}

/// `readQvmPlayerEvents` validations: publication orders below
/// `next_order` and unique; actors unique; predictable cursors
/// hold at most 2 entries with unique sequences within 1..=2
/// behind the observed sequence.
pub fn check_player_events(next_order: i64, clients: &[PlayerEventCursor]) -> Result<(), String> {
    if next_order < 0 {
        return Err("invalid player event publication order".to_string());
    }
    let mut actors: Vec<(u32, u32)> = Vec::new();
    let mut orders: Vec<i64> = Vec::new();
    for client in clients {
        let key = (client.actor_slot, client.actor_generation);
        if actors.contains(&key) {
            return Err("duplicate player event cursor".to_string());
        }
        actors.push(key);
        if let Some(order) = client.external_order {
            if order < 0 || order >= next_order || orders.contains(&order) {
                return Err("invalid player event publication order".to_string());
            }
            orders.push(order);
        }
        for entry in &client.predictable {
            let order = entry.order;
            if order < 0 || order >= next_order || orders.contains(&order) {
                return Err("invalid player event publication order".to_string());
            }
            orders.push(order);
        }
        if client.predictable.len() > 2 {
            return Err("invalid predictable player event cursor".to_string());
        }
        let mut sequences: Vec<i32> = Vec::new();
        for entry in &client.predictable {
            if sequences.contains(&entry.sequence) {
                return Err("invalid predictable player event cursor".to_string());
            }
            sequences.push(entry.sequence);
            let delta = client.observed_sequence - entry.sequence;
            if !(1..=2).contains(&delta) {
                return Err("invalid predictable player event cursor".to_string());
            }
        }
    }
    Ok(())
}

/// Drop predictable entries more than 2 behind the sequence.
pub fn prune_predictable(cursor: &mut PlayerEventCursor, sequence: i32) {
    cursor
        .predictable
        .retain(|entry| sequence - entry.sequence <= 2);
    cursor.sequence = sequence;
    cursor.observed_sequence = sequence;
}

/// Sequence reset clears predictable cursors.
pub fn reset_cursor(cursor: &mut PlayerEventCursor, sequence: i32) {
    cursor.sequence = sequence;
    cursor.observed_sequence = sequence;
    cursor.predictable.clear();
}
