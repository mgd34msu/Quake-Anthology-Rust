// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX usercmd codec.
//! Pure core of `src/network/q2/codecs/kex-usercmd.ts`: the retail
//! 2023 reader/writer with float angles/movement, optional server
//! frame, and mandatory msec. Transport stays host-side.

use crate::coord::{MessageReader, SizeBuf};

/// Q2 `UsercmdT` (angles as 16-bit shorts).
#[derive(Clone, Debug, PartialEq)]
pub struct Usercmd {
    pub server_frame: i32,
    pub msec: u8,
    pub buttons: u8,
    pub angles: [i16; 3],
    pub forwardmove: f32,
    pub sidemove: f32,
    pub upmove: f32,
    pub impulse: i32,
    pub lightlevel: i32,
}

impl Default for Usercmd {
    fn default() -> Self {
        Self {
            server_frame: 0,
            msec: 0,
            buttons: 0,
            angles: [0; 3],
            forwardmove: 0.0,
            sidemove: 0.0,
            upmove: 0.0,
            impulse: 0,
            lightlevel: 0,
        }
    }
}

/// `ANGLE2SHORT`: `trunc(x * 65536 / 360) & 65535` as an `i16`.
pub fn angle2short(x: f32) -> i16 {
    let value = ((x * 65536.0) / 360.0).trunc() as i32;
    (value & 0xffff) as i16
}

/// `SHORT2ANGLE`: `x * 360 / 65536` as `f32`.
pub fn short2angle(x: i16) -> f32 {
    (x as f32) * (360.0 / 65536.0)
}

fn read_float(reader: &mut MessageReader<'_>) -> f32 {
    reader.float()
}

/// `readKexUsercmd`: decode `to` from the message, inheriting `from`.
pub fn read_kex_usercmd(reader: &mut MessageReader<'_>, from: &Usercmd, to: &mut Usercmd) {
    let bits = reader.byte();
    to.angles = from.angles;
    to.forwardmove = from.forwardmove;
    to.sidemove = from.sidemove;
    to.buttons = from.buttons;
    to.server_frame = from.server_frame;
    to.upmove = 0.0;
    to.impulse = 0;
    for axis in 0..3 {
        if (bits & (1 << axis)) != 0 {
            to.angles[axis] = angle2short(read_float(reader));
        }
    }
    if (bits & 8) != 0 {
        to.forwardmove = read_float(reader);
    }
    if (bits & 16) != 0 {
        to.sidemove = read_float(reader);
    }
    if (bits & 64) != 0 {
        to.buttons = reader.byte();
    }
    if (bits & 128) != 0 {
        to.server_frame = reader.long();
    }
    to.msec = reader.byte();
}

/// `writeKexUsercmd`: encode `to` as a delta from `from`.
pub fn write_kex_usercmd(out: &mut SizeBuf, from: &Usercmd, to: &Usercmd) {
    let mut bits = 0u8;
    for axis in 0..3 {
        if from.angles[axis] != to.angles[axis] {
            bits |= 1 << axis;
        }
    }
    if from.forwardmove != to.forwardmove {
        bits |= 8;
    }
    if from.sidemove != to.sidemove {
        bits |= 16;
    }
    if from.buttons != to.buttons {
        bits |= 64;
    }
    if from.server_frame != to.server_frame {
        bits |= 128;
    }
    out.write_byte(bits);
    for axis in 0..3 {
        if (bits & (1 << axis)) != 0 {
            out.write_float(short2angle(to.angles[axis]));
        }
    }
    if (bits & 8) != 0 {
        out.write_float(to.forwardmove);
    }
    if (bits & 16) != 0 {
        out.write_float(to.sidemove);
    }
    if (bits & 64) != 0 {
        out.write_byte(to.buttons);
    }
    if (bits & 128) != 0 {
        out.write_long(to.server_frame);
    }
    out.write_byte(to.msec);
}
