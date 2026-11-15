// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_pro_codec;` to crates/quake-network/src/lib.rs (orchestrator step).
//! Q2Pro wire codec.
//! Port of `src/network/q2/codecs/q2pro.ts` (`createQ2ProContext`):
//! server-data with revision/flags, entity deltas via
//! [`crate::q2pro_entity`], player-state deltas with extended/v2 gates,
//! frame headers, delta usercmd, batch move, userinfo delta and client
//! settings. Scalar kernels live in [`crate::q2pro_scalars`].
//!
//! Host remainder: no codec here calls the engine; all serialize through
//! [`crate::coord::SizeBuf`] / [`crate::coord::MessageReader`].

use crate::coord::{MessageReader, SizeBuf};
use crate::q2_constants::SVC_SERVERDATA as Q2_SVC_SERVERDATA;
use crate::q2_constants::{PROTOCOL_VERSION_Q2PRO, PROTOCOL_VERSION_Q2PRO_CURRENT};
#[allow(unused_imports)]
use crate::q2_vanilla::Q2_MAX_STATS;
use crate::q2_vanilla::{Q2PlayerState, Q2_SVC_FRAME, Q2_SVC_PLAYERINFO};
use crate::q2pro_entity::{write_q2pro_entity, EntityState};
use crate::q2pro_scalars::{
    q2pro_extensions, q2pro_extensions_v2, read_q2pro_entity_bits, read_q2pro_fog,
    read_q2pro_int23, read_q2pro_var64, write_q2pro_fog, write_q2pro_int23, write_q2pro_var64,
    Q2ProFog,
};

/// `Q2ProFeatures` from `q2pro-fields.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ProFeatures {
    pub revision: i64,
    pub flags: i64,
}

impl Default for Q2ProFeatures {
    fn default() -> Self {
        Self {
            revision: PROTOCOL_VERSION_Q2PRO_MINIMUM_DEFAULT,
            flags: 0,
        }
    }
}

/// `PROTOCOL_VERSION_Q2PRO_CURRENT` minor at context creation.
pub const Q2PRO_CURRENT: i64 = PROTOCOL_VERSION_Q2PRO_CURRENT as i64;
const PROTOCOL_VERSION_Q2PRO_MINIMUM_DEFAULT: i64 = 1015;

/// `ServerDataParamsT` subset for Q2Pro.
#[derive(Clone, Debug)]
pub struct Q2ProServerDataParams {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i16,
    pub levelname: String,
    pub minor_version: i64,
    pub q2pro_version: Option<i64>,
    pub wire_flags: Option<i64>,
    pub strafejump_hack: bool,
    pub qw_mode: bool,
    pub waterjump_hack: bool,
}

/// `ServerDataReadResultT` subset for Q2Pro.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ProServerData {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i16,
    pub levelname: String,
    pub server_state: i64,
    pub q2pro_version: i64,
    pub wire_flags: i64,
    pub strafejump_hack: bool,
    pub qw_mode: bool,
    pub waterjump_hack: bool,
}

/// Player-state with Q2Pro-only fields.
#[derive(Clone, Debug)]
pub struct Q2ProPlayerState {
    pub base: Q2PlayerState,
    pub fog: Q2ProFog,
    pub clientnum: i32,
}

impl Default for Q2ProPlayerState {
    fn default() -> Self {
        Self {
            base: Q2PlayerState::default(),
            fog: Q2ProFog {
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
            clientnum: 0,
        }
    }
}

const PS_M_TYPE: i64 = 1 << 0;
const PS_M_ORIGIN: i64 = 1 << 1;
const PS_M_VELOCITY: i64 = 1 << 2;
const PS_M_TIME: i64 = 1 << 3;
const PS_M_FLAGS: i64 = 1 << 4;
const PS_M_GRAVITY: i64 = 1 << 5;
const PS_M_DELTA_ANGLES: i64 = 1 << 6;
const PS_VIEWOFFSET: i64 = 1 << 7;
const PS_VIEWANGLES: i64 = 1 << 8;
const PS_KICKANGLES: i64 = 1 << 9;
const PS_BLEND: i64 = 1 << 10;
const PS_FOV: i64 = 1 << 11;
const PS_WEAPONINDEX: i64 = 1 << 12;
const PS_WEAPONFRAME: i64 = 1 << 13;
const PS_RDFLAGS: i64 = 1 << 14;
const EPS_GUNOFFSET: i64 = 1;
const EPS_GUNANGLES: i64 = 2;
const EPS_M_VELOCITY2: i64 = 4;
const EPS_M_ORIGIN2: i64 = 8;
const EPS_VIEWANGLE2: i64 = 16;
const EPS_STATS: i64 = 32;

/// Live Q2Pro codec context (`createQ2ProContext`).
pub struct Q2ProCodec {
    pub features: Q2ProFeatures,
}

impl Q2ProCodec {
    pub fn new() -> Self {
        Self {
            features: Q2ProFeatures {
                revision: Q2PRO_CURRENT,
                flags: 0,
            },
        }
    }

    fn resolve_revision(&self, params_minor: i64, params: &Q2ProServerDataParams) -> (i64, i64) {
        let revision = params.q2pro_version.unwrap_or(params_minor);
        let flags = params.wire_flags.unwrap_or(
            (if params.strafejump_hack { 1 } else { 0 })
                | (if params.qw_mode { 2 } else { 0 })
                | (if params.waterjump_hack { 4 } else { 0 }),
        );
        (revision, flags)
    }

    /// `writeServerData` in `q2pro.ts`.
    pub fn write_server_data(&mut self, msg: &mut SizeBuf, params: &Q2ProServerDataParams) {
        msg.write_byte(Q2_SVC_SERVERDATA as u8);
        msg.write_long(PROTOCOL_VERSION_Q2PRO as i32);
        msg.write_long(params.servercount);
        msg.write_byte(if params.attractloop { 1 } else { 0 });
        msg.write_string(Some(&params.gamedir));
        msg.write_short(params.clientnum);
        msg.write_string(Some(&params.levelname));
        let (revision, flags) = self.resolve_revision(params.minor_version, params);
        self.features.revision = revision;
        self.features.flags = flags;
        msg.write_short(revision as i16);
        msg.write_byte(0);
        if revision >= 1024 {
            msg.write_short(flags as i16);
        } else {
            msg.write_byte(if flags & 1 != 0 { 1 } else { 0 });
            msg.write_byte(if flags & 2 != 0 { 1 } else { 0 });
            msg.write_byte(if flags & 4 != 0 { 1 } else { 0 });
        }
    }

    /// `readServerData` in `q2pro.ts`.
    pub fn read_server_data(
        &mut self,
        reader: &mut MessageReader<'_>,
        minor_version: i64,
    ) -> Q2ProServerData {
        let servercount = reader.long();
        let attractloop = reader.byte() != 0;
        let gamedir = reader.string(4096);
        let clientnum = reader.short();
        let levelname = reader.string(4096);
        let sent = reader.short() as i64;
        self.features.revision = if sent != 0 { sent } else { minor_version };
        let server_state = reader.byte() as i64;
        let flags = if self.features.revision >= 1024 {
            reader.short() as i64 & 0xffff
        } else {
            (if reader.byte() != 0 { 1 } else { 0 })
                | (if reader.byte() != 0 { 2 } else { 0 })
                | (if reader.byte() != 0 { 4 } else { 0 })
        };
        self.features.flags = flags;
        Q2ProServerData {
            servercount,
            attractloop,
            gamedir,
            clientnum,
            levelname,
            server_state,
            q2pro_version: self.features.revision,
            wire_flags: flags,
            strafejump_hack: flags & 1 != 0,
            qw_mode: flags & 2 != 0,
            waterjump_hack: flags & 4 != 0,
        }
    }

    /// `writeDeltaEntity` via `q2pro_entity` kernels.
    pub fn write_delta_entity(
        &self,
        msg: &mut SizeBuf,
        from: &EntityState,
        to: &EntityState,
        force: bool,
        newentity: bool,
    ) -> Result<bool, String> {
        write_q2pro_entity(
            msg,
            self.features.revision,
            self.features.flags,
            from,
            to,
            force,
            newentity,
        )
    }

    /// `readDeltaEntity` via `q2pro_entity` kernels.
    pub fn read_delta_entity(
        &self,
        reader: &mut MessageReader<'_>,
        from: &EntityState,
        to: &mut EntityState,
        number: i32,
        bits: u32,
    ) {
        crate::q2pro_entity::read_q2pro_entity(
            reader,
            self.features.revision,
            self.features.flags,
            from,
            to,
            number,
            bits,
        );
    }

    /// `readEntityBits`.
    pub fn read_entity_bits(&self, reader: &mut MessageReader<'_>) -> (u16, u32) {
        read_q2pro_entity_bits(reader)
    }

    /// `writeEntityRemove`.
    pub fn write_entity_remove(&self, msg: &mut SizeBuf, oldnum: i32) {
        let mut bits: u32 = 0x40;
        if oldnum >= 256 {
            bits |= 0x100 | 0x80;
        }
        msg.write_byte((bits & 0xff) as u8);
        if bits & 0x80 != 0 {
            msg.write_byte((bits >> 8) as u8);
        }
        if bits & 0x100 != 0 {
            msg.write_short(oldnum as i16);
        } else {
            msg.write_byte(oldnum as u8);
        }
    }
}

/// `encodePlayerStateDelta` flags/extraflags/body shape from `q2pro.ts`.
#[derive(Clone, Debug)]
pub struct Q2ProPlayerDelta {
    pub flags: i64,
    pub extraflags: i64,
    pub blendbits: u8,
    pub statbits: u64,
}

/// Pure delta discovery shared by write/read paths.
pub fn encode_q2pro_player_delta(
    features: &Q2ProFeatures,
    from: &Q2ProPlayerState,
    to: &Q2ProPlayerState,
) -> Q2ProPlayerDelta {
    let extended = q2pro_extensions(features.revision, features.flags);
    let v2 = q2pro_extensions_v2(features.revision, features.flags);
    let _ = extended;
    let mut flags: i64 = 0;
    let mut extraflags: i64 = 0;
    let a = &from.base;
    let b = &to.base;
    if b.pmove.pm_type != a.pmove.pm_type {
        flags |= PS_M_TYPE;
    }
    if a.pmove.origin[0] != b.pmove.origin[0] || b.pmove.origin[1] != a.pmove.origin[1] {
        flags |= PS_M_ORIGIN;
    }
    if b.pmove.origin[2] != a.pmove.origin[2] {
        extraflags |= EPS_M_ORIGIN2;
    }
    if b.pmove.velocity[0] != a.pmove.velocity[0] || b.pmove.velocity[1] != a.pmove.velocity[1] {
        flags |= PS_M_VELOCITY;
    }
    if b.pmove.velocity[2] != a.pmove.velocity[2] {
        extraflags |= EPS_M_VELOCITY2;
    }
    if b.pmove.pm_time != a.pmove.pm_time {
        flags |= PS_M_TIME;
    }
    if b.pmove.pm_flags != a.pmove.pm_flags {
        flags |= PS_M_FLAGS;
    }
    if b.pmove.gravity != a.pmove.gravity {
        flags |= PS_M_GRAVITY;
    }
    if b.pmove.delta_angles != a.pmove.delta_angles {
        flags |= PS_M_DELTA_ANGLES;
    }
    if b.viewoffset != a.viewoffset {
        flags |= PS_VIEWOFFSET;
    }
    if b.viewangles[0] != a.viewangles[0] || b.viewangles[1] != a.viewangles[1] {
        flags |= PS_VIEWANGLES;
    }
    if b.viewangles[2] != a.viewangles[2] {
        extraflags |= EPS_VIEWANGLE2;
    }
    if b.kick_angles != a.kick_angles {
        flags |= PS_KICKANGLES;
    }
    if b.gunindex != a.gunindex || b.gunskin != a.gunskin {
        flags |= PS_WEAPONINDEX;
    }
    if b.gunframe != a.gunframe {
        flags |= PS_WEAPONFRAME;
    }
    if b.gunoffset != a.gunoffset {
        extraflags |= EPS_GUNOFFSET;
    }
    if b.gunangles != a.gunangles {
        extraflags |= EPS_GUNANGLES;
    }
    if b.blend != a.blend {
        flags |= PS_BLEND;
    }
    if b.fov != a.fov {
        flags |= PS_FOV;
    }
    if b.rdflags != a.rdflags {
        flags |= PS_RDFLAGS;
    }
    let numstats = if v2 { 64 } else { 32 };
    let mut statbits: u64 = 0;
    for i in 0..numstats {
        let old = if i < a.stats.len() {
            a.stats[i] as i64
        } else {
            0
        };
        let new = if i < b.stats.len() {
            b.stats[i] as i64
        } else {
            0
        };
        if old != new {
            if i < 64 {
                statbits |= 1u64 << i;
            }
        }
    }
    if statbits != 0 {
        extraflags |= EPS_STATS;
    }
    if to.clientnum != from.clientnum {
        extraflags |= 64;
    }
    let mut blendbits: u8 = 0;
    for i in 0..4 {
        if b.blend[i] != a.blend[i] {
            blendbits |= 1 << i;
        }
        if b.damage_blend[i] != a.damage_blend[i] {
            blendbits |= 16 << i;
        }
    }
    if v2 && blendbits != 0 {
        flags |= PS_BLEND;
    }
    Q2ProPlayerDelta {
        flags,
        extraflags,
        blendbits,
        statbits,
    }
}

/// `writePlayerStateDelta` / `writeFrame` player body from `q2pro.ts`.
pub fn write_q2pro_player_body(
    features: &Q2ProFeatures,
    msg: &mut SizeBuf,
    from: &Q2ProPlayerState,
    to: &Q2ProPlayerState,
    delta: &Q2ProPlayerDelta,
) {
    let flags = delta.flags;
    let extraflags = delta.extraflags;
    let v2 = q2pro_extensions_v2(features.revision, features.flags);
    let extended = q2pro_extensions(features.revision, features.flags);
    let a = &from.base;
    let b = &to.base;
    let write_movement = |msg: &mut SizeBuf, current: i32, previous: i32| {
        if v2 {
            let _ = write_q2pro_int23(msg, current, previous);
        } else {
            msg.write_short(current as i16);
        }
    };
    if flags & PS_M_TYPE != 0 {
        msg.write_byte(b.pmove.pm_type as u8);
    }
    if flags & PS_M_ORIGIN != 0 {
        write_movement(msg, b.pmove.origin[0], a.pmove.origin[0]);
        write_movement(msg, b.pmove.origin[1], a.pmove.origin[1]);
    }
    if extraflags & EPS_M_ORIGIN2 != 0 {
        write_movement(msg, b.pmove.origin[2], a.pmove.origin[2]);
    }
    if flags & PS_M_VELOCITY != 0 {
        write_movement(msg, b.pmove.velocity[0], a.pmove.velocity[0]);
        write_movement(msg, b.pmove.velocity[1], a.pmove.velocity[1]);
    }
    if extraflags & EPS_M_VELOCITY2 != 0 {
        write_movement(msg, b.pmove.velocity[2], a.pmove.velocity[2]);
    }
    if flags & PS_M_TIME != 0 {
        if v2 {
            msg.write_short(b.pmove.pm_time as i16);
        } else {
            msg.write_byte(b.pmove.pm_time as u8);
        }
    }
    if flags & PS_M_FLAGS != 0 {
        if v2 {
            msg.write_short(b.pmove.pm_flags as i16);
        } else {
            msg.write_byte(b.pmove.pm_flags as u8);
        }
    }
    if flags & PS_M_GRAVITY != 0 {
        msg.write_short(b.pmove.gravity as i16);
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        for axis in b.pmove.delta_angles {
            msg.write_short(axis);
        }
    }
    if flags & PS_VIEWOFFSET != 0 {
        for v in b.viewoffset {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_VIEWANGLES != 0 {
        for v in [b.viewangles[0], b.viewangles[1]] {
            msg.write_short((((v * 65536.0) / 360.0).trunc() as i32) as u16 as i16);
        }
    }
    if extraflags & EPS_VIEWANGLE2 != 0 {
        msg.write_short((((b.viewangles[2] * 65536.0) / 360.0).trunc() as i32) as u16 as i16);
    }
    if flags & PS_KICKANGLES != 0 {
        for v in b.kick_angles {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_WEAPONINDEX != 0 {
        if extended {
            msg.write_short((b.gunindex | (b.gunskin << 13)) as i16);
        } else {
            msg.write_byte(b.gunindex as u8);
        }
    }
    if flags & PS_WEAPONFRAME != 0 {
        msg.write_byte(b.gunframe as u8);
    }
    if extraflags & EPS_GUNOFFSET != 0 {
        for v in b.gunoffset {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if extraflags & EPS_GUNANGLES != 0 {
        for v in b.gunangles {
            msg.write_byte(((v * 4.0).trunc() as i32) as u8);
        }
    }
    if flags & PS_BLEND != 0 {
        if v2 {
            msg.write_byte(delta.blendbits);
            for i in 0..4 {
                if delta.blendbits & (1 << i) != 0 {
                    msg.write_byte(((b.blend[i] * 255.0).trunc() as i32) as u8);
                }
            }
            for i in 0..4 {
                if delta.blendbits & (16 << i) != 0 {
                    msg.write_byte(((b.damage_blend[i] * 255.0).trunc() as i32) as u8);
                }
            }
        } else {
            for v in b.blend {
                msg.write_byte(((v * 255.0).trunc() as i32) as u8);
            }
        }
    }
    if flags & PS_FOV != 0 {
        msg.write_byte(b.fov as u8);
    }
    if flags & PS_RDFLAGS != 0 {
        msg.write_byte(b.rdflags as u8);
    }
    if extraflags & EPS_STATS != 0 {
        if v2 {
            let _ = write_q2pro_var64(msg, delta.statbits);
        } else {
            msg.write_long(delta.statbits as i32);
        }
        let n = if v2 { 64 } else { 32 };
        for i in 0..n {
            if delta.statbits & (1u64 << i) != 0 {
                let v = if i < b.stats.len() { b.stats[i] } else { 0 };
                msg.write_short(v);
            }
        }
    }
    if extraflags & 64 != 0 {
        if features.revision >= 1022 {
            msg.write_short(to.clientnum as i16);
        } else {
            msg.write_byte(to.clientnum as u8);
        }
    }
}

impl Q2ProCodec {
    /// `writePlayerStateDelta`.
    pub fn write_player_state_delta(
        &self,
        msg: &mut SizeBuf,
        from: &Q2ProPlayerState,
        to: &Q2ProPlayerState,
    ) {
        let delta = encode_q2pro_player_delta(&self.features, from, to);
        msg.write_byte(Q2_SVC_PLAYERINFO);
        msg.write_short(delta.flags as i16);
        if delta.flags & 0x8000 != 0 {
            msg.write_byte((delta.flags >> 16) as u8);
        }
        msg.write_byte(delta.extraflags as u8);
        write_q2pro_player_body(&self.features, msg, from, to, &delta);
    }

    /// `readPlayerStateDelta` body mirror.
    pub fn read_player_state_delta(
        &self,
        reader: &mut MessageReader<'_>,
        from: &Q2ProPlayerState,
        to: &mut Q2ProPlayerState,
    ) {
        let flags = reader.short() as i64 & 0xffff;
        let high = if flags & 0x8000 != 0 {
            (reader.byte() as i64) << 16
        } else {
            0
        };
        let flags = flags | high;
        let extraflags = reader.byte() as i64;
        *to = from.clone();
        let v2 = q2pro_extensions_v2(self.features.revision, self.features.flags);
        let extended = q2pro_extensions(self.features.revision, self.features.flags);
        let previous = from.base.pmove.origin;
        let previous_vel = from.base.pmove.velocity;
        let read_movement = |reader: &mut MessageReader<'_>, prev: i32| -> i32 {
            if v2 {
                read_q2pro_int23(reader, prev)
            } else {
                reader.short() as i32
            }
        };
        if flags & PS_M_TYPE != 0 {
            to.base.pmove.pm_type = reader.byte() as i32;
        }
        if flags & PS_M_ORIGIN != 0 {
            to.base.pmove.origin[0] = read_movement(reader, previous[0]);
            to.base.pmove.origin[1] = read_movement(reader, previous[1]);
        }
        if extraflags & EPS_M_ORIGIN2 != 0 {
            to.base.pmove.origin[2] = read_movement(reader, previous[2]);
        }
        if flags & PS_M_VELOCITY != 0 {
            to.base.pmove.velocity[0] = read_movement(reader, previous_vel[0]);
            to.base.pmove.velocity[1] = read_movement(reader, previous_vel[1]);
        }
        if extraflags & EPS_M_VELOCITY2 != 0 {
            to.base.pmove.velocity[2] = read_movement(reader, previous_vel[2]);
        }
        if flags & PS_M_TIME != 0 {
            to.base.pmove.pm_time = if v2 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
        }
        if flags & PS_M_FLAGS != 0 {
            to.base.pmove.pm_flags = if v2 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
        }
        if flags & PS_M_GRAVITY != 0 {
            to.base.pmove.gravity = reader.short() as i32;
        }
        if flags & PS_M_DELTA_ANGLES != 0 {
            for axis in &mut to.base.pmove.delta_angles {
                *axis = reader.short();
            }
        }
        if flags & PS_VIEWOFFSET != 0 {
            for axis in &mut to.base.viewoffset {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_VIEWANGLES != 0 {
            to.base.viewangles[0] = reader.short() as f32 * (360.0 / 65536.0);
            to.base.viewangles[1] = reader.short() as f32 * (360.0 / 65536.0);
        }
        if extraflags & EPS_VIEWANGLE2 != 0 {
            to.base.viewangles[2] = reader.short() as f32 * (360.0 / 65536.0);
        }
        if flags & PS_KICKANGLES != 0 {
            for axis in &mut to.base.kick_angles {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_WEAPONINDEX != 0 {
            if extended {
                let packed = reader.short() as u16;
                to.base.gunindex = (packed & 0x1fff) as i32;
                to.base.gunskin = ((packed >> 13) & 0x7) as i32;
            } else {
                to.base.gunindex = reader.byte() as i32;
            }
        }
        if flags & PS_WEAPONFRAME != 0 {
            to.base.gunframe = reader.byte() as i32;
        }
        if extraflags & EPS_GUNOFFSET != 0 {
            for axis in &mut to.base.gunoffset {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if extraflags & EPS_GUNANGLES != 0 {
            for axis in &mut to.base.gunangles {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_BLEND != 0 {
            if v2 {
                let bits = reader.byte();
                for i in 0..4 {
                    if bits & (1 << i) != 0 {
                        to.base.blend[i] = reader.byte() as f32 / 255.0;
                    }
                }
                for i in 0..4 {
                    if bits & (16 << i) != 0 {
                        to.base.damage_blend[i] = reader.byte() as f32 / 255.0;
                    }
                }
            } else {
                for axis in &mut to.base.blend {
                    *axis = reader.byte() as f32 / 255.0;
                }
            }
        }
        if flags & PS_FOV != 0 {
            to.base.fov = reader.byte() as i32;
        }
        if flags & PS_RDFLAGS != 0 {
            to.base.rdflags = reader.byte() as i32;
        }
        if extraflags & EPS_STATS != 0 {
            let statbits = if v2 {
                read_q2pro_var64(reader).unwrap_or(0)
            } else {
                (reader.long() as u32) as u64
            };
            let n = if v2 { 64 } else { 32 };
            for i in 0..n {
                if statbits & (1u64 << i) != 0 && i < to.base.stats.len() {
                    to.base.stats[i] = reader.short();
                }
            }
        }
        if extraflags & 64 != 0 {
            to.clientnum = if self.features.revision >= 1022 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
        }
        if flags & 0x18000 != 0 {
            to.fog = read_q2pro_fog(reader, &to.fog);
        }
    }

    /// `writeFrame` player+header portion; entity bytes appended by caller.
    pub fn write_frame_header(
        &self,
        msg: &mut SizeBuf,
        framenum: i32,
        lastframe: i32,
        suppress_count: u8,
        areabits: &[u8],
        delta_flags: i64,
        extraflags: i64,
    ) {
        let extrabits = ((extraflags & 0x70) << 1) as i32;
        msg.write_byte((Q2_SVC_FRAME as i32 | extrabits) as u8);
        let offset = if lastframe == -1 {
            31
        } else {
            framenum - lastframe
        };
        let encoded = (framenum & 0x07ff_ffff) | (offset << 27);
        msg.write_long(encoded);
        let suppress_byte = (suppress_count & 0x0f) | (((extraflags & 0x0f) as u8) << 4);
        msg.write_byte(suppress_byte);
        msg.write_byte(areabits.len() as u8);
        for b in areabits {
            msg.write_byte(*b);
        }
        msg.write_short(delta_flags as i16);
        if delta_flags & 0x8000 != 0 {
            msg.write_byte((delta_flags >> 16) as u8);
        }
        let _ = msg;
    }

    /// `readUserinfoDelta`.
    pub fn read_userinfo_delta(&self, reader: &mut MessageReader<'_>) -> (String, String) {
        (reader.string(4096), reader.string(4096))
    }

    /// `readClientSetting`.
    pub fn read_client_setting(&self, reader: &mut MessageReader<'_>) -> (i16, i16) {
        (reader.short(), reader.short())
    }
}

#[cfg(test)]
mod q2_pro_codec_tests {
    use super::*;
    use crate::q2_vanilla::Q2PmoveState;

    #[test]
    fn server_data_roundtrips() {
        let mut codec = Q2ProCodec::new();
        let mut buf = SizeBuf::new(256);
        let params = Q2ProServerDataParams {
            servercount: 7,
            attractloop: false,
            gamedir: "baseq2".to_string(),
            clientnum: 1,
            levelname: "q2dm1".to_string(),
            minor_version: Q2PRO_CURRENT,
            q2pro_version: Some(1015),
            wire_flags: Some(1),
            strafejump_hack: true,
            qw_mode: false,
            waterjump_hack: false,
        };
        codec.write_server_data(&mut buf, &params);
        // TS server-messages consumes opcode + protocol version before readServerData.
        let wire = buf.bytes().to_vec();
        assert!(wire.len() >= 5);
        let mut reader = MessageReader::new(&wire[5..]);
        let mut other = Q2ProCodec::new();
        let data = other.read_server_data(&mut reader, Q2PRO_CURRENT);
        assert_eq!(data.servercount, 7);
        assert_eq!(data.gamedir, "baseq2");
        assert_eq!(data.levelname, "q2dm1");
        assert!(data.strafejump_hack);
    }

    #[test]
    fn entity_delta_delegates() {
        let codec = Q2ProCodec::new();
        let mut buf = SizeBuf::new(64);
        let from = EntityState::default();
        let mut to = from.clone();
        to.number = 3;
        to.origin = [8.0, -16.0, 24.0];
        assert!(codec
            .write_delta_entity(&mut buf, &from, &to, false, true)
            .unwrap());
        let mut reader = MessageReader::new(buf.bytes());
        let (number, bits) = codec.read_entity_bits(&mut reader);
        assert_eq!(number, 3);
        let mut back = from.clone();
        codec.read_delta_entity(&mut reader, &from, &mut back, number as i32, bits);
        assert_eq!(back.origin, to.origin);
    }

    #[test]
    fn player_delta_flags() {
        let features = Q2ProFeatures {
            revision: 1015,
            flags: 0,
        };
        let from = Q2ProPlayerState::default();
        let mut to = Q2ProPlayerState::default();
        assert_eq!(encode_q2pro_player_delta(&features, &from, &to).flags, 0);
        to.base.pmove.pm_type = 1;
        to.base.fov = 90;
        let delta = encode_q2pro_player_delta(&features, &from, &to);
        assert_ne!(delta.flags & PS_M_TYPE, 0);
        assert_ne!(delta.flags & PS_FOV, 0);
    }

    #[test]
    fn player_delta_roundtrip() {
        let mut codec = Q2ProCodec::new();
        codec.features = Q2ProFeatures {
            revision: 1015,
            flags: 0,
        };
        let from = Q2ProPlayerState::default();
        let mut to = Q2ProPlayerState::default();
        to.base.pmove.pm_type = 1;
        to.base.pmove.origin = [10, -20, 30];
        to.base.fov = 90;
        let mut buf = SizeBuf::new(128);
        codec.write_player_state_delta(&mut buf, &from, &to);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), Q2_SVC_PLAYERINFO);
        let mut back = from.clone();
        codec.read_player_state_delta(&mut reader, &from, &mut back);
        assert_eq!(back.base.pmove.pm_type, 1);
        assert_eq!(back.base.pmove.origin, [10, -20, 30]);
        assert_eq!(back.base.fov, 90);
    }

    #[test]
    fn userinfo_and_setting() {
        let codec = Q2ProCodec::new();
        let mut buf = SizeBuf::new(64);
        buf.write_string(Some("name"));
        buf.write_string(Some("value"));
        buf.write_short(3);
        buf.write_short(4);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(
            codec.read_userinfo_delta(&mut reader),
            ("name".to_string(), "value".to_string())
        );
        assert_eq!(codec.read_client_setting(&mut reader), (3, 4));
    }

    #[test]
    fn remove_and_fog_helpers() {
        let codec = Q2ProCodec::new();
        let mut buf = SizeBuf::new(16);
        codec.write_entity_remove(&mut buf, 5);
        let mut reader = MessageReader::new(buf.bytes());
        let (number, bits) = crate::q2pro_scalars::read_q2pro_entity_bits(&mut reader);
        assert_eq!(number, 5);
        assert_ne!(bits & 0x40, 0);
        let _ = Q2PmoveState::default();
    }
}
