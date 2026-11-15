// SPDX-License-Identifier: GPL-2.0-or-later
//! Wide entity codec.
//! Port of `writeEntityUpdate` and `writeBaseline` in
//! `src/network/q1/codecs/wide.ts`: the full U_ bit dispatch
//! (origin tolerance, alpha/scale, frame2/model2, lerpfinish,
//! extend bits, long entity) and the spawnbaseline2 writer.

use crate::coord::SizeBuf;
use crate::prfl::{write_angle_flags, write_coord_flags};
use crate::q1_constants::{
    q_rint, B_ALPHA, B_LARGEMODEL, B_LARGEFRAME, B_SCALE, ENTALPHA_DEFAULT, ENTSCALE_DEFAULT,
    U_ALPHA, U_ANGLE1, U_ANGLE2, U_ANGLE3, U_COLORMAP, U_EFFECTS, U_EXTEND1, U_EXTEND2, U_FRAME,
    U_FRAME2, U_LERPFINISH, U_LONGENTITY, U_MODEL, U_MODEL2, U_MOREBITS, U_ORIGIN1, U_SCALE,
    U_SIGNAL, U_SKIN, U_STEP,
};

/// Wide update state.
#[derive(Clone, Debug, PartialEq)]
pub struct WideUpdate {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub effects: i32,
    pub alpha: i32,
    pub scale: f64,
    pub movetype_step: bool,
    pub send_interval: bool,
    pub lerpfinish: f64,
}

/// Wide baseline state.
#[derive(Clone, Debug, PartialEq)]
pub struct WideBaseline {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub effects: i32,
    pub alpha: i32,
    pub scale: f64,
}

impl Default for WideBaseline {
    fn default() -> Self {
        Self {
            origin: [0.0; 3],
            angles: [0.0; 3],
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            effects: 0,
            alpha: ENTALPHA_DEFAULT,
            scale: ENTSCALE_DEFAULT,
        }
    }
}

/// `writeEntityUpdate` (wide flavor).
pub fn write_wide_entity_update(
    buf: &mut SizeBuf,
    entity: i32,
    update: &WideUpdate,
    baseline: &WideBaseline,
    flags: i32,
) {
    let mut bits: i64 = 0;
    for i in 0..3 {
        let miss = update.origin[i] - baseline.origin[i];
        if miss < -0.1 || miss > 0.1 {
            bits |= (U_ORIGIN1 as i64) << i;
        }
    }
    if update.angles[0] != baseline.angles[0] {
        bits |= U_ANGLE1 as i64;
    }
    if update.angles[1] != baseline.angles[1] {
        bits |= U_ANGLE2 as i64;
    }
    if update.angles[2] != baseline.angles[2] {
        bits |= U_ANGLE3 as i64;
    }
    if update.movetype_step {
        bits |= U_STEP as i64;
    }
    if baseline.colormap != update.colormap {
        bits |= U_COLORMAP as i64;
    }
    if baseline.skin != update.skin {
        bits |= U_SKIN as i64;
    }
    if baseline.frame != update.frame {
        bits |= U_FRAME as i64;
    }
    if baseline.effects != update.effects {
        bits |= U_EFFECTS as i64;
    }
    if baseline.modelindex != update.modelindex {
        bits |= U_MODEL as i64;
    }
    if baseline.alpha != update.alpha {
        bits |= U_ALPHA as i64;
    }
    if baseline.scale != update.scale {
        bits |= U_SCALE as i64;
    }
    if bits & U_FRAME as i64 != 0 && update.frame & 0xff00 != 0 {
        bits |= U_FRAME2 as i64;
    }
    if bits & U_MODEL as i64 != 0 && update.modelindex & 0xff00 != 0 {
        bits |= U_MODEL2 as i64;
    }
    if update.send_interval {
        bits |= U_LERPFINISH as i64;
    }
    if bits >= 65536 {
        bits |= U_EXTEND1 as i64;
    }
    if bits >= 16777216 {
        bits |= U_EXTEND2 as i64;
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
    if bits & U_EXTEND1 as i64 != 0 {
        buf.write_byte((bits >> 16) as u8);
    }
    if bits & U_EXTEND2 as i64 != 0 {
        buf.write_byte((bits >> 24) as u8);
    }
    if bits & U_LONGENTITY as i64 != 0 {
        buf.write_short(entity as i16);
    } else {
        buf.write_byte(entity as u8);
    }
    if bits & U_MODEL as i64 != 0 {
        buf.write_byte(update.modelindex as u8);
    }
    if bits & U_FRAME as i64 != 0 {
        buf.write_byte(update.frame as u8);
    }
    if bits & U_COLORMAP as i64 != 0 {
        buf.write_byte(update.colormap as u8);
    }
    if bits & U_SKIN as i64 != 0 {
        buf.write_byte(update.skin as u8);
    }
    if bits & U_EFFECTS as i64 != 0 {
        buf.write_byte(update.effects as u8);
    }
    if bits & U_ORIGIN1 as i64 != 0 {
        write_coord_flags(buf, update.origin[0], flags);
    }
    if bits & U_ANGLE1 as i64 != 0 {
        write_angle_flags(buf, update.angles[0], flags);
    }
    if bits & U_ORIGIN1 as i64 * 2 != 0 {
        write_coord_flags(buf, update.origin[1], flags);
    }
    if bits & U_ANGLE2 as i64 != 0 {
        write_angle_flags(buf, update.angles[1], flags);
    }
    if bits & U_ORIGIN1 as i64 * 4 != 0 {
        write_coord_flags(buf, update.origin[2], flags);
    }
    if bits & U_ANGLE3 as i64 != 0 {
        write_angle_flags(buf, update.angles[2], flags);
    }
    if bits & U_ALPHA as i64 != 0 {
        buf.write_byte(update.alpha as u8);
    }
    if bits & U_SCALE as i64 != 0 {
        buf.write_byte(update.scale as u8);
    }
    if bits & U_FRAME2 as i64 != 0 {
        buf.write_byte((update.frame >> 8) as u8);
    }
    if bits & U_MODEL2 as i64 != 0 {
        buf.write_byte((update.modelindex >> 8) as u8);
    }
    if bits & U_LERPFINISH as i64 != 0 {
        buf.write_byte(q_rint(update.lerpfinish * 255.0) as u8);
    }
}

/// `writeBaseline` (wide flavor).
pub fn write_wide_baseline(buf: &mut SizeBuf, entnum: i32, baseline: &WideBaseline, flags: i32) {
    let mut bits: i32 = 0;
    if baseline.modelindex & 0xff00 != 0 {
        bits |= B_LARGEMODEL;
    }
    if baseline.frame & 0xff00 != 0 {
        bits |= B_LARGEFRAME;
    }
    if baseline.alpha != ENTALPHA_DEFAULT {
        bits |= B_ALPHA;
    }
    if baseline.scale != ENTSCALE_DEFAULT {
        bits |= B_SCALE;
    }
    buf.write_byte(if bits != 0 { 42 } else { 22 });
    buf.write_short(entnum as i16);
    if bits != 0 {
        buf.write_byte(bits as u8);
    }
    if bits & B_LARGEMODEL != 0 {
        buf.write_short(baseline.modelindex as i16);
    } else {
        buf.write_byte(baseline.modelindex as u8);
    }
    if bits & B_LARGEFRAME != 0 {
        buf.write_short(baseline.frame as i16);
    } else {
        buf.write_byte(baseline.frame as u8);
    }
    buf.write_byte(baseline.colormap as u8);
    buf.write_byte(baseline.skin as u8);
    for i in 0..3 {
        write_coord_flags(buf, baseline.origin[i], flags);
        write_angle_flags(buf, baseline.angles[i], flags);
    }
    if bits & B_ALPHA != 0 {
        buf.write_byte(baseline.alpha as u8);
    }
    if bits & B_SCALE != 0 {
        buf.write_byte(baseline.scale as u8);
    }
}

#[cfg(test)]
mod q1_wide_entity_tests {
    use super::*;

    fn baseline() -> WideBaseline {
        WideBaseline::default()
    }

    #[test]
    fn updates() {
        let base = baseline();
        let mut update = WideUpdate {
            origin: base.origin,
            angles: base.angles,
            modelindex: base.modelindex,
            frame: base.frame,
            colormap: base.colormap,
            skin: base.skin,
            effects: base.effects,
            alpha: base.alpha,
            scale: base.scale,
            movetype_step: false,
            send_interval: false,
            lerpfinish: 0.0,
        };
        let mut buf = SizeBuf::new(64);
        write_wide_entity_update(&mut buf, 5, &update, &base, 0);
        assert_eq!(buf.offset, 2);
        assert_eq!(buf.data[0], U_SIGNAL as u8);
        update.scale = 32.0;
        let mut buf = SizeBuf::new(64);
        write_wide_entity_update(&mut buf, 300, &update, &base, 0);
        // Long entity short follows the extended bit bytes.
        assert!(buf.offset >= 6);
        update.origin = [1.0, 0.0, 0.0];
        let mut buf = SizeBuf::new(64);
        write_wide_entity_update(&mut buf, 1, &update, &base, 0);
        assert!(buf.data[0] & 2 != 0);
    }

    #[test]
    fn baselines() {
        let mut big = baseline();
        big.modelindex = 0x1234;
        let mut buf = SizeBuf::new(64);
        write_wide_baseline(&mut buf, 9, &big, 0);
        assert_eq!(buf.data[0], 42);
        assert_eq!(&buf.data[4..6], &[0x34, 0x12]);
        let mut small = baseline();
        small.origin = [8.0, 8.0, 8.0];
        let mut buf = SizeBuf::new(64);
        write_wide_baseline(&mut buf, 3, &small, 0);
        assert_eq!(buf.data[0], 22);
        assert_eq!(buf.data[1] as i16 as u16, 3);
    }
}
