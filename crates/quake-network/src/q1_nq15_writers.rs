// SPDX-License-Identifier: GPL-2.0-or-later
//! NQ15 entity/baseline/static/sound writers.
//! Port of the classic-flavor `writeEntityUpdate`,
//! `writeBaseline`, `writeStatic`, `writeStaticSound`,
//! and `writeSound` in
//! `src/network/q1/codecs/nq15.ts`, including the
//! false-on-overflow gates.

use crate::coord::SizeBuf;
use crate::q1_constants::{
    DEFAULT_SOUND_PACKET_ATTENUATION, DEFAULT_SOUND_PACKET_VOLUME, SND_ATTENUATION, SND_VOLUME,
    U_ANGLE1, U_ANGLE2, U_ANGLE3, U_COLORMAP, U_EFFECTS, U_FRAME, U_LONGENTITY, U_MODEL,
    U_MOREBITS, U_NOLERP, U_ORIGIN1, U_SIGNAL, U_SKIN,
};
use crate::q1_wire::EntityState;

/// `writeEntityUpdate` (NQ15 flavor).
pub fn write_nq15_entity_update(
    buf: &mut SizeBuf,
    entity: i32,
    origin: [f64; 3],
    angles: [f64; 3],
    modelindex: i32,
    frame: i32,
    colormap: i32,
    skin: i32,
    effects: i32,
    movetype_step: bool,
    baseline: &EntityState,
) {
    let mut bits: i64 = 0;
    for i in 0..3 {
        let miss = origin[i] - baseline.origin.get(i);
        if miss < -0.1 || miss > 0.1 {
            bits |= (U_ORIGIN1 as i64) << i;
        }
    }
    if angles[0] != baseline.angles.get(0) {
        bits |= U_ANGLE1 as i64;
    }
    if angles[1] != baseline.angles.get(1) {
        bits |= U_ANGLE2 as i64;
    }
    if angles[2] != baseline.angles.get(2) {
        bits |= U_ANGLE3 as i64;
    }
    if movetype_step {
        bits |= U_NOLERP as i64;
    }
    if baseline.colormap != colormap {
        bits |= U_COLORMAP as i64;
    }
    if baseline.skin != skin {
        bits |= U_SKIN as i64;
    }
    if baseline.frame != frame {
        bits |= U_FRAME as i64;
    }
    if baseline.effects != effects {
        bits |= U_EFFECTS as i64;
    }
    if baseline.modelindex != modelindex {
        bits |= U_MODEL as i64;
    }
    if entity >= 256 {
        bits |= U_LONGENTITY as i64;
    }
    if bits >= 256 {
        bits |= U_MOREBITS as i64;
    }
    buf.write_byte((bits as u8) | U_SIGNAL as u8);
    if bits & U_MOREBITS as i64 != 0 {
        buf.write_byte((bits >> 8) as u8);
    }
    if bits & U_LONGENTITY as i64 != 0 {
        buf.write_short(entity as i16);
    } else {
        buf.write_byte(entity as u8);
    }
    if bits & U_MODEL as i64 != 0 {
        buf.write_byte(modelindex as u8);
    }
    if bits & U_FRAME as i64 != 0 {
        buf.write_byte(frame as u8);
    }
    if bits & U_COLORMAP as i64 != 0 {
        buf.write_byte(colormap as u8);
    }
    if bits & U_SKIN as i64 != 0 {
        buf.write_byte(skin as u8);
    }
    if bits & U_EFFECTS as i64 != 0 {
        buf.write_byte(effects as u8);
    }
    if bits & U_ORIGIN1 as i64 != 0 {
        buf.write_coord(origin[0] as f32);
    }
    if bits & U_ANGLE1 as i64 != 0 {
        buf.write_angle(angles[0] as f32);
    }
    if bits & (U_ORIGIN1 as i64) * 2 != 0 {
        buf.write_coord(origin[1] as f32);
    }
    if bits & U_ANGLE2 as i64 != 0 {
        buf.write_angle(angles[1] as f32);
    }
    if bits & (U_ORIGIN1 as i64) * 4 != 0 {
        buf.write_coord(origin[2] as f32);
    }
    if bits & U_ANGLE3 as i64 != 0 {
        buf.write_angle(angles[2] as f32);
    }
}

/// `writeBaseline` (NQ15 flavor).
pub fn write_nq15_baseline(buf: &mut SizeBuf, entnum: i32, baseline: &EntityState) {
    let mut baseline = baseline.clone();
    if baseline.modelindex & 0xff00 != 0 {
        baseline.modelindex = 0;
    }
    if baseline.frame & 0xff00 != 0 {
        baseline.frame = 0;
    }
    baseline.alpha = 0;
    baseline.scale = 16.0;
    buf.write_byte(22);
    buf.write_short(entnum as i16);
    buf.write_byte(baseline.modelindex as u8);
    buf.write_byte(baseline.frame as u8);
    buf.write_byte(baseline.colormap as u8);
    buf.write_byte(baseline.skin as u8);
    for i in 0..3 {
        buf.write_coord(baseline.origin.get(i) as f32);
        buf.write_angle(baseline.angles.get(i) as f32);
    }
}

/// `writeStatic` (NQ15 flavor): false when unrepresentable.
pub fn write_nq15_static(buf: &mut SizeBuf, state: &EntityState) -> bool {
    if state.modelindex & 0xff00 != 0 || state.frame & 0xff00 != 0 {
        return false;
    }
    buf.write_byte(20);
    buf.write_byte(state.modelindex as u8);
    buf.write_byte(state.frame as u8);
    buf.write_byte(state.colormap as u8);
    buf.write_byte(state.skin as u8);
    for i in 0..3 {
        buf.write_coord(state.origin.get(i) as f32);
        buf.write_angle(state.angles.get(i) as f32);
    }
    true
}

/// `writeStaticSound` (NQ15 flavor).
pub fn write_nq15_static_sound(
    buf: &mut SizeBuf,
    origin: [f64; 3],
    sound_num: i32,
    volume: f64,
    attenuation: f64,
) -> bool {
    if sound_num > 255 {
        return false;
    }
    buf.write_byte(29);
    for value in origin {
        buf.write_coord(value as f32);
    }
    buf.write_byte(sound_num as u8);
    buf.write_byte((volume * 255.0) as u8);
    buf.write_byte((attenuation * 64.0) as u8);
    true
}

/// `writeSound` (NQ15 flavor).
pub fn write_nq15_sound(
    buf: &mut SizeBuf,
    ent: i32,
    channel: i32,
    sound_num: i32,
    volume: i32,
    attenuation: f64,
    origin: [f64; 3],
) -> bool {
    if ent >= 8192 || sound_num >= 256 || channel >= 8 {
        return false;
    }
    let mut field_mask: i32 = 0;
    if volume != DEFAULT_SOUND_PACKET_VOLUME {
        field_mask |= SND_VOLUME;
    }
    if attenuation != DEFAULT_SOUND_PACKET_ATTENUATION {
        field_mask |= SND_ATTENUATION;
    }
    buf.write_byte(6);
    buf.write_byte(field_mask as u8);
    if field_mask & SND_VOLUME != 0 {
        buf.write_byte(volume as u8);
    }
    if field_mask & SND_ATTENUATION != 0 {
        buf.write_byte((attenuation * 64.0) as u8);
    }
    buf.write_short(((ent << 3) | channel) as i16);
    buf.write_byte(sound_num as u8);
    for value in origin {
        buf.write_coord(value as f32);
    }
    true
}

#[cfg(test)]
mod q1_nq15_writers_tests {
    use super::*;

    #[test]
    fn entity_update() {
        let baseline = EntityState::default();
        let mut buf = SizeBuf::new(64);
        write_nq15_entity_update(&mut buf, 5, [0.0; 3], [0.0; 3], 0, 0, 0, 0, 0, false, &baseline);
        assert_eq!(buf.offset, 2);
        let mut buf = SizeBuf::new(64);
        write_nq15_entity_update(&mut buf, 300, [8.0, 0.0, 0.0], [0.0; 3], 7, 0, 0, 0, 0, false, &baseline);
        assert!(buf.offset >= 6);
        assert!(buf.data[0] & 2 != 0);
    }

    #[test]
    fn statics_and_sounds() {
        let mut state = EntityState::default();
        state.modelindex = 0x1234;
        assert!(!write_nq15_static(&mut SizeBuf::new(32), &state));
        let mut state = EntityState::default();
        state.modelindex = 5;
        let mut buf = SizeBuf::new(32);
        assert!(write_nq15_static(&mut buf, &state));
        assert_eq!(buf.data[0], 20);
        assert!(!write_nq15_static_sound(&mut SizeBuf::new(32), [0.0; 3], 300, 1.0, 1.0));
        assert!(!write_nq15_sound(&mut SizeBuf::new(32), 8192, 1, 9, 255, 1.0, [0.0; 3]));
        let mut buf = SizeBuf::new(32);
        assert!(write_nq15_sound(&mut buf, 5, 1, 9, 255, 1.0, [0.0; 3]));
        assert_eq!(buf.data[0], 6);
        assert_eq!(buf.data[1], 0);
    }
}
