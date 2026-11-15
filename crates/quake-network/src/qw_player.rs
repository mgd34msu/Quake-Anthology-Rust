// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld player writer.
//! Port of `writeQuakeWorldPlayer` in
//! `src/network/q1/quakeworld.ts`: svc_playerinfo with
//! PF_-gated fields, delta usercmd, and model index.

use crate::coord::{MessageReader, SizeBuf};
use crate::qw_constants::{
    PF_COMMAND, PF_EFFECTS, PF_MODEL, PF_MSEC, PF_SKINNUM, PF_VELOCITY1, PF_VELOCITY2, PF_VELOCITY3,
    PF_WEAPONFRAME,
};
use crate::qw_delta::{read_delta_usercmd, write_delta_usercmd, QwUsercmd};

/// One QW player state.
#[derive(Clone, Debug, PartialEq)]
pub struct QwPlayerState {
    pub number: i32,
    pub flags: i32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub model_index: i32,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub weapon_frame: i32,
    pub milliseconds: i32,
    pub command: QwUsercmd,
}

/// `writeQuakeWorldPlayer`.
pub fn write_quake_world_player(buf: &mut SizeBuf, state: &QwPlayerState, flags: u32) {
    buf.write_byte(42);
    buf.write_byte(state.number as u8);
    buf.write_short(state.flags as i16);
    for value in state.origin {
        buf.write_coord(value as f32);
    }
    buf.write_byte(state.frame as u8);
    if state.flags & PF_MSEC != 0 {
        buf.write_byte(state.milliseconds as u8);
    }
    if state.flags & PF_COMMAND != 0 {
        write_delta_usercmd(buf, &QwUsercmd::default(), &state.command);
    }
    if state.flags & PF_VELOCITY1 != 0 {
        buf.write_short(state.velocity[0] as i16);
    }
    if state.flags & PF_VELOCITY2 != 0 {
        buf.write_short(state.velocity[1] as i16);
    }
    if state.flags & PF_VELOCITY3 != 0 {
        buf.write_short(state.velocity[2] as i16);
    }
    if state.flags & PF_MODEL != 0 {
        if flags & 0x8000_0000 != 0 {
            buf.write_short(state.model_index as i16);
        } else {
            buf.write_byte(state.model_index as u8);
        }
    }
    if state.flags & PF_SKINNUM != 0 {
        buf.write_byte(state.skin as u8);
    }
    if state.flags & PF_EFFECTS != 0 {
        buf.write_byte(state.effects as u8);
    }
    if state.flags & PF_WEAPONFRAME != 0 {
        buf.write_byte(state.weapon_frame as u8);
    }
}

/// Decoded player state (default model index when unset).
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedPlayer {
    pub state: QwPlayerState,
}

/// `readPlayer` in `QuakeWorldDecoder`.
pub fn read_quake_world_player(
    reader: &mut MessageReader<'_>,
    player_model_index: i32,
) -> Result<QwPlayerState, String> {
    let number = reader.byte() as i32;
    if number >= 32 {
        return Err("Player slot out of range".to_string());
    }
    let flags = reader.short() as u32 as i32 & 65535;
    let mut origin = [0.0; 3];
    for value in &mut origin {
        *value = reader.coord() as f64;
    }
    let frame = reader.byte() as i32;
    let milliseconds = if flags & PF_MSEC != 0 {
        reader.byte() as i32
    } else {
        0
    };
    let mut command = QwUsercmd::default();
    if flags & PF_COMMAND != 0 {
        command = read_delta_usercmd(reader, &QwUsercmd::default());
    }
    let mut velocity = [0.0; 3];
    for (i, bit) in [PF_VELOCITY1, PF_VELOCITY2, PF_VELOCITY3].iter().enumerate() {
        if flags & bit != 0 {
            velocity[i] = reader.short() as f64;
        }
    }
    let model_index = if flags & PF_MODEL != 0 {
        reader.byte() as i32
    } else {
        player_model_index
    };
    let skin = if flags & PF_SKINNUM != 0 { reader.byte() as i32 } else { 0 };
    let effects = if flags & PF_EFFECTS != 0 { reader.byte() as i32 } else { 0 };
    let weapon_frame = if flags & PF_WEAPONFRAME != 0 {
        reader.byte() as i32
    } else {
        0
    };
    Ok(QwPlayerState {
        number,
        flags,
        origin,
        velocity,
        model_index,
        frame,
        skin,
        effects,
        weapon_frame,
        milliseconds,
        command,
    })
}

#[cfg(test)]
mod qw_player_tests {
    use super::*;

    fn player(flags: i32) -> QwPlayerState {
        QwPlayerState {
            number: 3,
            flags,
            origin: [8.0, 16.0, 24.0],
            velocity: [100.0, 200.0, 300.0],
            model_index: 512,
            frame: 42,
            skin: 7,
            effects: 1,
            weapon_frame: 9,
            milliseconds: 33,
            command: QwUsercmd::default(),
        }
    }

    #[test]
    fn full_flags() {
        let flags = PF_MSEC | PF_COMMAND | PF_VELOCITY1 | PF_VELOCITY2 | PF_VELOCITY3 | PF_MODEL
            | PF_SKINNUM
            | PF_EFFECTS
            | PF_WEAPONFRAME;
        let mut buf = SizeBuf::new(64);
        write_quake_world_player(&mut buf, &player(flags), 0);
        assert_eq!(buf.data[0], 42);
        assert_eq!(buf.data[1], 3);
        // model index is a byte here (no extended flag).
        assert_eq!(buf.offset, 24);
    }

    #[test]
    fn sparse_flags() {
        let mut buf = SizeBuf::new(32);
        write_quake_world_player(&mut buf, &player(0), 0);
        assert_eq!(buf.offset, 1 + 1 + 2 + 6 + 1);
    }
    #[test]
    fn player_roundtrip() {
        let flags = PF_MSEC | PF_MODEL | PF_SKINNUM;
        let state = player(flags);
        let mut buf = SizeBuf::new(64);
        write_quake_world_player(&mut buf, &state, 0);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_quake_world_player(&mut reader, 99).unwrap();
        assert_eq!(back.number, 3);
        assert_eq!(back.origin, [8.0, 16.0, 24.0]);
        assert_eq!(back.frame, 42);
        assert_eq!(back.milliseconds, 33);
        assert_eq!(back.model_index, 512 & 0xff);
        assert_eq!(back.skin, 7);
        // Model falls back to the decoder's player model index.
        let mut buf = SizeBuf::new(32);
        let sparse = player(0);
        write_quake_world_player(&mut buf, &sparse, 0);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_quake_world_player(&mut reader, 77).unwrap();
        assert_eq!(back.model_index, 77);
        // Slot guard.
        let mut buf = SizeBuf::new(32);
        let mut bad = player(0);
        bad.number = 99;
        write_quake_world_player(&mut buf, &bad, 0);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        assert!(read_quake_world_player(&mut reader, 0).is_err());
    }

}
