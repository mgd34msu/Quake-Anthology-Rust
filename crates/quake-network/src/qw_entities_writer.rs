// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld entities writer.
//! Port of `writeQuakeWorldEntities` in
//! `src/network/q1/quakeworld.ts`: full vs delta packet
//! framing, sorted union of entity numbers, removals for
//! dropped entities, and per-entity delta writes against
//! the previous frame's state (or the baseline).

use std::collections::{BTreeMap, BTreeSet};

use crate::coord::SizeBuf;
use crate::qw_constants::MAX_PACKET_ENTITIES;
use crate::qw_delta::QwEntityState;
use crate::qw_delta::{write_delta_entity, write_remove_entity, write_packet_entities_end};

/// `writeQuakeWorldEntities`.
pub fn write_quake_world_entities(
    buf: &mut SizeBuf,
    states: &[QwEntityState],
    baselines: &BTreeMap<i32, QwEntityState>,
    previous: Option<(i32, &[QwEntityState])>,
    flags: u32,
    max_packet_entities: usize,
) -> Result<(), String> {
    if states.len() > max_packet_entities {
        return Err("Too many QuakeWorld packet entities".to_string());
    }
    buf.write_byte(if previous.is_none() { 47 } else { 48 });
    if let Some((sequence, _)) = previous {
        buf.write_byte((sequence & 255) as u8);
    }
    let old: BTreeMap<i32, QwEntityState> = previous
        .map(|(_, states)| {
            states
                .iter()
                .map(|state| (state.number, state.clone()))
                .collect()
        })
        .unwrap_or_default();
    let current: BTreeMap<i32, QwEntityState> = states
        .iter()
        .map(|state| (state.number, state.clone()))
        .collect();
    let numbers: BTreeSet<i32> = old.keys().chain(current.keys()).copied().collect();
    let default_state = QwEntityState::default();
    for number in numbers {
        let Some(state) = current.get(&number) else {
            write_remove_entity(buf, number);
            continue;
        };
        let prior = old.get(&number);
        let from = prior.unwrap_or_else(|| baselines.get(&number).unwrap_or(&default_state));
        if !write_delta_entity(buf, from, state, prior.is_none(), flags) {
            return Err(format!("Entity {number} exceeds QuakeWorld profile"));
        }
    }
    write_packet_entities_end(buf);
    Ok(())
}

#[cfg(test)]
mod qw_entities_writer_tests {
    use super::*;

    fn state(number: i32) -> QwEntityState {
        let mut state = QwEntityState::default();
        state.number = number;
        state.modelindex = 42;
        state
    }

    #[test]
    fn full_and_delta() {
        let states = vec![state(1), state(2)];
        let mut buf = SizeBuf::new(256);
        write_quake_world_entities(&mut buf, &states, &BTreeMap::new(), None, 0, MAX_PACKET_ENTITIES).unwrap();
        assert_eq!(buf.data[0], 47);
        assert!(buf.offset > 4);
        // Delta with a previous frame: removal for 2, delta for 1.
        let mut buf = SizeBuf::new(256);
        write_quake_world_entities(
            &mut buf,
            &[state(1)],
            &BTreeMap::new(),
            Some((77, &states)),
            0,
            MAX_PACKET_ENTITIES,
        )
        .unwrap();
        assert_eq!(buf.data[0], 48);
        assert_eq!(buf.data[1], 77);
        // Overflow rejected.
        let many: Vec<QwEntityState> = (0..(MAX_PACKET_ENTITIES + 1) as i32).map(state).collect();
        assert!(write_quake_world_entities(
            &mut SizeBuf::new(256),
            &many,
            &BTreeMap::new(),
            None,
            0,
            MAX_PACKET_ENTITIES,
        )
        .is_err());
    }
}
