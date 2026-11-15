// SPDX-License-Identifier: GPL-2.0-or-later
//! PRFL coord/angle primitives.
//! Port of the flagged readers/writers in
//! `src/network/q1/message.ts`: `MSG_WriteCoordFlags`,
//! `MSG_WriteAngleFlags`, `CoordFlags`, `AngleFlags`,
//! `MSG_WriteAngle16`, and `readMoveAngle16`.

use crate::coord::{MessageReader, SizeBuf};
use crate::q1_constants::{
    PRFL_24BITCOORD, PRFL_FLOATANGLE, PRFL_FLOATCOORD, PRFL_INT32COORD, PRFL_SHORTANGLE, q_rint,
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

#[cfg(test)]
mod prfl_tests {
    use super::*;

    #[test]
    fn coords() {
        let mut buf = SizeBuf::new(64);
        write_coord_flags(&mut buf, 1.5, 0);
        write_coord_flags(&mut buf, 2.25, PRFL_FLOATCOORD);
        write_coord_flags(&mut buf, 3.5, PRFL_INT32COORD);
        write_coord_flags(&mut buf, 0.5, PRFL_24BITCOORD);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        assert_eq!(read_coord_flags(&mut reader, 0), 1.5);
        assert_eq!(read_coord_flags(&mut reader, PRFL_FLOATCOORD), 2.25);
        assert_eq!(read_coord_flags(&mut reader, PRFL_INT32COORD), 3.5);
        let v = read_coord_flags(&mut reader, PRFL_24BITCOORD);
        assert!((v - 0.5).abs() < 0.06);
    }

    #[test]
    fn angles() {
        let mut buf = SizeBuf::new(64);
        write_angle_flags(&mut buf, 90.0, 0);
        write_angle_flags(&mut buf, 45.0, PRFL_SHORTANGLE);
        write_angle_flags(&mut buf, 10.0, PRFL_FLOATANGLE);
        write_angle16(&mut buf, 180.0, 0);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        assert_eq!(read_angle_flags(&mut reader, 0), 90.0);
        assert_eq!(read_angle_flags(&mut reader, PRFL_SHORTANGLE), 45.0);
        assert_eq!(read_angle_flags(&mut reader, PRFL_FLOATANGLE), 10.0);
        assert_eq!(read_move_angle16(&mut reader, 0), 179.9945068359375);
        let mut buf = SizeBuf::new(8);
        write_coord(&mut buf, 1.25);
        write_angle(&mut buf, 90.0);
        assert_eq!(buf.offset, 3);
    }
}
