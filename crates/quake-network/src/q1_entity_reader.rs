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
    for (axis, &angle_bit) in angle_bits.iter().enumerate() {
        if bits & (U_ORIGIN1 << axis) != 0 {
            state.origin.set(axis, read_coord_flags(reader, flags));
        }
        if bits & angle_bit != 0 {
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
