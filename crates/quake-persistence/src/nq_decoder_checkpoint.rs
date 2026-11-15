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
    for entry in reader
        .field("baselines")?
        .list(|item| Ok((item.field("slot")?.integer(0)?, read_nq_wire_entity(item.field("state")?)?)))?
    {
        if state.baselines.iter().any(|(slot, _)| *slot == entry.0) {
            return reader.fail("duplicate baseline");
        }
        state.baselines.push(entry);
    }
    Ok(state)
}

#[cfg(test)]
mod nq_decoder_checkpoint_tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let entity = Q1WireEntity {
            origin: [1.0, 2.0, 3.0],
            angles: [0.0, 0.0, 0.0],
            modelindex: 5,
            frame: 42,
            colormap: 1,
            skin: 7,
            alpha: 0,
            scale: 16,
            effects: 3,
        };
        let state = NqDecoderState {
            version: 15,
            flags: 0,
            time_seconds: 123.5,
            baselines: vec![(4, entity)],
        };
        let value = capture_nq_decoder(&state);
        let back = restore_nq_decoder(&value).unwrap();
        assert_eq!(back, state);
        let mut bad = value.clone();
        let first = bad["baselines"][0].clone();
        bad["baselines"].as_array_mut().unwrap().push(first);
        assert!(restore_nq_decoder(&bad).is_err());
    }
}
