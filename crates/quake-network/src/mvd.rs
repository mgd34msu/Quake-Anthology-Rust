// SPDX-License-Identifier: GPL-2.0-or-later
//! MVD stream codec.
//! Pure core of `src/network/q2/codecs/mvd.ts`: magic and protocol
//! versions, command header bits, player flags, and the MVD player
//! delta. Demos stay host-side.

use std::collections::HashMap;

use quake_contracts::protocol::Q2ProtocolIdentity;

use crate::coord::{MessageReader, SizeBuf};
use crate::kex_usercmd::{angle2short, short2angle};

/// MVD magic.
pub const MVD_MAGIC: u32 = 0x3244564d;
/// Protocol versions.
pub const PROTOCOL_MVD: i64 = 37;
pub const PROTOCOL_MVD_MINIMUM: i64 = 2009;
pub const PROTOCOL_MVD_DEFAULT: i64 = 2010;
pub const PROTOCOL_MVD_EXTENDED_LIMITS: i64 = 2011;
pub const PROTOCOL_MVD_EXTENDED_LIMITS_2: i64 = 2012;
pub const PROTOCOL_MVD_CURRENT: i64 = 2013;
pub const PROTOCOL_MVD_RERELEASE: i64 = 3038;
/// Command bits.
pub const SVCMD_BITS: i64 = 5;
pub const SVCMD_MASK: i64 = (1 << SVCMD_BITS) - 1;
/// Command ops.
pub const MVD_BAD: i64 = 0;
pub const MVD_NOP: i64 = 1;
pub const MVD_DISCONNECT: i64 = 2;
pub const MVD_RECONNECT: i64 = 3;
pub const MVD_SERVERDATA: i64 = 4;
pub const MVD_CONFIGSTRING: i64 = 5;
pub const MVD_FRAME: i64 = 6;
pub const MVD_FRAME_NODELTA: i64 = 7;
pub const MVD_UNICAST: i64 = 8;
pub const MVD_UNICAST_R: i64 = 9;
pub const MVD_MULTICAST_ALL: i64 = 10;
pub const MVD_MULTICAST_PHS: i64 = 11;
pub const MVD_MULTICAST_PVS: i64 = 12;
pub const MVD_MULTICAST_ALL_R: i64 = 13;
pub const MVD_MULTICAST_PHS_R: i64 = 14;
pub const MVD_MULTICAST_PVS_R: i64 = 15;
pub const MVD_SOUND: i64 = 16;
pub const MVD_PRINT: i64 = 17;
pub const MVD_STUFFTEXT: i64 = 18;
/// Frame flags.
pub const MVF_NOMSGS: i32 = 1 << 0;
pub const MVF_EXTLIMITS: i32 = 1 << 2;
pub const MVF_EXTLIMITS_2: i32 = 1 << 3;
/// Invalid client number.
pub const CLIENTNUM_NONE: i64 = 255;
/// Player-state flags.
pub const PPS_M_TYPE: i32 = 1 << 0;
pub const PPS_M_ORIGIN: i32 = 1 << 1;
pub const PPS_M_ORIGIN2: i32 = 1 << 2;
pub const PPS_VIEWOFFSET: i32 = 1 << 3;
pub const PPS_VIEWANGLES: i32 = 1 << 4;
pub const PPS_VIEWANGLE2: i32 = 1 << 5;
pub const PPS_KICKANGLES: i32 = 1 << 6;
pub const PPS_BLEND: i32 = 1 << 7;
pub const PPS_FOV: i32 = 1 << 8;
pub const PPS_WEAPONINDEX: i32 = 1 << 9;
pub const PPS_WEAPONFRAME: i32 = 1 << 10;
pub const PPS_GUNOFFSET: i32 = 1 << 11;
pub const PPS_GUNANGLES: i32 = 1 << 12;
pub const PPS_RDFLAGS: i32 = 1 << 13;
pub const PPS_STATS: i32 = 1 << 14;
pub const PPS_MOREBITS: i32 = 1 << 15;
/// GTV protocol version.
pub const GTV_PROTOCOL_VERSION: i64 = 0xed04;
/// Max stats (old).
pub const MAX_STATS_OLD: usize = 32;
/// Max stats (rerelease).
pub const MAX_STATS_NEW: usize = 64;
/// Gun-index bit layout.
pub const GUNINDEX_BITS: i64 = 13;
/// Rerelease scales.
pub const RERELEASE_VIEWOFFSET_SCALE: f64 = 16.0;
pub const RERELEASE_KICKANGLES_SCALE: f64 = 1024.0;
pub const RERELEASE_GUNOFFSET_SCALE: f64 = 512.0;
pub const RERELEASE_GUNANGLES_SCALE: f64 = 4096.0;

/// MVD profile (`mvdProfile` in `network/q2/mvd-profile.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct MvdProfile {
    pub revision: i64,
    pub flags: i64,
    pub protocol: Q2ProtocolIdentity,
    pub rerelease: bool,
    pub extended: bool,
    pub v2: bool,
    pub fog: bool,
    pub max_config_strings: i64,
    pub max_clients_index: i64,
    pub max_entities: i64,
}

/// `mvdProfile`.
pub fn mvd_profile(revision: i64, flags: i64) -> Result<MvdProfile, String> {
    if !(PROTOCOL_MVD_MINIMUM..=PROTOCOL_MVD_CURRENT).contains(&revision) && revision != PROTOCOL_MVD_RERELEASE {
        return Err(format!("Unsupported MVD revision {revision}"));
    }
    let rerelease = revision == PROTOCOL_MVD_RERELEASE;
    let extended = rerelease || (revision >= PROTOCOL_MVD_EXTENDED_LIMITS && (flags & 4) != 0);
    let v2 = !rerelease && revision >= PROTOCOL_MVD_EXTENDED_LIMITS_2 && (flags & 8) != 0;
    if v2 && !extended {
        return Err("MVD extended-v2 requires extended limits".to_string());
    }
    let protocol = if rerelease {
        Q2ProtocolIdentity::Q2Rerelease { version: 1038 }
    } else if extended {
        Q2ProtocolIdentity::Q2Q2Pro {
            version: 36,
            revision: if revision == PROTOCOL_MVD_CURRENT {
                1026
            } else if v2 {
                1025
            } else {
                1024
            },
        }
    } else {
        Q2ProtocolIdentity::Q2Classic { version: 34 }
    };
    Ok(MvdProfile {
        revision,
        flags,
        protocol,
        rerelease,
        extended,
        v2,
        fog: v2 && revision >= PROTOCOL_MVD_CURRENT,
        max_config_strings: if rerelease {
            12448
        } else if extended {
            13630
        } else {
            2080
        },
        max_clients_index: if extended { 60 } else { 30 },
        max_entities: if extended { 8192 } else { 1024 },
    })
}

/// MVD gamestate header (`readMvdHeader` in `network/q2/mvd-profile.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct MvdHeader {
    pub profile: MvdProfile,
    pub server_count: i64,
    pub game_dir: String,
    pub level_name: String,
    pub config_strings: HashMap<i64, String>,
    pub frame_offset: usize,
    pub dummy: i64,
    pub max_clients: i64,
    pub q2pro_version: Option<i64>,
    pub wire_flags: Option<i64>,
}

/// `readMvdHeader`.
pub fn read_mvd_header(bytes: &[u8]) -> Result<MvdHeader, String> {
    let mut reader = MessageReader::new(bytes);
    let command = reader.byte() as i64;
    if (command & 31) != 4 || reader.long() != 37 {
        return Err("MVD gamestate header expected".to_string());
    }
    let revision = reader.short() as i64;
    let flags = if revision >= PROTOCOL_MVD_EXTENDED_LIMITS_2 && revision != PROTOCOL_MVD_RERELEASE {
        reader.short() as i64
    } else {
        command >> 5
    };
    let profile = mvd_profile(revision, flags)?;
    let server_count = reader.long() as i64;
    let game_dir = reader.string(2047);
    let dummy = reader.short() as i64;
    let mut config_strings: HashMap<i64, String> = HashMap::new();
    loop {
        let index = reader.short() as i64;
        if reader.badread {
            return Err("Truncated Quake II message".to_string());
        }
        if index == profile.max_config_strings {
            break;
        }
        if index >= profile.max_config_strings {
            return Err("Invalid MVD configstring index".to_string());
        }
        config_strings.insert(index, reader.string(2047));
    }
    let max_text = config_strings.get(&profile.max_clients_index).cloned().unwrap_or_default();
    let max_clients = max_text.parse::<f64>().unwrap_or(f64::NAN);
    if !max_clients.is_finite() || max_clients.fract() != 0.0 || max_clients < 1.0 || max_clients > 256.0
        || dummy < -1 || dummy >= max_clients as i64
    {
        return Err("Invalid MVD player limits".to_string());
    }
    if reader.badread {
        return Err("Truncated Quake II message".to_string());
    }
    let (q2pro_version, wire_flags) = match &profile.protocol {
        Q2ProtocolIdentity::Q2Q2Pro { revision: protocol_revision, .. } => (
            Some(*protocol_revision as i64),
            Some(if profile.v2 { 24 } else { 8 }),
        ),
        _ => (None, None),
    };
    Ok(MvdHeader {
        level_name: config_strings.get(&0).cloned().unwrap_or_default(),
        profile,
        server_count,
        game_dir,
        config_strings,
        frame_offset: reader.offset,
        dummy,
        max_clients: max_clients as i64,
        q2pro_version,
        wire_flags,
    })
}

/// `MSG_WriteMvdCmd`.
pub fn write_mvd_cmd(buf: &mut SizeBuf, op: i64, extrabits: i64) {
    buf.write_byte((op | (extrabits << SVCMD_BITS)) as u8);
}

/// `MvdCmdT` (`codecs/mvd.ts`): one MVD command header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MvdCmd {
    pub op: i64,
    pub extrabits: i64,
}

/// `MSG_ReadMvdCmd` as an `MvdCmd` value.
pub fn read_mvd_cmd_t(reader: &mut MessageReader<'_>) -> MvdCmd {
    let (op, extrabits) = read_mvd_cmd(reader);
    MvdCmd { op, extrabits }
}

/// `MSG_WriteMvdCmd` as an `MvdCmd` value.
pub fn write_mvd_cmd_t(buf: &mut SizeBuf, cmd: MvdCmd) {
    write_mvd_cmd(buf, cmd.op, cmd.extrabits);
}

/// `GtvServerOpT` (`codecs/mvd.ts`): GTV server-to-client ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum GtvServerOp {
    GtsHello = 0,
    GtsPong = 1,
    GtsStreamStart = 2,
    GtsStreamStop = 3,
    GtsStreamData = 4,
    GtsError = 5,
    GtsBadrequest = 6,
    GtsNoaccess = 7,
    GtsDisconnect = 8,
    GtsReconnect = 9,
}

/// `GtvClientOpT` (`codecs/mvd.ts`): GTV client-to-server ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum GtvClientOp {
    GtcHello = 0,
    GtcPing = 1,
    GtcStreamStart = 2,
    GtcStreamStop = 3,
    GtcStringcmd = 4,
}

/// `MSG_ReadMvdCmd`: (op, extrabits).
pub fn read_mvd_cmd(reader: &mut MessageReader<'_>) -> (i64, i64) {
    let byte = reader.byte() as i64;
    (byte & SVCMD_MASK, (byte & 0xff) >> SVCMD_BITS)
}

/// `MSG_ValidMvdClientNumber`.
pub fn valid_mvd_client_number(number: i64) -> bool {
    number >= 0 && number < CLIENTNUM_NONE
}

/// `MSG_WriteMvdPlayersEnd`.
pub fn write_mvd_players_end(buf: &mut SizeBuf) {
    buf.write_byte(CLIENTNUM_NONE as u8);
}

/// Wire player state (`PlayerStateT` subset used by the MVD delta).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub pm_type: i32,
    pub origin: [i32; 3],
    pub origin_f: [f64; 3],
    pub q2pro_fog: crate::q2pro_scalars::Q2ProFog,
    pub velocity: [i32; 3],
    pub pm_time: i32,
    pub pm_flags: i32,
    pub gravity: i32,
    pub viewheight: i32,
    pub gunrate: i32,
    pub team_id: i32,
    pub viewoffset: [f64; 3],
    pub viewangles: [f64; 3],
    pub kick_angles: [f64; 3],
    pub gunindex: i32,
    pub gunframe: i32,
    pub gunoffset: [f64; 3],
    pub gunangles: [f64; 3],
    pub blend: [f64; 4],
    pub damage_blend: [f64; 4],
    pub gunskin: i32,
    pub fov: i64,
    pub rdflags: i64,
    pub stats: [i32; MAX_STATS_NEW],
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            pm_type: 0,
            origin: [0; 3],
            origin_f: [0.0; 3],
            q2pro_fog: crate::q2pro_scalars::Q2ProFog {
                color: [0; 3],
                density: 0,
                sky_factor: 0,
                height_density: 0,
                height_falloff: 0,
                height_start_color: [0; 3],
                height_end_color: [0; 3],
                height_start_distance: 0,
                height_end_distance: 0,
            },
            velocity: [0; 3],
            pm_time: 0,
            pm_flags: 0,
            gravity: 0,
            viewheight: 0,
            gunrate: 0,
            team_id: 0,
            viewoffset: [0.0; 3],
            viewangles: [0.0; 3],
            kick_angles: [0.0; 3],
            gunindex: 0,
            gunframe: 0,
            gunoffset: [0.0; 3],
            gunangles: [0.0; 3],
            blend: [0.0; 4],
            damage_blend: [0.0; 4],
            gunskin: 0,
            fov: 0,
            rdflags: 0,
            stats: [0; MAX_STATS_NEW],
        }
    }
}

/// `MSG_WriteDeltaMvdPlayerstate`. `to == None` writes the removal.
pub fn write_delta_mvd_playerstate(
    buf: &mut SizeBuf,
    from: Option<&PlayerState>,
    to: Option<&PlayerState>,
    number: i64,
    force: bool,
) -> Result<bool, String> {
    if !valid_mvd_client_number(number) {
        return Err(format!("MSG_WriteDeltaMvdPlayerstate: bad number: {number}"));
    }
    let to = match to {
        None => {
            buf.write_byte(number as u8);
            buf.write_short(PPS_MOREBITS as i16);
            return Ok(true);
        }
        Some(to) => to,
    };
    let default_state = PlayerState::default();
    let from = from.unwrap_or(&default_state);
    let mut pflags: i32 = 0;
    if to.pm_type != from.pm_type {
        pflags |= PPS_M_TYPE;
    }
    if to.origin[0] != from.origin[0] || to.origin[1] != from.origin[1] {
        pflags |= PPS_M_ORIGIN;
    }
    if to.origin[2] != from.origin[2] {
        pflags |= PPS_M_ORIGIN2;
    }
    if to.viewoffset != from.viewoffset {
        pflags |= PPS_VIEWOFFSET;
    }
    let to_yaw0 = angle2short(to.viewangles[0] as f32);
    let to_yaw1 = angle2short(to.viewangles[1] as f32);
    let to_yaw2 = angle2short(to.viewangles[2] as f32);
    if to_yaw0 != angle2short(from.viewangles[0] as f32) || to_yaw1 != angle2short(from.viewangles[1] as f32) {
        pflags |= PPS_VIEWANGLES;
    }
    if to_yaw2 != angle2short(from.viewangles[2] as f32) {
        pflags |= PPS_VIEWANGLE2;
    }
    if to.kick_angles != from.kick_angles {
        pflags |= PPS_KICKANGLES;
    }
    if to.blend != from.blend {
        pflags |= PPS_BLEND;
    }
    if to.fov != from.fov {
        pflags |= PPS_FOV;
    }
    if to.rdflags != from.rdflags {
        pflags |= PPS_RDFLAGS;
    }
    if to.gunindex != from.gunindex {
        pflags |= PPS_WEAPONINDEX;
    }
    if to.gunframe != from.gunframe {
        pflags |= PPS_WEAPONFRAME;
    }
    if to.gunoffset != from.gunoffset {
        pflags |= PPS_GUNOFFSET;
    }
    if to.gunangles != from.gunangles {
        pflags |= PPS_GUNANGLES;
    }
    let mut statbits: i32 = 0;
    for i in 0..MAX_STATS_OLD {
        if to.stats[i] != from.stats[i] {
            statbits |= 1 << i;
        }
    }
    if statbits != 0 {
        pflags |= PPS_STATS;
    }
    if pflags == 0 && !force {
        return Ok(false);
    }
    buf.write_byte(number as u8);
    buf.write_short((pflags & 0xffff) as i16);
    if pflags & PPS_M_TYPE != 0 {
        buf.write_byte(to.pm_type as u8);
    }
    if pflags & PPS_M_ORIGIN != 0 {
        buf.write_short(to.origin[0] as i16);
        buf.write_short(to.origin[1] as i16);
    }
    if pflags & PPS_M_ORIGIN2 != 0 {
        buf.write_short(to.origin[2] as i16);
    }
    if pflags & PPS_VIEWOFFSET != 0 {
        for value in to.viewoffset {
            buf.write_byte((value * 4.0).trunc() as u8);
        }
    }
    if pflags & PPS_VIEWANGLES != 0 {
        buf.write_short(to_yaw0);
        buf.write_short(to_yaw1);
    }
    if pflags & PPS_VIEWANGLE2 != 0 {
        buf.write_short(to_yaw2);
    }
    if pflags & PPS_KICKANGLES != 0 {
        for value in to.kick_angles {
            buf.write_byte((value * 4.0).trunc() as u8);
        }
    }
    if pflags & PPS_WEAPONINDEX != 0 {
        buf.write_byte(to.gunindex as u8);
    }
    if pflags & PPS_WEAPONFRAME != 0 {
        buf.write_byte(to.gunframe as u8);
    }
    if pflags & PPS_GUNOFFSET != 0 {
        for value in to.gunoffset {
            buf.write_byte((value * 4.0).trunc() as u8);
        }
    }
    if pflags & PPS_GUNANGLES != 0 {
        for value in to.gunangles {
            buf.write_byte((value * 4.0).trunc() as u8);
        }
    }
    if pflags & PPS_BLEND != 0 {
        for value in to.blend {
            buf.write_byte((value * 255.0).trunc() as u8);
        }
    }
    if pflags & PPS_FOV != 0 {
        buf.write_byte(to.fov as u8);
    }
    if pflags & PPS_RDFLAGS != 0 {
        buf.write_byte(to.rdflags as u8);
    }
    if pflags & PPS_STATS != 0 {
        buf.write_long(statbits);
        for i in 0..MAX_STATS_OLD {
            if statbits & (1 << i) != 0 {
                buf.write_short(to.stats[i] as i16);
            }
        }
    }
    Ok(true)
}

/// `MSG_ReadDeltaMvdPlayerstateBody`: (removed, state).
pub fn read_delta_mvd_playerstate_body(
    reader: &mut MessageReader<'_>,
    from: Option<&PlayerState>,
    number: i64,
) -> (bool, PlayerState) {
    let pflags = reader.short() as i32 & 0xffff;
    let mut ps = from.cloned().unwrap_or_default();
    if pflags == PPS_MOREBITS {
        return (true, ps);
    }
    if pflags & PPS_M_TYPE != 0 {
        ps.pm_type = reader.byte() as i32;
    }
    if pflags & PPS_M_ORIGIN != 0 {
        ps.origin[0] = reader.short() as i32;
        ps.origin[1] = reader.short() as i32;
    }
    if pflags & PPS_M_ORIGIN2 != 0 {
        ps.origin[2] = reader.short() as i32;
    }
    if pflags & PPS_VIEWOFFSET != 0 {
        for value in &mut ps.viewoffset {
            *value = reader.char() as f64 * 0.25;
        }
    }
    if pflags & PPS_VIEWANGLES != 0 {
        ps.viewangles[0] = short2angle(reader.short()) as f64;
        ps.viewangles[1] = short2angle(reader.short()) as f64;
    }
    if pflags & PPS_VIEWANGLE2 != 0 {
        ps.viewangles[2] = short2angle(reader.short()) as f64;
    }
    if pflags & PPS_KICKANGLES != 0 {
        for value in &mut ps.kick_angles {
            *value = reader.char() as f64 * 0.25;
        }
    }
    if pflags & PPS_WEAPONINDEX != 0 {
        ps.gunindex = reader.byte() as i32;
    }
    if pflags & PPS_WEAPONFRAME != 0 {
        ps.gunframe = reader.byte() as i32;
    }
    if pflags & PPS_GUNOFFSET != 0 {
        for value in &mut ps.gunoffset {
            *value = reader.char() as f64 * 0.25;
        }
    }
    if pflags & PPS_GUNANGLES != 0 {
        for value in &mut ps.gunangles {
            *value = reader.char() as f64 * 0.25;
        }
    }
    if pflags & PPS_BLEND != 0 {
        for value in &mut ps.blend {
            *value = reader.byte() as f64 / 255.0;
        }
    }
    if pflags & PPS_FOV != 0 {
        ps.fov = reader.byte() as i64;
    }
    if pflags & PPS_RDFLAGS != 0 {
        ps.rdflags = reader.byte() as i64;
    }
    if pflags & PPS_STATS != 0 {
        let statbits = reader.long() as u32;
        for i in 0..MAX_STATS_OLD {
            if statbits & (1 << i) != 0 {
                ps.stats[i] = reader.short() as i32;
            }
        }
    }
    let _ = number;
    (false, ps)
}

/// `MSG_ReadDeltaMvdPlayerstate`.
pub fn read_delta_mvd_playerstate(
    reader: &mut MessageReader<'_>,
    from: Option<&PlayerState>,
) -> (i64, bool, PlayerState) {
    let number = reader.byte() as i64;
    let (removed, ps) = read_delta_mvd_playerstate_body(reader, from, number);
    (number, removed, ps)
}

/// `MvdPlayerReadResultT` (`codecs/mvd.ts`): number, removal flag,
/// and the decoded player state.
#[derive(Clone, Debug, PartialEq)]
pub struct MvdPlayerReadResult {
    pub number: i64,
    pub removed: bool,
    pub ps: PlayerState,
}

/// `MSG_ReadDeltaMvdPlayerstate` as an `MvdPlayerReadResult`.
pub fn read_delta_mvd_playerstate_t(
    reader: &mut MessageReader<'_>,
    from: Option<&PlayerState>,
) -> MvdPlayerReadResult {
    let (number, removed, ps) = read_delta_mvd_playerstate(reader, from);
    MvdPlayerReadResult { number, removed, ps }
}

/// Rerelease delta helpers.
fn scaled_short(x: f64, scale: f64) -> i16 {
    (x * scale).trunc().clamp(-32768.0, 32767.0) as i16
}

fn blend_byte(x: f64) -> u8 {
    (x * 255.0).trunc().clamp(0.0, 255.0) as u8
}

fn packed_gun_index(ps: &PlayerState) -> i32 {
    (ps.gunindex & 0x1fff) | ((ps.gunskin & 0x7) << GUNINDEX_BITS)
}

fn blend_changed(from: &PlayerState, to: &PlayerState) -> bool {
    for i in 0..4 {
        if blend_byte(to.blend[i]) != blend_byte(from.blend[i]) {
            return true;
        }
        if blend_byte(to.damage_blend[i]) != blend_byte(from.damage_blend[i]) {
            return true;
        }
    }
    false
}

fn write_delta_blend(buf: &mut SizeBuf, from: &PlayerState, to: &PlayerState) {
    let mut bflags: u8 = 0;
    for i in 0..4 {
        if blend_byte(to.blend[i]) != blend_byte(from.blend[i]) {
            bflags |= 1 << i;
        }
        if blend_byte(to.damage_blend[i]) != blend_byte(from.damage_blend[i]) {
            bflags |= 1 << (4 + i);
        }
    }
    buf.write_byte(bflags);
    for i in 0..4 {
        if bflags & (1 << i) != 0 {
            buf.write_byte(blend_byte(to.blend[i]));
        }
    }
    for i in 0..4 {
        if bflags & (1 << (4 + i)) != 0 {
            buf.write_byte(blend_byte(to.damage_blend[i]));
        }
    }
}

fn read_delta_blend(reader: &mut MessageReader<'_>, ps: &mut PlayerState) {
    let bflags = reader.byte();
    for i in 0..4 {
        if bflags & (1 << i) != 0 {
            ps.blend[i] = reader.byte() as f64 / 255.0;
        }
    }
    for i in 0..4 {
        if bflags & (1 << (4 + i)) != 0 {
            ps.damage_blend[i] = reader.byte() as f64 / 255.0;
        }
    }
}

/// `MSG_WriteDeltaMvdPlayerstateRerelease`. `to == None` writes the removal.
pub fn write_delta_mvd_playerstate_rerelease(
    buf: &mut SizeBuf,
    from: Option<&PlayerState>,
    to: Option<&PlayerState>,
    number: i64,
    force: bool,
) -> Result<bool, String> {
    if !valid_mvd_client_number(number) {
        return Err(format!("MSG_WriteDeltaMvdPlayerstateRerelease: bad number: {number}"));
    }
    let to = match to {
        None => {
            buf.write_byte(number as u8);
            buf.write_short(PPS_MOREBITS as i16);
            return Ok(true);
        }
        Some(to) => to,
    };
    let default_state = PlayerState::default();
    let f = from.unwrap_or(&default_state);
    let mut pflags: i32 = 0;
    if to.pm_type != f.pm_type {
        pflags |= PPS_M_TYPE;
    }
    if to.origin[0] != f.origin[0] || to.origin[1] != f.origin[1] {
        pflags |= PPS_M_ORIGIN;
    }
    if to.origin[2] != f.origin[2] {
        pflags |= PPS_M_ORIGIN2;
    }
    let viewoff = |p: &PlayerState| {
        [
            scaled_short(p.viewoffset[0], RERELEASE_VIEWOFFSET_SCALE),
            scaled_short(p.viewoffset[1], RERELEASE_VIEWOFFSET_SCALE),
            scaled_short(p.viewoffset[2], RERELEASE_VIEWOFFSET_SCALE),
        ]
    };
    let from_viewoff = viewoff(f);
    let to_viewoff = viewoff(to);
    if to_viewoff != from_viewoff {
        pflags |= PPS_VIEWOFFSET;
    }
    let to_yaw0 = angle2short(to.viewangles[0] as f32);
    let to_yaw1 = angle2short(to.viewangles[1] as f32);
    let to_yaw2 = angle2short(to.viewangles[2] as f32);
    if to_yaw0 != angle2short(f.viewangles[0] as f32) || to_yaw1 != angle2short(f.viewangles[1] as f32) {
        pflags |= PPS_VIEWANGLES;
    }
    if to_yaw2 != angle2short(f.viewangles[2] as f32) {
        pflags |= PPS_VIEWANGLE2;
    }
    let kick = |p: &PlayerState| {
        [
            scaled_short(p.kick_angles[0], RERELEASE_KICKANGLES_SCALE),
            scaled_short(p.kick_angles[1], RERELEASE_KICKANGLES_SCALE),
            scaled_short(p.kick_angles[2], RERELEASE_KICKANGLES_SCALE),
        ]
    };
    let from_kick = kick(f);
    let to_kick = kick(to);
    if to_kick != from_kick {
        pflags |= PPS_KICKANGLES;
    }
    if blend_changed(f, to) {
        pflags |= PPS_BLEND;
    }
    if to.fov != f.fov {
        pflags |= PPS_FOV;
    }
    if to.rdflags != f.rdflags {
        pflags |= PPS_RDFLAGS;
    }
    let to_gun_index = packed_gun_index(to);
    let from_gun_index = packed_gun_index(f);
    if to_gun_index != from_gun_index {
        pflags |= PPS_WEAPONINDEX;
    }
    if to.gunframe != f.gunframe {
        pflags |= PPS_WEAPONFRAME;
    }
    let gunoffset = |p: &PlayerState| {
        [
            scaled_short(p.gunoffset[0], RERELEASE_GUNOFFSET_SCALE),
            scaled_short(p.gunoffset[1], RERELEASE_GUNOFFSET_SCALE),
            scaled_short(p.gunoffset[2], RERELEASE_GUNOFFSET_SCALE),
        ]
    };
    let from_gunoffset = gunoffset(f);
    let to_gunoffset = gunoffset(to);
    if to_gunoffset != from_gunoffset {
        pflags |= PPS_GUNOFFSET;
    }
    let gunangles = |p: &PlayerState| {
        [
            scaled_short(p.gunangles[0], RERELEASE_GUNANGLES_SCALE),
            scaled_short(p.gunangles[1], RERELEASE_GUNANGLES_SCALE),
            scaled_short(p.gunangles[2], RERELEASE_GUNANGLES_SCALE),
        ]
    };
    let from_gunangles = gunangles(f);
    let to_gunangles = gunangles(to);
    if to_gunangles != from_gunangles {
        pflags |= PPS_GUNANGLES;
    }
    let mut statbits: u64 = 0;
    for i in 0..MAX_STATS_NEW {
        if to.stats[i] != f.stats[i] {
            statbits |= 1u64 << i;
        }
    }
    if statbits != 0 {
        pflags |= PPS_STATS;
    }
    if pflags == 0 && !force {
        return Ok(false);
    }
    buf.write_byte(number as u8);
    buf.write_short((pflags & 0xffff) as i16);
    if pflags & PPS_M_TYPE != 0 {
        buf.write_byte(to.pm_type as u8);
    }
    if pflags & PPS_M_ORIGIN != 0 {
        buf.write_short(to.origin[0] as i16);
        buf.write_short(to.origin[1] as i16);
    }
    if pflags & PPS_M_ORIGIN2 != 0 {
        buf.write_short(to.origin[2] as i16);
    }
    if pflags & PPS_VIEWOFFSET != 0 {
        for value in to_viewoff {
            buf.write_short(value);
        }
    }
    if pflags & PPS_VIEWANGLES != 0 {
        buf.write_short(to_yaw0);
        buf.write_short(to_yaw1);
    }
    if pflags & PPS_VIEWANGLE2 != 0 {
        buf.write_short(to_yaw2);
    }
    if pflags & PPS_KICKANGLES != 0 {
        for value in to_kick {
            buf.write_short(value);
        }
    }
    if pflags & PPS_WEAPONINDEX != 0 {
        buf.write_short(to_gun_index as i16);
    }
    if pflags & PPS_WEAPONFRAME != 0 {
        buf.write_short(to.gunframe as i16);
    }
    if pflags & PPS_GUNOFFSET != 0 {
        for value in to_gunoffset {
            buf.write_short(value);
        }
    }
    if pflags & PPS_GUNANGLES != 0 {
        for value in to_gunangles {
            buf.write_short(value);
        }
    }
    if pflags & PPS_BLEND != 0 {
        write_delta_blend(buf, f, to);
    }
    if pflags & PPS_FOV != 0 {
        buf.write_byte(to.fov as u8);
    }
    if pflags & PPS_RDFLAGS != 0 {
        buf.write_byte(to.rdflags as u8);
    }
    if pflags & PPS_STATS != 0 {
        buf.write_long(statbits as i32);
        buf.write_long((statbits >> 32) as i32);
        for i in 0..MAX_STATS_NEW {
            if statbits & (1u64 << i) != 0 {
                buf.write_short(to.stats[i] as i16);
            }
        }
    }
    Ok(true)
}

/// `MSG_ReadDeltaMvdPlayerstateRereleaseBody`: (removed, state).
pub fn read_delta_mvd_playerstate_rerelease_body(
    reader: &mut MessageReader<'_>,
    from: Option<&PlayerState>,
    number: i64,
) -> (bool, PlayerState) {
    let pflags = reader.short() as i32 & 0xffff;
    let mut ps = from.cloned().unwrap_or_default();
    if pflags == PPS_MOREBITS {
        return (true, ps);
    }
    if pflags & PPS_M_TYPE != 0 {
        ps.pm_type = reader.byte() as i32;
    }
    if pflags & PPS_M_ORIGIN != 0 {
        ps.origin[0] = reader.short() as i32;
        ps.origin[1] = reader.short() as i32;
    }
    if pflags & PPS_M_ORIGIN2 != 0 {
        ps.origin[2] = reader.short() as i32;
    }
    if pflags & PPS_VIEWOFFSET != 0 {
        for value in &mut ps.viewoffset {
            *value = reader.short() as f64 / RERELEASE_VIEWOFFSET_SCALE;
        }
    }
    if pflags & PPS_VIEWANGLES != 0 {
        ps.viewangles[0] = short2angle(reader.short()) as f64;
        ps.viewangles[1] = short2angle(reader.short()) as f64;
    }
    if pflags & PPS_VIEWANGLE2 != 0 {
        ps.viewangles[2] = short2angle(reader.short()) as f64;
    }
    if pflags & PPS_KICKANGLES != 0 {
        for value in &mut ps.kick_angles {
            *value = reader.short() as f64 / RERELEASE_KICKANGLES_SCALE;
        }
    }
    if pflags & PPS_WEAPONINDEX != 0 {
        let packed = (reader.short() as u32) & 0xffff;
        ps.gunindex = (packed & 0x1fff) as i32;
        ps.gunskin = ((packed >> GUNINDEX_BITS) & 0x7) as i32;
    }
    if pflags & PPS_WEAPONFRAME != 0 {
        ps.gunframe = (reader.short() as u32 & 0xffff) as i32;
    }
    if pflags & PPS_GUNOFFSET != 0 {
        for value in &mut ps.gunoffset {
            *value = reader.short() as f64 / RERELEASE_GUNOFFSET_SCALE;
        }
    }
    if pflags & PPS_GUNANGLES != 0 {
        for value in &mut ps.gunangles {
            *value = reader.short() as f64 / RERELEASE_GUNANGLES_SCALE;
        }
    }
    if pflags & PPS_BLEND != 0 {
        read_delta_blend(reader, &mut ps);
    }
    if pflags & PPS_FOV != 0 {
        ps.fov = reader.byte() as i64;
    }
    if pflags & PPS_RDFLAGS != 0 {
        ps.rdflags = reader.byte() as i64;
    }
    if pflags & PPS_STATS != 0 {
        let statbits = (reader.long() as u32 as u64) | ((reader.long() as u32 as u64) << 32);
        for i in 0..MAX_STATS_NEW {
            if statbits & (1u64 << i) != 0 {
                ps.stats[i] = reader.short() as i32;
            }
        }
    }
    let _ = number;
    (false, ps)
}

/// `MSG_ReadDeltaMvdPlayerstateRerelease`.
pub fn read_delta_mvd_playerstate_rerelease(
    reader: &mut MessageReader<'_>,
    from: Option<&PlayerState>,
) -> (i64, bool, PlayerState) {
    let number = reader.byte() as i64;
    let (removed, ps) = read_delta_mvd_playerstate_rerelease_body(reader, from, number);
    (number, removed, ps)
}

/// `readMvdPlayer` in `network/q2/codecs/mvd.ts`: profile-aware delta
/// decode (classic, rerelease, and Q2PRO extended forms).
pub fn read_mvd_player(
    reader: &mut MessageReader<'_>,
    from: Option<&PlayerState>,
    number: i64,
    profile: &MvdProfile,
) -> (bool, PlayerState) {
    if !profile.extended {
        return read_delta_mvd_playerstate_body(reader, from, number);
    }
    let mut flags = reader.short() as i32 & 0xffff;
    if flags & PPS_MOREBITS != 0 {
        if profile.fog {
            flags |= (reader.byte() as i32) << 16;
        } else {
            return (true, from.cloned().unwrap_or_default());
        }
    }
    let mut ps = from.cloned().unwrap_or_default();
    if flags & PPS_M_TYPE != 0 {
        ps.pm_type = reader.byte() as i32;
    }
    for axis in 0..3 {
        if flags & (if axis == 2 { PPS_M_ORIGIN2 } else { PPS_M_ORIGIN }) != 0 {
            if profile.rerelease {
                ps.origin_f[axis] = reader.float() as f64;
            } else if profile.v2 {
                ps.origin[axis] = crate::q2pro_scalars::read_q2pro_int23(reader, ps.origin[axis]);
            } else {
                ps.origin[axis] = reader.short() as i32;
            }
        }
    }
    let vector = |reader: &mut MessageReader<'_>, target: &mut [f64; 3], scale: f64, short: bool| {
        for value in target.iter_mut() {
            *value = (if short { reader.short() as f64 } else { reader.char() as f64 }) / scale;
        }
    };
    if flags & PPS_VIEWOFFSET != 0 {
        vector(reader, &mut ps.viewoffset, if profile.rerelease { 16.0 } else { 4.0 }, profile.rerelease);
    }
    if flags & PPS_VIEWANGLES != 0 {
        ps.viewangles[0] = short2angle(reader.short()) as f64;
        ps.viewangles[1] = short2angle(reader.short()) as f64;
    }
    if flags & PPS_VIEWANGLE2 != 0 {
        ps.viewangles[2] = short2angle(reader.short()) as f64;
    }
    if flags & PPS_KICKANGLES != 0 {
        vector(reader, &mut ps.kick_angles, if profile.rerelease { 1024.0 } else { 4.0 }, profile.rerelease);
    }
    if flags & PPS_WEAPONINDEX != 0 {
        let packed = reader.short() as i32 & 0xffff;
        ps.gunindex = packed & 8191;
        ps.gunskin = packed >> 13;
    }
    if flags & PPS_WEAPONFRAME != 0 {
        ps.gunframe = if profile.rerelease {
            (reader.short() as u16) as i32
        } else {
            reader.byte() as i32
        };
    }
    if flags & PPS_GUNOFFSET != 0 {
        vector(reader, &mut ps.gunoffset, if profile.rerelease { 512.0 } else { 8.0 }, true);
    }
    if flags & PPS_GUNANGLES != 0 {
        vector(reader, &mut ps.gunangles, if profile.rerelease { 4096.0 } else { 65536.0 / 360.0 }, true);
    }
    if flags & PPS_BLEND != 0 {
        if profile.rerelease || profile.v2 {
            read_delta_blend(reader, &mut ps);
        } else {
            for value in ps.blend.iter_mut() {
                *value = reader.byte() as f64 / 255.0;
            }
        }
    }
    if flags & (1 << 17) != 0 {
        ps.q2pro_fog = crate::q2pro_scalars::read_q2pro_fog(reader, &ps.q2pro_fog);
    }
    if flags & PPS_FOV != 0 {
        ps.fov = reader.byte() as i64;
    }
    if flags & PPS_RDFLAGS != 0 {
        ps.rdflags = reader.byte() as i64;
    }
    if flags & PPS_STATS != 0 {
        let bits: u64 = if profile.rerelease {
            (reader.long() as u32 as u64) | ((reader.long() as u32 as u64) << 32)
        } else if profile.v2 {
            crate::q2pro_scalars::read_q2pro_var64(reader).unwrap_or(0)
        } else {
            reader.long() as u32 as u64
        };
        let limit = if profile.rerelease || profile.v2 { MAX_STATS_NEW } else { MAX_STATS_OLD };
        for index in 0..limit {
            if bits & (1u64 << index) != 0 {
                ps.stats[index] = reader.short() as i32;
            }
        }
    }
    (flags & (1 << 16) != 0, ps)
}

/// Maximum MVD message length (0x8000).
pub const MVD_MAX_MESSAGE: usize = 0x8000;

/// `mvdMagic`: the four magic bytes, little-endian.
pub fn mvd_magic() -> [u8; 4] {
    MVD_MAGIC.to_le_bytes()
}

/// `frameMvdMessage`: u16 length prefix plus payload.
pub fn frame_mvd_message(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.is_empty() || bytes.len() > MVD_MAX_MESSAGE {
        return Err("MVD message length outside 1..32768".to_string());
    }
    let mut result = Vec::with_capacity(bytes.len() + 2);
    result.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    result.extend_from_slice(bytes);
    Ok(result)
}

/// `MvdRecording`: framed append/close writing.
pub struct MvdRecording {
    started: bool,
    closed: bool,
}

impl MvdRecording {
    /// Create a recording.
    pub fn new() -> Self {
        Self {
            started: false,
            closed: false,
        }
    }

    /// Append one message.
    pub fn append(
        &mut self,
        message: &[u8],
        write: &mut dyn FnMut(&[u8]),
    ) -> Result<(), String> {
        if self.closed {
            return Err("MVD recording is closed".to_string());
        }
        let framed = frame_mvd_message(message)?;
        if !self.started {
            write(&mvd_magic());
            self.started = true;
        }
        write(&framed);
        Ok(())
    }

    /// Close the recording.
    pub fn close(&mut self, write: &mut dyn FnMut(&[u8])) {
        if self.closed {
            return;
        }
        if !self.started {
            write(&mvd_magic());
            self.started = true;
        }
        write(&[0, 0]);
        self.closed = true;
    }
}

#[cfg(test)]
mod mvd_tests {
    use super::*;

    #[test]
    fn profile_revisions() {
        let classic = mvd_profile(2010, 0).unwrap();
        assert_eq!(classic.protocol, Q2ProtocolIdentity::Q2Classic { version: 34 });
        assert_eq!(classic.max_config_strings, 2080);
        assert_eq!(classic.max_clients_index, 30);
        assert_eq!(classic.max_entities, 1024);
        let extended = mvd_profile(2011, 4).unwrap();
        assert!(extended.extended);
        assert_eq!(extended.max_config_strings, 13630);
        let v2 = mvd_profile(2013, 4 | 8).unwrap();
        assert!(v2.v2 && v2.fog);
        assert_eq!(v2.protocol, Q2ProtocolIdentity::Q2Q2Pro { version: 36, revision: 1026 });
        assert!(mvd_profile(2012, 8).is_err());
        let rerelease = mvd_profile(3038, 0).unwrap();
        assert!(rerelease.rerelease);
        assert_eq!(rerelease.protocol, Q2ProtocolIdentity::Q2Rerelease { version: 1038 });
        assert_eq!(rerelease.max_config_strings, 12448);
        assert!(mvd_profile(1999, 0).is_err());
    }

    #[test]
    fn header_wire() {
        let mut buf = SizeBuf::new(4096);
        // Classic revision (<2012): flags ride in the opcode.
        buf.write_byte(4);
        buf.write_long(37);
        buf.write_short(2010);
        buf.write_long(7);
        buf.write_string(Some("base"));
        buf.write_short(0);
        buf.write_short(0);
        buf.write_string(Some("q2dm1"));
        buf.write_short(30);
        buf.write_string(Some("16"));
        buf.write_short(2080);
        buf.write_byte(0);
        let header = read_mvd_header(&buf.data[..buf.offset]).unwrap();
        assert_eq!(header.server_count, 7);
        assert_eq!(header.game_dir, "base");
        assert_eq!(header.level_name, "q2dm1");
        assert_eq!(header.max_clients, 16);
        assert_eq!(header.q2pro_version, None);
        assert!(header.frame_offset < buf.offset);
        assert!(read_mvd_header(&[0u8; 8]).is_err());
    }

    #[test]
    fn header() {
        assert_eq!(MVD_MAGIC, 0x3244564d);
        assert_eq!(PROTOCOL_MVD_CURRENT, 2013);
        assert_eq!((SVCMD_MASK, CLIENTNUM_NONE), (31, 255));
        let mut buf = SizeBuf::new(4);
        write_mvd_cmd(&mut buf, 6, 3);
        assert_eq!(buf.data[0], (6 | (3 << 5)) as u8);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        assert_eq!(read_mvd_cmd(&mut reader), (6, 3));
    }

    #[test]
    fn rerelease_roundtrip() {
        let from = PlayerState::default();
        let mut to = PlayerState::default();
        to.viewoffset = [1.0, 2.0, 3.0];
        to.viewangles = [90.0, 135.0, 0.0];
        to.gunindex = 42;
        to.gunskin = 3;
        to.gunframe = 7;
        to.gunoffset = [0.5, -0.5, 1.25];
        to.blend = [1.0, 0.5, 0.0, 0.25];
        to.stats[40] = 99;
        to.fov = 90;
        let mut buf = SizeBuf::new(512);
        assert!(write_delta_mvd_playerstate_rerelease(&mut buf, Some(&from), Some(&to), 5, false).unwrap());
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let (number, removed, ps) = read_delta_mvd_playerstate_rerelease(&mut reader, Some(&from));
        assert_eq!(number, 5);
        assert!(!removed);
        assert_eq!(ps.viewoffset, [1.0, 2.0, 3.0]);
        assert_eq!((ps.gunindex, ps.gunskin, ps.gunframe), (42, 3, 7));
        assert_eq!(ps.viewangles[0], 90.0);
        assert_eq!(ps.viewangles[1], 135.0);
        assert_eq!(ps.gunoffset, [0.5, -0.5, 1.25]);
        assert_eq!(ps.stats[40], 99);
        assert_eq!(ps.fov, 90);
        assert_eq!(ps.blend[0], 1.0);
    }

    #[test]
    fn rerelease_removal_and_bounds() {
        let mut buf = SizeBuf::new(64);
        assert!(write_delta_mvd_playerstate_rerelease(&mut buf, None, None, 3, false).unwrap());
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let (number, removed, _) = read_delta_mvd_playerstate_rerelease(&mut reader, None);
        assert_eq!((number, removed), (3, true));
        assert!(write_delta_mvd_playerstate_rerelease(&mut SizeBuf::new(64), None, None, 255, false).is_err());
        let same = PlayerState::default();
        assert!(!write_delta_mvd_playerstate_rerelease(&mut SizeBuf::new(64), Some(&same), Some(&same), 1, false).unwrap());
    }

    #[test]
    fn numbers() {
        assert!(valid_mvd_client_number(0));
        assert!(valid_mvd_client_number(254));
        assert!(!valid_mvd_client_number(255));
        assert!(!valid_mvd_client_number(-1));
        let mut buf = SizeBuf::new(2);
        write_mvd_players_end(&mut buf);
        assert_eq!(buf.data[0], 255);
    }

    #[test]
    fn player_delta_roundtrip() {
        let from = PlayerState::default();
        let mut to = from.clone();
        to.pm_type = 3;
        to.origin = [100, -200, 300];
        to.fov = 90;
        to.stats[5] = 42;
        let mut buf = SizeBuf::new(64);
        assert!(write_delta_mvd_playerstate(&mut buf, Some(&from), Some(&to), 7, false).unwrap());
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let (number, removed, back) = read_delta_mvd_playerstate(&mut reader, Some(&from));
        assert_eq!(number, 7);
        assert!(!removed);
        assert_eq!(back.pm_type, 3);
        assert_eq!(back.origin, to.origin);
        assert_eq!(back.fov, 90);
        assert_eq!(back.stats[5], 42);
        assert!(reader.finish().is_ok());
        // Removal roundtrip.
        let mut buf = SizeBuf::new(8);
        assert!(write_delta_mvd_playerstate(&mut buf, Some(&from), None, 4, false).unwrap());
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let (_, removed, _) = read_delta_mvd_playerstate(&mut reader, Some(&from));
        assert!(removed);
        // Bad number.
        let mut buf = SizeBuf::new(8);
        assert!(write_delta_mvd_playerstate(&mut buf, None, Some(&to), 255, false).is_err());
    }

    #[test]
    fn framing() {
        assert_eq!(mvd_magic(), [0x4d, 0x56, 0x44, 0x32]);
        assert_eq!(frame_mvd_message(&[1, 2]).unwrap(), vec![2, 0, 1, 2]);
        assert!(frame_mvd_message(&[]).is_err());
        assert!(frame_mvd_message(&vec![0u8; MVD_MAX_MESSAGE + 1]).is_err());
    }

    #[test]
    fn recording_appends_and_closes() {
        let mut output = Vec::new();
        let mut recording = MvdRecording::new();
        {
            let mut write = |bytes: &[u8]| {
                output.extend_from_slice(bytes);
            };
            recording.append(&[9, 9], &mut write).unwrap();
            recording.close(&mut write);
            recording.close(&mut write);
        }
        assert_eq!(&output[..4], &mvd_magic());
        assert_eq!(&output[4..8], &[2, 0, 9, 9]);
        assert_eq!(&output[8..10], &[0, 0]);
        let mut appends_after_close = {
            let mut sink = |_: &[u8]| {};
            recording.append(&[1], &mut sink)
        };
        assert!(appends_after_close.is_err());
    }

    #[test]
    fn flag_layout() {
        assert_eq!((PPS_M_TYPE, PPS_M_ORIGIN2, PPS_MOREBITS), (1, 4, 32768));
        assert_eq!((MVF_NOMSGS, MVF_EXTLIMITS_2), (1, 8));
        assert_eq!(MAX_STATS_OLD, 32);
        assert_eq!(PROTOCOL_MVD_RERELEASE, 3038);
    }

    #[test]
    fn rerelease_round_trip() {
        use crate::coord::{MessageReader, SizeBuf};
        let mut to = PlayerState::default();
        to.pm_type = 4;
        to.origin = [100, -200, 300];
        to.viewoffset = [0.5, -0.25, 1.0];
        to.viewangles = [90.0, -45.0, 10.0];
        to.gunindex = 5;
        to.gunskin = 3;
        to.gunframe = 7;
        to.fov = 90;
        to.stats[0] = 42;
        let mut buf = SizeBuf::new(64);
        write_delta_mvd_playerstate_rerelease(&mut buf, None, Some(&to), 4, true).unwrap();
        let mut reader = MessageReader::new(buf.bytes());
        let (number, removed, decoded) = read_delta_mvd_playerstate_rerelease(&mut reader, None);
        assert_eq!(number, 4);
        assert!(!removed);
        assert_eq!(decoded.pm_type, 4);
        assert_eq!(decoded.origin, [100, -200, 300]);
        assert_eq!(decoded.viewoffset, [0.5, -0.25, 1.0]);
        // Short angles quantize to 1/182 degrees.
        assert!((decoded.viewangles[0] - 90.0).abs() < 0.01);
        assert!((decoded.viewangles[1] + 45.0).abs() < 0.01);
        assert!((decoded.viewangles[2] - 10.0).abs() < 0.01);
        assert_eq!(decoded.gunindex, 5);
        assert_eq!(decoded.gunskin, 3);
        assert_eq!(decoded.gunframe, 7);
        assert_eq!(decoded.fov, 90);
        assert_eq!(decoded.stats[0], 42);
    }

    #[test]
    fn rerelease_removed_round_trip() {
        use crate::coord::{MessageReader, SizeBuf};
        let mut buf = SizeBuf::new(64);
        write_delta_mvd_playerstate_rerelease(&mut buf, None, None, 2, false).unwrap();
        let mut reader = MessageReader::new(buf.bytes());
        let (number, removed, _) = read_delta_mvd_playerstate_rerelease(&mut reader, None);
        assert_eq!((number, removed), (2, true));
    }

    #[test]
    fn mvd_player_extended_dispatch() {
        use crate::coord::{MessageReader, SizeBuf};
        // Hand-crafted extended rerelease frame: flags word, float origin,
        // packed weapon index, gun frame word.
        let mut buf = SizeBuf::new(64);
        buf.write_byte(7);
        buf.write_short((PPS_M_TYPE | PPS_M_ORIGIN | PPS_M_ORIGIN2 | PPS_WEAPONINDEX | PPS_WEAPONFRAME) as i16);
        buf.write_byte(4);
        buf.write_float(12.5);
        buf.write_float(-3.25);
        buf.write_float(100.0);
        buf.write_short((9 | (2 << 13)) as i16);
        buf.write_short(3);
        let profile = MvdProfile {
            revision: PROTOCOL_MVD_RERELEASE,
            flags: 0,
            protocol: crate::mvd::Q2ProtocolIdentity::Q2Rerelease { version: 1038 },
            rerelease: true,
            extended: true,
            v2: false,
            fog: true,
            max_config_strings: 0,
            max_clients_index: 0,
            max_entities: 0,
        };
        let mut reader = MessageReader::new(buf.bytes());
        let number = reader.byte() as i64;
        assert_eq!(number, 7);
        let (removed, decoded) = read_mvd_player(&mut reader, None, number, &profile);
        assert!(!removed);
        assert_eq!(decoded.pm_type, 4);
        assert_eq!(decoded.origin_f, [12.5, -3.25, 100.0]);
        assert_eq!(decoded.gunindex, 9);
        assert_eq!(decoded.gunskin, 2);
        assert_eq!(decoded.gunframe, 3);
        // Non-extended profiles fall back to the classic body.
        let mut to = PlayerState::default();
        to.pm_type = 4;
        let mut buf = SizeBuf::new(64);
        write_delta_mvd_playerstate(&mut buf, None, Some(&to), 1, true).unwrap();
        let classic = MvdProfile { rerelease: false, extended: false, ..profile.clone() };
        let mut reader = MessageReader::new(buf.bytes());
        let number = reader.byte() as i64;
        let (removed, decoded) = read_mvd_player(&mut reader, None, number, &classic);
        assert!(!removed);
        assert_eq!(decoded.pm_type, 4);
    }
}
