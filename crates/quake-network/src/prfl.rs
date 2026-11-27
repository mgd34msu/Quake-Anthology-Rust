// SPDX-License-Identifier: GPL-2.0-or-later
//! PRFL coord/angle primitives.
//! Port of the flagged readers/writers in
//! `src/network/q1/message.ts`: `MSG_WriteCoordFlags`,
//! `MSG_WriteAngleFlags`, `CoordFlags`, `AngleFlags`,
//! `MSG_WriteAngle16`, and `readMoveAngle16`.

use crate::coord::{MessageReader, SizeBuf};
use crate::q1_constants::{
    q_rint, PRFL_24BITCOORD, PRFL_FLOATANGLE, PRFL_FLOATCOORD, PRFL_INT32COORD, PRFL_SHORTANGLE,
};

/// `MSG_WriteCoordFlags`: float/int32/24bit/short coord.
pub fn write_coord_flags(buf: &mut SizeBuf, value: f64, flags: i32) {
    if flags & PRFL_FLOATCOORD != 0 {
        buf.write_float(value as f32);
    } else if flags & PRFL_INT32COORD != 0 {
        buf.write_long(q_rint(value * 16.0) as i32);
    } else if flags & PRFL_24BITCOORD != 0 {
        buf.write_short(value as i16);
        buf.write_byte(((value * 255.0).trunc() as i64 % 255) as u8);
    } else {
        buf.write_short(q_rint(value * 8.0) as i16);
    }
}

/// `MSG_WriteAngleFlags`: float/short/byte angle.
pub fn write_angle_flags(buf: &mut SizeBuf, value: f64, flags: i32) {
    if flags & PRFL_FLOATANGLE != 0 {
        buf.write_float(value as f32);
    } else if flags & PRFL_SHORTANGLE != 0 {
        buf.write_short(q_rint(value * 65536.0 / 360.0) as i16);
    } else {
        buf.write_byte(q_rint(value * 256.0 / 360.0) as u8);
    }
}

/// `CoordFlags`.
pub fn read_coord_flags(reader: &mut MessageReader<'_>, flags: i32) -> f64 {
    if flags & PRFL_FLOATCOORD != 0 {
        reader.float() as f64
    } else if flags & PRFL_INT32COORD != 0 {
        reader.long() as f64 / 16.0
    } else if flags & PRFL_24BITCOORD != 0 {
        reader.short() as f64 + reader.byte() as f64 / 255.0
    } else {
        reader.coord() as f64
    }
}

/// `AngleFlags`.
pub fn read_angle_flags(reader: &mut MessageReader<'_>, flags: i32) -> f64 {
    if flags & PRFL_FLOATANGLE != 0 {
        reader.float() as f64
    } else if flags & PRFL_SHORTANGLE != 0 {
        reader.short() as f64 * 360.0 / 65536.0
    } else {
        reader.angle() as f64
    }
}

/// `MSG_WriteAngle16`.
pub fn write_angle16(buf: &mut SizeBuf, value: f64, flags: i32) {
    if flags & PRFL_FLOATANGLE != 0 {
        buf.write_float(value as f32);
    } else {
        buf.write_short(q_rint(value * 65536.0 / 360.0) as i16);
    }
}

/// `readMoveAngle16`.
pub fn read_move_angle16(reader: &mut MessageReader<'_>, flags: i32) -> f64 {
    if flags & PRFL_FLOATANGLE != 0 {
        reader.float() as f64
    } else {
        reader.short() as f64 * 360.0 / 65536.0
    }
}

/// `MSG_WriteCoord` (short eighth).
pub fn write_coord(buf: &mut SizeBuf, value: f64) {
    buf.write_short((value * 8.0).trunc() as i16);
}

/// `MSG_WriteAngle` (byte 256ths).
pub fn write_angle(buf: &mut SizeBuf, value: f64) {
    buf.write_byte(((value.trunc() as i64) * 256 / 360) as u8);
}
