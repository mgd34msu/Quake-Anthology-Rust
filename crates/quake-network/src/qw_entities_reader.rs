// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld entities reader.
//! Port of `QuakeWorldDecoder.readEntities` in
//! `src/network/q1/quakeworld.ts`: delta-base selection
//! (requested sequence or the newest earlier frame),
//! sorted-state merging with removal blocks, packet-entity
//! overflow checks, and 64-frame retention.

use std::collections::BTreeMap;

use crate::coord::MessageReader;
use crate::qw_constants::MAX_PACKET_ENTITIES;
use crate::qw_delta::{read_delta_entity, read_delta_entity_header, QwEntityState};

/// Frame store shared with the delta-request window.
#[derive(Clone, Debug, Default)]
pub struct QwFrameStore {
    frames: BTreeMap<i64, BTreeMap<i32, QwEntityState>>,
    baselines: BTreeMap<i32, QwEntityState>,
    delta_requests: BTreeMap<i64, Option<i64>>,
}

impl QwFrameStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_baseline(&mut self, state: QwEntityState) {
        self.baselines.insert(state.number, state);
    }

    pub fn record_request(&mut self, command_sequence: i64, base_sequence: Option<i64>) {
        self.delta_requests.insert(command_sequence, base_sequence);
        self.delta_requests
            .retain(|sequence, _| *sequence > command_sequence - 64);
    }

    pub fn frames(&self) -> &BTreeMap<i64, BTreeMap<i32, QwEntityState>> {
        &self.frames
    }

    /// `readEntities`.
    pub fn read_entities(
        &mut self,
        reader: &mut MessageReader<'_>,
        sequence: i64,
        delta: bool,
        flags: u32,
        max_packet_entities: usize,
    ) -> Result<BTreeMap<i32, QwEntityState>, String> {
        let requested = if delta { Some(reader.byte() as i64) } else { None };
        let mut base_sequence: Option<i64> = None;
        if let Some(_requested) = requested {
            if let Some(selected) = self.delta_requests.get(&sequence).copied().flatten() {
                if self.frames.contains_key(&selected) && sequence - selected < 63 {
                    base_sequence = Some(selected);
                }
            } else if let Some(&requested_byte) = requested.as_ref() {
                for sequence_key in self.frames.keys() {
                    if (*sequence_key & 255) == requested_byte
                        && *sequence_key < sequence
                        && base_sequence.is_none_or(|base| *sequence_key > base)
                    {
                        base_sequence = Some(*sequence_key);
                    }
                }
            }
        }
        let mut states: BTreeMap<i32, QwEntityState> = base_sequence
            .and_then(|base| self.frames.get(&base).cloned())
            .unwrap_or_default();
        let invalid = delta && base_sequence.is_none();
        let mut previous_number = 0;
        loop {
            let word = reader.short() as u32 as u16;
            if reader.badread {
                return Err("Truncated message".to_string());
            }
            if word == 0 {
                break;
            }
            let header = read_delta_entity_header(reader, word)?;
            if header.number <= previous_number && header.number != 0 {
                return Err("Unsorted packet entities".to_string());
            }
            previous_number = header.number;
            if header.remove {
                if !delta {
                    return Err("Removal in full packet entities".to_string());
                }
                states.remove(&header.number);
                continue;
            }
            let base = states
                .get(&header.number)
                .cloned()
                .or_else(|| self.baselines.get(&header.number).cloned())
                .unwrap_or_default();
            let state = read_delta_entity(reader, &base, &header, flags);
            states.insert(header.number, state);
        }
        if states.len() > max_packet_entities {
            return Err("Packet entities overflow".to_string());
        }
        if invalid {
            return Err("invalid-delta".to_string());
        }
        self.frames.insert(sequence, states.clone());
        self.frames.retain(|seq, _| *seq > sequence - 64);
        Ok(states)
    }
}

/// Default packet-entity cap.
pub fn qw_max_packet_entities() -> usize {
    MAX_PACKET_ENTITIES
}

#[cfg(test)]
mod qw_entities_reader_tests {
    use super::*;
    use crate::qw_delta::write_delta_entity;

    fn state(number: i32, modelindex: i32) -> QwEntityState {
        let mut state = QwEntityState::default();
        state.number = number;
        state.modelindex = modelindex;
        state
    }

    #[test]
    fn full_frame() {
        let states = vec![state(1, 42), state(2, 99)];
        let mut buf = crate::coord::SizeBuf::new(256);
        buf.write_byte(47);
        for state in &states {
            assert!(write_delta_entity(&mut buf, &QwEntityState::default(), state, true, 0));
        }
        crate::qw_delta::write_packet_entities_end(&mut buf);
        let mut store = QwFrameStore::new();
        store.record_baseline(state(1, 0));
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let merged = store.read_entities(&mut reader, 10, false, 0, MAX_PACKET_ENTITIES).unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[&2].modelindex, 99);
    }
}
