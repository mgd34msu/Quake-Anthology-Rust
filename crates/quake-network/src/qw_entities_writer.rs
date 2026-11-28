// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld entities writer.
//! Port of `writeQuakeWorldEntities` in
//! `src/network/q1/quakeworld.ts`: full vs delta packet
//! framing, sorted union of entity numbers, removals for
//! dropped entities, and per-entity delta writes against
//! the previous frame's state (or the baseline).

use std::collections::{BTreeMap, BTreeSet};

use crate::coord::SizeBuf;
use crate::qw_delta::QwEntityState;
use crate::qw_delta::{write_delta_entity, write_packet_entities_end, write_remove_entity};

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
