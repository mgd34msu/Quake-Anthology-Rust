// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld remaining writer arms.
//! Port of the set-angle, sound (with profile gates),
//! intermission, download, and model/sound-list arms in
//! `writeQuakeWorldMessage` in
//! `src/network/q1/quakeworld.ts`.

use crate::coord::SizeBuf;

/// `writeQuakeWorldMessage` set-angle arm.
pub fn write_set_angle(buf: &mut SizeBuf, angles: [f64; 3], flags: u32) {
    buf.write_byte(10);
    for angle in angles {
        crate::prfl::write_angle_flags(buf, angle, flags as i32);
    }
}

/// Sound with the QuakeWorld profile's range gate.
pub fn write_qw_sound(
    buf: &mut SizeBuf,
    ent: i32,
    channel: i32,
    index: i32,
    volume: i32,
    attenuation: f64,
    origin: [f64; 3],
    flags: u32,
    max_precache: i32,
) -> Result<(), String> {
    if !(0..1024).contains(&ent) || !(0..8).contains(&channel) || index >= max_precache {
        return Err("Sound exceeds selected QuakeWorld wire".to_string());
    }
    let mut mask = (ent << 3) | channel;
    if volume != 255 {
        mask |= 0x8000;
    }
    if attenuation != 1.0 {
        mask |= 0x4000;
    }
    buf.write_byte(6);
    buf.write_short(mask as i16);
    if mask & 0x8000 != 0 {
        buf.write_byte(volume as u8);
    }
    if mask & 0x4000 != 0 {
        buf.write_byte((attenuation * 64.0) as u8);
    }
    buf.write_byte(index as u8);
    for value in origin {
        crate::prfl::write_coord_flags(buf, value, flags as i32);
    }
    Ok(())
}

/// `writeQuakeWorldMessage` intermission arm.
pub fn write_intermission(buf: &mut SizeBuf, origin: [f64; 3], angles: [f64; 3], flags: u32) {
    buf.write_byte(30);
    for value in origin {
        crate::prfl::write_coord_flags(buf, value, flags as i32);
    }
    for angle in angles {
        crate::prfl::write_angle_flags(buf, angle, flags as i32);
    }
}
