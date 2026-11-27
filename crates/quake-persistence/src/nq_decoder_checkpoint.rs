// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake decoder checkpoints.
//! Port of `NetQuakeDecoder.capture`/`restore` in
//! `src/network/q1/netquake.ts`: protocol version/flags,
//! time, and baselines with duplicate rejection.

use serde_json::{json, Value};

use crate::q1_wire_checkpoint::{capture_wire_entity, read_nq_wire_entity, Q1WireEntity};
use crate::save_value::{SaveFormatError, SaveReader};

/// Decoder checkpoint state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NqDecoderState {
    pub version: i64,
    pub flags: i64,
    pub time_seconds: f64,
    pub baselines: Vec<(i64, Q1WireEntity)>,
}

/// `NetQuakeDecoder.capture`.
pub fn capture_nq_decoder(state: &NqDecoderState) -> Value {
    json!({
        "version": state.version,
        "flags": state.flags,
        "timeSeconds": state.time_seconds,
        "baselines": state.baselines.iter().map(|(slot, entity)| json!({
            "slot": slot,
            "state": capture_wire_entity(entity),
        })).collect::<Vec<_>>(),
    })
}

/// `NetQuakeDecoder.restore`.
pub fn restore_nq_decoder(value: &Value) -> Result<NqDecoderState, SaveFormatError> {
    let reader = SaveReader::with_path(value, "netquake.decoder");
    let mut state = NqDecoderState {
        version: reader.field("version")?.integer(0)?,
        flags: reader.field("flags")?.integer(0)?,
        time_seconds: reader.field("timeSeconds")?.number()?,
        baselines: Vec::new(),
    };
    for entry in reader.field("baselines")?.list(|item| {
        Ok((
            item.field("slot")?.integer(0)?,
            read_nq_wire_entity(item.field("state")?)?,
        ))
    })? {
        if state.baselines.iter().any(|(slot, _)| *slot == entry.0) {
            return reader.fail("duplicate baseline");
        }
        state.baselines.push(entry);
    }
    Ok(state)
}
