// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_server_messages; in crates/quake-network/src/lib.rs
//! Q2 server message encode/decode kernel.
//! Port of `src/network/q2/server-messages.ts` (`Q2ServerMessageReader`,
//! `Q2ServerEvent`, `Q2ServerRecord`), `src/network/q2/server-write.ts`
//! (`writeQ2Fog`, `Q2ServerWriteEvent`, `encodeQ2ServerEvent`,
//! `Q2DownloadSender`),
//! `src/network/q2/fog.ts` (`SvcFogDataT`, `SvcFogDataBitsT`) and
//! `src/network/q2/errors.ts` (`Com_Error`).
//!
//! Fully ported: nop/disconnect/reconnect/level-restart, print,
//! center-print, stuff-text/layout, config-string, download
//! (none/block/stream with `flate2` raw-deflate inflation), setting,
//! seat, muzzle flash, fog, inventory, baseline (vanilla/r1/q2pro/
//! rerelease/KEX delta-entity decode), frame (vanilla history +
//! rerelease header/playerstate/entities, KEX header/playerstate/
//! split-player blocks/entities), sound (KEX + classic
//! flag decode), temporary entity (parametric `read_temp_entity`
//! kernel), z-packet nesting (opcodes 21/34), private mod opcodes,
//! the KEX compressed configstring blast (opcode 22, zlib via
//! `flate2`), the KEX compressed spawn-baseline blast (opcode 23,
//! zlib via `flate2`), and the `Q2DownloadSender` block window.
//! Host-bound: `server-data` (opcode 12) validates the negotiated
//! protocol and resets retained state; its body stays a `Raw`
//! envelope. KEX baselines are keyed as `EntityState`, so the
//! KEX-only `instance_bits`/`owner`/`old_frame` fields drop on the
//! baseline/history path (see `kex_to_entity`).

use std::collections::{BTreeMap, HashMap};

use crate::coord::{MessageReader, SizeBuf};
use crate::kex_messages::{read_sound_kex, PROTOCOL_KEX, PROTOCOL_KEX_DEMOS};
use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_constants::{ComError, ERR_DROP};
use crate::q2_frames::{encode_q2_frame, Q2FrameHistory, Q2SplitPlayer, Q2WireFrame};
use crate::q2_message::{
    check_message_read, create_message, load_message, message_bytes, msg_read_byte, msg_read_float,
    msg_read_long, msg_read_long64, msg_read_short, msg_read_string, msg_read_word, msg_write_byte,
    msg_write_float, msg_write_long, msg_write_short, msg_write_string, Q2SzBuf,
};
use crate::q2_rerelease_codec::{
    read_entity_bits_wide as kex_read_entity_bits, read_spawnbaselineblast_kex, KexEntityCodec,
    KexEntityState,
};
use crate::q2_temp_entities::{
    read_game_position, read_temp_entity, IntFieldName, Q2TempEntity, Q2TempField, VecFieldName,
    TE_Q2PRO_DAMAGE_DEALT,
};
use crate::q2_vanilla::{read_delta_entity, read_entity_bits, Q2EntityState, Q2PlayerState};
use crate::q2pro_entity::EntityState;

/// `Com_Error` (`errors.ts`).
pub fn com_error(code: i32, message: &str) -> ComError {
    ComError::new(code, message.to_string())
}

/// Fog bit constants (`SvcFogDataBitsT` in `fog.ts`).
pub mod fog_bits {
    pub const BIT_DENSITY: i32 = 1 << 0;
    pub const BIT_R: i32 = 1 << 1;
    pub const BIT_G: i32 = 1 << 2;
    pub const BIT_B: i32 = 1 << 3;
    pub const BIT_TIME: i32 = 1 << 4;
    pub const BIT_HEIGHTFOG_FALLOFF: i32 = 1 << 5;
    pub const BIT_HEIGHTFOG_DENSITY: i32 = 1 << 6;
    pub const BIT_MORE_BITS: i32 = 1 << 7;
    pub const BIT_HEIGHTFOG_START_R: i32 = 1 << 8;
    pub const BIT_HEIGHTFOG_START_G: i32 = 1 << 9;
    pub const BIT_HEIGHTFOG_START_B: i32 = 1 << 10;
    pub const BIT_HEIGHTFOG_START_DIST: i32 = 1 << 11;
    pub const BIT_HEIGHTFOG_END_R: i32 = 1 << 12;
    pub const BIT_HEIGHTFOG_END_G: i32 = 1 << 13;
    pub const BIT_HEIGHTFOG_END_B: i32 = 1 << 14;
    pub const BIT_HEIGHTFOG_END_DIST: i32 = 1 << 15;
}

/// Fog payload (`SvcFogDataT` in `fog.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvcFogData {
    pub bits: i32,
    pub density: f32,
    pub skyfactor: i32,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub time: i32,
    pub hf_falloff: f32,
    pub hf_density: f32,
    pub hf_start_r: i32,
    pub hf_start_g: i32,
    pub hf_start_b: i32,
    pub hf_start_dist: i32,
    pub hf_end_r: i32,
    pub hf_end_g: i32,
    pub hf_end_b: i32,
    pub hf_end_dist: i32,
}

/// `writeQ2Fog` (`server-write.ts`).
pub fn write_q2_fog(buf: &mut Q2SzBuf, fog: &SvcFogData) -> Result<(), ComError> {
    let bits = fog.bits
        | (if fog.bits & 0xff00 != 0 {
            fog_bits::BIT_MORE_BITS
        } else {
            0
        });
    msg_write_byte(buf, bits)?;
    if bits & fog_bits::BIT_MORE_BITS != 0 {
        msg_write_byte(buf, bits >> 8)?;
    }
    if bits & fog_bits::BIT_DENSITY != 0 {
        msg_write_float(buf, fog.density)?;
        msg_write_byte(buf, fog.skyfactor)?;
    }
    if bits & fog_bits::BIT_R != 0 {
        msg_write_byte(buf, fog.red)?;
    }
    if bits & fog_bits::BIT_G != 0 {
        msg_write_byte(buf, fog.green)?;
    }
    if bits & fog_bits::BIT_B != 0 {
        msg_write_byte(buf, fog.blue)?;
    }
    if bits & fog_bits::BIT_TIME != 0 {
        msg_write_short(buf, fog.time)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_FALLOFF != 0 {
        msg_write_float(buf, fog.hf_falloff)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_DENSITY != 0 {
        msg_write_float(buf, fog.hf_density)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_R != 0 {
        msg_write_byte(buf, fog.hf_start_r)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_G != 0 {
        msg_write_byte(buf, fog.hf_start_g)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_B != 0 {
        msg_write_byte(buf, fog.hf_start_b)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_DIST != 0 {
        msg_write_long(buf, fog.hf_start_dist)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_R != 0 {
        msg_write_byte(buf, fog.hf_end_r)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_G != 0 {
        msg_write_byte(buf, fog.hf_end_g)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_B != 0 {
        msg_write_byte(buf, fog.hf_end_b)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_DIST != 0 {
        msg_write_long(buf, fog.hf_end_dist)?;
    }
    Ok(())
}

/// Read a fog payload written by `write_q2_fog`.
pub fn read_q2_fog(buf: &mut Q2SzBuf) -> Result<SvcFogData, ComError> {
    let low = msg_read_byte(buf);
    let mut fog = SvcFogData {
        bits: low,
        ..Default::default()
    };
    if low & fog_bits::BIT_MORE_BITS != 0 {
        fog.bits |= msg_read_byte(buf) << 8;
    }
    if fog.bits & fog_bits::BIT_DENSITY != 0 {
        fog.density = crate::q2_message::msg_read_float(buf);
        fog.skyfactor = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_R != 0 {
        fog.red = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_G != 0 {
        fog.green = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_B != 0 {
        fog.blue = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_TIME != 0 {
        fog.time = msg_read_short(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_FALLOFF != 0 {
        fog.hf_falloff = crate::q2_message::msg_read_float(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_DENSITY != 0 {
        fog.hf_density = crate::q2_message::msg_read_float(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_R != 0 {
        fog.hf_start_r = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_G != 0 {
        fog.hf_start_g = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_B != 0 {
        fog.hf_start_b = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_DIST != 0 {
        fog.hf_start_dist = msg_read_long(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_R != 0 {
        fog.hf_end_r = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_G != 0 {
        fog.hf_end_g = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_B != 0 {
        fog.hf_end_b = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_DIST != 0 {
        fog.hf_end_dist = msg_read_long(buf);
    }
    Ok(fog)
}

/// Decoded sound (`Q2SoundMessage` in `server-messages.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SoundMessage {
    pub flags: i32,
    pub index: i32,
    pub entity: i32,
    pub channel: i32,
    pub position: Option<[f32; 3]>,
    pub volume: f64,
    pub attenuation: f64,
    pub delay_seconds: f64,
}

/// One decoded server frame (`Q2WireFrame` in `frames.ts`, widened
/// entity flavor): player state (plus the KEX split-screen extra
/// player blocks) and packet entities.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerFrame {
    pub valid: bool,
    pub server_frame: i32,
    pub delta_frame: i32,
    pub suppress_count: i32,
    pub area_bits: Vec<u8>,
    pub player: Q2PlayerState,
    pub split_players: Option<Vec<Q2SplitPlayer>>,
    pub entities: Vec<EntityState>,
}

impl From<Q2WireFrame> for ServerFrame {
    fn from(frame: Q2WireFrame) -> Self {
        ServerFrame {
            valid: frame.valid,
            server_frame: frame.server_frame,
            delta_frame: frame.delta_frame,
            suppress_count: frame.suppressed_count as i32,
            area_bits: frame.area_bits,
            player: frame.player,
            split_players: frame.split_players,
            entities: frame.entities.iter().map(widen_entity).collect(),
        }
    }
}

/// Rerelease wide-bit constants (mirror of `q2_rerelease_codec`, local
/// until that module is registered).
const RR_U_ANGLE16: u64 = 1 << 13;
const RR_U_MODEL16: u64 = 1 << 28;
const RR_U_MOREFX8: u64 = 1 << 29;
const RR_U_ALPHA: u64 = 1 << 30;
const RR_U_MOREBITS4: u64 = 1 << 31;
const RR_HI_SCALE: u32 = 1;
const RR_HI_MOREFX16: u32 = 2;
const RR_SOUND_FLAG_VOLUME: i32 = 1 << 14;
const RR_SOUND_FLAG_ATTENUATION: i32 = 1 << 15;
const RR_EPS_GUNRATE: i32 = 1 << 7;
const RR_GUNINDEX_BITS: u32 = 13;
const RR_GUNINDEX_MASK: u32 = (1 << 13) - 1;

fn rr_short2angle(x: i32) -> f64 {
    x as f64 * (360.0 / 65536.0)
}

fn rr_bits_has_hi(bits: u64, hi_flag: u32) -> bool {
    ((bits >> 32) & hi_flag as u64) != 0
}

fn rr_read_entity_bits(buf: &mut Q2SzBuf) -> (i32, u64) {
    use crate::q2_constants::{U_MOREBITS1, U_MOREBITS2, U_MOREBITS3, U_NUMBER16};
    let mut lo = msg_read_byte(buf) as u32;
    if lo & U_MOREBITS1 as u32 != 0 {
        lo |= (msg_read_byte(buf) as u32) << 8;
    }
    if lo & U_MOREBITS2 as u32 != 0 {
        lo |= (msg_read_byte(buf) as u32) << 16;
    }
    if lo & U_MOREBITS3 as u32 != 0 {
        lo |= (msg_read_byte(buf) as u32) << 24;
    }
    let mut hi = 0u8;
    if lo & RR_U_MOREBITS4 as u32 != 0 {
        hi = msg_read_byte(buf) as u8;
    }
    let number = if lo & U_NUMBER16 as u32 != 0 {
        msg_read_word(buf)
    } else {
        msg_read_byte(buf)
    };
    (number, lo as u64 + (hi as u64) * 4294967296)
}

fn rr_read_delta_entity(
    buf: &mut Q2SzBuf,
    from: &EntityState,
    to: &mut EntityState,
    number: i32,
    bits: u64,
) {
    use crate::q2_constants::{
        U_ANGLE1, U_ANGLE2, U_ANGLE3, U_EFFECTS16, U_EFFECTS8, U_EVENT, U_FRAME16, U_FRAME8,
        U_MODEL, U_MODEL2, U_MODEL3, U_MODEL4, U_OLDORIGIN, U_ORIGIN1, U_ORIGIN2, U_ORIGIN3,
        U_RENDERFX16, U_RENDERFX8, U_SKIN16, U_SKIN8, U_SOLID, U_SOUND,
    };
    let scalars = |byte: i32| crate::q2repro_scalars::decode_alpha(byte);
    let _ = scalars;
    *to = from.clone();
    to.old_origin = from.origin;
    to.number = number;
    let model16 = bits & RR_U_MODEL16 != 0;
    if bits & U_MODEL as u64 != 0 {
        to.modelindex = if model16 {
            msg_read_word(buf)
        } else {
            msg_read_byte(buf)
        };
    }
    if bits & U_MODEL2 as u64 != 0 {
        to.modelindex2 = if model16 {
            msg_read_word(buf)
        } else {
            msg_read_byte(buf)
        };
    }
    if bits & U_MODEL3 as u64 != 0 {
        to.modelindex3 = if model16 {
            msg_read_word(buf)
        } else {
            msg_read_byte(buf)
        };
    }
    if bits & U_MODEL4 as u64 != 0 {
        to.modelindex4 = if model16 {
            msg_read_word(buf)
        } else {
            msg_read_byte(buf)
        };
    }
    if bits & U_FRAME16 as u64 != 0 {
        to.frame = msg_read_word(buf);
    } else if bits & U_FRAME8 as u64 != 0 {
        to.frame = msg_read_byte(buf);
    }
    if bits & (U_SKIN8 | U_SKIN16) as u64 == (U_SKIN8 | U_SKIN16) as u64 {
        to.skinnum = msg_read_long(buf);
    } else if bits & U_SKIN16 as u64 != 0 {
        to.skinnum = msg_read_word(buf);
    } else if bits & U_SKIN8 as u64 != 0 {
        to.skinnum = msg_read_byte(buf);
    }
    if bits & (U_EFFECTS8 | U_EFFECTS16) as u64 == (U_EFFECTS8 | U_EFFECTS16) as u64 {
        to.effects = msg_read_long(buf);
    } else if bits & U_EFFECTS16 as u64 != 0 {
        to.effects = msg_read_word(buf);
    } else if bits & U_EFFECTS8 as u64 != 0 {
        to.effects = msg_read_byte(buf);
    }
    if bits & (U_RENDERFX8 | U_RENDERFX16) as u64 == (U_RENDERFX8 | U_RENDERFX16) as u64 {
        to.renderfx = msg_read_long(buf);
    } else if bits & U_RENDERFX16 as u64 != 0 {
        to.renderfx = msg_read_word(buf);
    } else if bits & U_RENDERFX8 as u64 != 0 {
        to.renderfx = msg_read_byte(buf);
    }
    if bits & U_ORIGIN1 as u64 != 0 {
        to.origin[0] = msg_read_float(buf) as f64;
    }
    if bits & U_ORIGIN2 as u64 != 0 {
        to.origin[1] = msg_read_float(buf) as f64;
    }
    if bits & U_ORIGIN3 as u64 != 0 {
        to.origin[2] = msg_read_float(buf) as f64;
    }
    if bits & RR_U_ANGLE16 != 0 {
        if bits & U_ANGLE1 as u64 != 0 {
            to.angles[0] = rr_short2angle(msg_read_short(buf));
        }
        if bits & U_ANGLE2 as u64 != 0 {
            to.angles[1] = rr_short2angle(msg_read_short(buf));
        }
        if bits & U_ANGLE3 as u64 != 0 {
            to.angles[2] = rr_short2angle(msg_read_short(buf));
        }
    } else {
        if bits & U_ANGLE1 as u64 != 0 {
            to.angles[0] = msg_read_byte(buf) as f64 * (360.0 / 256.0);
        }
        if bits & U_ANGLE2 as u64 != 0 {
            to.angles[1] = msg_read_byte(buf) as f64 * (360.0 / 256.0);
        }
        if bits & U_ANGLE3 as u64 != 0 {
            to.angles[2] = msg_read_byte(buf) as f64 * (360.0 / 256.0);
        }
    }
    if bits & U_OLDORIGIN as u64 != 0 {
        to.old_origin[0] = msg_read_float(buf) as f64;
        to.old_origin[1] = msg_read_float(buf) as f64;
        to.old_origin[2] = msg_read_float(buf) as f64;
    }
    if bits & U_SOUND as u64 != 0 {
        let word = msg_read_word(buf);
        to.sound = word & 0x3fff;
        if word & RR_SOUND_FLAG_VOLUME != 0 {
            to.loop_volume = crate::q2repro_scalars::decode_loop_volume(msg_read_byte(buf));
        }
        if word & RR_SOUND_FLAG_ATTENUATION != 0 {
            to.loop_attenuation =
                crate::q2repro_scalars::decode_loop_attenuation(msg_read_byte(buf));
        }
    }
    if bits & U_EVENT as u64 != 0 {
        to.event = msg_read_byte(buf);
    } else {
        to.event = 0;
    }
    if bits & U_SOLID as u64 != 0 {
        to.solid = msg_read_long(buf);
    }
    if rr_bits_has_hi(bits, RR_HI_MOREFX16) && bits & RR_U_MOREFX8 != 0 {
        to.morefx = msg_read_long(buf);
    } else if rr_bits_has_hi(bits, RR_HI_MOREFX16) {
        to.morefx = msg_read_word(buf);
    } else if bits & RR_U_MOREFX8 != 0 {
        to.morefx = msg_read_byte(buf);
    }
    if bits & RR_U_ALPHA != 0 {
        to.alpha = crate::q2repro_scalars::decode_alpha(msg_read_byte(buf));
    }
    if rr_bits_has_hi(bits, RR_HI_SCALE) {
        to.scale = crate::q2repro_scalars::decode_scale(msg_read_byte(buf));
    }
}

/// Rerelease `readPlayerStateFields` (mirror of `q2_rerelease_codec`).
fn rr_read_playerstate_fields(
    buf: &mut Q2SzBuf,
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    flags: i32,
    extraflags: i32,
) {
    use crate::q2_constants::{
        EPS_GUNANGLES, EPS_GUNOFFSET, EPS_M_ORIGIN2, EPS_M_VELOCITY2, EPS_STATS, EPS_VIEWANGLE2,
        PS_BLEND, PS_FOV, PS_KICKANGLES, PS_M_DELTA_ANGLES, PS_M_FLAGS, PS_M_GRAVITY, PS_M_ORIGIN,
        PS_M_TIME, PS_M_TYPE, PS_M_VELOCITY, PS_RDFLAGS, PS_RR_VIEWHEIGHT, PS_VIEWANGLES,
        PS_VIEWOFFSET, PS_WEAPONFRAME, PS_WEAPONINDEX,
    };
    *to = from.clone();
    if flags & PS_M_TYPE != 0 {
        to.pmove.pm_type = msg_read_byte(buf);
    }
    let mut ox = to.pmove.origin_f[0];
    let mut oy = to.pmove.origin_f[1];
    let mut oz = to.pmove.origin_f[2];
    if flags & PS_M_ORIGIN != 0 {
        ox = msg_read_float(buf);
        oy = msg_read_float(buf);
    }
    if extraflags & EPS_M_ORIGIN2 != 0 {
        oz = msg_read_float(buf);
    }
    if flags & PS_M_ORIGIN != 0 || extraflags & EPS_M_ORIGIN2 != 0 {
        to.pmove.origin_f = [ox, oy, oz];
        to.pmove.origin = [
            crate::q2repro_scalars::clamp_int16((ox * 8.0).round() as i64),
            crate::q2repro_scalars::clamp_int16((oy * 8.0).round() as i64),
            crate::q2repro_scalars::clamp_int16((oz * 8.0).round() as i64),
        ];
    }
    let mut vx = to.pmove.velocity_f[0];
    let mut vy = to.pmove.velocity_f[1];
    let mut vz = to.pmove.velocity_f[2];
    if flags & PS_M_VELOCITY != 0 {
        vx = msg_read_float(buf);
        vy = msg_read_float(buf);
    }
    if extraflags & EPS_M_VELOCITY2 != 0 {
        vz = msg_read_float(buf);
    }
    if flags & PS_M_VELOCITY != 0 || extraflags & EPS_M_VELOCITY2 != 0 {
        to.pmove.velocity_f = [vx, vy, vz];
        to.pmove.velocity = [
            crate::q2repro_scalars::clamp_int16((vx * 8.0).round() as i64),
            crate::q2repro_scalars::clamp_int16((vy * 8.0).round() as i64),
            crate::q2repro_scalars::clamp_int16((vz * 8.0).round() as i64),
        ];
    }
    if flags & PS_M_TIME != 0 {
        to.pmove.pm_time = msg_read_word(buf);
    }
    if flags & PS_M_FLAGS != 0 {
        to.pmove.pm_flags = msg_read_word(buf);
    }
    if flags & PS_M_GRAVITY != 0 {
        to.pmove.gravity = msg_read_short(buf);
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        to.pmove.delta_angles = [
            msg_read_short(buf) as i16,
            msg_read_short(buf) as i16,
            msg_read_short(buf) as i16,
        ];
    }
    if flags & PS_VIEWOFFSET != 0 {
        to.viewoffset = [
            msg_read_short(buf) as f32 / 16.0,
            msg_read_short(buf) as f32 / 16.0,
            msg_read_short(buf) as f32 / 16.0,
        ];
    }
    if flags & PS_VIEWANGLES != 0 {
        to.viewangles[0] = rr_short2angle(msg_read_short(buf)) as f32;
        to.viewangles[1] = rr_short2angle(msg_read_short(buf)) as f32;
    }
    if extraflags & EPS_VIEWANGLE2 != 0 {
        to.viewangles[2] = rr_short2angle(msg_read_short(buf)) as f32;
    }
    if flags & PS_KICKANGLES != 0 {
        to.kick_angles = [
            msg_read_short(buf) as f32 / 1024.0,
            msg_read_short(buf) as f32 / 1024.0,
            msg_read_short(buf) as f32 / 1024.0,
        ];
    }
    if flags & PS_WEAPONINDEX != 0 {
        let packed = msg_read_word(buf) as u32;
        to.gunindex = (packed & RR_GUNINDEX_MASK) as i32;
        to.gunskin = (packed >> RR_GUNINDEX_BITS) as i32;
    }
    if flags & PS_WEAPONFRAME != 0 {
        to.gunframe = msg_read_word(buf);
    }
    if extraflags & EPS_GUNOFFSET != 0 {
        to.gunoffset = [
            msg_read_short(buf) as f32 / 512.0,
            msg_read_short(buf) as f32 / 512.0,
            msg_read_short(buf) as f32 / 512.0,
        ];
    }
    if extraflags & EPS_GUNANGLES != 0 {
        to.gunangles = [
            msg_read_short(buf) as f32 / 4096.0,
            msg_read_short(buf) as f32 / 4096.0,
            msg_read_short(buf) as f32 / 4096.0,
        ];
    }
    if flags & PS_BLEND != 0 {
        let bits = msg_read_byte(buf);
        for i in 0..4 {
            if bits & (1 << i) != 0 {
                to.blend[i] = msg_read_byte(buf) as f32 / 255.0;
            }
            if bits & (1 << (i + 4)) != 0 {
                to.damage_blend[i] = msg_read_byte(buf) as f32 / 255.0;
            }
        }
    }
    if flags & PS_FOV != 0 {
        to.fov = msg_read_byte(buf);
    }
    if flags & PS_RDFLAGS != 0 {
        to.rdflags = msg_read_byte(buf);
    }
    if extraflags & EPS_STATS != 0 {
        let statbits = msg_read_long64(buf) as u64;
        for i in 0..to.stats.len() {
            if statbits & (1u64 << i) != 0 {
                to.stats[i] = msg_read_short(buf) as i16;
            }
        }
    }
    if extraflags & RR_EPS_GUNRATE != 0 {
        to.gunrate = msg_read_byte(buf);
    }
    if flags & PS_RR_VIEWHEIGHT != 0 {
        to.pmove.viewheight = crate::q2_message::msg_read_char(buf);
    }
}

/// KEX `readKexFlags` (`kexdemo.ts`): low word, then a high word when
/// `PS_MOREBITS` is set.
fn kex_read_flags(buf: &mut Q2SzBuf) -> i32 {
    use crate::kex_playerstate::PS_MOREBITS;
    let mut flags = msg_read_word(buf) as u32;
    if flags & PS_MOREBITS as u32 != 0 {
        flags |= (msg_read_word(buf) as u32) << 16;
    }
    flags as i32
}

/// KEX `readKexPlayerStateFields` (`kexdemo.ts`) into the wire
/// `Q2PlayerState` shape. Mirrors the TS float/short duality
/// (`originF` plus `pmFloatToShort` short) and the `delta_angles`
/// float encoding.
fn kex_read_playerstate_fields(
    buf: &mut Q2SzBuf,
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    flags: i32,
) {
    use crate::kex_playerstate::{
        PS_BLEND, PS_FOV, PS_KEX_DAMAGE_BLEND, PS_KEX_TEAM_ID, PS_KICKANGLES, PS_M_DELTA_ANGLES,
        PS_M_FLAGS, PS_M_GRAVITY, PS_M_ORIGIN, PS_M_TIME, PS_M_TYPE, PS_M_VELOCITY, PS_RDFLAGS,
        PS_VIEWANGLES, PS_VIEWOFFSET, PS_WEAPONFRAME, PS_WEAPONINDEX,
    };
    use crate::q2_rerelease_codec::{
        angle2short, pm_float_to_short, KICK_ANGLE_SCALE, Q2PRO_GUNINDEX_BITS, Q2PRO_GUNINDEX_MASK,
        VIEWOFFSET_SCALE,
    };
    *to = from.clone();
    if flags & PS_M_TYPE != 0 {
        to.pmove.pm_type = msg_read_byte(buf);
    }
    if flags & PS_M_ORIGIN != 0 {
        let x = msg_read_float(buf);
        let y = msg_read_float(buf);
        let z = msg_read_float(buf);
        to.pmove.origin_f = [x, y, z];
        to.pmove.origin = [
            pm_float_to_short(x),
            pm_float_to_short(y),
            pm_float_to_short(z),
        ];
    }
    if flags & PS_M_VELOCITY != 0 {
        let x = msg_read_float(buf);
        let y = msg_read_float(buf);
        let z = msg_read_float(buf);
        to.pmove.velocity_f = [x, y, z];
        to.pmove.velocity = [
            pm_float_to_short(x),
            pm_float_to_short(y),
            pm_float_to_short(z),
        ];
    }
    if flags & PS_M_TIME != 0 {
        to.pmove.pm_time = msg_read_word(buf);
    }
    if flags & PS_M_FLAGS != 0 {
        to.pmove.pm_flags = msg_read_word(buf);
    }
    if flags & PS_M_GRAVITY != 0 {
        to.pmove.gravity = msg_read_short(buf);
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        to.pmove.delta_angle_float = true;
        for i in 0..3 {
            let f = msg_read_float(buf);
            to.pmove.delta_angles_f[i] = f;
            to.pmove.delta_angles[i] = angle2short(f as f64) as i16;
        }
    }
    if flags & PS_VIEWOFFSET != 0 {
        to.viewoffset = [
            msg_read_short(buf) as f32 / VIEWOFFSET_SCALE as f32,
            msg_read_short(buf) as f32 / VIEWOFFSET_SCALE as f32,
            msg_read_short(buf) as f32 / VIEWOFFSET_SCALE as f32,
        ];
        to.pmove.viewheight = crate::q2_message::msg_read_char(buf);
    }
    if flags & PS_VIEWANGLES != 0 {
        to.viewangles = [
            msg_read_float(buf),
            msg_read_float(buf),
            msg_read_float(buf),
        ];
    }
    if flags & PS_KICKANGLES != 0 {
        to.kick_angles = [
            msg_read_short(buf) as f32 / KICK_ANGLE_SCALE as f32,
            msg_read_short(buf) as f32 / KICK_ANGLE_SCALE as f32,
            msg_read_short(buf) as f32 / KICK_ANGLE_SCALE as f32,
        ];
    }
    if flags & PS_WEAPONINDEX != 0 {
        let packed = msg_read_word(buf) as u32;
        to.gunindex = (packed & Q2PRO_GUNINDEX_MASK as u32) as i32;
        to.gunskin = (packed >> Q2PRO_GUNINDEX_BITS as u32) as i32;
    }
    if flags & PS_WEAPONFRAME != 0 {
        let mut gunbits = msg_read_word(buf) as u32;
        to.gunframe = (gunbits & 0x1ff) as i32;
        gunbits >>= 9;
        if gunbits & (1 << 0) != 0 {
            to.gunoffset[0] = msg_read_float(buf);
        }
        if gunbits & (1 << 1) != 0 {
            to.gunoffset[1] = msg_read_float(buf);
        }
        if gunbits & (1 << 2) != 0 {
            to.gunoffset[2] = msg_read_float(buf);
        }
        if gunbits & (1 << 3) != 0 {
            to.gunangles[0] = msg_read_float(buf);
        }
        if gunbits & (1 << 4) != 0 {
            to.gunangles[1] = msg_read_float(buf);
        }
        if gunbits & (1 << 5) != 0 {
            to.gunangles[2] = msg_read_float(buf);
        }
        if gunbits & (1 << 6) != 0 {
            to.gunrate = msg_read_byte(buf);
        }
    }
    if flags & PS_BLEND != 0 {
        for i in 0..4 {
            to.blend[i] = msg_read_byte(buf) as f32 / 255.0;
        }
    }
    if flags & PS_FOV != 0 {
        to.fov = msg_read_byte(buf);
    }
    if flags & PS_RDFLAGS != 0 {
        to.rdflags = msg_read_byte(buf);
    }
    let statbits1 = msg_read_long(buf) as u32;
    for i in 0..32 {
        if statbits1 & (1 << i) != 0 {
            to.stats[i] = msg_read_short(buf) as i16;
        }
    }
    let statbits2 = msg_read_long(buf) as u32;
    for i in 0..32 {
        if statbits2 & (1 << i) != 0 {
            to.stats[32 + i] = msg_read_short(buf) as i16;
        }
    }
    if flags & PS_KEX_DAMAGE_BLEND != 0 {
        for i in 0..4 {
            to.damage_blend[i] = msg_read_byte(buf) as f32 / 255.0;
        }
    }
    if flags & PS_KEX_TEAM_ID != 0 {
        to.team_id = msg_read_byte(buf);
    }
}

/// Narrow vanilla entity widened to the rerelease shape (alpha/scale/
/// loop/morefx default to unset).
pub fn widen_entity(entity: &Q2EntityState) -> EntityState {
    EntityState {
        number: entity.number as i32,
        origin: [
            entity.origin[0] as f64,
            entity.origin[1] as f64,
            entity.origin[2] as f64,
        ],
        angles: [
            entity.angles[0] as f64,
            entity.angles[1] as f64,
            entity.angles[2] as f64,
        ],
        old_origin: [
            entity.old_origin[0] as f64,
            entity.old_origin[1] as f64,
            entity.old_origin[2] as f64,
        ],
        modelindex: entity.modelindex as i32,
        modelindex2: entity.modelindex2 as i32,
        modelindex3: entity.modelindex3 as i32,
        modelindex4: entity.modelindex4 as i32,
        frame: entity.frame,
        skinnum: entity.skinnum,
        effects: entity.effects,
        renderfx: entity.renderfx,
        solid: entity.solid as i32,
        sound: entity.sound as i32,
        event: entity.event as i32,
        alpha: 0.0,
        scale: 0.0,
        loop_volume: 0.0,
        loop_attenuation: 0.0,
        instance_bits: 0,
        owner: 0,
        old_frame: 0,
        morefx: 0,
    }
}

/// KEX entity converted to the wide rerelease shape. The KEX-only
/// `instance_bits`/`owner`/`old_frame` fields have no `EntityState`
/// counterpart and drop here (baseline/history keying).
fn kex_to_entity(state: &KexEntityState) -> EntityState {
    EntityState {
        number: state.number,
        origin: state.origin,
        angles: state.angles,
        old_origin: state.old_origin,
        modelindex: state.modelindex,
        modelindex2: state.modelindex2,
        modelindex3: state.modelindex3,
        modelindex4: state.modelindex4,
        frame: state.frame,
        skinnum: state.skinnum,
        effects: state.effects,
        renderfx: state.renderfx,
        solid: state.solid,
        sound: state.sound,
        event: state.event,
        alpha: state.alpha,
        scale: state.scale,
        loop_volume: state.loop_volume,
        loop_attenuation: state.loop_attenuation,
        instance_bits: state.instance_bits,
        owner: state.owner,
        old_frame: state.old_frame,
        morefx: state.morefx,
    }
}

/// Wide rerelease entity converted to the KEX shape for delta
/// decoding (KEX-only fields start unset, then decode over the wire).
fn entity_to_kex(entity: &EntityState) -> KexEntityState {
    KexEntityState {
        number: entity.number,
        origin: entity.origin,
        angles: entity.angles,
        old_origin: entity.old_origin,
        modelindex: entity.modelindex,
        modelindex2: entity.modelindex2,
        modelindex3: entity.modelindex3,
        modelindex4: entity.modelindex4,
        frame: entity.frame,
        skinnum: entity.skinnum,
        effects: entity.effects,
        morefx: entity.morefx,
        renderfx: entity.renderfx,
        solid: entity.solid,
        sound: entity.sound,
        event: entity.event,
        alpha: entity.alpha,
        scale: entity.scale,
        loop_volume: entity.loop_volume,
        loop_attenuation: entity.loop_attenuation,
        instance_bits: entity.instance_bits,
        owner: entity.owner,
        old_frame: entity.old_frame,
    }
}

/// Wide entity narrowed to the vanilla shape for history/encode kernels.
pub fn narrow_entity(entity: &EntityState) -> Q2EntityState {
    Q2EntityState {
        number: entity.number as usize,
        origin: [
            entity.origin[0] as f32,
            entity.origin[1] as f32,
            entity.origin[2] as f32,
        ],
        angles: [
            entity.angles[0] as f32,
            entity.angles[1] as f32,
            entity.angles[2] as f32,
        ],
        old_origin: [
            entity.old_origin[0] as f32,
            entity.old_origin[1] as f32,
            entity.old_origin[2] as f32,
        ],
        modelindex: entity.modelindex as u8,
        modelindex2: entity.modelindex2 as u8,
        modelindex3: entity.modelindex3 as u8,
        modelindex4: entity.modelindex4 as u8,
        frame: entity.frame,
        skinnum: entity.skinnum,
        effects: entity.effects,
        renderfx: entity.renderfx,
        solid: entity.solid as u32,
        sound: entity.sound as u8,
        event: entity.event as u8,
    }
}

/// Server event (`Q2ServerEvent`).
#[derive(Clone, Debug)]
pub enum Q2ServerEvent {
    Nop,
    Disconnect,
    Reconnect,
    LevelRestart,
    ServerData {
        data: crate::kex_server_data::KexServerData,
    },
    Print {
        level: i32,
        text: String,
    },
    CenterPrint {
        text: String,
    },
    CommandText {
        text: String,
    },
    Layout {
        text: String,
    },
    ConfigString {
        index: i32,
        value: String,
    },
    Baseline {
        entity: EntityState,
    },
    Frame {
        frame: ServerFrame,
    },
    Sound {
        sound: Q2SoundMessage,
    },
    TemporaryEntity {
        value: Q2TempEntity,
    },
    Download {
        percent: i32,
        bytes: Option<Vec<u8>>,
    },
    Setting {
        index: i64,
        value: i64,
    },
    Seat {
        seat: i32,
    },
    Inventory {
        counts: Vec<i32>,
    },
    MuzzleFlash {
        entity: i32,
        flash: i32,
        monster: bool,
        silenced: bool,
    },
    Fog {
        value: SvcFogData,
    },
    Damage {
        indicators: Vec<crate::kex_messages::DamageIndicator>,
    },
    LocalizedPrint {
        value: crate::kex_messages::Locprint,
    },
    Poi {
        value: crate::kex_messages::Poi,
    },
    HelpPath {
        value: crate::kex_messages::HelpPath,
    },
    Achievement {
        text: String,
    },
    Private {
        opcode: i32,
        payload: Vec<u8>,
    },
    Raw {
        opcode: i32,
        payload: Vec<u8>,
    },
}

/// Manual `PartialEq` (Q2TempEntity has no PartialEq derive).
impl PartialEq for Q2ServerEvent {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Q2ServerEvent::Nop, Q2ServerEvent::Nop) => true,
            (Q2ServerEvent::Disconnect, Q2ServerEvent::Disconnect) => true,
            (Q2ServerEvent::Reconnect, Q2ServerEvent::Reconnect) => true,
            (Q2ServerEvent::LevelRestart, Q2ServerEvent::LevelRestart) => true,
            (Q2ServerEvent::ServerData { data: a }, Q2ServerEvent::ServerData { data: b }) => {
                a == b
            }
            (
                Q2ServerEvent::Print { level: a, text: b },
                Q2ServerEvent::Print { level: c, text: d },
            ) => a == c && b == d,
            (Q2ServerEvent::CenterPrint { text: a }, Q2ServerEvent::CenterPrint { text: b }) => {
                a == b
            }
            (Q2ServerEvent::CommandText { text: a }, Q2ServerEvent::CommandText { text: b }) => {
                a == b
            }
            (Q2ServerEvent::Layout { text: a }, Q2ServerEvent::Layout { text: b }) => a == b,
            (
                Q2ServerEvent::ConfigString { index: a, value: b },
                Q2ServerEvent::ConfigString { index: c, value: d },
            ) => a == c && b == d,
            (Q2ServerEvent::Baseline { entity: a }, Q2ServerEvent::Baseline { entity: b }) => {
                a == b
            }
            (Q2ServerEvent::Frame { frame: a }, Q2ServerEvent::Frame { frame: b }) => a == b,
            (Q2ServerEvent::Sound { sound: a }, Q2ServerEvent::Sound { sound: b }) => a == b,
            (
                Q2ServerEvent::TemporaryEntity { value: a },
                Q2ServerEvent::TemporaryEntity { value: b },
            ) => a.temp_type == b.temp_type && a.fields == b.fields && a.raw == b.raw,
            (
                Q2ServerEvent::Download {
                    percent: a,
                    bytes: b,
                },
                Q2ServerEvent::Download {
                    percent: c,
                    bytes: d,
                },
            ) => a == c && b == d,
            (
                Q2ServerEvent::Setting { index: a, value: b },
                Q2ServerEvent::Setting { index: c, value: d },
            ) => a == c && b == d,
            (Q2ServerEvent::Seat { seat: a }, Q2ServerEvent::Seat { seat: b }) => a == b,
            (Q2ServerEvent::Inventory { counts: a }, Q2ServerEvent::Inventory { counts: b }) => {
                a == b
            }
            (
                Q2ServerEvent::MuzzleFlash {
                    entity: a,
                    flash: b,
                    monster: c,
                    silenced: d,
                },
                Q2ServerEvent::MuzzleFlash {
                    entity: e,
                    flash: f,
                    monster: g,
                    silenced: h,
                },
            ) => a == e && b == f && c == g && d == h,
            (Q2ServerEvent::Fog { value: a }, Q2ServerEvent::Fog { value: b }) => a == b,
            (Q2ServerEvent::Damage { indicators: a }, Q2ServerEvent::Damage { indicators: b }) => {
                a == b
            }
            (
                Q2ServerEvent::LocalizedPrint { value: a },
                Q2ServerEvent::LocalizedPrint { value: b },
            ) => a == b,
            (Q2ServerEvent::Poi { value: a }, Q2ServerEvent::Poi { value: b }) => a == b,
            (Q2ServerEvent::HelpPath { value: a }, Q2ServerEvent::HelpPath { value: b }) => a == b,
            (Q2ServerEvent::Achievement { text: a }, Q2ServerEvent::Achievement { text: b }) => {
                a == b
            }
            (
                Q2ServerEvent::Private {
                    opcode: a,
                    payload: b,
                },
                Q2ServerEvent::Private {
                    opcode: c,
                    payload: d,
                },
            ) => a == c && b == d,
            (
                Q2ServerEvent::Raw {
                    opcode: a,
                    payload: b,
                },
                Q2ServerEvent::Raw {
                    opcode: c,
                    payload: d,
                },
            ) => a == c && b == d,
            _ => false,
        }
    }
}

/// `Q2ServerWriteEvent` (`server-write.ts`):
/// `Exclude<Q2ServerEvent, { kind: "frame" | "private" }>`.
/// Rust has no subset type alias, so the writable subset is a distinct
/// enum mirroring `Q2ServerEvent` without its `Frame` and `Private` arms.
/// Use `TryFrom<&Q2ServerEvent>` to narrow an event to the subset.
#[derive(Clone, Debug)]
pub enum Q2ServerWriteEvent {
    Nop,
    Disconnect,
    Reconnect,
    LevelRestart,
    ServerData {
        data: crate::kex_server_data::KexServerData,
    },
    Print {
        level: i32,
        text: String,
    },
    CenterPrint {
        text: String,
    },
    CommandText {
        text: String,
    },
    Layout {
        text: String,
    },
    ConfigString {
        index: i32,
        value: String,
    },
    Baseline {
        entity: EntityState,
    },
    Sound {
        sound: Q2SoundMessage,
    },
    TemporaryEntity {
        value: Q2TempEntity,
    },
    Download {
        percent: i32,
        bytes: Option<Vec<u8>>,
    },
    Setting {
        index: i64,
        value: i64,
    },
    Seat {
        seat: i32,
    },
    Inventory {
        counts: Vec<i32>,
    },
    MuzzleFlash {
        entity: i32,
        flash: i32,
        monster: bool,
        silenced: bool,
    },
    Fog {
        value: SvcFogData,
    },
    Damage {
        indicators: Vec<crate::kex_messages::DamageIndicator>,
    },
    LocalizedPrint {
        value: crate::kex_messages::Locprint,
    },
    Poi {
        value: crate::kex_messages::Poi,
    },
    HelpPath {
        value: crate::kex_messages::HelpPath,
    },
    Achievement {
        text: String,
    },
    /// The `server-data` envelope (opcode 12). See module docs: its body
    /// stays a `Raw` envelope until the per-protocol server-data write
    /// codec lands; `encode_q2_server_event` rejects it.
    Raw {
        opcode: i32,
        payload: Vec<u8>,
    },
}

/// Manual `PartialEq` (mirrors `Q2ServerEvent`: `Q2TempEntity` has no
/// `PartialEq` derive, so comparison delegates to the converted event).
impl PartialEq for Q2ServerWriteEvent {
    fn eq(&self, other: &Self) -> bool {
        Q2ServerEvent::from(self.clone()) == Q2ServerEvent::from(other.clone())
    }
}

/// Widen a writable event back to `Q2ServerEvent` (infallible: the
/// write subset is a subset of the full event set).
impl From<Q2ServerWriteEvent> for Q2ServerEvent {
    fn from(event: Q2ServerWriteEvent) -> Self {
        match event {
            Q2ServerWriteEvent::Nop => Q2ServerEvent::Nop,
            Q2ServerWriteEvent::Disconnect => Q2ServerEvent::Disconnect,
            Q2ServerWriteEvent::Reconnect => Q2ServerEvent::Reconnect,
            Q2ServerWriteEvent::LevelRestart => Q2ServerEvent::LevelRestart,
            Q2ServerWriteEvent::ServerData { data } => Q2ServerEvent::ServerData { data },
            Q2ServerWriteEvent::Print { level, text } => Q2ServerEvent::Print { level, text },
            Q2ServerWriteEvent::CenterPrint { text } => Q2ServerEvent::CenterPrint { text },
            Q2ServerWriteEvent::CommandText { text } => Q2ServerEvent::CommandText { text },
            Q2ServerWriteEvent::Layout { text } => Q2ServerEvent::Layout { text },
            Q2ServerWriteEvent::ConfigString { index, value } => {
                Q2ServerEvent::ConfigString { index, value }
            }
            Q2ServerWriteEvent::Baseline { entity } => Q2ServerEvent::Baseline { entity },
            Q2ServerWriteEvent::Sound { sound } => Q2ServerEvent::Sound { sound },
            Q2ServerWriteEvent::TemporaryEntity { value } => {
                Q2ServerEvent::TemporaryEntity { value }
            }
            Q2ServerWriteEvent::Download { percent, bytes } => {
                Q2ServerEvent::Download { percent, bytes }
            }
            Q2ServerWriteEvent::Setting { index, value } => Q2ServerEvent::Setting { index, value },
            Q2ServerWriteEvent::Seat { seat } => Q2ServerEvent::Seat { seat },
            Q2ServerWriteEvent::Inventory { counts } => Q2ServerEvent::Inventory { counts },
            Q2ServerWriteEvent::MuzzleFlash {
                entity,
                flash,
                monster,
                silenced,
            } => Q2ServerEvent::MuzzleFlash {
                entity,
                flash,
                monster,
                silenced,
            },
            Q2ServerWriteEvent::Fog { value } => Q2ServerEvent::Fog { value },
            Q2ServerWriteEvent::Damage { indicators } => Q2ServerEvent::Damage { indicators },
            Q2ServerWriteEvent::LocalizedPrint { value } => Q2ServerEvent::LocalizedPrint { value },
            Q2ServerWriteEvent::Poi { value } => Q2ServerEvent::Poi { value },
            Q2ServerWriteEvent::HelpPath { value } => Q2ServerEvent::HelpPath { value },
            Q2ServerWriteEvent::Achievement { text } => Q2ServerEvent::Achievement { text },
            Q2ServerWriteEvent::Raw { opcode, payload } => Q2ServerEvent::Raw { opcode, payload },
        }
    }
}

/// Narrow a `Q2ServerEvent` to the writable subset. `Frame` and
/// `Private` events are rejected, matching the TS `Exclude`.
impl TryFrom<&Q2ServerEvent> for Q2ServerWriteEvent {
    type Error = String;

    fn try_from(event: &Q2ServerEvent) -> Result<Self, Self::Error> {
        Ok(match event {
            Q2ServerEvent::Nop => Q2ServerWriteEvent::Nop,
            Q2ServerEvent::Disconnect => Q2ServerWriteEvent::Disconnect,
            Q2ServerEvent::Reconnect => Q2ServerWriteEvent::Reconnect,
            Q2ServerEvent::LevelRestart => Q2ServerWriteEvent::LevelRestart,
            Q2ServerEvent::ServerData { data } => {
                Q2ServerWriteEvent::ServerData { data: data.clone() }
            }
            Q2ServerEvent::Print { level, text } => Q2ServerWriteEvent::Print {
                level: *level,
                text: text.clone(),
            },
            Q2ServerEvent::CenterPrint { text } => {
                Q2ServerWriteEvent::CenterPrint { text: text.clone() }
            }
            Q2ServerEvent::CommandText { text } => {
                Q2ServerWriteEvent::CommandText { text: text.clone() }
            }
            Q2ServerEvent::Layout { text } => Q2ServerWriteEvent::Layout { text: text.clone() },
            Q2ServerEvent::ConfigString { index, value } => Q2ServerWriteEvent::ConfigString {
                index: *index,
                value: value.clone(),
            },
            Q2ServerEvent::Baseline { entity } => Q2ServerWriteEvent::Baseline {
                entity: entity.clone(),
            },
            Q2ServerEvent::Sound { sound } => Q2ServerWriteEvent::Sound {
                sound: sound.clone(),
            },
            Q2ServerEvent::TemporaryEntity { value } => Q2ServerWriteEvent::TemporaryEntity {
                value: value.clone(),
            },
            Q2ServerEvent::Download { percent, bytes } => Q2ServerWriteEvent::Download {
                percent: *percent,
                bytes: bytes.clone(),
            },
            Q2ServerEvent::Setting { index, value } => Q2ServerWriteEvent::Setting {
                index: *index,
                value: *value,
            },
            Q2ServerEvent::Seat { seat } => Q2ServerWriteEvent::Seat { seat: *seat },
            Q2ServerEvent::Inventory { counts } => Q2ServerWriteEvent::Inventory {
                counts: counts.clone(),
            },
            Q2ServerEvent::MuzzleFlash {
                entity,
                flash,
                monster,
                silenced,
            } => Q2ServerWriteEvent::MuzzleFlash {
                entity: *entity,
                flash: *flash,
                monster: *monster,
                silenced: *silenced,
            },
            Q2ServerEvent::Fog { value } => Q2ServerWriteEvent::Fog {
                value: value.clone(),
            },
            Q2ServerEvent::Damage { indicators } => Q2ServerWriteEvent::Damage {
                indicators: indicators.clone(),
            },
            Q2ServerEvent::LocalizedPrint { value } => Q2ServerWriteEvent::LocalizedPrint {
                value: value.clone(),
            },
            Q2ServerEvent::Poi { value } => Q2ServerWriteEvent::Poi {
                value: value.clone(),
            },
            Q2ServerEvent::HelpPath { value } => Q2ServerWriteEvent::HelpPath {
                value: value.clone(),
            },
            Q2ServerEvent::Achievement { text } => {
                Q2ServerWriteEvent::Achievement { text: text.clone() }
            }
            Q2ServerEvent::Raw { opcode, payload } => Q2ServerWriteEvent::Raw {
                opcode: *opcode,
                payload: payload.clone(),
            },
            Q2ServerEvent::Frame { .. } | Q2ServerEvent::Private { .. } => {
                return Err("Q2 frame/private events are not writable".to_string());
            }
        })
    }
}

/// One decoded server record.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServerRecord {
    pub seat: i32,
    pub opcode: i32,
    pub raw: Vec<u8>,
    pub event: Q2ServerEvent,
}

/// Reader options (`Q2ServerMessageOptions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ServerMessageOptions {
    pub max_config_strings: i32,
    pub inventory_slots: i32,
    /// Mod-owned `privateOpcodes`: decoded as private payload events.
    pub private_opcodes: Vec<i32>,
    /// `readMode == "demo"` (legacy protocol-26 server-data frame gate).
    pub demo_read_mode: bool,
}

impl Q2ServerMessageOptions {
    pub fn new(max_config_strings: i32, inventory_slots: i32) -> Result<Self, String> {
        if !(1..=65535).contains(&max_config_strings) {
            return Err("Invalid Q2 message layout limits".to_string());
        }
        if !(1..=32768).contains(&inventory_slots) {
            return Err("Invalid Q2 message layout limits".to_string());
        }
        Ok(Self {
            max_config_strings,
            inventory_slots,
            private_opcodes: Vec::new(),
            demo_read_mode: false,
        })
    }
}

/// `Q2UnboundServerMessage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2UnboundServerMessage {
    pub opcode: i32,
    pub remaining: Vec<u8>,
}

impl std::fmt::Display for Q2UnboundServerMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Q2 service opcode {} has no binding", self.opcode)
    }
}

impl std::error::Error for Q2UnboundServerMessage {}

impl From<Q2UnboundServerMessage> for ComError {
    fn from(value: Q2UnboundServerMessage) -> Self {
        ComError::new(ERR_DROP, value.to_string())
    }
}

/// Reader (`Q2ServerMessageReader` kernel).
pub struct Q2ServerMessageReader {
    pub protocol: Q2ChannelProtocol,
    pub options: Q2ServerMessageOptions,
    pub config_strings: BTreeMap<i32, String>,
    pub selected_seat: i32,
    pub baselines: HashMap<i32, EntityState>,
    histories: HashMap<i32, Q2FrameHistory>,
    legacy_demo26: bool,
    entity_bit_counts: [i32; 32],
    q2pro_revision: i64,
    q2pro_flags: i64,
    stream: StreamMode,
    compressed_download: Vec<u8>,
    inflated_download_bytes: usize,
    kex_codec: KexEntityCodec,
    kex_split_players: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamMode {
    None,
    Config,
    Baseline,
    GamestateConfig,
}

const MAX_STREAM_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;

impl Q2ServerMessageReader {
    pub fn new(protocol: Q2ChannelProtocol, options: Q2ServerMessageOptions) -> Self {
        let mut kex_codec = KexEntityCodec::new();
        if protocol.kind == Q2ChannelProtocolKind::KexDemo {
            kex_codec.set_protocol(PROTOCOL_KEX_DEMOS);
        } else {
            kex_codec.set_protocol(PROTOCOL_KEX);
        }
        Self {
            protocol,
            options,
            config_strings: BTreeMap::new(),
            selected_seat: 0,
            baselines: HashMap::new(),
            histories: HashMap::new(),
            legacy_demo26: false,
            entity_bit_counts: [0; 32],
            q2pro_revision: 0,
            q2pro_flags: 0,
            stream: StreamMode::None,
            compressed_download: Vec::new(),
            inflated_download_bytes: 0,
            kex_codec,
            kex_split_players: 1,
        }
    }

    pub fn reset(&mut self) {
        self.legacy_demo26 = false;
        self.kex_split_players = 1;
        self.histories.clear();
        self.baselines.clear();
        self.config_strings.clear();
        self.selected_seat = 0;
        self.stream = StreamMode::None;
        self.compressed_download.clear();
        self.inflated_download_bytes = 0;
        self.kex_codec.demo_edict_nonzero_solid.clear();
        if self.protocol.kind == Q2ChannelProtocolKind::KexDemo {
            self.kex_codec.set_protocol(PROTOCOL_KEX_DEMOS);
        } else {
            self.kex_codec.set_protocol(PROTOCOL_KEX);
        }
    }

    /// `acceptQ2ProFeatures` (`codec.ts`): record the server's Q2PRO
    /// features for the extended-gated readers below.
    pub fn accept_q2_pro_features(&mut self, revision: i64, flags: i64) -> Result<(), String> {
        if self.protocol.kind != Q2ChannelProtocolKind::Q2pro || !(0..=65535).contains(&flags) {
            return Err("Recorded Q2PRO features disagree with protocol identity".to_string());
        }
        self.q2pro_revision = revision;
        self.q2pro_flags = flags;
        Ok(())
    }

    /// `history(seat)`: per-seat frame history seeded with baselines.
    pub fn history(&mut self, seat: i32) -> Result<&mut Q2FrameHistory, String> {
        if !self.histories.contains_key(&seat) {
            let mut history = Q2FrameHistory::new(16)?;
            for (number, entity) in &self.baselines {
                history
                    .baselines
                    .insert(*number as usize, narrow_entity(entity));
            }
            self.histories.insert(seat, history);
        }
        Ok(self
            .histories
            .get_mut(&seat)
            .expect("history just inserted"))
    }

    /// `splitPlayerCount` (`kexdemo.ts` `createKexContext`): players
    /// per KEX frame, set from the latest `ServerData` split list
    /// (one otherwise).
    pub fn split_player_count(&self) -> usize {
        self.kex_split_players.max(1)
    }

    /// `latestFrames()`: latest frame per seat.
    pub fn latest_frames(&self) -> Vec<(i32, Q2WireFrame)> {
        let mut out = Vec::new();
        for (seat, history) in &self.histories {
            if let Some(frame) = history.latest() {
                out.push((*seat, frame.clone()));
            }
        }
        out
    }

    pub fn read(&mut self, bytes: &[u8]) -> Result<Vec<Q2ServerRecord>, String> {
        let mut buf = load_message(bytes.to_vec());
        let records = self.parse(&mut buf)?;
        check_message_read(&buf).map_err(|_| "Truncated Q2 server message".to_string())?;
        Ok(records)
    }

    pub fn accept_decoded(&mut self, records: &[Q2ServerRecord]) {
        for record in records {
            if let Q2ServerEvent::Raw { opcode: 12, .. } = &record.event {
                self.reset();
            }
            if let Q2ServerEvent::ServerData { data } = &record.event {
                self.reset();
                self.kex_split_players = data.client_numbers.len().max(1);
                continue;
            }
            if matches!(record.event, Q2ServerEvent::Raw { .. }) {
                continue;
            }
            self.selected_seat = record.seat;
            match &record.event {
                Q2ServerEvent::ConfigString { index, value } => {
                    self.config_strings.insert(*index, value.clone());
                }
                Q2ServerEvent::Baseline { entity } => {
                    self.baselines.insert(entity.number, entity.clone());
                    let narrow = narrow_entity(entity);
                    for history in self.histories.values_mut() {
                        history
                            .baselines
                            .insert(entity.number as usize, narrow.clone());
                    }
                }
                Q2ServerEvent::Frame { frame } => {
                    if let Ok(history) = self.history(record.seat) {
                        let wire = Q2WireFrame {
                            valid: frame.valid,
                            server_frame: frame.server_frame,
                            delta_frame: frame.delta_frame,
                            suppressed_count: frame.suppress_count as u8,
                            area_bits: frame.area_bits.clone(),
                            player: frame.player.clone(),
                            split_players: frame.split_players.clone(),
                            entities: frame.entities.iter().map(narrow_entity).collect(),
                        };
                        history.accept(wire);
                    }
                }
                _ => {}
            }
        }
    }

    fn record(
        &self,
        opcode: i32,
        start: usize,
        buf: &Q2SzBuf,
        event: Q2ServerEvent,
    ) -> Q2ServerRecord {
        let end = buf.readcount.min(buf.data.len());
        let start = start.min(end);
        let seat = if matches!(event, Q2ServerEvent::Frame { .. }) && self.is_kex() {
            0
        } else {
            self.selected_seat
        };
        Q2ServerRecord {
            seat,
            opcode,
            raw: buf.data[start..end].to_vec(),
            event,
        }
    }

    /// Bridge a `Q2SzBuf` tail into a `MessageReader`, run `read`, and
    /// advance the cursor past the consumed bytes.
    fn with_reader<R>(
        &mut self,
        buf: &mut Q2SzBuf,
        mut read: impl FnMut(&mut MessageReader<'_>) -> R,
    ) -> R {
        let _ = &mut self.entity_bit_counts;
        let remaining: Vec<u8> = buf.data[buf.readcount..buf.cursize].to_vec();
        let mut reader = MessageReader::new(&remaining);
        let out = read(&mut reader);
        let consumed = reader.offset;
        buf.readcount += consumed;
        out
    }

    fn config(&mut self, buf: &mut Q2SzBuf) -> Result<Option<Q2ServerEvent>, String> {
        let index = msg_read_word(buf);
        if index == self.options.max_config_strings {
            return Ok(None);
        }
        if index > self.options.max_config_strings {
            return Err("Q2 configstring index exceeds selected layout".to_string());
        }
        let value = msg_read_string(buf);
        self.config_strings.insert(index, value.clone());
        Ok(Some(Q2ServerEvent::ConfigString { index, value }))
    }

    /// `floatingCoordinates` (`codec.ts`).
    fn floating_coordinates(&self) -> bool {
        matches!(
            self.protocol.kind,
            Q2ChannelProtocolKind::Rerelease
                | Q2ChannelProtocolKind::PrivateClassic
                | Q2ChannelProtocolKind::Kex
        )
    }

    /// `q2proExtended` (`codec.ts`).
    fn q2pro_extended(&self) -> bool {
        crate::q2pro_scalars::q2pro_extensions(self.q2pro_revision, self.q2pro_flags)
    }

    /// `q2proExtendedV2` (`codec.ts`).
    fn q2pro_extended_v2(&self) -> bool {
        crate::q2pro_scalars::q2pro_extensions_v2(self.q2pro_revision, self.q2pro_flags)
    }

    /// `sound()` in `server-messages.ts`.
    fn sound(&mut self, buf: &mut Q2SzBuf) -> Q2SoundMessage {
        if self.is_kex() {
            let demo = matches!(self.protocol.kind, Q2ChannelProtocolKind::KexDemo);
            let s = self.with_reader(buf, |reader| read_sound_kex(reader, demo));
            return Q2SoundMessage {
                flags: 0,
                index: s.index,
                entity: s.entity,
                channel: s.channel,
                position: s.pos.map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]),
                volume: s.volume,
                attenuation: s.attenuation,
                delay_seconds: s.timeofs,
            };
        }
        let flags = msg_read_byte(buf);
        let index = if flags & 32 != 0 {
            msg_read_word(buf)
        } else {
            msg_read_byte(buf)
        };
        let volume = if flags & 1 != 0 {
            msg_read_byte(buf) as f64 / 255.0
        } else {
            1.0
        };
        let attenuation = if flags & 2 != 0 {
            msg_read_byte(buf) as f64 / 64.0
        } else {
            1.0
        };
        let delay_seconds = if flags & 16 != 0 {
            msg_read_byte(buf) as f64 / 1000.0
        } else {
            0.0
        };
        let channel_word = if flags & 8 != 0 {
            msg_read_word(buf)
        } else {
            0
        };
        let position = if flags & 4 != 0 {
            let floating = self.floating_coordinates();
            let int23 = self.q2pro_extended_v2();
            let pos = self.with_reader(buf, |reader| read_game_position(reader, floating, int23));
            Some([pos.x, pos.y, pos.z])
        } else {
            None
        };
        Q2SoundMessage {
            flags,
            index,
            volume,
            attenuation,
            delay_seconds,
            entity: (channel_word as u32 >> 3) as i32,
            channel: (channel_word as u32 & 7) as i32,
            position,
        }
    }

    /// `temporary-entity` decode via the parametric kernel.
    fn temp_entity(&mut self, buf: &mut Q2SzBuf) -> Result<Q2ServerEvent, String> {
        let floating = self.floating_coordinates();
        let extended = self.q2pro_extended();
        let int23 = self.q2pro_extended_v2();
        let value = self.with_reader(buf, |reader| {
            read_temp_entity(reader, floating, extended, int23)
        });
        let value = value.map_err(|_| "Truncated Q2 temp entity".to_string())?;
        Ok(Q2ServerEvent::TemporaryEntity { value })
    }

    /// `baseline(terminated)` in `server-messages.ts`.
    fn baseline(
        &mut self,
        buf: &mut Q2SzBuf,
        terminated: bool,
    ) -> Result<Option<Q2ServerEvent>, String> {
        if self.is_rerelease() {
            return self.baseline_rerelease(buf, terminated);
        }
        if self.is_kex() {
            return self.baseline_kex(buf, terminated);
        }
        let kind = self.protocol.kind;
        let decoded = self.with_reader(buf, |reader| {
            let (number, bits) = match kind {
                Q2ChannelProtocolKind::R1q2 => crate::q2_r1_codec::read_r1q2_entity_bits(reader),
                Q2ChannelProtocolKind::Q2pro => {
                    crate::q2pro_scalars::read_q2pro_entity_bits(reader)
                }
                _ => read_entity_bits(reader, &mut [0i32; 32]),
            };
            (number as i32, bits)
        });
        let (number, bits) = decoded;
        if terminated && number == 0 {
            return Ok(None);
        }
        let minor_version = self.protocol.version as i32;
        let q2pro_revision = self.q2pro_revision;
        let q2pro_flags = self.q2pro_flags;
        let narrow: Q2EntityState = match self.protocol.kind {
            Q2ChannelProtocolKind::R1q2 => {
                let from = self
                    .baselines
                    .get(&number)
                    .map(narrow_entity)
                    .unwrap_or_default();
                let mut to = Q2EntityState::default();
                self.with_reader(buf, |reader| {
                    crate::q2_r1_codec::read_r1q2_delta_entity(
                        reader,
                        &from,
                        &mut to,
                        number as u16,
                        bits,
                        minor_version,
                    );
                });
                to
            }
            Q2ChannelProtocolKind::Q2pro => {
                let from = self.baselines.get(&number).cloned().unwrap_or_default();
                let mut to = EntityState::default();
                self.with_reader(buf, |reader| {
                    crate::q2pro_entity::read_q2pro_entity(
                        reader,
                        q2pro_revision,
                        q2pro_flags,
                        &from,
                        &mut to,
                        number,
                        bits,
                    );
                });
                narrow_entity(&to)
            }
            _ => {
                let from = self
                    .baselines
                    .get(&number)
                    .map(narrow_entity)
                    .unwrap_or_default();
                let mut to = Q2EntityState::default();
                self.with_reader(buf, |reader| {
                    read_delta_entity(&from, &mut to, number as u16, bits, reader);
                });
                to
            }
        };
        let entity = widen_entity(&narrow);
        self.baselines.insert(entity.number, entity.clone());
        let narrow = narrow_entity(&entity);
        for history in self.histories.values_mut() {
            history
                .baselines
                .insert(entity.number as usize, narrow.clone());
        }
        Ok(Some(Q2ServerEvent::Baseline { entity }))
    }

    /// Rerelease `baseline(terminated)`: wide-bit entity deltas.
    fn baseline_rerelease(
        &mut self,
        buf: &mut Q2SzBuf,
        terminated: bool,
    ) -> Result<Option<Q2ServerEvent>, String> {
        let (number, bits) = rr_read_entity_bits(buf);
        if terminated && number == 0 {
            return Ok(None);
        }
        let from = self.baselines.get(&number).cloned().unwrap_or_default();
        let mut entity = EntityState::default();
        rr_read_delta_entity(buf, &from, &mut entity, number, bits);
        self.baselines.insert(entity.number, entity.clone());
        let narrow = narrow_entity(&entity);
        for history in self.histories.values_mut() {
            history
                .baselines
                .insert(entity.number as usize, narrow.clone());
        }
        Ok(Some(Q2ServerEvent::Baseline { entity }))
    }

    /// KEX `baseline(terminated)`: wide-bit KEX entity deltas decoded
    /// from empty state (`baseline` in `server-messages.ts`).
    fn baseline_kex(
        &mut self,
        buf: &mut Q2SzBuf,
        terminated: bool,
    ) -> Result<Option<Q2ServerEvent>, String> {
        let (number, bits) = kex_read_entity_bits(buf);
        if terminated && number == 0 {
            return Ok(None);
        }
        let from = KexEntityState::default();
        let mut decoded = KexEntityState::default();
        self.kex_codec
            .read_delta_entity(buf, &from, &mut decoded, number, bits);
        decoded.number = number;
        let entity = kex_to_entity(&decoded);
        self.baselines.insert(entity.number, entity.clone());
        let narrow = narrow_entity(&entity);
        for history in self.histories.values_mut() {
            history
                .baselines
                .insert(entity.number as usize, narrow.clone());
        }
        Ok(Some(Q2ServerEvent::Baseline { entity }))
    }

    /// `frame` (opcode 20): vanilla-history for the classic family,
    /// rerelease/KEX header/playerstate/entities for rerelease/KEX.
    fn frame(&mut self, buf: &mut Q2SzBuf) -> Result<Q2ServerEvent, String> {
        if self.is_rerelease() {
            return self.frame_rerelease(buf);
        }
        if self.is_kex() {
            return self.frame_kex(buf);
        }
        let seat = self.selected_seat;
        let protocol = self.protocol;
        let read_suppress = !self.legacy_demo26;
        let histories_len = self.histories.len();
        let _ = histories_len;
        let baseline_seed: Vec<(usize, Q2EntityState)> = self
            .baselines
            .iter()
            .map(|(number, entity)| (*number as usize, narrow_entity(entity)))
            .collect();
        let history = self.history(seat)?;
        if history.baselines.is_empty() {
            for (number, entity) in baseline_seed {
                history.baselines.insert(number, entity);
            }
        }
        let remaining: Vec<u8> = buf.data[buf.readcount..buf.cursize].to_vec();
        let mut reader = MessageReader::new(&remaining);
        let wire = history
            .read(&protocol, &mut reader, read_suppress)
            .map_err(|e| e.to_string())?;
        buf.readcount += reader.offset;
        Ok(Q2ServerEvent::Frame {
            frame: ServerFrame::from(wire),
        })
    }

    /// Rerelease frame: header, extended playerstate, wide packet entities.
    fn frame_rerelease(&mut self, buf: &mut Q2SzBuf) -> Result<Q2ServerEvent, String> {
        let encoded = msg_read_long(buf);
        let offset = ((encoded as u32) >> 27) as i32;
        let serverframe = encoded & 0x07ffffff;
        let deltaframe = if offset == 31 {
            -1
        } else {
            serverframe - offset
        };
        let frame_flags = msg_read_byte(buf) & 0x0f;
        let extraflags = msg_read_byte(buf);
        let len = msg_read_byte(buf).max(0) as usize;
        let area_start = buf.readcount;
        let area_bits = if area_start + len <= buf.cursize {
            buf.data[area_start..area_start + len].to_vec()
        } else {
            return Err("Truncated Q2 rerelease frame areabits".to_string());
        };
        buf.readcount += len;
        let valid = deltaframe <= 0;
        let mut player = Q2PlayerState::default();
        let base = player.clone();
        let flags = msg_read_word(buf);
        rr_read_playerstate_fields(buf, &base, &mut player, flags, extraflags);
        let mut entities = Vec::new();
        loop {
            let (number, bits) = rr_read_entity_bits(buf);
            if number == 0 {
                break;
            }
            let from = self.baselines.get(&number).cloned().unwrap_or_default();
            let mut entity = EntityState::default();
            rr_read_delta_entity(buf, &from, &mut entity, number, bits);
            entities.push(entity);
        }
        let frame = ServerFrame {
            valid,
            server_frame: serverframe,
            delta_frame: deltaframe,
            suppress_count: if frame_flags & 1 != 0 { 1 } else { 0 },
            area_bits,
            player,
            split_players: None,
            entities,
        };
        Ok(Q2ServerEvent::Frame { frame })
    }

    /// KEX frame: KEX header, KEX playerstate (svc_playerinfo), then
    /// the per-split extra player blocks (areabits length + areabits
    /// + svc_playerinfo playerstate, `frames.ts` `Q2FrameHistory.read`)
    /// and KEX packet entities (svc_packetentities) with the KEX
    /// delta-entity codec. Packet entities merge against the delta
    /// frame's entities and the spawn baselines (`frames.ts`).
    fn frame_kex(&mut self, buf: &mut Q2SzBuf) -> Result<Q2ServerEvent, String> {
        use crate::q2_constants::{SVC_PACKETENTITIES, SVC_PLAYERINFO, U_REMOVE};
        let serverframe = msg_read_long(buf);
        let deltaframe = msg_read_long(buf);
        let suppress_count = msg_read_byte(buf);
        let len = msg_read_byte(buf).max(0) as usize;
        let area_start = buf.readcount;
        let area_bits = if area_start + len <= buf.cursize {
            buf.data[area_start..area_start + len].to_vec()
        } else {
            return Err("Truncated Q2 KEX frame areabits".to_string());
        };
        buf.readcount += len;
        let old = if deltaframe > 0 {
            self.histories
                .get(&0)
                .and_then(|history| history.get(deltaframe))
                .cloned()
        } else {
            None
        };
        let valid = deltaframe <= 0 || old.as_ref().is_some_and(|frame| frame.valid);
        let player_base = old
            .as_ref()
            .map(|frame| frame.player.clone())
            .unwrap_or_default();
        let cmd = msg_read_byte(buf);
        if cmd != SVC_PLAYERINFO {
            return Err(format!(
                "kexdemo: CL_ParseFrame: not playerinfo (got {cmd})"
            ));
        }
        let mut player = player_base.clone();
        let flags = kex_read_flags(buf);
        kex_read_playerstate_fields(buf, &player_base, &mut player, flags);
        // KEX split-screen extra player blocks (`frames.ts`
        // `Q2FrameHistory.read`): for each index 1..splitPlayerCount,
        // an areabits length + areabits + a svc_playerinfo playerstate
        // decoded against the delta frame's matching split player.
        let old_split: Vec<Q2SplitPlayer> = old
            .as_ref()
            .and_then(|frame| frame.split_players.as_ref())
            .cloned()
            .unwrap_or_default();
        let mut split_players: Vec<Q2SplitPlayer> = Vec::new();
        for index in 1..self.kex_split_players {
            let area_len = msg_read_byte(buf).max(0) as usize;
            let section_start = buf.readcount;
            let section_bits = if section_start + area_len <= buf.cursize {
                buf.data[section_start..section_start + area_len].to_vec()
            } else {
                return Err("Truncated Q2 KEX frame split areabits".to_string());
            };
            buf.readcount += area_len;
            let cmd = msg_read_byte(buf);
            if cmd != SVC_PLAYERINFO {
                return Err(format!(
                    "kexdemo: CL_ParseFrame: not playerinfo (got {cmd})"
                ));
            }
            let base = old_split
                .get(index - 1)
                .map(|split| split.player.clone())
                .unwrap_or_default();
            let mut next = base.clone();
            let flags = kex_read_flags(buf);
            kex_read_playerstate_fields(buf, &base, &mut next, flags);
            split_players.push(Q2SplitPlayer {
                area_bits: section_bits,
                player: next,
            });
        }
        let cmd = msg_read_byte(buf);
        if cmd != SVC_PACKETENTITIES {
            return Err(format!(
                "kexdemo: CL_ParseFrame: not packetentities (got {cmd})"
            ));
        }
        let previous: Vec<Q2EntityState> = old.map(|frame| frame.entities).unwrap_or_default();
        let previous_kex: Vec<KexEntityState> = previous
            .iter()
            .map(|entity| entity_to_kex(&widen_entity(entity)))
            .collect();
        let mut entities: Vec<EntityState> = Vec::new();
        let mut cursor = 0usize;
        loop {
            if buf.readcount > buf.cursize {
                return Err("Truncated Q2 KEX frame packet entities".to_string());
            }
            let (number, bits) = kex_read_entity_bits(buf);
            if number == 0 {
                break;
            }
            while cursor < previous_kex.len() && previous_kex[cursor].number < number {
                let from = previous_kex[cursor].clone();
                let mut unchanged = KexEntityState::default();
                self.kex_codec
                    .read_delta_entity(buf, &from, &mut unchanged, from.number, 0);
                entities.push(kex_to_entity(&unchanged));
                cursor += 1;
            }
            if bits & U_REMOVE as u64 != 0 {
                if cursor < previous_kex.len() {
                    cursor += 1;
                }
                continue;
            }
            let matched = cursor < previous_kex.len() && previous_kex[cursor].number == number;
            let from_kex = if matched {
                previous_kex[cursor].clone()
            } else {
                self.baselines
                    .get(&number)
                    .map(entity_to_kex)
                    .unwrap_or_default()
            };
            let mut decoded = KexEntityState::default();
            self.kex_codec
                .read_delta_entity(buf, &from_kex, &mut decoded, number, bits);
            decoded.number = number;
            entities.push(kex_to_entity(&decoded));
            if matched {
                cursor += 1;
            }
        }
        while cursor < previous_kex.len() {
            let from = previous_kex[cursor].clone();
            let mut unchanged = KexEntityState::default();
            self.kex_codec
                .read_delta_entity(buf, &from, &mut unchanged, from.number, 0);
            entities.push(kex_to_entity(&unchanged));
            cursor += 1;
        }
        let frame = ServerFrame {
            valid,
            server_frame: serverframe,
            delta_frame: deltaframe,
            suppress_count,
            area_bits,
            player,
            split_players: if split_players.is_empty() {
                None
            } else {
                Some(split_players)
            },
            entities,
        };
        Ok(Q2ServerEvent::Frame { frame })
    }

    fn download(
        &mut self,
        buf: &mut Q2SzBuf,
        compressed: DownloadCompression,
    ) -> Result<Q2ServerEvent, String> {
        let length = msg_read_short(buf);
        let percent = msg_read_byte(buf);
        if length < 0 {
            self.compressed_download.clear();
            self.inflated_download_bytes = 0;
            return Ok(Q2ServerEvent::Download {
                percent,
                bytes: None,
            });
        }
        let expected = if compressed == DownloadCompression::Block {
            Some(msg_read_word(buf))
        } else {
            None
        };
        let length = length as usize;
        if buf.readcount + length > buf.cursize {
            return Err("Truncated Q2 download block".to_string());
        }
        let bytes = buf.data[buf.readcount..buf.readcount + length].to_vec();
        buf.readcount += length;
        match compressed {
            DownloadCompression::None => Ok(Q2ServerEvent::Download {
                percent,
                bytes: Some(bytes),
            }),
            DownloadCompression::Block => {
                let expected = expected
                    .ok_or_else(|| "Compressed download missing length".to_string())?
                    as usize;
                let inflated = inflate_raw(&bytes, expected)
                    .map_err(|_| "Q2 download length mismatch".to_string())?;
                if inflated.len() != expected {
                    return Err("Q2 download length mismatch".to_string());
                }
                Ok(Q2ServerEvent::Download {
                    percent,
                    bytes: Some(inflated),
                })
            }
            DownloadCompression::Stream => {
                if self.compressed_download.len() + bytes.len() > MAX_STREAM_DOWNLOAD_BYTES {
                    return Err("Q2 compressed download stream exceeds its limit".to_string());
                }
                self.compressed_download.extend_from_slice(&bytes);
                let inflated = inflate_raw(&self.compressed_download, MAX_STREAM_DOWNLOAD_BYTES)
                    .map_err(|_| "Q2 compressed download stream is corrupt".to_string())?;
                let delta = inflated[self.inflated_download_bytes..].to_vec();
                self.inflated_download_bytes = inflated.len();
                if percent == 100 {
                    self.compressed_download.clear();
                    self.inflated_download_bytes = 0;
                }
                Ok(Q2ServerEvent::Download {
                    percent,
                    bytes: Some(delta),
                })
            }
        }
    }

    fn parse(&mut self, buf: &mut Q2SzBuf) -> Result<Vec<Q2ServerRecord>, String> {
        let mut records = Vec::new();
        while buf.readcount < buf.cursize {
            let start = buf.readcount;
            if self.stream != StreamMode::None {
                let mode = self.stream;
                let event = match mode {
                    StreamMode::Config | StreamMode::GamestateConfig => self.config(buf)?,
                    StreamMode::Baseline => self.baseline(buf, true)?,
                    StreamMode::None => None,
                };
                match event {
                    Some(event) => records.push(self.record(
                        match mode {
                            StreamMode::Baseline => 14,
                            _ => 13,
                        },
                        start,
                        buf,
                        event,
                    )),
                    None => {
                        self.stream = if mode == StreamMode::GamestateConfig {
                            StreamMode::Baseline
                        } else {
                            StreamMode::None
                        }
                    }
                }
                check_message_read(buf).map_err(|_| "Truncated Q2 server message".to_string())?;
                continue;
            }
            let raw_opcode = msg_read_byte(buf);
            let opcode = raw_opcode;
            if self.options.private_opcodes.contains(&opcode) {
                let payload = buf.data[buf.readcount..buf.cursize].to_vec();
                buf.readcount = buf.cursize;
                records.push(self.record(
                    opcode,
                    start,
                    buf,
                    Q2ServerEvent::Private { opcode, payload },
                ));
                continue;
            }
            if (opcode == 21
                && matches!(
                    self.protocol.kind,
                    Q2ChannelProtocolKind::R1q2 | Q2ChannelProtocolKind::Q2pro
                ))
                || (opcode == 34 && self.is_rerelease())
            {
                let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                let payload = crate::zpacket::read_z_packet_payload(&remaining)
                    .map_err(|_| "Truncated Q2 zpacket".to_string())?;
                let compressed_len = u16::from_le_bytes([remaining[0], remaining[1]]) as usize;
                buf.readcount += 4 + compressed_len;
                let mut nested = load_message(payload);
                let mut inner = self.parse(&mut nested)?;
                records.append(&mut inner);
                continue;
            }
            // KEX configblast (`server-messages.ts` case 22): a zlib
            // blob of (index, value) pairs expands into config-string
            // records under the same opcode.
            if opcode == 22 && self.is_kex() {
                let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                let mut reader = crate::coord::MessageReader::new(&remaining);
                let blasts = crate::kex_messages::read_configblast_kex(&mut reader)
                    .map_err(|_| "Truncated Q2 configblast".to_string())?;
                buf.readcount += reader.offset;
                for item in blasts {
                    if item.index >= self.options.max_config_strings {
                        return Err("KEX configblast index exceeds selected layout".to_string());
                    }
                    self.config_strings.insert(item.index, item.value.clone());
                    records.push(self.record(
                        opcode,
                        start,
                        buf,
                        Q2ServerEvent::ConfigString {
                            index: item.index,
                            value: item.value,
                        },
                    ));
                }
                continue;
            }
            // KEX spawn-baseline blast (`server-messages.ts` case 23):
            // a zlib blob of KEX entity deltas expands into baseline
            // records under the same opcode.
            if opcode == 23 && self.is_kex() {
                let items = read_spawnbaselineblast_kex(buf, &mut self.kex_codec)
                    .map_err(|e| e.to_string())?;
                for item in items {
                    let entity = kex_to_entity(&item.state);
                    self.baselines.insert(entity.number, entity.clone());
                    let narrow = narrow_entity(&entity);
                    for history in self.histories.values_mut() {
                        history
                            .baselines
                            .insert(entity.number as usize, narrow.clone());
                    }
                    records.push(self.record(
                        opcode,
                        start,
                        buf,
                        Q2ServerEvent::Baseline { entity },
                    ));
                }
                continue;
            }
            let event = match opcode {
                6 => Q2ServerEvent::Nop,
                7 => Q2ServerEvent::Disconnect,
                8 => Q2ServerEvent::Reconnect,
                10 => Q2ServerEvent::Print {
                    level: msg_read_byte(buf),
                    text: msg_read_string(buf),
                },
                11 => Q2ServerEvent::CommandText {
                    text: msg_read_string(buf),
                },
                15 => Q2ServerEvent::CenterPrint {
                    text: msg_read_string(buf),
                },
                4 => Q2ServerEvent::Layout {
                    text: msg_read_string(buf),
                },
                13 => self
                    .config(buf)?
                    .ok_or_else(|| "Q2 configstring terminator outside stream".to_string())?,
                14 => self
                    .baseline(buf, false)?
                    .ok_or_else(|| "Q2 spawn baseline missing".to_string())?,
                20 => self.frame(buf)?,
                9 => Q2ServerEvent::Sound {
                    sound: self.sound(buf),
                },
                3 => self.temp_entity(buf)?,
                16 => self.download(buf, DownloadCompression::None)?,
                5 => {
                    let mut counts = Vec::with_capacity(self.options.inventory_slots as usize);
                    for _ in 0..self.options.inventory_slots {
                        counts.push(msg_read_short(buf));
                    }
                    Q2ServerEvent::Inventory { counts }
                }
                24 => {
                    if self.is_kex() {
                        Q2ServerEvent::LevelRestart
                    } else {
                        let index = msg_read_long(buf) as i64;
                        let value = msg_read_long(buf) as i64;
                        Q2ServerEvent::Setting { index, value }
                    }
                }
                22 if !self.is_kex() => {
                    let compression = if self.protocol.kind == Q2ChannelProtocolKind::Q2pro
                        && self.q2pro_revision >= 1021
                    {
                        DownloadCompression::Stream
                    } else {
                        DownloadCompression::Block
                    };
                    self.download(buf, compression)?
                }
                25 if !self.is_kex() && !self.is_rerelease() => {
                    self.stream = StreamMode::Config;
                    continue;
                }
                26 if !self.is_kex() && !self.is_rerelease() => {
                    self.stream = StreamMode::Baseline;
                    continue;
                }
                23 if !self.is_kex() => {
                    self.stream = StreamMode::GamestateConfig;
                    continue;
                }
                25 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let indicators = crate::kex_messages::read_damage_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::Damage { indicators }
                }
                26 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let value = crate::kex_messages::read_locprint_kex(&mut reader)
                        .map_err(|_| "Truncated Q2 locprint".to_string())?;
                    buf.readcount += reader.offset;
                    Q2ServerEvent::LocalizedPrint { value }
                }
                30 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let value = crate::kex_messages::read_poi_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::Poi { value }
                }
                31 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let value = crate::kex_messages::read_help_path_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::HelpPath { value }
                }
                32 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let (entity, weapon) = crate::kex_messages::read_muzzleflash3_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::MuzzleFlash {
                        entity,
                        flash: weapon,
                        monster: true,
                        silenced: false,
                    }
                }
                33 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let text = crate::kex_messages::read_achievement_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::Achievement { text }
                }
                35 if self.is_rerelease() => self.download(buf, DownloadCompression::Stream)?,
                37 if self.is_rerelease() => {
                    let index = msg_read_long(buf) as i64;
                    let value = msg_read_long(buf) as i64;
                    Q2ServerEvent::Setting { index, value }
                }
                36 if self.is_rerelease() => {
                    self.stream = StreamMode::GamestateConfig;
                    continue;
                }
                38 if self.is_rerelease() => {
                    self.stream = StreamMode::Config;
                    continue;
                }
                39 if self.is_rerelease() => {
                    self.stream = StreamMode::Baseline;
                    continue;
                }
                21 if self.is_kex() => {
                    // Splitclient seat marker (single byte).
                    self.selected_seat = msg_read_byte(buf);
                    Q2ServerEvent::Seat {
                        seat: self.selected_seat,
                    }
                }
                27 => Q2ServerEvent::Fog {
                    value: read_q2_fog(buf).map_err(|_| "Truncated Q2 fog".to_string())?,
                },
                1 | 2 => {
                    let mut entity = msg_read_word(buf);
                    let mut flash = msg_read_byte(buf);
                    let monster = opcode == 2;
                    let silenced = !monster && flash & 128 != 0;
                    if !monster {
                        flash &= 127;
                    }
                    if monster && (self.is_rerelease() || self.q2pro_extended()) {
                        flash |= (entity & 0xe000) >> 5;
                        entity &= 0x1fff;
                    }
                    Q2ServerEvent::MuzzleFlash {
                        entity,
                        flash,
                        monster,
                        silenced,
                    }
                }
                12 => {
                    let protocol = msg_read_long(buf);
                    let legacy_demo26 = protocol == 26
                        && self.options.demo_read_mode
                        && self.protocol.kind == Q2ChannelProtocolKind::Classic;
                    if protocol != self.protocol.version as i32 && !legacy_demo26 {
                        return Err(format!(
                            "Q2 serverdata protocol {protocol} differs from negotiated {}",
                            self.protocol.version
                        ));
                    }
                    if self.is_kex() {
                        let remaining: Vec<u8> = buf.data[buf.readcount..buf.cursize].to_vec();
                        let mut reader = crate::coord::MessageReader::new(&remaining);
                        let data = crate::kex_server_data::read_kex_server_data(&mut reader)
                            .map_err(|_| "Truncated Q2 KEX serverdata".to_string())?;
                        buf.readcount += reader.offset;
                        // Consume any trailing padding to keep `cursize` framing
                        // aligned with `Raw` envelope behavior.
                        let trailing = buf.data[buf.readcount..buf.cursize].to_vec();
                        for _ in 0..trailing.len() {
                            let _ = msg_read_byte(buf);
                        }
                        self.reset();
                        self.legacy_demo26 = legacy_demo26;
                        self.kex_split_players = data.client_numbers.len().max(1);
                        records.push(self.record(
                            opcode,
                            start,
                            buf,
                            Q2ServerEvent::ServerData { data },
                        ));
                        continue;
                    }
                    self.reset();
                    self.legacy_demo26 = legacy_demo26;
                    let remaining = buf.data[buf.readcount..].to_vec();
                    for _ in 0..remaining.len() {
                        let _ = msg_read_byte(buf);
                    }
                    records.push(self.record(
                        opcode,
                        start,
                        buf,
                        Q2ServerEvent::Raw {
                            opcode,
                            payload: remaining,
                        },
                    ));
                    continue;
                }
                other => {
                    let remaining = buf.data[start..].to_vec();
                    for _ in 0..remaining.len() {
                        let _ = msg_read_byte(buf);
                    }
                    return Err(Q2UnboundServerMessage {
                        opcode: other,
                        remaining,
                    }
                    .to_string());
                }
            };
            records.push(self.record(opcode, start, buf, event));
        }
        Ok(records)
    }

    fn is_kex(&self) -> bool {
        matches!(
            self.protocol.kind,
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo
        )
    }

    fn is_rerelease(&self) -> bool {
        matches!(
            self.protocol.kind,
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic
        )
    }
}

#[derive(PartialEq, Eq)]
enum DownloadCompression {
    None,
    Block,
    Stream,
}

fn inflate_raw(bytes: &[u8], max: usize) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut decoder = flate2::read::DeflateDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|_| "Q2 deflate stream is corrupt".to_string())?;
    if out.len() > max {
        return Err("Q2 deflate output exceeds its limit".to_string());
    }
    Ok(out)
}

/// Encode one server event (`encodeQ2ServerEvent` kernel subset).
pub fn encode_q2_server_event(
    protocol: Q2ChannelProtocol,
    event: &Q2ServerEvent,
) -> Result<Vec<u8>, String> {
    let mut buf = create_message(32768);
    buf.readcount = 0;
    let kex = matches!(
        protocol.kind,
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo
    );
    let rerelease = matches!(
        protocol.kind,
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic
    );
    // `Q2ChannelProtocol` carries no negotiated Q2PRO features, so the
    // kind alone is the extension gate (TS `wire.q2proExtended` requires
    // kind `q2-q2pro` first).
    let q2pro_extended = protocol.kind == Q2ChannelProtocolKind::Q2pro;
    let q2pro_extended_v2 = protocol.kind == Q2ChannelProtocolKind::Q2pro;
    let floating_coordinates = matches!(
        protocol.kind,
        Q2ChannelProtocolKind::Rerelease
            | Q2ChannelProtocolKind::PrivateClassic
            | Q2ChannelProtocolKind::Kex
    );
    // `encodeQ2ServerEvent` (`server-write.ts`): rerelease service
    // messages cannot fit the classic wire.
    let needs_rerelease_wire = matches!(
        event,
        Q2ServerEvent::Fog { .. }
            | Q2ServerEvent::Damage { .. }
            | Q2ServerEvent::LocalizedPrint { .. }
            | Q2ServerEvent::Poi { .. }
            | Q2ServerEvent::HelpPath { .. }
            | Q2ServerEvent::Achievement { .. }
    );
    if needs_rerelease_wire && !kex && !rerelease {
        return Err("Q2 rerelease service message cannot fit selected protocol".to_string());
    }
    if matches!(event, Q2ServerEvent::Setting { .. })
        && !matches!(
            protocol.kind,
            Q2ChannelProtocolKind::R1q2
                | Q2ChannelProtocolKind::Q2pro
                | Q2ChannelProtocolKind::Rerelease
                | Q2ChannelProtocolKind::PrivateClassic
        )
    {
        return Err("Selected Q2 protocol has no server setting message".to_string());
    }
    match event {
        Q2ServerEvent::Nop => msg_write_byte(&mut buf, 6).map_err(|e| e.to_string())?,
        Q2ServerEvent::Disconnect => msg_write_byte(&mut buf, 7).map_err(|e| e.to_string())?,
        Q2ServerEvent::Reconnect => msg_write_byte(&mut buf, 8).map_err(|e| e.to_string())?,
        Q2ServerEvent::LevelRestart => {
            if !kex {
                return Err("Level-restart opcode requires KEX wire".to_string());
            }
            msg_write_byte(&mut buf, 24).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::ServerData { data } => {
            if !matches!(
                protocol.kind,
                Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo
            ) {
                return Err("Serverdata encode requires KEX wire".to_string());
            }
            msg_write_byte(&mut buf, 12).map_err(|e| e.to_string())?;
            msg_write_long(&mut buf, protocol.version as i32).map_err(|e| e.to_string())?;
            let mut body = crate::coord::SizeBuf::new(1024);
            crate::kex_server_data::write_kex_server_data(&mut body, data)
                .map_err(|e| e.to_string())?;
            crate::q2_message::sz_write(&mut buf, body.bytes()).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Print { level, text } => {
            msg_write_byte(&mut buf, 10).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, *level).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::CenterPrint { text } => {
            msg_write_byte(&mut buf, 15).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::CommandText { text } => {
            msg_write_byte(&mut buf, 11).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Layout { text } => {
            msg_write_byte(&mut buf, 4).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::ConfigString { index, value } => {
            msg_write_byte(&mut buf, 13).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, *index).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(value)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Download { percent, bytes } => {
            msg_write_byte(&mut buf, 16).map_err(|e| e.to_string())?;
            let length = bytes.as_ref().map(|b| b.len() as i32).unwrap_or(-1);
            msg_write_short(&mut buf, length).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, *percent).map_err(|e| e.to_string())?;
            if let Some(bytes) = bytes {
                crate::q2_message::sz_write(&mut buf, bytes).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::Setting { index, value } => {
            let opcode = if protocol.version == 1038 || protocol.version == 4038 {
                37
            } else {
                24
            };
            msg_write_byte(&mut buf, opcode).map_err(|e| e.to_string())?;
            msg_write_long(&mut buf, *index as i32).map_err(|e| e.to_string())?;
            msg_write_long(&mut buf, *value as i32).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Seat { seat } => {
            if !kex {
                return Err("Source seat marker requires KEX wire".to_string());
            }
            msg_write_byte(&mut buf, 21).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, *seat).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Inventory { counts } => {
            msg_write_byte(&mut buf, 5).map_err(|e| e.to_string())?;
            for count in counts {
                msg_write_short(&mut buf, *count).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::MuzzleFlash {
            entity,
            flash,
            monster,
            silenced,
        } => {
            let mut entity = *entity;
            let mut flash = *flash;
            let mut wrote_long_form = false;
            if *monster && flash > 255 {
                if kex || rerelease {
                    msg_write_byte(&mut buf, 32).map_err(|e| e.to_string())?;
                    msg_write_short(&mut buf, entity).map_err(|e| e.to_string())?;
                    msg_write_short(&mut buf, flash).map_err(|e| e.to_string())?;
                    wrote_long_form = true;
                } else if q2pro_extended {
                    entity |= (flash & 0x700) << 5;
                    flash &= 255;
                } else {
                    return Err("Monster muzzleflash cannot fit selected Q2 protocol".to_string());
                }
            }
            if !wrote_long_form {
                msg_write_byte(&mut buf, if *monster { 2 } else { 1 })
                    .map_err(|e| e.to_string())?;
                msg_write_short(&mut buf, entity).map_err(|e| e.to_string())?;
                msg_write_byte(&mut buf, flash | if *silenced { 128 } else { 0 })
                    .map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::Fog { value } => {
            msg_write_byte(&mut buf, 27).map_err(|e| e.to_string())?;
            write_q2_fog(&mut buf, value).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Damage { indicators } => {
            msg_write_byte(&mut buf, 25).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, indicators.len() as i32).map_err(|e| e.to_string())?;
            for damage in indicators {
                let encoded = (damage.damage & 31)
                    | if damage.health { 32 } else { 0 }
                    | if damage.armor { 64 } else { 0 }
                    | if damage.shield { 128 } else { 0 };
                msg_write_byte(&mut buf, encoded).map_err(|e| e.to_string())?;
                let direction = [
                    damage.direction[0] as f32,
                    damage.direction[1] as f32,
                    damage.direction[2] as f32,
                ];
                crate::q2_message::msg_write_dir(&mut buf, Some(direction))
                    .map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::LocalizedPrint { value } => {
            msg_write_byte(&mut buf, 26).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.flags).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(&value.base)).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.args.len() as i32).map_err(|e| e.to_string())?;
            for arg in &value.args {
                msg_write_string(&mut buf, Some(arg)).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::Poi { value } => {
            msg_write_byte(&mut buf, 30).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, value.key).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, value.time).map_err(|e| e.to_string())?;
            for component in value.pos {
                msg_write_float(&mut buf, component as f32).map_err(|e| e.to_string())?;
            }
            msg_write_short(&mut buf, value.image).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.color).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.flags).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::HelpPath { value } => {
            msg_write_byte(&mut buf, 31).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, if value.start { 1 } else { 0 }).map_err(|e| e.to_string())?;
            for component in value.pos {
                msg_write_float(&mut buf, component as f32).map_err(|e| e.to_string())?;
            }
            let direction = [
                value.dir[0] as f32,
                value.dir[1] as f32,
                value.dir[2] as f32,
            ];
            crate::q2_message::msg_write_dir(&mut buf, Some(direction))
                .map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Achievement { text } => {
            msg_write_byte(&mut buf, 33).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Baseline { entity } => {
            let narrow = narrow_entity(entity);
            let mut builder = crate::coord::SizeBuf::new(8192);
            // Includes the svc_spawnbaseline byte; decode accepts it
            // under opcode 14 without a second copy.
            crate::q2_vanilla::write_spawn_baseline(&narrow, &mut builder)
                .map_err(|e| e.to_string())?;
            crate::q2_message::sz_write(&mut buf, builder.bytes()).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Frame { frame } => {
            let wire = Q2WireFrame {
                valid: frame.valid,
                server_frame: frame.server_frame,
                delta_frame: frame.delta_frame,
                suppressed_count: frame.suppress_count as u8,
                area_bits: frame.area_bits.clone(),
                player: frame.player.clone(),
                split_players: frame.split_players.clone(),
                entities: frame.entities.iter().map(narrow_entity).collect(),
            };
            let bytes = encode_q2_frame(&protocol, &wire, None, &HashMap::new(), 16)
                .map_err(|e| e.to_string())?;
            // The frame encoder already emits the svc_frame byte.
            crate::q2_message::sz_write(&mut buf, &bytes).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Sound { sound } => {
            let channel = (sound.entity << 3) | sound.channel;
            let mut flags = sound.flags;
            if !kex && sound.index > 255 {
                if !rerelease && !q2pro_extended {
                    return Err("Q2 sound index needs extended game layout".to_string());
                }
                flags |= 32;
            }
            if sound.position.is_some() {
                flags |= 4;
            }
            if sound.entity != 0 || sound.channel != 0 {
                flags |= 8;
            }
            if sound.volume != 1.0 {
                flags |= 1;
            }
            if sound.attenuation != 1.0 {
                flags |= 2;
            }
            if sound.delay_seconds != 0.0 {
                flags |= 16;
            }
            if kex && channel > 65535 {
                flags |= 64;
            }
            msg_write_byte(&mut buf, 9).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, flags).map_err(|e| e.to_string())?;
            if kex || flags & 32 != 0 {
                msg_write_short(&mut buf, sound.index).map_err(|e| e.to_string())?;
            } else {
                msg_write_byte(&mut buf, sound.index).map_err(|e| e.to_string())?;
            }
            if flags & 1 != 0 {
                msg_write_byte(&mut buf, (sound.volume * 255.0).trunc() as i32)
                    .map_err(|e| e.to_string())?;
            }
            if flags & 2 != 0 {
                msg_write_byte(&mut buf, (sound.attenuation * 64.0).trunc() as i32)
                    .map_err(|e| e.to_string())?;
            }
            if flags & 16 != 0 {
                msg_write_byte(&mut buf, (sound.delay_seconds * 1000.0).trunc() as i32)
                    .map_err(|e| e.to_string())?;
            }
            if flags & 8 != 0 {
                if kex && flags & 64 != 0 {
                    msg_write_long(&mut buf, channel).map_err(|e| e.to_string())?;
                } else {
                    msg_write_short(&mut buf, channel).map_err(|e| e.to_string())?;
                }
            }
            if flags & 4 != 0 {
                let position = sound
                    .position
                    .ok_or_else(|| "Positioned Q2 sound has no position".to_string())?;
                if q2pro_extended_v2 {
                    let mut encoded = SizeBuf::new(32);
                    for component in position {
                        crate::q2pro_scalars::write_q2pro_int23(
                            &mut encoded,
                            (component * 8.0).trunc() as i32,
                            0,
                        )?;
                    }
                    crate::q2_message::sz_write(&mut buf, encoded.bytes())
                        .map_err(|e| e.to_string())?;
                } else if floating_coordinates {
                    for component in position {
                        msg_write_float(&mut buf, component).map_err(|e| e.to_string())?;
                    }
                } else {
                    crate::q2_message::msg_write_pos(&mut buf, position)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Q2ServerEvent::TemporaryEntity { value } => {
            msg_write_byte(&mut buf, 3).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.temp_type as i32).map_err(|e| e.to_string())?;
            for field in &value.fields {
                match field {
                    Q2TempField::Integer {
                        name,
                        value: field_value,
                    } => {
                        if *name == IntFieldName::Time {
                            msg_write_long(&mut buf, *field_value).map_err(|e| e.to_string())?;
                        } else if *name == IntFieldName::Entity1
                            || *name == IntFieldName::Entity2
                            || value.temp_type == TE_Q2PRO_DAMAGE_DEALT
                        {
                            msg_write_short(&mut buf, *field_value).map_err(|e| e.to_string())?;
                        } else {
                            msg_write_byte(&mut buf, *field_value).map_err(|e| e.to_string())?;
                        }
                    }
                    Q2TempField::Vector { name, value: vec } => {
                        let components = [vec.x, vec.y, vec.z];
                        if *name == VecFieldName::Direction {
                            crate::q2_message::msg_write_dir(&mut buf, Some(components))
                                .map_err(|e| e.to_string())?;
                        } else if q2pro_extended_v2 {
                            let mut encoded = SizeBuf::new(32);
                            for component in components {
                                crate::q2pro_scalars::write_q2pro_int23(
                                    &mut encoded,
                                    (component * 8.0).trunc() as i32,
                                    0,
                                )?;
                            }
                            crate::q2_message::sz_write(&mut buf, encoded.bytes())
                                .map_err(|e| e.to_string())?;
                        } else if floating_coordinates {
                            for component in components {
                                msg_write_float(&mut buf, component).map_err(|e| e.to_string())?;
                            }
                        } else {
                            crate::q2_message::msg_write_pos(&mut buf, components)
                                .map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
        }
        Q2ServerEvent::Private { opcode, payload } => {
            msg_write_byte(&mut buf, *opcode).map_err(|e| e.to_string())?;
            crate::q2_message::sz_write(&mut buf, payload).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Raw { .. } => return Err("Raw server events are not encodable".to_string()),
    }
    Ok(message_bytes(&buf))
}

/// `encodeQ2ServerEvent` (`server-write.ts`) restricted to the writable
/// subset: accepts `Q2ServerWriteEvent` in place of `Q2ServerEvent`,
/// matching the TS signature.
pub fn encode_q2_server_write_event(
    protocol: Q2ChannelProtocol,
    event: &Q2ServerWriteEvent,
) -> Result<Vec<u8>, String> {
    encode_q2_server_event(protocol, &Q2ServerEvent::from(event.clone()))
}

/// `Q2DownloadSender` (`server-write.ts`).
pub struct Q2DownloadSender {
    source: Vec<u8>,
    offset: usize,
    block_bytes: usize,
    ended: bool,
}

impl Q2DownloadSender {
    pub fn new(source: Vec<u8>, offset: usize, block_bytes: usize) -> Result<Self, String> {
        if block_bytes == 0 || block_bytes > 32767 || offset > source.len() {
            return Err("Invalid Q2 download range".to_string());
        }
        Ok(Self {
            source,
            offset,
            block_bytes,
            ended: false,
        })
    }

    pub fn next_event(&mut self) -> Option<Q2ServerEvent> {
        if self.ended {
            return None;
        }
        let end = (self.offset + self.block_bytes).min(self.source.len());
        let bytes = self.source[self.offset..end].to_vec();
        self.offset = end;
        let percent = if self.source.is_empty() {
            100
        } else {
            ((self.offset * 100) / self.source.len()) as i32
        };
        if self.offset == self.source.len() {
            self.ended = true;
        }
        Some(Q2ServerEvent::Download {
            percent,
            bytes: Some(bytes),
        })
    }

    pub fn close(&mut self) {
        self.ended = true;
    }

    pub fn remaining(&self) -> usize {
        self.source.len().saturating_sub(self.offset)
    }

    pub fn command_strings(&self) -> HashMap<String, String> {
        HashMap::new()
    }
}
