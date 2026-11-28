// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld decoder checkpoints.
//! Port of `QuakeWorldDecoder.capture`/`restore` in
//! `src/network/q1/quakeworld.ts`: protocol, player model
//! index, baselines, frames, and delta requests through the
//! save reader. The module lives in quake-persistence
//! because `SaveReader` lives there.

use serde_json::{json, Value};

use crate::q1_wire_checkpoint::{capture_qw_wire_entity, read_qw_wire_entity, QwWireEntity};
use crate::save_value::{SaveFormatError, SaveReader};

/// Decoder checkpoint state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QwDecoderState {
    pub version: i64,
    pub flags: i64,
    pub player_model_index: i64,
    pub baselines: Vec<(i64, QwWireEntity)>,
    pub frames: Vec<(i64, Vec<QwWireEntity>)>,
    pub delta_requests: Vec<(i64, Option<i64>)>,
}

/// `QuakeWorldDecoder.capture`.
pub fn capture_qw_decoder(state: &QwDecoderState) -> Value {
    json!({
        "version": state.version,
        "flags": state.flags,
        "playerModelIndex": state.player_model_index,
        "baselines": state.baselines.iter().map(|(slot, entity)| json!({
            "slot": slot,
            "state": capture_qw_wire_entity(entity),
        })).collect::<Vec<_>>(),
        "frames": state.frames.iter().map(|(sequence, entities)| json!({
            "sequence": sequence,
            "states": entities.iter().map(capture_qw_wire_entity).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "deltaRequests": state.delta_requests.iter().map(|(sequence, base)| json!({
            "sequence": sequence,
            "base": base,
        })).collect::<Vec<_>>(),
    })
}

/// `QuakeWorldDecoder.restore`.
pub fn restore_qw_decoder(value: &Value) -> Result<QwDecoderState, SaveFormatError> {
    let reader = SaveReader::with_path(value, "quakeworld.decoder");
    let mut state = QwDecoderState {
        version: reader.field("version")?.integer(0)?,
        flags: reader.field("flags")?.integer(0)?,
        player_model_index: reader.field("playerModelIndex")?.integer(0)?,
        baselines: Vec::new(),
        frames: Vec::new(),
        delta_requests: Vec::new(),
    };
    for entry in reader.field("baselines")?.list(|item| {
        Ok((
            item.field("slot")?.integer(0)?,
            read_qw_wire_entity(item.field("state")?)?,
        ))
    })? {
        if state.baselines.iter().any(|(slot, _)| *slot == entry.0) {
            return reader.fail("duplicate baseline");
        }
        state.baselines.push(entry);
    }
    for entry in reader.field("frames")?.list(|item| {
        Ok((
            item.field("sequence")?.integer(i64::MIN)?,
            item.field("states")?.list(read_qw_wire_entity)?,
        ))
    })? {
        if state
            .frames
            .iter()
            .any(|(sequence, _)| *sequence == entry.0)
        {
            return reader.fail("duplicate frame");
        }
        state.frames.push(entry);
    }
    for entry in reader.field("deltaRequests")?.list(|item| {
        Ok((
            item.field("sequence")?.integer(i64::MIN)?,
            item.field("base")?
                .nullable(|field| field.integer(i64::MIN))?,
        ))
    })? {
        if state
            .delta_requests
            .iter()
            .any(|(sequence, _)| *sequence == entry.0)
        {
            return reader.fail("duplicate delta request");
        }
        state.delta_requests.push(entry);
    }
    Ok(state)
}
