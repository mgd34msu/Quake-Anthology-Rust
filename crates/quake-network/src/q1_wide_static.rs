// SPDX-License-Identifier: GPL-2.0-or-later
//! Wide static writers.
//! Port of `writeStatic` and `writeStaticSound` in
//! `src/network/q1/codecs/wide.ts`: spawnstatic2 with large
//! model/frame/alpha/(RMQ scale) bits, and the large-sound
//! static-sound variant.

use crate::coord::SizeBuf;
use crate::prfl::{write_angle_flags, write_coord_flags};
use crate::q1_constants::{
    B_ALPHA, B_LARGEFRAME, B_LARGEMODEL, B_SCALE, ENTALPHA_DEFAULT, ENTSCALE_DEFAULT,
};

/// Static entity state.
#[derive(Clone, Debug, PartialEq)]
pub struct StaticEntity {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub alpha: i32,
    pub scale: f64,
}

/// `writeStatic`.
pub fn write_wide_static(buf: &mut SizeBuf, state: &StaticEntity, flags: i32, is_rmq: bool) {
    let mut bits: i32 = 0;
    if state.modelindex & 0xff00 != 0 {
        bits |= B_LARGEMODEL;
    }
    if state.frame & 0xff00 != 0 {
        bits |= B_LARGEFRAME;
    }
    if state.alpha != ENTALPHA_DEFAULT {
        bits |= B_ALPHA;
    }
    if is_rmq && state.scale != ENTSCALE_DEFAULT {
        bits |= B_SCALE;
    }
    if bits != 0 {
        buf.write_byte(43);
        buf.write_byte(bits as u8);
    } else {
        buf.write_byte(20);
    }
    if bits & B_LARGEMODEL != 0 {
        buf.write_short(state.modelindex as i16);
    } else {
        buf.write_byte(state.modelindex as u8);
    }
    if bits & B_LARGEFRAME != 0 {
        buf.write_short(state.frame as i16);
    } else {
        buf.write_byte(state.frame as u8);
    }
    buf.write_byte(state.colormap as u8);
    buf.write_byte(state.skin as u8);
    for i in 0..3 {
        write_coord_flags(buf, state.origin[i], flags);
        write_angle_flags(buf, state.angles[i], flags);
    }
    if bits & B_ALPHA != 0 {
        buf.write_byte(state.alpha as u8);
    }
    if bits & B_SCALE != 0 {
        buf.write_byte(state.scale as u8);
    }
}

/// `writeStaticSound`.
pub fn write_wide_static_sound(
    buf: &mut SizeBuf,
    origin: [f64; 3],
    sound_num: i32,
    volume: f64,
    attenuation: f64,
    flags: i32,
) {
    let large = sound_num > 255;
    buf.write_byte(if large { 44 } else { 29 });
    for value in origin {
        write_coord_flags(buf, value, flags);
    }
    if large {
        buf.write_short(sound_num as i16);
    } else {
        buf.write_byte(sound_num as u8);
    }
    buf.write_byte((volume * 255.0) as u8);
    buf.write_byte((attenuation * 64.0) as u8);
}
