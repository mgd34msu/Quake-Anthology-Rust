// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_r1_codec;` to crates/quake-network/src/lib.rs (orchestrator step).
//! R1Q2 wire codec.
//! Port of `src/network/q2/codecs/r1q2.ts` (`createR1Context`):
//! server-data with r1q2 version/hack, entity deltas with long-solid
//! gate, player-state deltas, frame headers, and delta usercmd with
//! compressed movements. Vanilla kernels in [`crate::q2_vanilla`] are
//! reused where the wire matches; R1-specific widths stay here.

use crate::coord::{MessageReader, SizeBuf};
use crate::q2_constants::{
    PROTOCOL_VERSION_R1Q2, PROTOCOL_VERSION_R1Q2_CURRENT, PROTOCOL_VERSION_R1Q2_LONG_SOLID,
    PROTOCOL_VERSION_R1Q2_UCMD, SVC_SERVERDATA,
};
use crate::q2_vanilla::{
    read_entity_bits, write_entity_remove, Q2EntityState, Q2FrameWriteParams, Q2PlayerState,
    Q2_SVC_FRAME, Q2_SVC_PACKETENTITIES, Q2_SVC_PLAYERINFO, Q2_SVC_SPAWNBASELINE,
};
use crate::q2_vanilla::{
    U_ANGLE1, U_ANGLE2, U_ANGLE3, U_EFFECTS16, U_EFFECTS8, U_EVENT, U_FRAME16, U_FRAME8, U_MODEL,
    U_MODEL2, U_MODEL3, U_MODEL4, U_MOREBITS1, U_MOREBITS2, U_MOREBITS3, U_NUMBER16, U_OLDORIGIN,
    U_ORIGIN1, U_ORIGIN2, U_ORIGIN3, U_RENDERFX16, U_RENDERFX8, U_SKIN16, U_SKIN8, U_SOLID,
    U_SOUND,
};

/// `ServerDataParamsT` subset for R1Q2.
#[derive(Clone, Debug)]
pub struct R1Q2ServerDataParams {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i16,
    pub levelname: String,
    pub r1q2_version: Option<i32>,
    pub strafejump_hack: bool,
}

/// `ServerDataReadResultT` subset for R1Q2.
#[derive(Clone, Debug, PartialEq)]
pub struct R1Q2ServerData {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i16,
    pub levelname: String,
    pub r1q2_version: i32,
    pub strafejump_hack: bool,
}

/// User command (`UsercmdT` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct R1Q2Usercmd {
    pub angles: [i32; 3],
    pub forwardmove: i32,
    pub sidemove: i32,
    pub upmove: i32,
    pub buttons: i32,
    pub impulse: i32,
    pub msec: i32,
    pub lightlevel: i32,
}

impl Default for R1Q2Usercmd {
    fn default() -> Self {
        Self {
            angles: [0; 3],
            forwardmove: 0,
            sidemove: 0,
            upmove: 0,
            buttons: 0,
            impulse: 0,
            msec: 0,
            lightlevel: 0,
        }
    }
}

const PS_M_TYPE: u16 = 1 << 0;
const PS_M_ORIGIN: u16 = 1 << 1;
const PS_M_VELOCITY: u16 = 1 << 2;
const PS_M_TIME: u16 = 1 << 3;
const PS_M_FLAGS: u16 = 1 << 4;
const PS_M_GRAVITY: u16 = 1 << 5;
const PS_M_DELTA_ANGLES: u16 = 1 << 6;
const PS_VIEWOFFSET: u16 = 1 << 7;
const PS_VIEWANGLES: u16 = 1 << 8;
const PS_KICKANGLES: u16 = 1 << 9;
const PS_BLEND: u16 = 1 << 10;
const PS_FOV: u16 = 1 << 11;
const PS_WEAPONINDEX: u16 = 1 << 12;
const PS_WEAPONFRAME: u16 = 1 << 13;
const PS_RDFLAGS: u16 = 1 << 14;
const EPS_GUNOFFSET: u16 = 1;
const EPS_GUNANGLES: u16 = 2;
const EPS_M_VELOCITY2: u16 = 4;
const EPS_M_ORIGIN2: u16 = 8;
const EPS_VIEWANGLE2: u16 = 16;
const EPS_STATS: u16 = 32;
const Q2_MAX_EDICTS: usize = 1024;
const Q2_RF_BEAM: i32 = 128;

/// `writeServerData` in `r1q2.ts`.
pub fn write_r1q2_server_data(msg: &mut SizeBuf, params: &R1Q2ServerDataParams) {
    msg.write_byte(SVC_SERVERDATA as u8);
    msg.write_long(PROTOCOL_VERSION_R1Q2 as i32);
    msg.write_long(params.servercount);
    msg.write_byte(if params.attractloop { 1 } else { 0 });
    msg.write_string(Some(&params.gamedir));
    msg.write_short(params.clientnum);
    msg.write_string(Some(&params.levelname));
    msg.write_byte(0);
    msg.write_short(
        params
            .r1q2_version
            .unwrap_or(PROTOCOL_VERSION_R1Q2_CURRENT as i32) as i16,
    );
    msg.write_byte(0);
    msg.write_byte(if params.strafejump_hack { 1 } else { 0 });
}

/// `readServerData` in `r1q2.ts`.
pub fn read_r1q2_server_data(reader: &mut MessageReader<'_>) -> R1Q2ServerData {
    let servercount = reader.long();
    let attractloop = reader.byte() != 0;
    let gamedir = reader.string(4096);
    let clientnum = reader.short();
    let levelname = reader.string(4096);
    let _ = reader.byte();
    let r1q2_version = reader.short() as i32;
    let _ = reader.byte();
    let strafejump_hack = reader.byte() != 0;
    R1Q2ServerData {
        servercount,
        attractloop,
        gamedir,
        clientnum,
        levelname,
        r1q2_version,
        strafejump_hack,
    }
}

/// `writeDeltaEntity` in `r1q2.ts` (`makeEntityDeltaCodec`).
pub fn write_r1q2_delta_entity(
    msg: &mut SizeBuf,
    from: &Q2EntityState,
    to: &Q2EntityState,
    force: bool,
    newentity: bool,
    minor_version: i32,
) -> Result<bool, String> {
    if to.number == 0 {
        return Err("Unset entity number".to_string());
    }
    if to.number >= Q2_MAX_EDICTS {
        return Err("Entity number >= MAX_EDICTS".to_string());
    }
    let long_solid = minor_version >= PROTOCOL_VERSION_R1Q2_LONG_SOLID as i32;
    let mut bits: u32 = 0;
    if to.number >= 256 {
        bits |= U_NUMBER16;
    }
    if to.origin[0] != from.origin[0] {
        bits |= U_ORIGIN1;
    }
    if to.origin[1] != from.origin[1] {
        bits |= U_ORIGIN2;
    }
    if to.origin[2] != from.origin[2] {
        bits |= U_ORIGIN3;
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
    if to.skinnum != from.skinnum {
        if (to.skinnum as u32) < 256 {
            bits |= U_SKIN8;
        } else if (to.skinnum as u32) < 0x8000 {
            bits |= U_SKIN16;
        } else {
            bits |= U_SKIN8 | U_SKIN16;
        }
    }
    if to.frame != from.frame {
        if to.frame < 256 {
            bits |= U_FRAME8;
        } else {
            bits |= U_FRAME16;
        }
    }
    if (to.effects as u32) != (from.effects as u32) {
        if (to.effects as u32) < 256 {
            bits |= U_EFFECTS8;
        } else if (to.effects as u32) < 0x8000 {
            bits |= U_EFFECTS16;
        } else {
            bits |= U_EFFECTS8 | U_EFFECTS16;
        }
    }
    if to.renderfx != from.renderfx {
        if to.renderfx < 256 {
            bits |= U_RENDERFX8;
        } else if to.renderfx < 0x8000 {
            bits |= U_RENDERFX16;
        } else {
            bits |= U_RENDERFX8 | U_RENDERFX16;
        }
    }
    if to.solid != from.solid {
        bits |= U_SOLID;
    }
    if to.event != 0 {
        bits |= U_EVENT;
    }
    if to.modelindex != from.modelindex {
        bits |= U_MODEL;
    }
    if to.modelindex2 != from.modelindex2 {
        bits |= U_MODEL2;
    }
    if to.modelindex3 != from.modelindex3 {
        bits |= U_MODEL3;
    }
    if to.modelindex4 != from.modelindex4 {
        bits |= U_MODEL4;
    }
    if to.sound != from.sound {
        bits |= U_SOUND;
    }
    if newentity || (to.renderfx & Q2_RF_BEAM) != 0 {
        bits |= U_OLDORIGIN;
    }
    if bits == 0 && !force {
        return Ok(false);
    }
    if bits & 0xff00_0000 != 0 {
        bits |= U_MOREBITS3 | U_MOREBITS2 | U_MOREBITS1;
    } else if bits & 0x00ff_0000 != 0 {
        bits |= U_MOREBITS2 | U_MOREBITS1;
    } else if bits & 0x0000_ff00 != 0 {
        bits |= U_MOREBITS1;
    }
    msg.write_byte(bits as u8);
    if bits & 0xff00_0000 != 0 {
        msg.write_byte((bits >> 8) as u8);
        msg.write_byte((bits >> 16) as u8);
        msg.write_byte((bits >> 24) as u8);
    } else if bits & 0x00ff_0000 != 0 {
        msg.write_byte((bits >> 8) as u8);
        msg.write_byte((bits >> 16) as u8);
    } else if bits & 0x0000_ff00 != 0 {
        msg.write_byte((bits >> 8) as u8);
    }
    if bits & U_NUMBER16 != 0 {
        msg.write_short(to.number as i16);
    } else {
        msg.write_byte(to.number as u8);
    }
    if bits & U_MODEL != 0 {
        msg.write_byte(to.modelindex);
    }
    if bits & U_MODEL2 != 0 {
        msg.write_byte(to.modelindex2);
    }
    if bits & U_MODEL3 != 0 {
        msg.write_byte(to.modelindex3);
    }
    if bits & U_MODEL4 != 0 {
        msg.write_byte(to.modelindex4);
    }
    if bits & U_FRAME8 != 0 {
        msg.write_byte(to.frame as u8);
    }
    if bits & U_FRAME16 != 0 {
        msg.write_short(to.frame as i16);
    }
    if bits & U_SKIN8 != 0 && bits & U_SKIN16 != 0 {
        msg.write_long(to.skinnum);
    } else if bits & U_SKIN8 != 0 {
        msg.write_byte(to.skinnum as u8);
    } else if bits & U_SKIN16 != 0 {
        msg.write_short(to.skinnum as i16);
    }
    if bits & (U_EFFECTS8 | U_EFFECTS16) == (U_EFFECTS8 | U_EFFECTS16) {
        msg.write_long(to.effects);
    } else if bits & U_EFFECTS8 != 0 {
        msg.write_byte(to.effects as u8);
    } else if bits & U_EFFECTS16 != 0 {
        msg.write_short(to.effects as i16);
    }
    if bits & (U_RENDERFX8 | U_RENDERFX16) == (U_RENDERFX8 | U_RENDERFX16) {
        msg.write_long(to.renderfx);
    } else if bits & U_RENDERFX8 != 0 {
        msg.write_byte(to.renderfx as u8);
    } else if bits & U_RENDERFX16 != 0 {
        msg.write_short(to.renderfx as i16);
    }
    if bits & U_ORIGIN1 != 0 {
        msg.write_coord(to.origin[0]);
    }
    if bits & U_ORIGIN2 != 0 {
        msg.write_coord(to.origin[1]);
    }
    if bits & U_ORIGIN3 != 0 {
        msg.write_coord(to.origin[2]);
    }
    if bits & U_ANGLE1 != 0 {
        msg.write_angle(to.angles[0]);
    }
    if bits & U_ANGLE2 != 0 {
        msg.write_angle(to.angles[1]);
    }
    if bits & U_ANGLE3 != 0 {
        msg.write_angle(to.angles[2]);
    }
    if bits & U_OLDORIGIN != 0 {
        msg.write_coord(to.old_origin[0]);
        msg.write_coord(to.old_origin[1]);
        msg.write_coord(to.old_origin[2]);
    }
    if bits & U_SOUND != 0 {
        msg.write_byte(to.sound);
    }
    if bits & U_EVENT != 0 {
        msg.write_byte(to.event);
    }
    if bits & U_SOLID != 0 {
        if long_solid {
            msg.write_long(to.solid as i32);
        } else {
            msg.write_short(to.solid);
        }
    }
    Ok(true)
}

/// `readDeltaEntity` in `r1q2.ts`.
pub fn read_r1q2_delta_entity(
    reader: &mut MessageReader<'_>,
    from: &Q2EntityState,
    to: &mut Q2EntityState,
    number: u16,
    bits: u32,
    minor_version: i32,
) {
    let long_solid = minor_version >= PROTOCOL_VERSION_R1Q2_LONG_SOLID as i32;
    *to = from.clone();
    to.old_origin = from.origin;
    to.number = number as usize;
    if bits & U_MODEL != 0 {
        to.modelindex = reader.byte();
    }
    if bits & U_MODEL2 != 0 {
        to.modelindex2 = reader.byte();
    }
    if bits & U_MODEL3 != 0 {
        to.modelindex3 = reader.byte();
    }
    if bits & U_MODEL4 != 0 {
        to.modelindex4 = reader.byte();
    }
    if bits & U_FRAME8 != 0 {
        to.frame = reader.byte() as i32;
    }
    if bits & U_FRAME16 != 0 {
        to.frame = reader.short() as i32;
    }
    if bits & U_SKIN8 != 0 && bits & U_SKIN16 != 0 {
        to.skinnum = reader.long();
    } else if bits & U_SKIN8 != 0 {
        to.skinnum = reader.byte() as i32;
    } else if bits & U_SKIN16 != 0 {
        to.skinnum = reader.short() as i32;
    }
    if bits & (U_EFFECTS8 | U_EFFECTS16) == (U_EFFECTS8 | U_EFFECTS16) {
        to.effects = reader.long();
    } else if bits & U_EFFECTS8 != 0 {
        to.effects = reader.byte() as i32;
    } else if bits & U_EFFECTS16 != 0 {
        to.effects = reader.short() as i32;
    }
    if bits & (U_RENDERFX8 | U_RENDERFX16) == (U_RENDERFX8 | U_RENDERFX16) {
        to.renderfx = reader.long();
    } else if bits & U_RENDERFX8 != 0 {
        to.renderfx = reader.byte() as i32;
    } else if bits & U_RENDERFX16 != 0 {
        to.renderfx = reader.short() as i32;
    }
    if bits & U_ORIGIN1 != 0 {
        to.origin[0] = reader.coord();
    }
    if bits & U_ORIGIN2 != 0 {
        to.origin[1] = reader.coord();
    }
    if bits & U_ORIGIN3 != 0 {
        to.origin[2] = reader.coord();
    }
    if bits & U_ANGLE1 != 0 {
        to.angles[0] = reader.angle();
    }
    if bits & U_ANGLE2 != 0 {
        to.angles[1] = reader.angle();
    }
    if bits & U_ANGLE3 != 0 {
        to.angles[2] = reader.angle();
    }
    if bits & U_OLDORIGIN != 0 {
        to.old_origin = [reader.coord(), reader.coord(), reader.coord()];
    }
    if bits & U_SOUND != 0 {
        to.sound = reader.byte();
    }
    if bits & U_EVENT != 0 {
        to.event = reader.byte();
    } else {
        to.event = 0;
    }
    if bits & U_SOLID != 0 {
        to.solid = if long_solid {
            reader.long() as i16
        } else {
            reader.short()
        };
    }
}

/// `readEntityBits` in `r1q2.ts`.
pub fn read_r1q2_entity_bits(reader: &mut MessageReader<'_>) -> (u16, u32) {
    let mut total = reader.byte() as u32;
    if total & U_MOREBITS1 != 0 {
        total |= (reader.byte() as u32) << 8;
    }
    if total & U_MOREBITS2 != 0 {
        total |= (reader.byte() as u32) << 16;
    }
    if total & U_MOREBITS3 != 0 {
        total |= (reader.byte() as u32) << 24;
    }
    let number = if total & U_NUMBER16 != 0 {
        reader.short() as u16
    } else {
        reader.byte() as u16
    };
    (number, total)
}

/// `encodePlayerStateDelta` in `r1q2.ts` (weapons always flagged).
pub fn encode_r1q2_player_delta(from: &Q2PlayerState, to: &Q2PlayerState) -> (u16, u16) {
    let mut flags: u16 = 0;
    let mut extraflags: u16 = 0;
    if to.pmove.pm_type != from.pmove.pm_type {
        flags |= PS_M_TYPE;
    }
    if to.pmove.origin[0] != from.pmove.origin[0] || to.pmove.origin[1] != from.pmove.origin[1] {
        flags |= PS_M_ORIGIN;
    }
    if to.pmove.origin[2] != from.pmove.origin[2] {
        extraflags |= EPS_M_ORIGIN2;
    }
    if to.pmove.velocity[0] != from.pmove.velocity[0]
        || to.pmove.velocity[1] != from.pmove.velocity[1]
    {
        flags |= PS_M_VELOCITY;
    }
    if to.pmove.velocity[2] != from.pmove.velocity[2] {
        extraflags |= EPS_M_VELOCITY2;
    }
    if to.pmove.pm_time != from.pmove.pm_time {
        flags |= PS_M_TIME;
    }
    if to.pmove.pm_flags != from.pmove.pm_flags {
        flags |= PS_M_FLAGS;
    }
    if to.pmove.gravity != from.pmove.gravity {
        flags |= PS_M_GRAVITY;
    }
    if to.pmove.delta_angles != from.pmove.delta_angles {
        flags |= PS_M_DELTA_ANGLES;
    }
    if to.viewoffset != from.viewoffset {
        flags |= PS_VIEWOFFSET;
    }
    if to.viewangles[0] != from.viewangles[0] || to.viewangles[1] != from.viewangles[1] {
        flags |= PS_VIEWANGLES;
    }
    if to.viewangles[2] != from.viewangles[2] {
        extraflags |= EPS_VIEWANGLE2;
    }
    if to.kick_angles != from.kick_angles {
        flags |= PS_KICKANGLES;
    }
    if to.blend != from.blend {
        flags |= PS_BLEND;
    }
    if to.fov != from.fov {
        flags |= PS_FOV;
    }
    if to.rdflags != from.rdflags {
        flags |= PS_RDFLAGS;
    }
    flags |= PS_WEAPONINDEX;
    if to.gunframe != from.gunframe {
        flags |= PS_WEAPONFRAME;
    }
    if to.gunoffset != from.gunoffset {
        extraflags |= EPS_GUNOFFSET;
    }
    if to.gunangles != from.gunangles {
        extraflags |= EPS_GUNANGLES;
    }
    let mut statbits: u32 = 0;
    for i in 0..32 {
        if i < to.stats.len() && i < from.stats.len() && to.stats[i] != from.stats[i] {
            statbits |= 1u32 << i;
        }
    }
    if statbits != 0 {
        extraflags |= EPS_STATS;
    }
    (flags, extraflags)
}

/// `writePlayerStateDelta` / `writeFrame` player body.
pub fn write_r1q2_player_body(
    msg: &mut SizeBuf,
    from: &Q2PlayerState,
    to: &Q2PlayerState,
    flags: u16,
    extraflags: u16,
) {
    if flags & PS_M_TYPE != 0 {
        msg.write_byte(to.pmove.pm_type as u8);
    }
    if flags & PS_M_ORIGIN != 0 {
        msg.write_short(to.pmove.origin[0] as i16);
        msg.write_short(to.pmove.origin[1] as i16);
    }
    if extraflags & EPS_M_ORIGIN2 != 0 {
        msg.write_short(to.pmove.origin[2] as i16);
    }
    if flags & PS_M_VELOCITY != 0 {
        msg.write_short(to.pmove.velocity[0] as i16);
        msg.write_short(to.pmove.velocity[1] as i16);
    }
    if extraflags & EPS_M_VELOCITY2 != 0 {
        msg.write_short(to.pmove.velocity[2] as i16);
    }
    if flags & PS_M_TIME != 0 {
        msg.write_byte(to.pmove.pm_time as u8);
    }
    if flags & PS_M_FLAGS != 0 {
        msg.write_byte(to.pmove.pm_flags as u8);
    }
    if flags & PS_M_GRAVITY != 0 {
        msg.write_short(to.pmove.gravity as i16);
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        for axis in to.pmove.delta_angles {
            msg.write_short(axis);
        }
    }
    if flags & PS_VIEWOFFSET != 0 {
        for v in to.viewoffset {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_VIEWANGLES != 0 {
        for v in [to.viewangles[0], to.viewangles[1]] {
            msg.write_short((((v * 65536.0) / 360.0).trunc() as i32) as u16 as i16);
        }
    }
    if extraflags & EPS_VIEWANGLE2 != 0 {
        msg.write_short((((to.viewangles[2] * 65536.0) / 360.0).trunc() as i32) as u16 as i16);
    }
    if flags & PS_KICKANGLES != 0 {
        for v in to.kick_angles {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_WEAPONINDEX != 0 {
        msg.write_byte(to.gunindex as u8);
    }
    if flags & PS_WEAPONFRAME != 0 {
        msg.write_byte(to.gunframe as u8);
    }
    if extraflags & EPS_GUNOFFSET != 0 {
        for v in to.gunoffset {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if extraflags & EPS_GUNANGLES != 0 {
        for v in to.gunangles {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_BLEND != 0 {
        for v in to.blend {
            msg.write_byte(((v * 255.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_FOV != 0 {
        msg.write_byte(to.fov as u8);
    }
    if flags & PS_RDFLAGS != 0 {
        msg.write_byte(to.rdflags as u8);
    }
    if extraflags & EPS_STATS != 0 {
        let mut statbits: u32 = 0;
        for i in 0..32 {
            if i < to.stats.len() && i < from.stats.len() && to.stats[i] != from.stats[i] {
                statbits |= 1u32 << i;
            }
        }
        msg.write_long(statbits as i32);
        for i in 0..32 {
            if statbits & (1u32 << i) != 0 && i < to.stats.len() {
                msg.write_short(to.stats[i]);
            }
        }
    }
}

/// `writePlayerStateDelta`.
pub fn write_r1q2_player_state_delta(msg: &mut SizeBuf, from: &Q2PlayerState, to: &Q2PlayerState) {
    let (flags, extraflags) = encode_r1q2_player_delta(from, to);
    msg.write_short(flags as i16);
    msg.write_byte(extraflags as u8);
    write_r1q2_player_body(msg, from, to, flags, extraflags);
}

/// `readPlayerStateDelta`.
pub fn read_r1q2_player_state_delta(
    reader: &mut MessageReader<'_>,
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
) {
    *to = from.clone();
    let flags = reader.short() as u16;
    let extraflags = reader.byte() as u16;
    if flags & PS_M_TYPE != 0 {
        to.pmove.pm_type = reader.byte() as i32;
    }
    if flags & PS_M_ORIGIN != 0 {
        to.pmove.origin[0] = reader.short() as i32;
        to.pmove.origin[1] = reader.short() as i32;
    }
    if extraflags & EPS_M_ORIGIN2 != 0 {
        to.pmove.origin[2] = reader.short() as i32;
    }
    if flags & PS_M_VELOCITY != 0 {
        to.pmove.velocity[0] = reader.short() as i32;
        to.pmove.velocity[1] = reader.short() as i32;
    }
    if extraflags & EPS_M_VELOCITY2 != 0 {
        to.pmove.velocity[2] = reader.short() as i32;
    }
    if flags & PS_M_TIME != 0 {
        to.pmove.pm_time = reader.byte() as i32;
    }
    if flags & PS_M_FLAGS != 0 {
        to.pmove.pm_flags = reader.byte() as i32;
    }
    if flags & PS_M_GRAVITY != 0 {
        to.pmove.gravity = reader.short() as i32;
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        for axis in &mut to.pmove.delta_angles {
            *axis = reader.short();
        }
    }
    if flags & PS_VIEWOFFSET != 0 {
        for axis in &mut to.viewoffset {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if flags & PS_VIEWANGLES != 0 {
        to.viewangles[0] = reader.short() as f32 * (360.0 / 65536.0);
        to.viewangles[1] = reader.short() as f32 * (360.0 / 65536.0);
    }
    if extraflags & EPS_VIEWANGLE2 != 0 {
        to.viewangles[2] = reader.short() as f32 * (360.0 / 65536.0);
    }
    if flags & PS_KICKANGLES != 0 {
        for axis in &mut to.kick_angles {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if flags & PS_WEAPONINDEX != 0 {
        to.gunindex = reader.byte() as i32;
    }
    if flags & PS_WEAPONFRAME != 0 {
        to.gunframe = reader.byte() as i32;
    }
    if extraflags & EPS_GUNOFFSET != 0 {
        for axis in &mut to.gunoffset {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if extraflags & EPS_GUNANGLES != 0 {
        for axis in &mut to.gunangles {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if flags & PS_BLEND != 0 {
        for axis in &mut to.blend {
            *axis = reader.byte() as f32 / 255.0;
        }
    }
    if flags & PS_FOV != 0 {
        to.fov = reader.byte() as i32;
    }
    if flags & PS_RDFLAGS != 0 {
        to.rdflags = reader.byte() as i32;
    }
    if extraflags & EPS_STATS != 0 {
        let statbits = reader.long() as u32;
        for i in 0..32 {
            if statbits & (1u32 << i) != 0 && i < to.stats.len() {
                let _ = reader.short();
            }
        }
    }
}

/// `writeFrame` header + player body.
pub fn write_r1q2_frame(
    msg: &mut SizeBuf,
    params: &Q2FrameWriteParams<'_>,
    write_entities: &mut dyn FnMut(&mut SizeBuf),
) {
    let (flags, extraflags) = encode_r1q2_player_delta(
        params.ps_from.unwrap_or(&Q2PlayerState::default()),
        params.ps_to,
    );
    msg.write_byte(Q2_SVC_FRAME | ((extraflags & 0xf0) << 1) as u8);
    let offset = if params.lastframe == -1 {
        31
    } else {
        params.framenum - params.lastframe
    };
    let encoded = (params.framenum & 0x07ff_ffff) | (offset << 27);
    msg.write_long(encoded);
    msg.write_byte((params.suppress_count & 0x0f) | ((extraflags & 0x0f) << 4) as u8);
    msg.write_byte(params.areabits.len() as u8);
    for b in params.areabits {
        msg.write_byte(*b);
    }
    msg.write_short(flags as i16);
    write_r1q2_player_state_delta_body(
        msg,
        params.ps_from.unwrap_or(&Q2PlayerState::default()),
        params.ps_to,
        flags,
        extraflags,
    );
    write_entities(msg);
}

fn write_r1q2_player_state_delta_body(
    msg: &mut SizeBuf,
    from: &Q2PlayerState,
    to: &Q2PlayerState,
    flags: u16,
    extraflags: u16,
) {
    write_r1q2_player_body(msg, from, to, flags, extraflags);
}

const BUTTON_UCMD_DBLFORWARD: u8 = 1 << 2;
const BUTTON_UCMD_DBLSIDE: u8 = 1 << 3;
const BUTTON_UCMD_DBLUP: u8 = 1 << 4;
const BUTTON_UCMD_DBL_ANGLE1: u8 = 1 << 5;
const BUTTON_UCMD_DBL_ANGLE2: u8 = 1 << 6;

/// `writeDeltaUsercmd` in `r1q2.ts`.
pub fn write_r1q2_delta_usercmd(
    msg: &mut SizeBuf,
    from: &R1Q2Usercmd,
    cmd: &R1Q2Usercmd,
    minor_version: i32,
) {
    let compressed = minor_version >= PROTOCOL_VERSION_R1Q2_UCMD as i32;
    let mut bits: u8 = 0;
    if cmd.angles[0] != from.angles[0] {
        bits |= 1 << 0;
    }
    if cmd.angles[1] != from.angles[1] {
        bits |= 1 << 1;
    }
    if cmd.angles[2] != from.angles[2] {
        bits |= 1 << 2;
    }
    if cmd.forwardmove != from.forwardmove {
        bits |= 1 << 3;
    }
    if cmd.sidemove != from.sidemove {
        bits |= 1 << 4;
    }
    if cmd.upmove != from.upmove {
        bits |= 1 << 5;
    }
    if cmd.buttons != from.buttons {
        bits |= 1 << 6;
    }
    if cmd.impulse != from.impulse {
        bits |= 1 << 7;
    }
    msg.write_byte(bits);
    let mut buttons = if bits & (1 << 6) != 0 {
        cmd.buttons as u8
    } else {
        0
    };
    if compressed && bits & (1 << 6) != 0 {
        if bits & (1 << 3) != 0 && cmd.forwardmove % 5 == 0 && cmd.forwardmove.abs() < 640 {
            buttons |= BUTTON_UCMD_DBLFORWARD;
        }
        if bits & (1 << 4) != 0 && cmd.sidemove % 5 == 0 && cmd.sidemove.abs() < 640 {
            buttons |= BUTTON_UCMD_DBLSIDE;
        }
        if bits & (1 << 5) != 0 && cmd.upmove % 5 == 0 && cmd.upmove.abs() < 640 {
            buttons |= BUTTON_UCMD_DBLUP;
        }
        if bits & (1 << 0) != 0 && cmd.angles[0] % 64 == 0 && (cmd.angles[0] / 64).abs() < 128 {
            buttons |= BUTTON_UCMD_DBL_ANGLE1;
        }
        if bits & (1 << 1) != 0 && cmd.angles[1] % 256 == 0 {
            buttons |= BUTTON_UCMD_DBL_ANGLE2;
        }
        msg.write_byte(buttons);
    }
    if bits & (1 << 0) != 0 {
        if buttons & BUTTON_UCMD_DBL_ANGLE1 != 0 {
            msg.write_byte((cmd.angles[0] / 64) as u8);
        } else {
            msg.write_short(cmd.angles[0] as i16);
        }
    }
    if bits & (1 << 1) != 0 {
        if buttons & BUTTON_UCMD_DBL_ANGLE2 != 0 {
            msg.write_byte((cmd.angles[1] / 256) as u8);
        } else {
            msg.write_short(cmd.angles[1] as i16);
        }
    }
    if bits & (1 << 2) != 0 {
        msg.write_short(cmd.angles[2] as i16);
    }
    if bits & (1 << 3) != 0 {
        if buttons & BUTTON_UCMD_DBLFORWARD != 0 {
            msg.write_byte((cmd.forwardmove / 5) as u8);
        } else {
            msg.write_short(cmd.forwardmove as i16);
        }
    }
    if bits & (1 << 4) != 0 {
        if buttons & BUTTON_UCMD_DBLSIDE != 0 {
            msg.write_byte((cmd.sidemove / 5) as u8);
        } else {
            msg.write_short(cmd.sidemove as i16);
        }
    }
    if bits & (1 << 5) != 0 {
        if buttons & BUTTON_UCMD_DBLUP != 0 {
            msg.write_byte((cmd.upmove / 5) as u8);
        } else {
            msg.write_short(cmd.upmove as i16);
        }
    }
    if !compressed && bits & (1 << 6) != 0 {
        msg.write_byte(cmd.buttons as u8);
    }
    if bits & (1 << 7) != 0 {
        msg.write_byte(cmd.impulse as u8);
    }
    msg.write_byte(cmd.msec as u8);
    msg.write_byte(cmd.lightlevel as u8);
}

/// `readDeltaUsercmd` in `r1q2.ts`.
pub fn read_r1q2_delta_usercmd(
    reader: &mut MessageReader<'_>,
    from: &R1Q2Usercmd,
    out: &mut R1Q2Usercmd,
    minor_version: i32,
) {
    *out = from.clone();
    let compressed = minor_version >= PROTOCOL_VERSION_R1Q2_UCMD as i32;
    let bits = reader.byte();
    let mut buttons: u8 = 0;
    if compressed && bits & (1 << 6) != 0 {
        buttons = reader.byte();
    }
    if bits & (1 << 0) != 0 {
        out.angles[0] = if buttons & BUTTON_UCMD_DBL_ANGLE1 != 0 {
            reader.char() as i32 * 64
        } else {
            reader.short() as i32
        };
    }
    if bits & (1 << 1) != 0 {
        out.angles[1] = if buttons & BUTTON_UCMD_DBL_ANGLE2 != 0 {
            reader.char() as i32 * 256
        } else {
            reader.short() as i32
        };
    }
    if bits & (1 << 2) != 0 {
        out.angles[2] = reader.short() as i32;
    }
    if bits & (1 << 3) != 0 {
        out.forwardmove = if buttons & BUTTON_UCMD_DBLFORWARD != 0 {
            reader.char() as i32 * 5
        } else {
            reader.short() as i32
        };
    }
    if bits & (1 << 4) != 0 {
        out.sidemove = if buttons & BUTTON_UCMD_DBLSIDE != 0 {
            reader.char() as i32 * 5
        } else {
            reader.short() as i32
        };
    }
    if bits & (1 << 5) != 0 {
        out.upmove = if buttons & BUTTON_UCMD_DBLUP != 0 {
            reader.char() as i32 * 5
        } else {
            reader.short() as i32
        };
    }
    if !compressed && bits & (1 << 6) != 0 {
        buttons = reader.byte();
    }
    if bits & (1 << 7) != 0 {
        out.impulse = reader.byte() as i32;
    }
    out.msec = reader.byte() as i32;
    out.lightlevel = reader.byte() as i32;
    if bits & (1 << 6) != 0 {
        out.buttons = (buttons
            & !(BUTTON_UCMD_DBLFORWARD
                | BUTTON_UCMD_DBLSIDE
                | BUTTON_UCMD_DBLUP
                | BUTTON_UCMD_DBL_ANGLE1
                | BUTTON_UCMD_DBL_ANGLE2)) as i32;
    }
}

/// `readClientSetting`.
pub fn read_r1q2_client_setting(reader: &mut MessageReader<'_>) -> (i16, i16) {
    (reader.short(), reader.short())
}

/// Convenience: re-export vanilla remove/end/baseline framing for codec tables.
pub fn write_r1q2_entity_remove(msg: &mut SizeBuf, oldnum: usize) {
    write_entity_remove(oldnum, msg);
}

pub fn write_r1q2_packet_end(msg: &mut SizeBuf) {
    crate::q2_vanilla::write_packet_entities_end(msg);
}

pub fn write_r1q2_spawn_baseline(msg: &mut SizeBuf, base: &Q2EntityState, minor_version: i32) {
    msg.write_byte(Q2_SVC_SPAWNBASELINE);
    let _ = write_r1q2_delta_entity(
        msg,
        &Q2EntityState::default(),
        base,
        true,
        true,
        minor_version,
    );
}

pub fn write_r1q2_packet_begin(_msg: &mut SizeBuf) {}

#[cfg(test)]
mod q2_r1_codec_tests {
    use super::*;

    #[test]
    fn server_data_roundtrips() {
        let mut buf = SizeBuf::new(256);
        let params = R1Q2ServerDataParams {
            servercount: 9,
            attractloop: true,
            gamedir: "baseq2".to_string(),
            clientnum: 2,
            levelname: "q2dm2".to_string(),
            r1q2_version: Some(1905),
            strafejump_hack: true,
        };
        write_r1q2_server_data(&mut buf, &params);
        // Skip opcode + protocol as TS dispatcher does before readServerData.
        let wire = buf.bytes().to_vec();
        assert!(wire.len() >= 5);
        let mut reader = MessageReader::new(&wire[5..]);
        let data = read_r1q2_server_data(&mut reader);
        assert_eq!(data.servercount, 9);
        assert_eq!(data.gamedir, "baseq2");
        assert_eq!(data.r1q2_version, 1905);
        assert!(data.strafejump_hack);
    }

    #[test]
    fn entity_delta_roundtrips() {
        let mut buf = SizeBuf::new(128);
        let from = Q2EntityState::default();
        let mut to = from.clone();
        to.number = 7;
        to.origin = [8.0, -16.0, 24.0];
        to.frame = 5;
        assert!(write_r1q2_delta_entity(&mut buf, &from, &to, false, true, 1905).unwrap());
        let mut reader = MessageReader::new(buf.bytes());
        let (number, bits) = read_r1q2_entity_bits(&mut reader);
        let mut back = from.clone();
        read_r1q2_delta_entity(&mut reader, &from, &mut back, number, bits, 1905);
        assert_eq!(back.origin, to.origin);
        assert_eq!(back.frame, 5);
    }

    #[test]
    fn player_delta_flags() {
        let from = Q2PlayerState::default();
        let mut to = Q2PlayerState::default();
        let (flags, _) = encode_r1q2_player_delta(&from, &to);
        assert_ne!(flags & PS_WEAPONINDEX, 0);
        to.pmove.pm_type = 1;
        let (flags2, _) = encode_r1q2_player_delta(&from, &to);
        assert_ne!(flags2 & PS_M_TYPE, 0);
    }

    #[test]
    fn usercmd_roundtrips() {
        let from = R1Q2Usercmd::default();
        let mut cmd = from.clone();
        cmd.angles = [64, 256, 10];
        cmd.forwardmove = 100;
        // DBL flags occupy bits 2..6; choose 1 to avoid collision (5 collides per TS).
        cmd.buttons = 1;
        let mut buf = SizeBuf::new(64);
        write_r1q2_delta_usercmd(&mut buf, &from, &cmd, 1905);
        let mut reader = MessageReader::new(buf.bytes());
        let mut back = from.clone();
        read_r1q2_delta_usercmd(&mut reader, &from, &mut back, 1905);
        assert_eq!(back.angles, cmd.angles);
        assert_eq!(back.forwardmove, 100);
        assert_eq!(back.buttons, 1);
    }

    #[test]
    fn entity_bits_and_setting() {
        let mut buf = SizeBuf::new(16);
        buf.write_byte(0x05);
        buf.write_byte(7);
        buf.write_short(11);
        buf.write_short(22);
        let mut reader = MessageReader::new(buf.bytes());
        let (number, _) = read_r1q2_entity_bits(&mut reader);
        assert_eq!(number, 7);
        assert_eq!(read_r1q2_client_setting(&mut reader), (11, 22));
        let mut buf2 = SizeBuf::new(8);
        write_r1q2_entity_remove(&mut buf2, 5);
        let mut r2 = MessageReader::new(buf2.bytes());
        let (n2, _) = read_entity_bits(&mut r2, &mut [0i32; 32]);
        assert_eq!(n2, 5);
    }
}
