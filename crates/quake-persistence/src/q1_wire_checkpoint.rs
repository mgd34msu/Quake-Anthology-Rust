// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 wire-entity save checkpoints.
//! Port of `src/network/q1/decoder-checkpoint.ts`: capture and
//! restore of Q1 (`EntityStateT`) and QW (`QwEntityStateT`)
//! wire entities through the save reader. This module stays
//! in quake-persistence because `SaveReader` lives here; the
//! wire types are redeclared minimally (no quake-network
//! dependency).

use serde_json::{json, Value};

use crate::save_value::{SaveFormatError, SaveReader};

/// Q1 wire entity (minimal mirror of the network type).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q1WireEntity {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i64,
    pub frame: i64,
    pub colormap: i64,
    pub skin: i64,
    pub alpha: i64,
    pub scale: i64,
    pub effects: i64,
}

/// QW wire entity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QwWireEntity {
    pub classic: Q1WireEntity,
    pub number: i64,
    pub flags: i64,
}

/// `captureWireEntity`.
pub fn capture_wire_entity(state: &Q1WireEntity) -> Value {
    json!({
        "origin": state.origin,
        "angles": state.angles,
        "modelindex": state.modelindex,
        "frame": state.frame,
        "colormap": state.colormap,
        "skin": state.skin,
        "alpha": state.alpha,
        "scale": state.scale,
        "effects": state.effects,
    })
}

/// `captureQwWireEntity`.
pub fn capture_qw_wire_entity(state: &QwWireEntity) -> Value {
    let mut value = capture_wire_entity(&state.classic);
    value["number"] = json!(state.number);
    value["flags"] = json!(state.flags);
    value
}

fn vector(reader: SaveReader<'_>) -> Result<[f64; 3], SaveFormatError> {
    let values: Vec<f64> = reader.list(|item| item.number())?;
    if values.len() != 3 {
        return reader.fail("expected a three component vector");
    }
    Ok([values[0], values[1], values[2]])
}

fn restore_fields(reader: &SaveReader<'_>) -> Result<Q1WireEntity, SaveFormatError> {
    Ok(Q1WireEntity {
        origin: vector(reader.field("origin")?)?,
        angles: vector(reader.field("angles")?)?,
        modelindex: reader.field("modelindex")?.integer(0)?,
        frame: reader.field("frame")?.integer(0)?,
        colormap: reader.field("colormap")?.integer(0)?,
        skin: reader.field("skin")?.integer(i64::MIN)?,
        alpha: reader.field("alpha")?.integer(0)?,
        scale: reader.field("scale")?.integer(0)?,
        effects: reader.field("effects")?.integer(i64::MIN)?,
    })
}

/// `readNqWireEntity`.
pub fn read_nq_wire_entity(reader: SaveReader<'_>) -> Result<Q1WireEntity, SaveFormatError> {
    restore_fields(&reader)
}

/// `readQwWireEntity`.
pub fn read_qw_wire_entity(reader: SaveReader<'_>) -> Result<QwWireEntity, SaveFormatError> {
    let classic = restore_fields(&reader)?;
    Ok(QwWireEntity {
        classic,
        number: reader.field("number")?.integer(0)?,
        flags: reader.field("flags")?.integer(i64::MIN)?,
    })
}

#[cfg(test)]
mod q1_wire_checkpoint_tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let entity = Q1WireEntity {
            origin: [1.0, 2.0, 3.0],
            angles: [90.0, 0.0, 180.0],
            modelindex: 5,
            frame: 42,
            colormap: 1,
            skin: 7,
            alpha: 0,
            scale: 16,
            effects: 3,
        };
        let value = capture_wire_entity(&entity);
        let back = read_nq_wire_entity(SaveReader::new(&value)).unwrap();
        assert_eq!(back, entity);
        let qw = QwWireEntity {
            classic: entity.clone(),
            number: 9,
            flags: 8,
        };
        let value = capture_qw_wire_entity(&qw);
        let back = read_qw_wire_entity(SaveReader::new(&value)).unwrap();
        assert_eq!(back, qw);
        // Bad vectors rejected.
        let bad = json!({"origin": [1.0, 2.0], "angles": [0.0, 0.0, 0.0], "modelindex": 0, "frame": 0, "colormap": 0, "skin": 0, "alpha": 0, "scale": 16, "effects": 0});
        assert!(read_nq_wire_entity(SaveReader::new(&bad)).is_err());
    }
}
