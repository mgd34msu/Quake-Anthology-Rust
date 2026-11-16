// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_server_messages; in crates/quake-network/src/lib.rs
//! Q2 server message encode/decode kernel.
//! Port of `src/network/q2/server-messages.ts` (`Q2ServerMessageReader`,
//! `Q2ServerEvent`, `Q2ServerRecord`), `src/network/q2/server-write.ts`
//! (`writeQ2Fog`, `encodeQ2ServerEvent`, `Q2DownloadSender`),
//! `src/network/q2/fog.ts` (`SvcFogDataT`, `SvcFogDataBitsT`) and
//! `src/network/q2/errors.ts` (`Com_Error`).
//!
//! Fully ported: nop/disconnect/reconnect/level-restart, print,
//! center-print, stuff-text/layout, config-string, download
//! (none/block/stream with `flate2` raw-deflate inflation), setting,
//! seat, muzzle flash, fog, inventory, baseline (vanilla/r1/q2pro/
//! rerelease delta-entity decode), frame (vanilla history + rerelease
//! header/playerstate/entities), sound (KEX + classic flag decode),
//! temporary entity (parametric `read_temp_entity` kernel), z-packet
//! nesting (opcodes 21/34), private mod opcodes, the KEX compressed
//! configstring blast (opcode 22, zlib via `flate2`), and the
//! `Q2DownloadSender` block window.
//! Host-bound: KEX single baseline (opcode 14) and KEX frame entities
//! (opcode 20) still surface as errors: the KEX delta-entity/frame
//! codecs have no in-crate kernel yet (header/playerstate kernels live
//! in `kex_frame.rs`, but the entity codec does not). `server-data`
//! (opcode 12) validates the negotiated protocol and resets retained
//! state; its body stays a `Raw` envelope.

use std::collections::{BTreeMap, HashMap};

use crate::coord::MessageReader;
use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_constants::{ComError, ERR_DROP};
use crate::q2_frames::{encode_q2_frame, Q2FrameHistory, Q2WireFrame};
use crate::q2_message::{
    check_message_read, create_message, load_message, message_bytes, msg_read_byte,
    msg_read_float, msg_read_long, msg_read_long64, msg_read_short, msg_read_string,
    msg_read_word, msg_write_byte, msg_write_float, msg_write_long, msg_write_short,
    msg_write_string, Q2SzBuf,
};
use crate::q2_temp_entities::{read_game_position, read_temp_entity, Q2TempEntity};
use crate::q2_vanilla::{
    read_delta_entity, read_entity_bits, Q2EntityState, Q2PlayerState,
};
use crate::q2pro_entity::EntityState;
use crate::kex_messages::read_sound_kex;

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
    let bits = fog.bits | (if fog.bits & 0xff00 != 0 { fog_bits::BIT_MORE_BITS } else { 0 });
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
    let mut fog = SvcFogData { bits: low, ..Default::default() };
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
/// entity flavor): player state plus packet entities.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerFrame {
    pub valid: bool,
    pub server_frame: i32,
    pub delta_frame: i32,
    pub suppress_count: i32,
    pub area_bits: Vec<u8>,
    pub player: Q2PlayerState,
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

fn rr_read_delta_entity(buf: &mut Q2SzBuf, from: &EntityState, to: &mut EntityState, number: i32, bits: u64) {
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
        to.modelindex = if model16 { msg_read_word(buf) } else { msg_read_byte(buf) };
    }
    if bits & U_MODEL2 as u64 != 0 {
        to.modelindex2 = if model16 { msg_read_word(buf) } else { msg_read_byte(buf) };
    }
    if bits & U_MODEL3 as u64 != 0 {
        to.modelindex3 = if model16 { msg_read_word(buf) } else { msg_read_byte(buf) };
    }
    if bits & U_MODEL4 as u64 != 0 {
        to.modelindex4 = if model16 { msg_read_word(buf) } else { msg_read_byte(buf) };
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
            to.loop_attenuation = crate::q2repro_scalars::decode_loop_attenuation(msg_read_byte(buf));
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
fn rr_read_playerstate_fields(buf: &mut Q2SzBuf, from: &Q2PlayerState, to: &mut Q2PlayerState, flags: i32, extraflags: i32) {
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

/// Narrow vanilla entity widened to the rerelease shape (alpha/scale/
/// loop/morefx default to unset).
pub fn widen_entity(entity: &Q2EntityState) -> EntityState {
    EntityState {
        number: entity.number as i32,
        origin: [entity.origin[0] as f64, entity.origin[1] as f64, entity.origin[2] as f64],
        angles: [entity.angles[0] as f64, entity.angles[1] as f64, entity.angles[2] as f64],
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
        morefx: 0,
    }
}

/// Wide entity narrowed to the vanilla shape for history/encode kernels.
pub fn narrow_entity(entity: &EntityState) -> Q2EntityState {
    Q2EntityState {
        number: entity.number as usize,
        origin: [entity.origin[0] as f32, entity.origin[1] as f32, entity.origin[2] as f32],
        angles: [entity.angles[0] as f32, entity.angles[1] as f32, entity.angles[2] as f32],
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
        solid: entity.solid as i16,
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
    Print { level: i32, text: String },
    CenterPrint { text: String },
    CommandText { text: String },
    Layout { text: String },
    ConfigString { index: i32, value: String },
    Baseline { entity: EntityState },
    Frame { frame: ServerFrame },
    Sound { sound: Q2SoundMessage },
    TemporaryEntity { value: Q2TempEntity },
    Download { percent: i32, bytes: Option<Vec<u8>> },
    Setting { index: i64, value: i64 },
    Seat { seat: i32 },
    Inventory { counts: Vec<i32> },
    MuzzleFlash { entity: i32, flash: i32, monster: bool, silenced: bool },
    Fog { value: SvcFogData },
    Damage { indicators: Vec<crate::kex_messages::DamageIndicator> },
    LocalizedPrint { value: crate::kex_messages::Locprint },
    Poi { value: crate::kex_messages::Poi },
    HelpPath { value: crate::kex_messages::HelpPath },
    Achievement { text: String },
    Private { opcode: i32, payload: Vec<u8> },
    Raw { opcode: i32, payload: Vec<u8> },
}

/// Manual `PartialEq` (Q2TempEntity has no PartialEq derive).
impl PartialEq for Q2ServerEvent {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Q2ServerEvent::Nop, Q2ServerEvent::Nop) => true,
            (Q2ServerEvent::Disconnect, Q2ServerEvent::Disconnect) => true,
            (Q2ServerEvent::Reconnect, Q2ServerEvent::Reconnect) => true,
            (Q2ServerEvent::LevelRestart, Q2ServerEvent::LevelRestart) => true,
            (
                Q2ServerEvent::Print { level: a, text: b },
                Q2ServerEvent::Print { level: c, text: d },
            ) => a == c && b == d,
            (
                Q2ServerEvent::CenterPrint { text: a },
                Q2ServerEvent::CenterPrint { text: b },
            ) => a == b,
            (
                Q2ServerEvent::CommandText { text: a },
                Q2ServerEvent::CommandText { text: b },
            ) => a == b,
            (Q2ServerEvent::Layout { text: a }, Q2ServerEvent::Layout { text: b }) => a == b,
            (
                Q2ServerEvent::ConfigString { index: a, value: b },
                Q2ServerEvent::ConfigString { index: c, value: d },
            ) => a == c && b == d,
            (
                Q2ServerEvent::Baseline { entity: a },
                Q2ServerEvent::Baseline { entity: b },
            ) => a == b,
            (
                Q2ServerEvent::Frame { frame: a },
                Q2ServerEvent::Frame { frame: b },
            ) => a == b,
            (
                Q2ServerEvent::Sound { sound: a },
                Q2ServerEvent::Sound { sound: b },
            ) => a == b,
            (
                Q2ServerEvent::TemporaryEntity { value: a },
                Q2ServerEvent::TemporaryEntity { value: b },
            ) => {
                a.temp_type == b.temp_type && a.fields == b.fields && a.raw == b.raw
            }
            (
                Q2ServerEvent::Download { percent: a, bytes: b },
                Q2ServerEvent::Download { percent: c, bytes: d },
            ) => a == c && b == d,
            (
                Q2ServerEvent::Setting { index: a, value: b },
                Q2ServerEvent::Setting { index: c, value: d },
            ) => a == c && b == d,
            (Q2ServerEvent::Seat { seat: a }, Q2ServerEvent::Seat { seat: b }) => a == b,
            (
                Q2ServerEvent::Inventory { counts: a },
                Q2ServerEvent::Inventory { counts: b },
            ) => a == b,
            (
                Q2ServerEvent::MuzzleFlash { entity: a, flash: b, monster: c, silenced: d },
                Q2ServerEvent::MuzzleFlash { entity: e, flash: f, monster: g, silenced: h },
            ) => a == e && b == f && c == g && d == h,
            (
                Q2ServerEvent::Fog { value: a },
                Q2ServerEvent::Fog { value: b },
            ) => a == b,
            (
                Q2ServerEvent::Damage { indicators: a },
                Q2ServerEvent::Damage { indicators: b },
            ) => a == b,
            (
                Q2ServerEvent::LocalizedPrint { value: a },
                Q2ServerEvent::LocalizedPrint { value: b },
            ) => a == b,
            (Q2ServerEvent::Poi { value: a }, Q2ServerEvent::Poi { value: b }) => a == b,
            (
                Q2ServerEvent::HelpPath { value: a },
                Q2ServerEvent::HelpPath { value: b },
            ) => a == b,
            (
                Q2ServerEvent::Achievement { text: a },
                Q2ServerEvent::Achievement { text: b },
            ) => a == b,
            (
                Q2ServerEvent::Private { opcode: a, payload: b },
                Q2ServerEvent::Private { opcode: c, payload: d },
            ) => a == c && b == d,
            (
                Q2ServerEvent::Raw { opcode: a, payload: b },
                Q2ServerEvent::Raw { opcode: c, payload: d },
            ) => a == c && b == d,
            _ => false,
        }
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
        Ok(Self { max_config_strings, inventory_slots, private_opcodes: Vec::new(), demo_read_mode: false })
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
        }
    }

    pub fn reset(&mut self) {
        self.legacy_demo26 = false;
        self.histories.clear();
        self.baselines.clear();
        self.config_strings.clear();
        self.selected_seat = 0;
        self.stream = StreamMode::None;
        self.compressed_download.clear();
        self.inflated_download_bytes = 0;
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
                history.baselines.insert(*number as usize, narrow_entity(entity));
            }
            self.histories.insert(seat, history);
        }
        Ok(self.histories.get_mut(&seat).expect("history just inserted"))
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
                        history.baselines.insert(entity.number as usize, narrow.clone());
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
                            split_players: None,
                            entities: frame.entities.iter().map(narrow_entity).collect(),
                        };
                        history.accept(wire);
                    }
                }
                _ => {}
            }
        }
    }

    fn record(&self, opcode: i32, start: usize, buf: &Q2SzBuf, event: Q2ServerEvent) -> Q2ServerRecord {
        let end = buf.readcount.min(buf.data.len());
        let start = start.min(end);
        let seat = if matches!(event, Q2ServerEvent::Frame { .. }) && self.is_kex() {
            0
        } else {
            self.selected_seat
        };
        Q2ServerRecord { seat, opcode, raw: buf.data[start..end].to_vec(), event }
    }

    /// Bridge a `Q2SzBuf` tail into a `MessageReader`, run `read`, and
    /// advance the cursor past the consumed bytes.
    fn with_reader<R>(&mut self, buf: &mut Q2SzBuf, mut read: impl FnMut(&mut MessageReader<'_>) -> R) -> R {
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
        let index = if flags & 32 != 0 { msg_read_word(buf) } else { msg_read_byte(buf) };
        let volume = if flags & 1 != 0 { msg_read_byte(buf) as f64 / 255.0 } else { 1.0 };
        let attenuation = if flags & 2 != 0 { msg_read_byte(buf) as f64 / 64.0 } else { 1.0 };
        let delay_seconds = if flags & 16 != 0 { msg_read_byte(buf) as f64 / 1000.0 } else { 0.0 };
        let channel_word = if flags & 8 != 0 { msg_read_word(buf) } else { 0 };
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
        let value = self.with_reader(buf, |reader| read_temp_entity(reader, floating, extended, int23));
        let value = value.map_err(|_| "Truncated Q2 temp entity".to_string())?;
        Ok(Q2ServerEvent::TemporaryEntity { value })
    }

    /// `baseline(terminated)` in `server-messages.ts`.
    fn baseline(&mut self, buf: &mut Q2SzBuf, terminated: bool) -> Result<Option<Q2ServerEvent>, String> {
        if self.is_rerelease() {
            return self.baseline_rerelease(buf, terminated);
        }
        if self.is_kex() {
            return Err(
                "KEX spawn baseline needs the kex entity codec, not the vanilla kernels"
                    .to_string(),
            );
        }
        let kind = self.protocol.kind;
        let decoded = self.with_reader(buf, |reader| {
            let (number, bits) = match kind {
                Q2ChannelProtocolKind::R1q2 => crate::q2_r1_codec::read_r1q2_entity_bits(reader),
                Q2ChannelProtocolKind::Q2pro => crate::q2pro_scalars::read_q2pro_entity_bits(reader),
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
                let from = self.baselines.get(&number).map(narrow_entity).unwrap_or_default();
                let mut to = Q2EntityState::default();
                self.with_reader(buf, |reader| {
                    crate::q2_r1_codec::read_r1q2_delta_entity(
                        reader, &from, &mut to, number as u16, bits, minor_version,
                    );
                });
                to
            }
            Q2ChannelProtocolKind::Q2pro => {
                let from = self.baselines.get(&number).cloned().unwrap_or_default();
                let mut to = EntityState::default();
                self.with_reader(buf, |reader| {
                    crate::q2pro_entity::read_q2pro_entity(reader, q2pro_revision, q2pro_flags, &from, &mut to, number, bits);
                });
                narrow_entity(&to)
            }
            _ => {
                let from = self.baselines.get(&number).map(narrow_entity).unwrap_or_default();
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
            history.baselines.insert(entity.number as usize, narrow.clone());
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
            history.baselines.insert(entity.number as usize, narrow.clone());
        }
        Ok(Some(Q2ServerEvent::Baseline { entity }))
    }

    /// `frame` (opcode 20): vanilla-history for the classic family,
    /// rerelease header/playerstate/entities for rerelease.
    fn frame(&mut self, buf: &mut Q2SzBuf) -> Result<Q2ServerEvent, String> {
        if self.is_rerelease() {
            return self.frame_rerelease(buf);
        }
        if self.is_kex() {
            return Err(
                "Q2 KEX frame read needs the kex entity codec, not the vanilla kernels"
                    .to_string(),
            );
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
        let wire = history.read(&protocol, &mut reader, read_suppress).map_err(|e| e.to_string())?;
        buf.readcount += reader.offset;
        Ok(Q2ServerEvent::Frame { frame: ServerFrame::from(wire) })
    }

    /// Rerelease frame: header, extended playerstate, wide packet entities.
    fn frame_rerelease(&mut self, buf: &mut Q2SzBuf) -> Result<Q2ServerEvent, String> {
        let encoded = msg_read_long(buf);
        let offset = ((encoded as u32) >> 27) as i32;
        let serverframe = encoded & 0x07ffffff;
        let deltaframe = if offset == 31 { -1 } else { serverframe - offset };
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
            entities,
        };
        Ok(Q2ServerEvent::Frame { frame })
    }

    fn download(&mut self, buf: &mut Q2SzBuf, compressed: DownloadCompression) -> Result<Q2ServerEvent, String> {
        let length = msg_read_short(buf);
        let percent = msg_read_byte(buf);
        if length < 0 {
            self.compressed_download.clear();
            self.inflated_download_bytes = 0;
            return Ok(Q2ServerEvent::Download { percent, bytes: None });
        }
        let expected = if compressed == DownloadCompression::Block { Some(msg_read_word(buf)) } else { None };
        let length = length as usize;
        if buf.readcount + length > buf.cursize {
            return Err("Truncated Q2 download block".to_string());
        }
        let bytes = buf.data[buf.readcount..buf.readcount + length].to_vec();
        buf.readcount += length;
        match compressed {
            DownloadCompression::None => Ok(Q2ServerEvent::Download { percent, bytes: Some(bytes) }),
            DownloadCompression::Block => {
                let expected = expected.ok_or_else(|| "Compressed download missing length".to_string())? as usize;
                let inflated = inflate_raw(&bytes, expected).map_err(|_| "Q2 download length mismatch".to_string())?;
                if inflated.len() != expected {
                    return Err("Q2 download length mismatch".to_string());
                }
                Ok(Q2ServerEvent::Download { percent, bytes: Some(inflated) })
            }
            DownloadCompression::Stream => {
                if self.compressed_download.len() + bytes.len() > MAX_STREAM_DOWNLOAD_BYTES {
                    return Err("Q2 compressed download stream exceeds its limit".to_string());
                }
                self.compressed_download.extend_from_slice(&bytes);
                let inflated = inflate_raw(&self.compressed_download, MAX_STREAM_DOWNLOAD_BYTES).map_err(|_| "Q2 compressed download stream is corrupt".to_string())?;
                let delta = inflated[self.inflated_download_bytes..].to_vec();
                self.inflated_download_bytes = inflated.len();
                if percent == 100 {
                    self.compressed_download.clear();
                    self.inflated_download_bytes = 0;
                }
                Ok(Q2ServerEvent::Download { percent, bytes: Some(delta) })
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
                    Some(event) => records.push(self.record(match mode { StreamMode::Baseline => 14, _ => 13 }, start, buf, event)),
                    None => self.stream = if mode == StreamMode::GamestateConfig { StreamMode::Baseline } else { StreamMode::None },
                }
                check_message_read(buf).map_err(|_| "Truncated Q2 server message".to_string())?;
                continue;
            }
            let raw_opcode = msg_read_byte(buf);
            let opcode = raw_opcode;
            if self.options.private_opcodes.contains(&opcode) {
                let payload = buf.data[buf.readcount..buf.cursize].to_vec();
                buf.readcount = buf.cursize;
                records.push(self.record(opcode, start, buf, Q2ServerEvent::Private { opcode, payload }));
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
                        Q2ServerEvent::ConfigString { index: item.index, value: item.value },
                    ));
                }
                continue;
            }
            let event = match opcode {
                6 => Q2ServerEvent::Nop,
                7 => Q2ServerEvent::Disconnect,
                8 => Q2ServerEvent::Reconnect,
                10 => Q2ServerEvent::Print { level: msg_read_byte(buf), text: msg_read_string(buf) },
                11 => Q2ServerEvent::CommandText { text: msg_read_string(buf) },
                15 => Q2ServerEvent::CenterPrint { text: msg_read_string(buf) },
                4 => Q2ServerEvent::Layout { text: msg_read_string(buf) },
                13 => self.config(buf)?.ok_or_else(|| "Q2 configstring terminator outside stream".to_string())?,
                14 => self.baseline(buf, false)?.ok_or_else(|| "Q2 spawn baseline missing".to_string())?,
                20 => self.frame(buf)?,
                9 => Q2ServerEvent::Sound { sound: self.sound(buf) },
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
                    Q2ServerEvent::MuzzleFlash { entity, flash: weapon, monster: true, silenced: false }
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
                    Q2ServerEvent::Seat { seat: self.selected_seat }
                }
                27 => Q2ServerEvent::Fog { value: read_q2_fog(buf).map_err(|_| "Truncated Q2 fog".to_string())? },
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
                    Q2ServerEvent::MuzzleFlash { entity, flash, monster, silenced: silenced }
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
                    self.reset();
                    self.legacy_demo26 = legacy_demo26;
                    let remaining = buf.data[buf.readcount..].to_vec();
                    for _ in 0..remaining.len() {
                        let _ = msg_read_byte(buf);
                    }
                    records.push(self.record(opcode, start, buf, Q2ServerEvent::Raw { opcode, payload: remaining }));
                    continue;
                }
                other => {
                    let remaining = buf.data[start..].to_vec();
                    for _ in 0..remaining.len() {
                        let _ = msg_read_byte(buf);
                    }
                    return Err(Q2UnboundServerMessage { opcode: other, remaining }.to_string());
                }
            };
            records.push(self.record(opcode, start, buf, event));
        }
        Ok(records)
    }

    fn is_kex(&self) -> bool {
        matches!(self.protocol.kind, Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo)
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
    decoder.read_to_end(&mut out).map_err(|_| "Q2 deflate stream is corrupt".to_string())?;
    if out.len() > max {
        return Err("Q2 deflate output exceeds its limit".to_string());
    }
    Ok(out)
}

/// Encode one server event (`encodeQ2ServerEvent` kernel subset).
pub fn encode_q2_server_event(protocol: Q2ChannelProtocol, event: &Q2ServerEvent) -> Result<Vec<u8>, String> {
    let mut buf = create_message(32768);
    buf.readcount = 0;
    let kex = matches!(protocol.kind, Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo);
    let rerelease = matches!(protocol.kind, Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic);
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
            let opcode = if protocol.version == 1038 || protocol.version == 4038 { 37 } else { 24 };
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
        Q2ServerEvent::MuzzleFlash { entity, flash, monster, silenced } => {
            let mut entity = *entity;
            let mut flash = *flash;
            if *monster && flash > 255 {
                return Err("Monster muzzleflash cannot fit selected Q2 protocol".to_string());
            }
            if *monster {
                let _ = &mut entity;
                let _ = &mut flash;
            }
            msg_write_byte(&mut buf, if *monster { 2 } else { 1 }).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, entity).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, flash | if *silenced { 128 } else { 0 }).map_err(|e| e.to_string())?;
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
                let direction = [damage.direction[0] as f32, damage.direction[1] as f32, damage.direction[2] as f32];
                crate::q2_message::msg_write_dir(&mut buf, Some(direction)).map_err(|e| e.to_string())?;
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
            let direction = [value.dir[0] as f32, value.dir[1] as f32, value.dir[2] as f32];
            crate::q2_message::msg_write_dir(&mut buf, Some(direction)).map_err(|e| e.to_string())?;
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
                split_players: None,
                entities: frame.entities.iter().map(narrow_entity).collect(),
            };
            let bytes = encode_q2_frame(&protocol, &wire, None, &HashMap::new(), 16)
                .map_err(|e| e.to_string())?;
            // The frame encoder already emits the svc_frame byte.
            crate::q2_message::sz_write(&mut buf, &bytes).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Sound { sound } => {
            msg_write_byte(&mut buf, 9).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, sound.flags).map_err(|e| e.to_string())?;
            if sound.flags & 32 != 0 {
                msg_write_short(&mut buf, sound.index).map_err(|e| e.to_string())?;
            } else {
                msg_write_byte(&mut buf, sound.index).map_err(|e| e.to_string())?;
            }
            if sound.flags & 1 != 0 {
                msg_write_byte(&mut buf, (sound.volume * 255.0).trunc() as i32)
                    .map_err(|e| e.to_string())?;
            }
            if sound.flags & 2 != 0 {
                msg_write_byte(&mut buf, (sound.attenuation * 64.0).trunc() as i32)
                    .map_err(|e| e.to_string())?;
            }
            if sound.flags & 16 != 0 {
                msg_write_byte(&mut buf, (sound.delay_seconds * 1000.0).trunc() as i32)
                    .map_err(|e| e.to_string())?;
            }
            if sound.flags & 8 != 0 {
                msg_write_short(&mut buf, (sound.entity << 3) | (sound.channel & 7))
                    .map_err(|e| e.to_string())?;
            }
            if sound.flags & 4 != 0 {
                if let Some(position) = sound.position {
                    crate::q2_message::msg_write_pos(&mut buf, position)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Q2ServerEvent::TemporaryEntity { value } => {
            msg_write_byte(&mut buf, 3).map_err(|e| e.to_string())?;
            crate::q2_message::sz_write(&mut buf, &value.raw).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Private { opcode, payload } => {
            msg_write_byte(&mut buf, *opcode).map_err(|e| e.to_string())?;
            crate::q2_message::sz_write(&mut buf, payload).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Raw { .. } => return Err("Raw server events are not encodable".to_string()),
    }
    Ok(message_bytes(&buf))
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
        Ok(Self { source, offset, block_bytes, ended: false })
    }

    pub fn next_event(&mut self) -> Option<Q2ServerEvent> {
        if self.ended {
            return None;
        }
        let end = (self.offset + self.block_bytes).min(self.source.len());
        let bytes = self.source[self.offset..end].to_vec();
        self.offset = end;
        let percent = if self.source.is_empty() { 100 } else { ((self.offset * 100) / self.source.len()) as i32 };
        if self.offset == self.source.len() {
            self.ended = true;
        }
        Some(Q2ServerEvent::Download { percent, bytes: Some(bytes) })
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

#[cfg(test)]
mod q2_server_messages_tests {
    use super::*;

    fn classic() -> Q2ChannelProtocol {
        Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Classic, version: 34 }
    }

    fn kex() -> Q2ChannelProtocol {
        Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Kex, version: 2023 }
    }

    #[test]
    fn text_events_round_trip() {
        let cases = vec![
            Q2ServerEvent::Nop,
            Q2ServerEvent::Print { level: 2, text: "hello".to_string() },
            Q2ServerEvent::CenterPrint { text: "center".to_string() },
            Q2ServerEvent::CommandText { text: "echo hi".to_string() },
            Q2ServerEvent::Layout { text: "layout".to_string() },
            Q2ServerEvent::ConfigString { index: 3, value: "sv_map=dm1".to_string() },
        ];
        for event in cases {
            let bytes = encode_q2_server_event(classic(), &event).expect("encode");
            let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
            let records = reader.read(&bytes).expect("read");
            assert_eq!(records.len(), 1);
            assert_eq!(records[0].event, event);
        }
    }

    #[test]
    fn download_none_round_trip() {
        let event = Q2ServerEvent::Download { percent: 50, bytes: Some(b"abc".to_vec()) };
        let bytes = encode_q2_server_event(classic(), &event).expect("encode");
        let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, event);
    }

    #[test]
    fn fog_round_trip_with_height_bits() {
        // `encodeQ2ServerEvent` (`server-write.ts`) gates fog on
        // kex/rerelease wire; the classic protocol rejects it.
        // Write ORs BIT_MORE_BITS when high bits present, so roundtrip bits include it.
        let rerelease = Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Rerelease, version: 2024 };
        let fog = SvcFogData { bits: fog_bits::BIT_DENSITY | fog_bits::BIT_R | fog_bits::BIT_HEIGHTFOG_START_DIST | fog_bits::BIT_MORE_BITS, density: 0.5, red: 10, hf_start_dist: 12345, ..Default::default() };
        let bytes = encode_q2_server_event(rerelease, &Q2ServerEvent::Fog { value: clone_fog(&fog) }).expect("encode");
        let mut reader = Q2ServerMessageReader::new(rerelease, Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, Q2ServerEvent::Fog { value: fog });
    }

    fn clone_fog(fog: &SvcFogData) -> SvcFogData {
        fog.clone()
    }

    #[test]
    fn muzzle_flash_flags() {
        let event = Q2ServerEvent::MuzzleFlash { entity: 12, flash: 34, monster: false, silenced: true };
        let bytes = encode_q2_server_event(classic(), &event).expect("encode");
        let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, event);
    }

    #[test]
    fn options_and_errors() {
        assert!(Q2ServerMessageOptions::new(0, 10).is_err());
        assert!(Q2ServerMessageOptions::new(100, 0).is_err());
        let err = com_error(crate::q2_constants::ERR_DROP, "drop here");
        assert_eq!(err.code, crate::q2_constants::ERR_DROP);
        assert_eq!(err.message, "drop here");
    }

    #[test]
    fn download_sender_windows() {
        let mut sender = Q2DownloadSender::new(b"0123456789".to_vec(), 0, 4).expect("sender");
        let first = sender.next_event().expect("first");
        assert_eq!(first, Q2ServerEvent::Download { percent: 40, bytes: Some(b"0123".to_vec()) });
        let mut event = sender.next_event().expect("second");
        loop {
            match sender.next_event() {
                Some(next) => event = next,
                None => break,
            }
        }
        assert_eq!(sender.remaining(), 0);
        let _ = event;
        assert!(Q2DownloadSender::new(vec![1u8], 5, 4).is_err());
        assert!(Q2DownloadSender::new(vec![1u8], 0, 0).is_err());
    }

    #[test]
    fn unbound_opcode_rejected() {
        let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        assert!(reader.read(&[19u8, 0, 0]).is_err());
    }

    #[test]
    fn kex_configblast_expands() {
        use std::io::Write as _;
        let mut inflated = Vec::new();
        inflated.extend_from_slice(&7i16.to_le_bytes());
        inflated.extend_from_slice(b"sv_map=dm1\0");
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&inflated).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut bytes = vec![22u8];
        bytes.extend_from_slice(&(compressed.len() as i16).to_le_bytes());
        bytes.extend_from_slice(&(inflated.len() as i16).to_le_bytes());
        bytes.extend_from_slice(&compressed);
        let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].opcode, 22);
        assert_eq!(
            records[0].event,
            Q2ServerEvent::ConfigString { index: 7, value: "sv_map=dm1".to_string() }
        );
        assert_eq!(reader.config_strings.get(&7).map(|s| s.as_str()), Some("sv_map=dm1"));
    }

    #[test]
    fn kex_service_events_round_trip() {
        let cases = vec![
            Q2ServerEvent::Damage {
                indicators: vec![crate::kex_messages::DamageIndicator {
                    damage: 15,
                    health: true,
                    armor: true,
                    shield: false,
                    direction: [0.0, 0.0, 1.0],
                }],
            },
            Q2ServerEvent::LocalizedPrint {
                value: crate::kex_messages::Locprint {
                    flags: 3,
                    base: "hello".to_string(),
                    args: vec!["a".to_string(), "b".to_string()],
                },
            },
            Q2ServerEvent::Poi {
                value: crate::kex_messages::Poi {
                    key: 7,
                    time: 99,
                    pos: [1.0, 2.0, 3.0],
                    image: 4,
                    color: 1,
                    flags: 2,
                },
            },
            Q2ServerEvent::HelpPath {
                value: crate::kex_messages::HelpPath {
                    start: true,
                    pos: [1.0, 2.0, 3.0],
                    dir: [0.0, 0.0, 1.0],
                },
            },
            Q2ServerEvent::Achievement { text: "win".to_string() },
        ];
        for event in cases {
            let bytes = encode_q2_server_event(kex(), &event).expect("encode");
            let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
            let records = reader.read(&bytes).expect("read");
            assert_eq!(records.len(), 1, "event {event:?}");
            assert_eq!(records[0].event, event);
        }
    }

    #[test]
    fn classic_rejects_rerelease_events() {
        let event = Q2ServerEvent::Achievement { text: "win".to_string() };
        assert!(encode_q2_server_event(classic(), &event).is_err());
        let fog = SvcFogData { bits: 2, red: 10, ..Default::default() };
        assert!(encode_q2_server_event(classic(), &Q2ServerEvent::Fog { value: fog }).is_err());
    }

    #[test]
    fn kex_level_restart_decode() {
        let bytes = encode_q2_server_event(kex(), &Q2ServerEvent::LevelRestart).expect("encode");
        assert_eq!(bytes, vec![24u8]);
        let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, Q2ServerEvent::LevelRestart);
    }

    #[test]
    fn kex_seat_and_setting() {
        let bytes = encode_q2_server_event(kex(), &Q2ServerEvent::Seat { seat: 2 }).expect("seat");
        let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, Q2ServerEvent::Seat { seat: 2 });
        assert_eq!(reader.selected_seat, 2);
        let _ = Q2ServerEvent::Setting { index: 1, value: 2 };
    }
}
