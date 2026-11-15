// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake entity reader.
//! Port of `NetQuakeDecoder.readEntity` in
//! `src/network/q1/netquake.ts`: U_ bit dispatch over the
//! baseline, extended tail fields, and lerpfinish in
//! absolute server time.

use crate::coord::MessageReader;
use crate::prfl::{read_angle_flags, read_coord_flags};
use crate::q1_constants::{
    U_ANGLE1, U_ANGLE2, U_ANGLE3, U_COLORMAP, U_EFFECTS, U_FRAME, U_LONGENTITY, U_MODEL,
    U_MOREBITS, U_ORIGIN1, U_SKIN, U_STEP,
};
use crate::q1_wide_clientdata::{read_entity_bits, read_entity_update_tail};
use crate::q1_wire::EntityState;

/// Decoded extended entity.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtendedEntity {
    pub number: i32,
    pub state: EntityState,
    pub step: bool,
    pub lerp_finish_seconds: f64,
}

/// `readEntity` in `NetQuakeDecoder`.
pub fn read_entity(
    reader: &mut MessageReader<'_>,
    initial: i32,
    baseline: &EntityState,
    time_seconds: f64,
    flags: i32,
) -> ExtendedEntity {
    let mut bits = initial;
    if bits & U_MOREBITS != 0 {
        bits |= (reader.byte() as i32) << 8;
    }
    bits = read_entity_bits(reader, bits as i64) as i32;
    let number = if bits & U_LONGENTITY != 0 {
        reader.short() as u32 as i32 & 65535
    } else {
        reader.byte() as i32
    };
    let mut state = baseline.clone();
    if bits & U_MODEL != 0 {
        state.modelindex = reader.byte() as i32;
    }
    if bits & U_FRAME != 0 {
        state.frame = reader.byte() as i32;
    }
    if bits & U_COLORMAP != 0 {
        state.colormap = reader.byte() as i32;
    }
    if bits & U_SKIN != 0 {
        state.skin = reader.byte() as i32;
    }
    if bits & U_EFFECTS != 0 {
        state.effects = reader.byte() as i32;
    }
    let angle_bits = [U_ANGLE1, U_ANGLE2, U_ANGLE3];
    for axis in 0..3 {
        if bits & (U_ORIGIN1 << axis) != 0 {
            state.origin.set(axis, read_coord_flags(reader, flags));
        }
        if bits & angle_bits[axis] != 0 {
            state.angles.set(axis, read_angle_flags(reader, flags));
        }
    }
    let tail = read_entity_update_tail(reader, bits as i64);
    if tail.has_alpha {
        state.alpha = tail.alpha;
    }
    if tail.has_scale {
        state.scale = tail.scale as f64;
    }
    if tail.has_frame2 {
        state.frame |= tail.frame_high << 8;
    }
    if tail.has_model2 {
        state.modelindex |= tail.model_high << 8;
    }
    ExtendedEntity {
        number,
        step: bits & U_STEP != 0,
        lerp_finish_seconds: if tail.has_lerpfinish {
            time_seconds + tail.lerpfinish
        } else {
            0.0
        },
        state,
    }
}

#[cfg(test)]
mod q1_entity_reader_tests {
    use super::*;
    use crate::q1_wide_entity::{write_wide_entity_update, WideBaseline};

    #[test]
    fn wide_roundtrip() {
        let baseline = WideBaseline::default();
        let update = crate::q1_wide_entity::WideUpdate {
            origin: [8.0, 0.0, 0.0],
            angles: [90.0, 0.0, 0.0],
            modelindex: 0x1234,
            frame: 42,
            colormap: 1,
            skin: 7,
            effects: 3,
            alpha: 0,
            scale: 16.0,
            movetype_step: false,
            send_interval: false,
            lerpfinish: 0.0,
        };
        let mut buf = crate::coord::SizeBuf::new(64);
        write_wide_entity_update(&mut buf, 5, &update, &baseline, 0);
        let baseline_state = EntityState::default();
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        // The wire initial byte carries the signal bit (0x80); the
        // decoder strips it to form the initial bits (op & 127).
        let initial = reader.byte() as i32 & 0x7f;
        let decoded = read_entity(&mut reader, initial, &baseline_state, 0.0, 0);
        assert_eq!(decoded.number, 5);
        assert_eq!(decoded.state.modelindex, 0x1234);
    }
}
