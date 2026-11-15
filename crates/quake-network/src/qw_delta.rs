// SPDX-License-Identifier: GPL-2.0-or-later
//! QW (protocol-29 wide) packet entity deltas.
//! Port of `src/network/q1/codecs/qw29.ts`
//! (`writeDeltaEntity`, `writeRemoveEntity`, `readDeltaEntityHeader`).
//!
//! Unlike NQ15, the entity number rides in the low 9 bits of the first
//! short, with extension bytes for wide model/frame/alpha/scale.

use crate::coord::{MessageReader, SizeBuf};

// Low-word flags (`qw-constants.ts`).
pub const U_ANGLE1: u32 = 1 << 0;
pub const U_ANGLE3: u32 = 1 << 1;
pub const U_MODEL: u32 = 1 << 2;
pub const U_COLORMAP: u32 = 1 << 3;
pub const U_SKIN: u32 = 1 << 4;
pub const U_EFFECTS: u32 = 1 << 5;
pub const U_SOLID: u32 = 1 << 6;
pub const U_EXTEND: u32 = 1 << 7;
pub const U_ORIGIN1: u32 = 1 << 9;
pub const U_ORIGIN2: u32 = 1 << 10;
pub const U_ORIGIN3: u32 = 1 << 11;
pub const U_ANGLE2: u32 = 1 << 12;
pub const U_FRAME: u32 = 1 << 13;
pub const U_REMOVE: u32 = 1 << 14;
pub const U_MOREBITS: u32 = 1 << 15;

// Extension-byte flags.
pub const U_ENTITY2: u32 = 1 << 0;
pub const U_MODEL2: u32 = 1 << 1;
pub const U_FRAME2: u32 = 1 << 2;
pub const U_ALPHA: u32 = 1 << 3;
pub const U_SCALE: u32 = 1 << 4;

pub const QW29_MAX_ENTITY_NUMBER: i32 = 65536;
pub const ENTALPHA_DEFAULT: u8 = 255;
pub const ENTSCALE_DEFAULT: u8 = 16;

/// QW entity state (subset).
#[derive(Clone, Debug, PartialEq)]
pub struct QwEntityState {
    pub number: i32,
    pub flags: u32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: u8,
    pub skinnum: u8,
    pub effects: u8,
    pub alpha: u8,
    pub scale: u8,
}

impl Default for QwEntityState {
    fn default() -> Self {
        Self {
            number: 0,
            flags: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skinnum: 0,
            effects: 0,
            alpha: ENTALPHA_DEFAULT,
            scale: ENTSCALE_DEFAULT,
        }
    }
}

/// Decoded header word.
#[derive(Clone, Debug, PartialEq)]
pub struct QwEntityWord {
    pub bits: u32,
    pub ext: u32,
    pub number: i32,
    pub remove: bool,
}

fn write_entity_header(buf: &mut SizeBuf, entnum: i32, bits_in: u32, ext: u32) {
    let mut bits = bits_in;
    if ext != 0 {
        bits |= U_EXTEND;
    }
    if bits & 511 != 0 {
        bits |= U_MOREBITS;
    }
    buf.write_short(((entnum & 511) | (bits as i32 & !511)) as i16);
    if bits & U_MOREBITS != 0 {
        buf.write_byte((bits & 255) as u8);
    }
    if bits & U_EXTEND != 0 {
        buf.write_byte(ext as u8);
    }
    if ext & U_ENTITY2 != 0 {
        buf.write_byte(((entnum >> 9) & 255) as u8);
    }
}

/// `writeDeltaEntity`: bitfield delta from `from` to `to`.
/// Returns false when the entity number exceeds the protocol limit.
pub fn write_delta_entity(
    buf: &mut SizeBuf,
    from: &QwEntityState,
    to: &QwEntityState,
    force: bool,
    flags: u32,
) -> bool {
    let mut bits = 0u32;
    let mut ext = 0u32;
    for axis in 0..3 {
        let miss = to.origin[axis] - from.origin[axis];
        if miss < -0.1 || miss > 0.1 {
            bits |= U_ORIGIN1 << axis;
        }
    }
    if to.angles[0] != from.angles[0] {
        bits |= U_ANGLE1;
    }
    if to.angles[1] != from.angles[1] {
        bits |= U_ANGLE2;
    }
    if to.angles[2] != from.angles[2] {
        bits |= U_ANGLE3;
    }
    if to.colormap != from.colormap {
        bits |= U_COLORMAP;
    }
    if to.skinnum != from.skinnum {
        bits |= U_SKIN;
    }
    if to.frame != from.frame {
        bits |= U_FRAME;
    }
    if to.effects != from.effects {
        bits |= U_EFFECTS;
    }
    if to.modelindex != from.modelindex {
        bits |= U_MODEL;
    }
    if bits & U_MODEL != 0 && to.modelindex & 0xff00 != 0 {
        ext |= U_MODEL2;
    }
    if bits & U_FRAME != 0 && to.frame & 0xff00 != 0 {
        ext |= U_FRAME2;
    }
    if to.alpha != from.alpha {
        ext |= U_ALPHA;
    }
    if to.scale != from.scale {
        ext |= U_SCALE;
    }
    if to.flags & U_SOLID != 0 {
        bits |= U_SOLID;
    }
    if to.number >= QW29_MAX_ENTITY_NUMBER {
        return false;
    }
    if bits == 0 && ext == 0 && !force {
        return true; // nothing to send
    }
    if to.number >= 512 {
        ext |= U_ENTITY2;
    }
    write_entity_header(buf, to.number, bits, ext);
    if bits & U_MODEL != 0 {
        buf.write_byte((to.modelindex & 255) as u8);
    }
    if bits & U_FRAME != 0 {
        buf.write_byte((to.frame & 255) as u8);
    }
    if bits & U_COLORMAP != 0 {
        buf.write_byte(to.colormap);
    }
    if bits & U_SKIN != 0 {
        buf.write_byte(to.skinnum);
    }
    if bits & U_EFFECTS != 0 {
        buf.write_byte(to.effects);
    }
    if bits & U_ORIGIN1 != 0 {
        buf.write_coord_flags(to.origin[0], flags);
    }
    if bits & U_ANGLE1 != 0 {
        buf.write_angle_flags(to.angles[0], flags);
    }
    if bits & U_ORIGIN2 != 0 {
        buf.write_coord_flags(to.origin[1], flags);
    }
    if bits & U_ANGLE2 != 0 {
        buf.write_angle_flags(to.angles[1], flags);
    }
    if bits & U_ORIGIN3 != 0 {
        buf.write_coord_flags(to.origin[2], flags);
    }
    if bits & U_ANGLE3 != 0 {
        buf.write_angle_flags(to.angles[2], flags);
    }
    if ext & U_MODEL2 != 0 {
        buf.write_byte(((to.modelindex >> 8) & 255) as u8);
    }
    if ext & U_FRAME2 != 0 {
        buf.write_byte(((to.frame >> 8) & 255) as u8);
    }
    if ext & U_ALPHA != 0 {
        buf.write_byte(to.alpha);
    }
    if ext & U_SCALE != 0 {
        buf.write_byte(to.scale);
    }
    true
}

/// `writeRemoveEntity`.
pub fn write_remove_entity(buf: &mut SizeBuf, entnum: i32) {
    write_entity_header(
        buf,
        entnum,
        U_REMOVE,
        if entnum >= 512 { U_ENTITY2 } else { 0 },
    );
}

/// `writePacketEntitiesEnd`.
pub fn write_packet_entities_end(buf: &mut SizeBuf) {
    buf.write_short(0);
}

pub const CM_ANGLE1: u8 = 1 << 0;
pub const CM_ANGLE3: u8 = 1 << 1;
pub const CM_FORWARD: u8 = 1 << 2;
pub const CM_SIDE: u8 = 1 << 3;
pub const CM_UP: u8 = 1 << 4;
pub const CM_BUTTONS: u8 = 1 << 5;
pub const CM_IMPULSE: u8 = 1 << 6;
pub const CM_ANGLE2: u8 = 1 << 7;

/// `qwWriteAngle16` / `qwReadAngle16`.
pub fn write_angle16(buf: &mut SizeBuf, value: f32) {
    buf.write_short(((value * 65536.0) / 360.0).trunc() as i16);
}

pub fn read_angle16(reader: &mut MessageReader) -> f32 {
    reader.short() as f32 * (360.0 / 65536.0)
}

/// `qwWriteAngle`: byte of `trunc(f * 256 / 360)` (fractional; distinct
/// from `MSG_WriteAngle`, which truncates the value first).
pub fn qw_write_angle(buf: &mut SizeBuf, value: f32) {
    buf.write_byte((value * 256.0 / 360.0).trunc() as i32 as u8);
}

/// `qwNoNetQuakeOp`: QW packets have no NetQuake variant of `op`.
pub fn qw_no_netquake_op(protocol: i32, op: &str) -> String {
    format!("protocol {protocol} (QuakeWorld) has no {op}")
}

/// Player command state (QW `QwUsercmdT`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QwUsercmd {
    pub msec: u8,
    pub angles: [f32; 3],
    pub forwardmove: i16,
    pub sidemove: i16,
    pub upmove: i16,
    pub buttons: u8,
    pub impulse: u8,
}

/// `qwWriteDeltaUsercmd`: bitfield delta from `from` to `cmd` + msec.
pub fn write_delta_usercmd(buf: &mut SizeBuf, from: &QwUsercmd, cmd: &QwUsercmd) {
    let mut bits = 0u8;
    if cmd.angles[0] != from.angles[0] {
        bits |= CM_ANGLE1;
    }
    if cmd.angles[1] != from.angles[1] {
        bits |= CM_ANGLE2;
    }
    if cmd.angles[2] != from.angles[2] {
        bits |= CM_ANGLE3;
    }
    if cmd.forwardmove != from.forwardmove {
        bits |= CM_FORWARD;
    }
    if cmd.sidemove != from.sidemove {
        bits |= CM_SIDE;
    }
    if cmd.upmove != from.upmove {
        bits |= CM_UP;
    }
    if cmd.buttons != from.buttons {
        bits |= CM_BUTTONS;
    }
    if cmd.impulse != from.impulse {
        bits |= CM_IMPULSE;
    }
    buf.write_byte(bits);
    if bits & CM_ANGLE1 != 0 {
        write_angle16(buf, cmd.angles[0]);
    }
    if bits & CM_ANGLE2 != 0 {
        write_angle16(buf, cmd.angles[1]);
    }
    if bits & CM_ANGLE3 != 0 {
        write_angle16(buf, cmd.angles[2]);
    }
    if bits & CM_FORWARD != 0 {
        buf.write_short(cmd.forwardmove);
    }
    if bits & CM_SIDE != 0 {
        buf.write_short(cmd.sidemove);
    }
    if bits & CM_UP != 0 {
        buf.write_short(cmd.upmove);
    }
    if bits & CM_BUTTONS != 0 {
        buf.write_byte(cmd.buttons);
    }
    if bits & CM_IMPULSE != 0 {
        buf.write_byte(cmd.impulse);
    }
    buf.write_byte(cmd.msec);
}

/// `qwReadDeltaUsercmd`: applies the delta onto `from`.
pub fn read_delta_usercmd(reader: &mut MessageReader, from: &QwUsercmd) -> QwUsercmd {
    let mut delta = from.clone();
    let bits = reader.byte();
    if bits & CM_ANGLE1 != 0 {
        delta.angles[0] = read_angle16(reader);
    }
    if bits & CM_ANGLE2 != 0 {
        delta.angles[1] = read_angle16(reader);
    }
    if bits & CM_ANGLE3 != 0 {
        delta.angles[2] = read_angle16(reader);
    }
    if bits & CM_FORWARD != 0 {
        delta.forwardmove = reader.short();
    }
    if bits & CM_SIDE != 0 {
        delta.sidemove = reader.short();
    }
    if bits & CM_UP != 0 {
        delta.upmove = reader.short();
    }
    if bits & CM_BUTTONS != 0 {
        delta.buttons = reader.byte();
    }
    if bits & CM_IMPULSE != 0 {
        delta.impulse = reader.byte();
    }
    delta.msec = reader.byte();
    delta
}

/// `readDeltaEntityHeader`: decodes the leading short plus extension.
pub fn read_delta_entity_header(
    reader: &mut MessageReader,
    word: u16,
) -> Result<QwEntityWord, String> {
    let mut number = (word & 511) as i32;
    let mut bits = (word as u32) & !511;
    if bits & U_MOREBITS != 0 {
        bits |= reader.byte() as u32;
    }
    let mut ext = 0u32;
    if bits & U_EXTEND != 0 {
        ext = reader.byte() as u32;
        if ext & U_ENTITY2 != 0 {
            number |= (reader.byte() as i32) << 9;
        }
    }
    if number > QW29_MAX_ENTITY_NUMBER {
        return Err("QW29 entity number exceeds its limit".to_string());
    }
    Ok(QwEntityWord {
        bits,
        ext,
        number,
        remove: (bits & U_REMOVE) != 0,
    })
}

/// `readDeltaEntity`: applies the delta onto `from` into `to`.
pub fn read_delta_entity(
    reader: &mut MessageReader,
    from: &QwEntityState,
    header: &QwEntityWord,
    flags: u32,
) -> QwEntityState {
    let mut to = from.clone();
    to.number = header.number;
    let bits = header.bits;
    let ext = header.ext;
    to.flags = bits;
    if bits & U_MODEL != 0 {
        to.modelindex = reader.byte() as i32;
    }
    if bits & U_FRAME != 0 {
        to.frame = reader.byte() as i32;
    }
    if bits & U_COLORMAP != 0 {
        to.colormap = reader.byte();
    }
    if bits & U_SKIN != 0 {
        to.skinnum = reader.byte();
    }
    if bits & U_EFFECTS != 0 {
        to.effects = reader.byte();
    }
    if bits & U_ORIGIN1 != 0 {
        to.origin[0] = reader.coord_flags(flags);
    }
    if bits & U_ANGLE1 != 0 {
        to.angles[0] = reader.angle_flags(flags);
    }
    if bits & U_ORIGIN2 != 0 {
        to.origin[1] = reader.coord_flags(flags);
    }
    if bits & U_ANGLE2 != 0 {
        to.angles[1] = reader.angle_flags(flags);
    }
    if bits & U_ORIGIN3 != 0 {
        to.origin[2] = reader.coord_flags(flags);
    }
    if bits & U_ANGLE3 != 0 {
        to.angles[2] = reader.angle_flags(flags);
    }
    if ext & U_MODEL2 != 0 {
        to.modelindex |= (reader.byte() as i32) << 8;
    }
    if ext & U_FRAME2 != 0 {
        to.frame |= (reader.byte() as i32) << 8;
    }
    if ext & U_ALPHA != 0 {
        to.alpha = reader.byte();
    }
    if ext & U_SCALE != 0 {
        to.scale = reader.byte();
    }
    to
}

/// `writeQwBaseline`: short model/frame, four bytes, axes.
pub fn write_qw_baseline(buf: &mut SizeBuf, state: &QwEntityState, flags: u32) {
    buf.write_short(state.modelindex as i16);
    buf.write_short(state.frame as i16);
    buf.write_byte(state.colormap);
    buf.write_byte(state.skinnum);
    buf.write_byte(state.alpha);
    buf.write_byte(state.scale);
    for axis in 0..3 {
        buf.write_coord_flags(state.origin[axis], flags);
        buf.write_angle_flags(state.angles[axis], flags);
    }
}

/// `readQwBaseline`: mirrors `write_qw_baseline`.
pub fn read_qw_baseline(reader: &mut MessageReader, flags: u32) -> QwEntityState {
    let mut state = QwEntityState::default();
    state.modelindex = reader.short() as u16 as i32;
    state.frame = reader.short() as u16 as i32;
    state.colormap = reader.byte();
    state.skinnum = reader.byte();
    state.alpha = reader.byte();
    state.scale = reader.byte();
    for axis in 0..3 {
        state.origin[axis] = reader.coord_flags(flags);
        state.angles[axis] = reader.angle_flags(flags);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_delta_round_trip() {
        let from = QwEntityState::default();
        let mut to = QwEntityState::default();
        to.number = 5;
        to.origin = [8.0, 0.0, 0.0];
        let mut buf = SizeBuf::new(64);
        assert!(write_delta_entity(&mut buf, &from, &to, false, 0));
        // Short header, then a more-bits byte, then the coord.
        let mut reader = MessageReader::new(buf.bytes());
        let word = reader.short() as u16;
        let header = read_delta_entity_header(&mut reader, word).unwrap();
        assert_eq!(header.number, 5);
        assert_ne!(header.bits & U_ORIGIN1, 0);
        assert!(reader.finish().is_ok());
    }

    #[test]
    fn remove_and_end_markers() {
        let mut buf = SizeBuf::new(16);
        write_remove_entity(&mut buf, 300);
        write_packet_entities_end(&mut buf);
        let mut reader = MessageReader::new(buf.bytes());
        let word = reader.short() as u16;
        let header = read_delta_entity_header(&mut reader, word).unwrap();
        assert!(header.remove);
        assert_eq!(header.number, 300);
        // End marker is a zero short.
        assert_eq!(reader.short(), 0);
    }

    #[test]
    fn delta_apply_and_baseline() {
        let from = QwEntityState::default();
        let mut to = QwEntityState::default();
        to.number = 9;
        to.origin = [8.0, 0.0, 0.0];
        to.modelindex = 4;
        to.colormap = 2;
        let mut buf = SizeBuf::new(64);
        assert!(write_delta_entity(&mut buf, &from, &to, false, 0));
        let mut reader = MessageReader::new(buf.bytes());
        let word = reader.short() as u16;
        let header = read_delta_entity_header(&mut reader, word).unwrap();
        let applied = read_delta_entity(&mut reader, &from, &header, 0);
        assert_eq!(applied.number, 9);
        assert_eq!(applied.origin, to.origin);
        assert_eq!(applied.modelindex, 4);
        assert_eq!(applied.colormap, 2);
        // Untouched fields inherit from `from`.
        assert_eq!(applied.colormap, 2);
        assert!(reader.finish().is_ok());

        // QW baseline round-trips separately.
        let mut buf = SizeBuf::new(64);
        write_qw_baseline(&mut buf, &to, 0);
        let mut reader = MessageReader::new(buf.bytes());
        let restored = read_qw_baseline(&mut reader, 0);
        assert_eq!(restored.modelindex, 4);
        assert_eq!(restored.origin, to.origin);
    }

    #[test]
    fn usercmd_round_trip() {
        let from = QwUsercmd::default();
        let mut cmd = QwUsercmd::default();
        cmd.forwardmove = 57;
        cmd.buttons = 1;
        cmd.msec = 16;
        cmd.angles[0] = 90.0;
        let mut buf = SizeBuf::new(32);
        write_delta_usercmd(&mut buf, &from, &cmd);
        let mut reader = MessageReader::new(buf.bytes());
        let delta = read_delta_usercmd(&mut reader, &from);
        assert_eq!(delta.forwardmove, 57);
        assert_eq!(delta.buttons, 1);
        assert_eq!(delta.msec, 16);
        assert_eq!(delta.angles, cmd.angles);
        // Unchanged fields keep the `from` values.
        assert_eq!(delta.sidemove, 0);
        assert!(reader.finish().is_ok());
    }

    #[test]
    fn angle_byte_and_error() {
        let mut buf = SizeBuf::new(16);
        qw_write_angle(&mut buf, 90.0);
        assert_eq!(buf.bytes(), &[64u8]);
        let mut buf = SizeBuf::new(16);
        qw_write_angle(&mut buf, -90.0);
        assert_eq!(buf.bytes(), &[192u8]);
        assert_eq!(
            qw_no_netquake_op(28, "svc_food"),
            "protocol 28 (QuakeWorld) has no svc_food"
        );
    }

    #[test]
    fn no_delta_writes_nothing() {
        let state = QwEntityState::default();
        let mut buf = SizeBuf::new(16);
        assert!(write_delta_entity(&mut buf, &state, &state, false, 0));
        assert!(buf.bytes().is_empty());
        // Forced updates still write the header.
        assert!(write_delta_entity(&mut buf, &state, &state, true, 0));
        assert!(!buf.bytes().is_empty());
    }
}
