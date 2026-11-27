// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_codec;` to crates/quake-network/src/lib.rs
//! Q2 rerelease (q2repro) wire codec.
//! Port of `src/network/q2/codecs/q2repro.ts` (`createRereleaseContext`):
//! server-data, entity deltas (`U_*` wide bits incl. alpha/scale/morefx),
//! player-state deltas (EPS extraflags), delta usercmd, batch move,
//! frame headers, fog and client-setting/userinfo-delta reads.
//! Scalar kernels live in [`crate::q2repro_scalars`]; the entity shape
//! is [`crate::q2pro_entity::EntityState`] and the player shape is
//! [`crate::q2_vanilla::Q2PlayerState`].

use std::collections::HashMap;

use crate::kex_messages::{COORD_SHORT_SCALE, PROTOCOL_KEX, PROTOCOL_KEX_DEMOS};
use crate::q2_constants::{
    ComError, CM_ANGLE1, CM_ANGLE2, CM_ANGLE3, CM_BUTTONS, CM_FORWARD, CM_IMPULSE, CM_SIDE, CM_UP,
    EPS_GUNANGLES, EPS_GUNOFFSET, EPS_M_ORIGIN2, EPS_M_VELOCITY2, EPS_STATS, EPS_VIEWANGLE2,
    ERR_DROP, PROTOCOL_VERSION_RERELEASE, PROTOCOL_VERSION_RERELEASE_CLASSIC, PS_BLEND, PS_FOV,
    PS_KICKANGLES, PS_M_DELTA_ANGLES, PS_M_FLAGS, PS_M_GRAVITY, PS_M_ORIGIN, PS_M_TIME, PS_M_TYPE,
    PS_M_VELOCITY, PS_RDFLAGS, PS_RR_VIEWHEIGHT, PS_VIEWANGLES, PS_VIEWOFFSET, PS_WEAPONFRAME,
    PS_WEAPONINDEX, SVC_FRAME, SVC_PLAYERINFO, SVC_SERVERDATA, SVC_SPAWNBASELINE, U_ANGLE1,
    U_ANGLE2, U_ANGLE3, U_EFFECTS16, U_EFFECTS8, U_EVENT, U_FRAME16, U_FRAME8, U_MODEL, U_MODEL2,
    U_MODEL3, U_MODEL4, U_MOREBITS1, U_MOREBITS2, U_MOREBITS3, U_NUMBER16, U_OLDORIGIN, U_ORIGIN1,
    U_ORIGIN2, U_ORIGIN3, U_REMOVE, U_RENDERFX16, U_RENDERFX8, U_SKIN16, U_SKIN8, U_SOLID, U_SOUND,
};
use crate::q2_message::{
    load_message, msg_read_byte, msg_read_char, msg_read_data, msg_read_float, msg_read_long,
    msg_read_long64, msg_read_short, msg_read_string, msg_read_word, msg_write_byte,
    msg_write_float, msg_write_long, msg_write_long64, msg_write_short, msg_write_string, Q2SzBuf,
    Q2Usercmd,
};
use crate::q2_vanilla::{Q2PlayerState, Q2_RF_BEAM};
use crate::q2pro_entity::EntityState;
use crate::q2repro_scalars::{
    clamp_int16, decode_alpha, decode_loop_attenuation, decode_loop_volume, decode_scale,
    encode_alpha, encode_fixed16, encode_loop_attenuation, encode_loop_volume, encode_scale,
};

/// `U_ANGLE16` (`constants.ts`). q2_vanilla uses this bit too; the
/// rerelease delta only sets it when an angle component changed.
pub const U_ANGLE16: i32 = 1 << 13;
/// `U_MODEL16` (rerelease-wide model index).
pub const U_MODEL16: i32 = 1 << 28;
/// `U_MOREFX8` (rerelease morefx byte).
pub const U_MOREFX8: i32 = 1 << 29;
/// `U_ALPHA` (rerelease entity transparency).
pub const U_ALPHA: i32 = 1 << 30;
/// `U_MOREBITS4` (5th bits byte: hi bits).
pub const U_MOREBITS4: i32 = 1 << 31;
/// `HI_SCALE`: hi-word scale-present flag.
pub const HI_SCALE: u32 = 1;
/// `HI_MOREFX16`: hi-word morefx-wide flag.
pub const HI_MOREFX16: u32 = 2;
/// `EPS_GUNRATE = 1 << 7` (absent from q2_constants).
pub const EPS_GUNRATE: i32 = 1 << 7;
/// `SOUND_FLAG_VOLUME = 1 << 14`.
pub const SOUND_FLAG_VOLUME: i32 = 1 << 14;
/// `SOUND_FLAG_ATTENUATION = 1 << 15`.
pub const SOUND_FLAG_ATTENUATION: i32 = 1 << 15;
/// `Q2PRO_GUNINDEX_BITS = 13`.
pub const Q2PRO_GUNINDEX_BITS: i32 = 13;
/// `Q2PRO_GUNINDEX_MASK`.
pub const Q2PRO_GUNINDEX_MASK: i32 = (1 << 13) - 1;
/// Player-state fixed-point scales.
pub const VIEWOFFSET_SCALE: i32 = 16;
pub const GUNOFFSET_SCALE: i32 = 512;
pub const KICK_ANGLE_SCALE: i32 = 1024;
pub const GUNANGLE_SCALE: i32 = 4096;
/// `FF_SUPPRESSED = 1 << 0`.
pub const FF_SUPPRESSED: i32 = 1;
/// `MAX_CLC_BATCH_MOVE_FRAMES`.
pub const MAX_CLC_BATCH_MOVE_FRAMES: usize = 4;

/// `combineBits` (lo u32 + hi byte widened to u64).
pub fn combine_bits(lo: u32, hi: u8) -> u64 {
    lo as u64 + (hi as u64) * 4294967296
}

/// `bitsHasHi`.
pub fn bits_has_hi(bits: u64, hi_flag: u32) -> bool {
    ((bits >> 32) & hi_flag as u64) != 0
}

/// `widthOf(value, uint16Safe)`: 0 = byte, 1 = word, 2 = long.
fn width_of(value: i32, uint16_safe: bool) -> u8 {
    let v = value as u32;
    let mask32: u32 = if uint16_safe { 0xffff0000 } else { 0xffff8000 };
    if v & mask32 != 0 {
        2
    } else if v & 0xff00 != 0 {
        1
    } else {
        0
    }
}

/// `pmFloatToShort`: pmove float to 14.3-ish short.
pub fn pm_float_to_short(f: f32) -> i32 {
    clamp_int16((f * 8.0).round() as i64)
}

/// `ANGLE2SHORT`.
pub fn angle2short(x: f64) -> i32 {
    ((x * 65536.0 / 360.0).trunc() as i32) & 65535
}

/// `SHORT2ANGLE`.
pub fn short2angle(x: i32) -> f64 {
    x as f64 * (360.0 / 65536.0)
}

/// `writeEntityBitsWide`.
pub fn write_entity_bits_wide(
    buf: &mut Q2SzBuf,
    lo0: i32,
    hi: u32,
    entnum: i32,
) -> Result<(), ComError> {
    let mut lo = lo0 as u32;
    if entnum >= 256 {
        lo |= U_NUMBER16 as u32;
    }
    if hi != 0 {
        lo |= U_MOREBITS4 as u32 | U_MOREBITS3 as u32 | U_MOREBITS2 as u32 | U_MOREBITS1 as u32;
    } else if lo & 0xff000000 != 0 {
        lo |= U_MOREBITS3 as u32 | U_MOREBITS2 as u32 | U_MOREBITS1 as u32;
    } else if lo & 0x00ff0000 != 0 {
        lo |= U_MOREBITS2 as u32 | U_MOREBITS1 as u32;
    } else if lo & 0x0000ff00 != 0 {
        lo |= U_MOREBITS1 as u32;
    }
    msg_write_byte(buf, (lo & 0xff) as i32)?;
    if lo & U_MOREBITS1 as u32 != 0 {
        msg_write_byte(buf, ((lo >> 8) & 0xff) as i32)?;
    }
    if lo & U_MOREBITS2 as u32 != 0 {
        msg_write_byte(buf, ((lo >> 16) & 0xff) as i32)?;
    }
    if lo & U_MOREBITS3 as u32 != 0 {
        msg_write_byte(buf, ((lo >> 24) & 0xff) as i32)?;
    }
    if lo & U_MOREBITS4 as u32 != 0 {
        msg_write_byte(buf, (hi & 0xff) as i32)?;
    }
    if lo & U_NUMBER16 as u32 != 0 {
        msg_write_short(buf, entnum)?;
    } else {
        msg_write_byte(buf, entnum)?;
    }
    Ok(())
}

/// `readEntityBitsWide`: (number, bits as widened u64).
pub fn read_entity_bits_wide(buf: &mut Q2SzBuf) -> (i32, u64) {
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
    if lo & U_MOREBITS4 as u32 != 0 {
        hi = msg_read_byte(buf) as u8;
    }
    let number = if lo & U_NUMBER16 as u32 != 0 {
        msg_read_word(buf)
    } else {
        msg_read_byte(buf)
    };
    (number, combine_bits(lo, hi))
}

/// `writeDeltaEntity` (q2repro): entity delta over the wide bits.
pub fn write_delta_entity(
    buf: &mut Q2SzBuf,
    from: &EntityState,
    to: &EntityState,
    force: bool,
    newentity: bool,
) -> Result<(), ComError> {
    let mut lo: i32 = 0;
    let mut hi: u32 = 0;
    if to.origin[0] != from.origin[0] {
        lo |= U_ORIGIN1;
    }
    if to.origin[1] != from.origin[1] {
        lo |= U_ORIGIN2;
    }
    if to.origin[2] != from.origin[2] {
        lo |= U_ORIGIN3;
    }
    let to_angle = [
        angle2short(to.angles[0]),
        angle2short(to.angles[1]),
        angle2short(to.angles[2]),
    ];
    let from_angle = [
        angle2short(from.angles[0]),
        angle2short(from.angles[1]),
        angle2short(from.angles[2]),
    ];
    if to_angle[0] != from_angle[0] {
        lo |= U_ANGLE1;
    }
    if to_angle[1] != from_angle[1] {
        lo |= U_ANGLE2;
    }
    if to_angle[2] != from_angle[2] {
        lo |= U_ANGLE3;
    }
    if lo & (U_ANGLE1 | U_ANGLE2 | U_ANGLE3) != 0 {
        lo |= U_ANGLE16;
    }
    if to.skinnum != from.skinnum {
        lo |= match width_of(to.skinnum, true) {
            2 => U_SKIN8 | U_SKIN16,
            1 => U_SKIN16,
            _ => U_SKIN8,
        };
    }
    if to.frame != from.frame {
        lo |= if to.frame >= 256 { U_FRAME16 } else { U_FRAME8 };
    }
    if to.effects != from.effects {
        lo |= match width_of(to.effects, true) {
            2 => U_EFFECTS8 | U_EFFECTS16,
            1 => U_EFFECTS16,
            _ => U_EFFECTS8,
        };
    }
    if to.morefx != from.morefx {
        match width_of(to.morefx, true) {
            0 => lo |= U_MOREFX8,
            1 => hi |= HI_MOREFX16,
            _ => {
                lo |= U_MOREFX8;
                hi |= HI_MOREFX16;
            }
        }
    }
    if to.renderfx != from.renderfx {
        lo |= match width_of(to.renderfx, true) {
            2 => U_RENDERFX8 | U_RENDERFX16,
            1 => U_RENDERFX16,
            _ => U_RENDERFX8,
        };
    }
    if to.solid != from.solid {
        lo |= U_SOLID;
    }
    if to.event != 0 {
        lo |= U_EVENT;
    }
    if to.modelindex != from.modelindex {
        lo |= U_MODEL;
    }
    if to.modelindex2 != from.modelindex2 {
        lo |= U_MODEL2;
    }
    if to.modelindex3 != from.modelindex3 {
        lo |= U_MODEL3;
    }
    if to.modelindex4 != from.modelindex4 {
        lo |= U_MODEL4;
    }
    if (lo & U_MODEL != 0 && to.modelindex > 255)
        || (lo & U_MODEL2 != 0 && to.modelindex2 > 255)
        || (lo & U_MODEL3 != 0 && to.modelindex3 > 255)
        || (lo & U_MODEL4 != 0 && to.modelindex4 > 255)
    {
        lo |= U_MODEL16;
    }
    let sound_changed = to.sound != from.sound;
    if sound_changed {
        lo |= U_SOUND;
    }
    let loop_volume_changed = to.loop_volume != from.loop_volume;
    let loop_attenuation_changed = to.loop_attenuation != from.loop_attenuation;
    if newentity || (to.renderfx & Q2_RF_BEAM) != 0 {
        lo |= U_OLDORIGIN;
    }
    if to.alpha != from.alpha {
        lo |= U_ALPHA;
    }
    if to.scale != from.scale {
        hi |= HI_SCALE;
    }
    if lo == 0 && hi == 0 && !force {
        return Ok(());
    }
    write_entity_bits_wide(buf, lo, hi, to.number)?;
    if lo & U_MODEL16 != 0 {
        if lo & U_MODEL != 0 {
            msg_write_short(buf, to.modelindex)?;
        }
        if lo & U_MODEL2 != 0 {
            msg_write_short(buf, to.modelindex2)?;
        }
        if lo & U_MODEL3 != 0 {
            msg_write_short(buf, to.modelindex3)?;
        }
        if lo & U_MODEL4 != 0 {
            msg_write_short(buf, to.modelindex4)?;
        }
    } else {
        if lo & U_MODEL != 0 {
            msg_write_byte(buf, to.modelindex)?;
        }
        if lo & U_MODEL2 != 0 {
            msg_write_byte(buf, to.modelindex2)?;
        }
        if lo & U_MODEL3 != 0 {
            msg_write_byte(buf, to.modelindex3)?;
        }
        if lo & U_MODEL4 != 0 {
            msg_write_byte(buf, to.modelindex4)?;
        }
    }
    if lo & U_FRAME16 != 0 {
        msg_write_short(buf, to.frame)?;
    } else if lo & U_FRAME8 != 0 {
        msg_write_byte(buf, to.frame)?;
    }
    if lo & (U_SKIN8 | U_SKIN16) == (U_SKIN8 | U_SKIN16) {
        msg_write_long(buf, to.skinnum)?;
    } else if lo & U_SKIN16 != 0 {
        msg_write_short(buf, to.skinnum)?;
    } else if lo & U_SKIN8 != 0 {
        msg_write_byte(buf, to.skinnum)?;
    }
    if lo & (U_EFFECTS8 | U_EFFECTS16) == (U_EFFECTS8 | U_EFFECTS16) {
        msg_write_long(buf, to.effects)?;
    } else if lo & U_EFFECTS16 != 0 {
        msg_write_short(buf, to.effects)?;
    } else if lo & U_EFFECTS8 != 0 {
        msg_write_byte(buf, to.effects)?;
    }
    if lo & (U_RENDERFX8 | U_RENDERFX16) == (U_RENDERFX8 | U_RENDERFX16) {
        msg_write_long(buf, to.renderfx)?;
    } else if lo & U_RENDERFX16 != 0 {
        msg_write_short(buf, to.renderfx)?;
    } else if lo & U_RENDERFX8 != 0 {
        msg_write_byte(buf, to.renderfx)?;
    }
    if lo & U_ORIGIN1 != 0 {
        msg_write_float(buf, to.origin[0] as f32)?;
    }
    if lo & U_ORIGIN2 != 0 {
        msg_write_float(buf, to.origin[1] as f32)?;
    }
    if lo & U_ORIGIN3 != 0 {
        msg_write_float(buf, to.origin[2] as f32)?;
    }
    if lo & U_ANGLE1 != 0 {
        msg_write_short(buf, to_angle[0])?;
    }
    if lo & U_ANGLE2 != 0 {
        msg_write_short(buf, to_angle[1])?;
    }
    if lo & U_ANGLE3 != 0 {
        msg_write_short(buf, to_angle[2])?;
    }
    if lo & U_OLDORIGIN != 0 {
        msg_write_float(buf, to.old_origin[0] as f32)?;
        msg_write_float(buf, to.old_origin[1] as f32)?;
        msg_write_float(buf, to.old_origin[2] as f32)?;
    }
    if lo & U_SOUND != 0 {
        let mut word = to.sound & 0x3fff;
        if loop_attenuation_changed {
            word |= SOUND_FLAG_ATTENUATION;
        }
        if loop_volume_changed {
            word |= SOUND_FLAG_VOLUME;
        }
        msg_write_short(buf, word)?;
        if word & SOUND_FLAG_VOLUME != 0 {
            msg_write_byte(buf, encode_loop_volume(to.loop_volume))?;
        }
        if word & SOUND_FLAG_ATTENUATION != 0 {
            msg_write_byte(buf, encode_loop_attenuation(to.loop_attenuation))?;
        }
    }
    if lo & U_EVENT != 0 {
        msg_write_byte(buf, to.event)?;
    }
    if lo & U_SOLID != 0 {
        msg_write_long(buf, to.solid)?;
    }
    if bits_has_hi(combine_bits(lo as u32, (hi & 0xff) as u8), HI_MOREFX16) && lo & U_MOREFX8 != 0 {
        msg_write_long(buf, to.morefx)?;
    } else if bits_has_hi(combine_bits(lo as u32, (hi & 0xff) as u8), HI_MOREFX16) {
        msg_write_short(buf, to.morefx)?;
    } else if lo & U_MOREFX8 != 0 {
        msg_write_byte(buf, to.morefx)?;
    }
    if lo & U_ALPHA != 0 {
        msg_write_byte(buf, encode_alpha(to.alpha))?;
    }
    if bits_has_hi(combine_bits(lo as u32, (hi & 0xff) as u8), HI_SCALE) {
        msg_write_byte(buf, encode_scale(to.scale))?;
    }
    Ok(())
}

/// `copyEntityState` + `readDeltaEntity` (q2repro).
pub fn read_delta_entity(
    buf: &mut Q2SzBuf,
    from: &EntityState,
    to: &mut EntityState,
    number: i32,
    bits: u64,
) {
    *to = from.clone();
    to.old_origin = from.origin;
    to.number = number;
    let model16 = bits & U_MODEL16 as u64 != 0;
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
    if bits & U_ANGLE16 as u64 != 0 {
        if bits & U_ANGLE1 as u64 != 0 {
            to.angles[0] = short2angle(msg_read_short(buf));
        }
        if bits & U_ANGLE2 as u64 != 0 {
            to.angles[1] = short2angle(msg_read_short(buf));
        }
        if bits & U_ANGLE3 as u64 != 0 {
            to.angles[2] = short2angle(msg_read_short(buf));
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
        if word & SOUND_FLAG_VOLUME != 0 {
            to.loop_volume = decode_loop_volume(msg_read_byte(buf));
        }
        if word & SOUND_FLAG_ATTENUATION != 0 {
            to.loop_attenuation = decode_loop_attenuation(msg_read_byte(buf));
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
    if bits_has_hi(bits, HI_MOREFX16) && bits & U_MOREFX8 as u64 != 0 {
        to.morefx = msg_read_long(buf);
    } else if bits_has_hi(bits, HI_MOREFX16) {
        to.morefx = msg_read_word(buf);
    } else if bits & U_MOREFX8 as u64 != 0 {
        to.morefx = msg_read_byte(buf);
    }
    if bits & U_ALPHA as u64 != 0 {
        to.alpha = decode_alpha(msg_read_byte(buf));
    }
    if bits_has_hi(bits, HI_SCALE) {
        to.scale = decode_scale(msg_read_byte(buf));
    }
}

/// `writeEntityRemove` (vanilla kernel reused by q2repro).
pub fn write_entity_remove(buf: &mut Q2SzBuf, oldnum: i32) -> Result<(), ComError> {
    let mut bits: i32 = U_REMOVE;
    if oldnum >= 256 {
        bits |= U_NUMBER16 | U_MOREBITS1;
    }
    msg_write_byte(buf, bits & 255)?;
    if bits & 0x0000ff00 != 0 {
        msg_write_byte(buf, (bits >> 8) & 255)?;
    }
    if bits & U_NUMBER16 != 0 {
        msg_write_short(buf, oldnum)?;
    } else {
        msg_write_byte(buf, oldnum)?;
    }
    Ok(())
}

/// `writePacketEntitiesEnd` (`MSG_WriteShort(0)`).
pub fn write_packet_entities_end(buf: &mut Q2SzBuf) -> Result<(), ComError> {
    msg_write_short(buf, 0)
}

/// `writeSpawnBaseline` (`svc_spawnbaseline` + forced delta from empty).
pub fn write_spawn_baseline(buf: &mut Q2SzBuf, base: &EntityState) -> Result<(), ComError> {
    msg_write_byte(buf, SVC_SPAWNBASELINE)?;
    write_delta_entity(buf, &EntityState::default(), base, true, true)
}

/// `encodePlayerStateDelta` result (flags + body writer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerStateDelta {
    pub flags: i32,
    pub extraflags: i32,
}

fn byte_color(x: f32) -> i32 {
    ((x * 255.0).trunc() as i32) & 0xff
}

/// `encodePlayerStateDelta` (q2repro).
pub fn encode_player_state_delta(from: &Q2PlayerState, to: &Q2PlayerState) -> PlayerStateDelta {
    let mut flags: i32 = 0;
    let mut extraflags: i32 = 0;
    if to.pmove.pm_type != from.pmove.pm_type {
        flags |= PS_M_TYPE;
    }
    if to.pmove.origin_f[0] != from.pmove.origin_f[0]
        || to.pmove.origin_f[1] != from.pmove.origin_f[1]
    {
        flags |= PS_M_ORIGIN;
    }
    if to.pmove.origin_f[2] != from.pmove.origin_f[2] {
        extraflags |= EPS_M_ORIGIN2;
    }
    if to.pmove.velocity_f[0] != from.pmove.velocity_f[0]
        || to.pmove.velocity_f[1] != from.pmove.velocity_f[1]
    {
        flags |= PS_M_VELOCITY;
    }
    if to.pmove.velocity_f[2] != from.pmove.velocity_f[2] {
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
    if to.pmove.viewheight != from.pmove.viewheight {
        flags |= PS_RR_VIEWHEIGHT;
    }
    let to_offset: [i32; 3] = [
        encode_fixed16(to.viewoffset[0] as f64, VIEWOFFSET_SCALE as f64),
        encode_fixed16(to.viewoffset[1] as f64, VIEWOFFSET_SCALE as f64),
        encode_fixed16(to.viewoffset[2] as f64, VIEWOFFSET_SCALE as f64),
    ];
    let from_offset: [i32; 3] = [
        encode_fixed16(from.viewoffset[0] as f64, VIEWOFFSET_SCALE as f64),
        encode_fixed16(from.viewoffset[1] as f64, VIEWOFFSET_SCALE as f64),
        encode_fixed16(from.viewoffset[2] as f64, VIEWOFFSET_SCALE as f64),
    ];
    if to_offset != from_offset {
        flags |= PS_VIEWOFFSET;
    }
    let to_view = [
        angle2short(to.viewangles[0] as f64),
        angle2short(to.viewangles[1] as f64),
        angle2short(to.viewangles[2] as f64),
    ];
    let from_view = [
        angle2short(from.viewangles[0] as f64),
        angle2short(from.viewangles[1] as f64),
        angle2short(from.viewangles[2] as f64),
    ];
    if to_view[0] != from_view[0] || to_view[1] != from_view[1] {
        flags |= PS_VIEWANGLES;
    }
    if to_view[2] != from_view[2] {
        extraflags |= EPS_VIEWANGLE2;
    }
    let to_kick: [i32; 3] = [
        encode_fixed16(to.kick_angles[0] as f64, KICK_ANGLE_SCALE as f64),
        encode_fixed16(to.kick_angles[1] as f64, KICK_ANGLE_SCALE as f64),
        encode_fixed16(to.kick_angles[2] as f64, KICK_ANGLE_SCALE as f64),
    ];
    let from_kick: [i32; 3] = [
        encode_fixed16(from.kick_angles[0] as f64, KICK_ANGLE_SCALE as f64),
        encode_fixed16(from.kick_angles[1] as f64, KICK_ANGLE_SCALE as f64),
        encode_fixed16(from.kick_angles[2] as f64, KICK_ANGLE_SCALE as f64),
    ];
    if to_kick != from_kick {
        flags |= PS_KICKANGLES;
    }
    let mut blend_bits: i32 = 0;
    for i in 0..4 {
        if byte_color(to.blend[i]) != byte_color(from.blend[i]) {
            blend_bits |= 1 << i;
        }
    }
    let mut damage_blend_bits: i32 = 0;
    for i in 0..4 {
        if byte_color(to.damage_blend[i]) != byte_color(from.damage_blend[i]) {
            damage_blend_bits |= 1 << i;
        }
    }
    if blend_bits != 0 || damage_blend_bits != 0 {
        flags |= PS_BLEND;
    }
    if to.fov != from.fov {
        flags |= PS_FOV;
    }
    if to.rdflags != from.rdflags {
        flags |= PS_RDFLAGS;
    }
    if to.gunindex != from.gunindex || to.gunskin != from.gunskin {
        flags |= PS_WEAPONINDEX;
    }
    if to.gunframe != from.gunframe {
        flags |= PS_WEAPONFRAME;
    }
    let to_gunoff: [i32; 3] = [
        encode_fixed16(to.gunoffset[0] as f64, GUNOFFSET_SCALE as f64),
        encode_fixed16(to.gunoffset[1] as f64, GUNOFFSET_SCALE as f64),
        encode_fixed16(to.gunoffset[2] as f64, GUNOFFSET_SCALE as f64),
    ];
    let from_gunoff: [i32; 3] = [
        encode_fixed16(from.gunoffset[0] as f64, GUNOFFSET_SCALE as f64),
        encode_fixed16(from.gunoffset[1] as f64, GUNOFFSET_SCALE as f64),
        encode_fixed16(from.gunoffset[2] as f64, GUNOFFSET_SCALE as f64),
    ];
    if to_gunoff != from_gunoff {
        extraflags |= EPS_GUNOFFSET;
    }
    let to_gunang: [i32; 3] = [
        encode_fixed16(to.gunangles[0] as f64, GUNANGLE_SCALE as f64),
        encode_fixed16(to.gunangles[1] as f64, GUNANGLE_SCALE as f64),
        encode_fixed16(to.gunangles[2] as f64, GUNANGLE_SCALE as f64),
    ];
    let from_gunang: [i32; 3] = [
        encode_fixed16(from.gunangles[0] as f64, GUNANGLE_SCALE as f64),
        encode_fixed16(from.gunangles[1] as f64, GUNANGLE_SCALE as f64),
        encode_fixed16(from.gunangles[2] as f64, GUNANGLE_SCALE as f64),
    ];
    if to_gunang != from_gunang {
        extraflags |= EPS_GUNANGLES;
    }
    let mut statbits: u64 = 0;
    for i in 0..to.stats.len() {
        if to.stats[i] != from.stats[i] {
            statbits |= 1u64 << i;
        }
    }
    if statbits != 0 {
        extraflags |= EPS_STATS;
    }
    if to.gunrate != from.gunrate {
        extraflags |= EPS_GUNRATE;
    }
    PlayerStateDelta { flags, extraflags }
}

/// `writeBody` of `encodePlayerStateDelta`.
pub fn write_player_state_body(
    buf: &mut Q2SzBuf,
    from: &Q2PlayerState,
    to: &Q2PlayerState,
    delta: PlayerStateDelta,
) -> Result<(), ComError> {
    let flags = delta.flags;
    let extraflags = delta.extraflags;
    let to_offset: [i32; 3] = [
        encode_fixed16(to.viewoffset[0] as f64, VIEWOFFSET_SCALE as f64),
        encode_fixed16(to.viewoffset[1] as f64, VIEWOFFSET_SCALE as f64),
        encode_fixed16(to.viewoffset[2] as f64, VIEWOFFSET_SCALE as f64),
    ];
    let to_view = [
        angle2short(to.viewangles[0] as f64),
        angle2short(to.viewangles[1] as f64),
        angle2short(to.viewangles[2] as f64),
    ];
    let to_kick: [i32; 3] = [
        encode_fixed16(to.kick_angles[0] as f64, KICK_ANGLE_SCALE as f64),
        encode_fixed16(to.kick_angles[1] as f64, KICK_ANGLE_SCALE as f64),
        encode_fixed16(to.kick_angles[2] as f64, KICK_ANGLE_SCALE as f64),
    ];
    let to_gunoff: [i32; 3] = [
        encode_fixed16(to.gunoffset[0] as f64, GUNOFFSET_SCALE as f64),
        encode_fixed16(to.gunoffset[1] as f64, GUNOFFSET_SCALE as f64),
        encode_fixed16(to.gunoffset[2] as f64, GUNOFFSET_SCALE as f64),
    ];
    let to_gunang: [i32; 3] = [
        encode_fixed16(to.gunangles[0] as f64, GUNANGLE_SCALE as f64),
        encode_fixed16(to.gunangles[1] as f64, GUNANGLE_SCALE as f64),
        encode_fixed16(to.gunangles[2] as f64, GUNANGLE_SCALE as f64),
    ];
    if flags & PS_M_TYPE != 0 {
        msg_write_byte(buf, to.pmove.pm_type)?;
    }
    if flags & PS_M_ORIGIN != 0 {
        msg_write_float(buf, to.pmove.origin_f[0])?;
        msg_write_float(buf, to.pmove.origin_f[1])?;
    }
    if extraflags & EPS_M_ORIGIN2 != 0 {
        msg_write_float(buf, to.pmove.origin_f[2])?;
    }
    if flags & PS_M_VELOCITY != 0 {
        msg_write_float(buf, to.pmove.velocity_f[0])?;
        msg_write_float(buf, to.pmove.velocity_f[1])?;
    }
    if extraflags & EPS_M_VELOCITY2 != 0 {
        msg_write_float(buf, to.pmove.velocity_f[2])?;
    }
    if flags & PS_M_TIME != 0 {
        msg_write_short(buf, to.pmove.pm_time)?;
    }
    if flags & PS_M_FLAGS != 0 {
        msg_write_short(buf, to.pmove.pm_flags)?;
    }
    if flags & PS_M_GRAVITY != 0 {
        msg_write_short(buf, to.pmove.gravity)?;
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        msg_write_short(buf, to.pmove.delta_angles[0] as i32)?;
        msg_write_short(buf, to.pmove.delta_angles[1] as i32)?;
        msg_write_short(buf, to.pmove.delta_angles[2] as i32)?;
    }
    if flags & PS_VIEWOFFSET != 0 {
        msg_write_short(buf, to_offset[0])?;
        msg_write_short(buf, to_offset[1])?;
        msg_write_short(buf, to_offset[2])?;
    }
    if flags & PS_VIEWANGLES != 0 {
        msg_write_short(buf, to_view[0])?;
        msg_write_short(buf, to_view[1])?;
    }
    if extraflags & EPS_VIEWANGLE2 != 0 {
        msg_write_short(buf, to_view[2])?;
    }
    if flags & PS_KICKANGLES != 0 {
        msg_write_short(buf, to_kick[0])?;
        msg_write_short(buf, to_kick[1])?;
        msg_write_short(buf, to_kick[2])?;
    }
    if flags & PS_WEAPONINDEX != 0 {
        let gun_index_and_skin =
            (to.gunindex as u32 & 0xffff) | (((to.gunskin as u32) << Q2PRO_GUNINDEX_BITS) & 0xffff);
        msg_write_short(buf, gun_index_and_skin as i32)?;
    }
    if flags & PS_WEAPONFRAME != 0 {
        msg_write_short(buf, to.gunframe)?;
    }
    if extraflags & EPS_GUNOFFSET != 0 {
        msg_write_short(buf, to_gunoff[0])?;
        msg_write_short(buf, to_gunoff[1])?;
        msg_write_short(buf, to_gunoff[2])?;
    }
    if extraflags & EPS_GUNANGLES != 0 {
        msg_write_short(buf, to_gunang[0])?;
        msg_write_short(buf, to_gunang[1])?;
        msg_write_short(buf, to_gunang[2])?;
    }
    if flags & PS_BLEND != 0 {
        let mut blend_bits: i32 = 0;
        let mut damage_blend_bits: i32 = 0;
        for i in 0..4 {
            if byte_color(to.blend[i]) != byte_color(from.blend[i]) {
                blend_bits |= 1 << i;
            }
            if byte_color(to.damage_blend[i]) != byte_color(from.damage_blend[i]) {
                damage_blend_bits |= 1 << i;
            }
        }
        msg_write_byte(buf, (blend_bits & 0xf) | ((damage_blend_bits & 0xf) << 4))?;
        for i in 0..4 {
            if blend_bits & (1 << i) != 0 {
                msg_write_byte(buf, byte_color(to.blend[i]))?;
            }
        }
        for i in 0..4 {
            if damage_blend_bits & (1 << i) != 0 {
                msg_write_byte(buf, byte_color(to.damage_blend[i]))?;
            }
        }
    }
    if flags & PS_FOV != 0 {
        msg_write_byte(buf, to.fov)?;
    }
    if flags & PS_RDFLAGS != 0 {
        msg_write_byte(buf, to.rdflags)?;
    }
    if extraflags & EPS_STATS != 0 {
        let mut statbits: u64 = 0;
        for i in 0..to.stats.len() {
            if to.stats[i] != from.stats[i] {
                statbits |= 1u64 << i;
            }
        }
        msg_write_long64(buf, statbits as i64)?;
        for i in 0..to.stats.len() {
            if statbits & (1u64 << i) != 0 {
                msg_write_short(buf, to.stats[i] as i32)?;
            }
        }
    }
    if extraflags & EPS_GUNRATE != 0 {
        msg_write_byte(buf, to.gunrate)?;
    }
    if flags & PS_RR_VIEWHEIGHT != 0 {
        msg_write_byte(buf, to.pmove.viewheight)?;
    }
    Ok(())
}

/// `writePlayerStateDelta` (q2repro): `svc_playerinfo` + flags + body.
pub fn write_player_state_delta(
    buf: &mut Q2SzBuf,
    from: &Q2PlayerState,
    to: &Q2PlayerState,
) -> Result<(), ComError> {
    let delta = encode_player_state_delta(from, to);
    msg_write_byte(buf, SVC_PLAYERINFO)?;
    msg_write_short(buf, delta.flags)?;
    msg_write_byte(buf, delta.extraflags)?;
    write_player_state_body(buf, from, to, delta)
}

/// `readPlayerStateFields` (q2repro): copy `from` then apply flagged fields.
pub fn read_player_state_fields(
    buf: &mut Q2SzBuf,
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    flags: i32,
    extraflags: i32,
) {
    *to = from.clone();
    if flags & PS_M_TYPE != 0 {
        to.pmove.pm_type = msg_read_byte(buf);
    }
    let mut origin_x = to.pmove.origin_f[0];
    let mut origin_y = to.pmove.origin_f[1];
    let mut origin_z = to.pmove.origin_f[2];
    if flags & PS_M_ORIGIN != 0 {
        origin_x = msg_read_float(buf);
        origin_y = msg_read_float(buf);
    }
    if extraflags & EPS_M_ORIGIN2 != 0 {
        origin_z = msg_read_float(buf);
    }
    if flags & PS_M_ORIGIN != 0 || extraflags & EPS_M_ORIGIN2 != 0 {
        to.pmove.origin_f = [origin_x, origin_y, origin_z];
        to.pmove.origin = [
            pm_float_to_short(origin_x),
            pm_float_to_short(origin_y),
            pm_float_to_short(origin_z),
        ];
    }
    let mut vel_x = to.pmove.velocity_f[0];
    let mut vel_y = to.pmove.velocity_f[1];
    let mut vel_z = to.pmove.velocity_f[2];
    if flags & PS_M_VELOCITY != 0 {
        vel_x = msg_read_float(buf);
        vel_y = msg_read_float(buf);
    }
    if extraflags & EPS_M_VELOCITY2 != 0 {
        vel_z = msg_read_float(buf);
    }
    if flags & PS_M_VELOCITY != 0 || extraflags & EPS_M_VELOCITY2 != 0 {
        to.pmove.velocity_f = [vel_x, vel_y, vel_z];
        to.pmove.velocity = [
            pm_float_to_short(vel_x),
            pm_float_to_short(vel_y),
            pm_float_to_short(vel_z),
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
            msg_read_short(buf) as f32 / VIEWOFFSET_SCALE as f32,
            msg_read_short(buf) as f32 / VIEWOFFSET_SCALE as f32,
            msg_read_short(buf) as f32 / VIEWOFFSET_SCALE as f32,
        ];
    }
    if flags & PS_VIEWANGLES != 0 {
        to.viewangles[0] = short2angle(msg_read_short(buf)) as f32;
        to.viewangles[1] = short2angle(msg_read_short(buf)) as f32;
    }
    if extraflags & EPS_VIEWANGLE2 != 0 {
        to.viewangles[2] = short2angle(msg_read_short(buf)) as f32;
    }
    if flags & PS_KICKANGLES != 0 {
        to.kick_angles = [
            msg_read_short(buf) as f32 / KICK_ANGLE_SCALE as f32,
            msg_read_short(buf) as f32 / KICK_ANGLE_SCALE as f32,
            msg_read_short(buf) as f32 / KICK_ANGLE_SCALE as f32,
        ];
    }
    if flags & PS_WEAPONINDEX != 0 {
        let gun_index_and_skin = msg_read_word(buf) as u32;
        to.gunindex = (gun_index_and_skin & Q2PRO_GUNINDEX_MASK as u32) as i32;
        to.gunskin = (gun_index_and_skin >> Q2PRO_GUNINDEX_BITS) as i32;
    }
    if flags & PS_WEAPONFRAME != 0 {
        to.gunframe = msg_read_word(buf);
    }
    if extraflags & EPS_GUNOFFSET != 0 {
        to.gunoffset = [
            msg_read_short(buf) as f32 / GUNOFFSET_SCALE as f32,
            msg_read_short(buf) as f32 / GUNOFFSET_SCALE as f32,
            msg_read_short(buf) as f32 / GUNOFFSET_SCALE as f32,
        ];
    }
    if extraflags & EPS_GUNANGLES != 0 {
        to.gunangles = [
            msg_read_short(buf) as f32 / GUNANGLE_SCALE as f32,
            msg_read_short(buf) as f32 / GUNANGLE_SCALE as f32,
            msg_read_short(buf) as f32 / GUNANGLE_SCALE as f32,
        ];
    }
    if flags & PS_BLEND != 0 {
        let blend_bits = msg_read_byte(buf);
        for i in 0..4 {
            if blend_bits & (1 << i) != 0 {
                to.blend[i] = msg_read_byte(buf) as f32 / 255.0;
            }
            if blend_bits & (1 << (i + 4)) != 0 {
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
    if extraflags & EPS_GUNRATE != 0 {
        to.gunrate = msg_read_byte(buf);
    }
    if flags & PS_RR_VIEWHEIGHT != 0 {
        to.pmove.viewheight = msg_read_char(buf);
    }
}

/// `readPlayerStateDelta` (q2repro): flags word + extraflags byte + fields.
pub fn read_player_state_delta(buf: &mut Q2SzBuf, from: &Q2PlayerState, to: &mut Q2PlayerState) {
    let flags = msg_read_word(buf);
    let extraflags = msg_read_byte(buf);
    read_player_state_fields(buf, from, to, flags, extraflags);
}

/// `writeDeltaUsercmd` (q2repro): upmove changes are rejected on the
/// non-batched wire; use batched movement for upmove.
pub fn write_delta_usercmd(
    buf: &mut Q2SzBuf,
    from: &Q2Usercmd,
    cmd: &Q2Usercmd,
) -> Result<(), ComError> {
    if cmd.upmove != from.upmove {
        return Err(ComError::new(
            ERR_DROP,
            "q2repro (1038) non-batched clc_move cannot encode upmove changes; use batched movement".to_string(),
        ));
    }
    crate::q2_message::msg_write_delta_usercmd(buf, from, cmd)
}

/// `readDeltaUsercmd` (q2repro): the reserved `CM_UP` bit rejects.
pub fn read_delta_usercmd(buf: &mut Q2SzBuf, from: &Q2Usercmd) -> Result<Q2Usercmd, ComError> {
    let bits = buf.data.get(buf.readcount).copied().unwrap_or(0) as i32;
    if bits & CM_UP != 0 {
        return Err(ComError::new(
            ERR_DROP,
            "q2repro (1038) non-batched movement has reserved CM_UP bit".to_string(),
        ));
    }
    Ok(crate::q2_message::msg_read_delta_usercmd(buf, from))
}

/// `ClcBatchMoveError` (`clc_batch_move.ts`): batch-move bitstream
/// failure whose `Error.message` is the failure text and whose
/// `Error.name` is `"ClcBatchMoveError"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClcBatchMoveError {
    pub message: String,
}

impl ClcBatchMoveError {
    /// `Error.name` in TS (`"ClcBatchMoveError"`).
    pub const NAME: &'static str = "ClcBatchMoveError";

    pub fn new(message: String) -> Self {
        Self { message }
    }
}

impl std::fmt::Display for ClcBatchMoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ClcBatchMoveError {}

/// LSB-first bit reader over a `Q2SzBuf` (`BitReader` in
/// `clc_batch_move.ts`).
pub struct BitReader<'a> {
    buf: &'a mut Q2SzBuf,
    bitbuf: u32,
    left: u32,
}

impl<'a> BitReader<'a> {
    pub fn new(buf: &'a mut Q2SzBuf) -> Self {
        Self {
            buf,
            bitbuf: 0,
            left: 0,
        }
    }

    fn fill(&mut self, bits: u32) -> Result<(), ClcBatchMoveError> {
        while self.left < bits {
            let byte = msg_read_byte(self.buf);
            if byte < 0 {
                return Err(ClcBatchMoveError::new(
                    "clc batch move: truncated message (bitreader ran past end of buffer)"
                        .to_string(),
                ));
            }
            self.bitbuf |= (byte as u32) << self.left;
            self.left += 8;
        }
        Ok(())
    }

    /// `readUnsigned`.
    pub fn read_unsigned(&mut self, bits: u32) -> Result<u32, ClcBatchMoveError> {
        self.fill(bits)?;
        let value = self.bitbuf & ((1u32 << bits) - 1);
        self.bitbuf >>= bits;
        self.left -= bits;
        Ok(value)
    }

    /// `readSigned`.
    pub fn read_signed(&mut self, bits: u32) -> Result<i32, ClcBatchMoveError> {
        let value = self.read_unsigned(bits)? as i32;
        let sign_bit = 1i32 << (bits - 1);
        Ok((value ^ sign_bit) - sign_bit)
    }
}

/// `readBatchMoveAngleComponent`.
pub fn read_batch_move_angle_component(
    br: &mut BitReader,
    prev_angle: i32,
) -> Result<i32, ClcBatchMoveError> {
    if br.read_unsigned(1)? != 0 {
        Ok(prev_angle + br.read_signed(8)?)
    } else {
        br.read_signed(16)
    }
}

/// LSB-first bit writer over a `Q2SzBuf` (`BitWriter`).
pub struct BitWriter<'a> {
    buf: &'a mut Q2SzBuf,
    bitbuf: u32,
    left: u32,
}

impl<'a> BitWriter<'a> {
    pub fn new(buf: &'a mut Q2SzBuf) -> Self {
        Self {
            buf,
            bitbuf: 0,
            left: 0,
        }
    }

    /// `writeUnsigned`.
    pub fn write_unsigned(&mut self, value: u32, bits: u32) -> Result<(), ComError> {
        self.bitbuf |= (value & ((1u32 << bits) - 1)) << self.left;
        self.left += bits;
        while self.left >= 8 {
            msg_write_byte(self.buf, (self.bitbuf & 0xff) as i32)?;
            self.bitbuf >>= 8;
            self.left -= 8;
        }
        Ok(())
    }

    /// `writeSigned`.
    pub fn write_signed(&mut self, value: i32, bits: u32) -> Result<(), ComError> {
        self.write_unsigned((value as u32) & ((1u32 << bits) - 1), bits)
    }

    /// `flush`.
    pub fn flush(&mut self) -> Result<(), ComError> {
        if self.left > 0 {
            msg_write_byte(self.buf, (self.bitbuf & 0xff) as i32)?;
            self.bitbuf = 0;
            self.left = 0;
        }
        Ok(())
    }
}

/// One batch-move frame (`ClcBatchMoveFrameT`).
#[derive(Clone, Debug, PartialEq)]
pub struct BatchMoveFrame {
    pub cmds: Vec<Q2Usercmd>,
}

/// Batched move payload (`ClcBatchMoveT`).
#[derive(Clone, Debug, PartialEq)]
pub struct BatchMove {
    pub lastframe: i32,
    pub num_dups: i32,
    pub frames: Vec<BatchMoveFrame>,
}

/// `seedFromPrev`.
pub fn seed_from_prev(prev: Option<&Q2Usercmd>) -> Q2Usercmd {
    let mut cmd = Q2Usercmd::default();
    if let Some(prev) = prev {
        cmd.angles = prev.angles;
        cmd.forwardmove = prev.forwardmove;
        cmd.sidemove = prev.sidemove;
        cmd.upmove = prev.upmove;
        cmd.buttons = prev.buttons;
        cmd.impulse = prev.impulse;
        cmd.msec = prev.msec;
        cmd.lightlevel = prev.lightlevel;
    }
    cmd
}

/// `decodeQ2ReproBatchCmd` (1038, and the classic-fields variant).
pub fn decode_batch_cmd(
    br: &mut BitReader,
    prev: Option<&Q2Usercmd>,
    classic_fields: bool,
) -> Result<Q2Usercmd, ClcBatchMoveError> {
    let mut cmd = seed_from_prev(prev);
    if br.read_unsigned(1)? == 0 {
        return Ok(cmd);
    }
    let bits = br.read_unsigned(8)? as i32;
    if bits & CM_ANGLE1 != 0 {
        cmd.angles[0] =
            read_batch_move_angle_component(br, prev.map(|p| p.angles[0] as i32).unwrap_or(0))?
                as i16;
    }
    if bits & CM_ANGLE2 != 0 {
        cmd.angles[1] =
            read_batch_move_angle_component(br, prev.map(|p| p.angles[1] as i32).unwrap_or(0))?
                as i16;
    }
    if bits & CM_ANGLE3 != 0 {
        cmd.angles[2] = br.read_signed(16)? as i16;
    }
    if bits & CM_FORWARD != 0 {
        cmd.forwardmove = br.read_signed(10)?;
    }
    if bits & CM_SIDE != 0 {
        cmd.sidemove = br.read_signed(10)?;
    }
    if bits & CM_UP != 0 {
        if !classic_fields {
            return Err(ClcBatchMoveError::new(
                "clc_q2pro_move_batched (1038): CM_UP bit set -- q2repro's own decoder rejects this".to_string(),
            ));
        }
        cmd.upmove = br.read_signed(10)?;
    }
    if bits & CM_BUTTONS != 0 {
        cmd.buttons = br.read_unsigned(8)? as i32;
    }
    if bits & CM_IMPULSE != 0 {
        cmd.msec = br.read_unsigned(8)? as i32;
    } else {
        cmd.msec = prev.map(|p| p.msec).unwrap_or(0);
    }
    Ok(cmd)
}

/// `encodeQ2ReproBatchCmd`.
pub fn encode_batch_cmd(
    bw: &mut BitWriter,
    cmd: &Q2Usercmd,
    prev: Option<&Q2Usercmd>,
    classic_fields: bool,
) -> Result<(), ComError> {
    bw.write_unsigned(1, 1)?;
    let mut bits: i32 = CM_IMPULSE;
    let p0 = prev.map(|p| p.angles[0] as i32).unwrap_or(0);
    let p1 = prev.map(|p| p.angles[1] as i32).unwrap_or(0);
    let p2 = prev.map(|p| p.angles[2] as i32).unwrap_or(0);
    if cmd.angles[0] as i32 != p0 {
        bits |= CM_ANGLE1;
    }
    if cmd.angles[1] as i32 != p1 {
        bits |= CM_ANGLE2;
    }
    if cmd.angles[2] as i32 != p2 {
        bits |= CM_ANGLE3;
    }
    if cmd.forwardmove != prev.map(|p| p.forwardmove).unwrap_or(0) {
        bits |= CM_FORWARD;
    }
    if cmd.sidemove != prev.map(|p| p.sidemove).unwrap_or(0) {
        bits |= CM_SIDE;
    }
    if classic_fields && cmd.upmove != prev.map(|p| p.upmove).unwrap_or(0) {
        bits |= CM_UP;
    }
    if cmd.buttons != prev.map(|p| p.buttons).unwrap_or(0) {
        bits |= CM_BUTTONS;
    }
    bw.write_unsigned(bits as u32, 8)?;
    if bits & CM_ANGLE1 != 0 {
        bw.write_unsigned(0, 1)?;
        bw.write_signed(cmd.angles[0] as i32, 16)?;
    }
    if bits & CM_ANGLE2 != 0 {
        bw.write_unsigned(0, 1)?;
        bw.write_signed(cmd.angles[1] as i32, 16)?;
    }
    if bits & CM_ANGLE3 != 0 {
        bw.write_signed(cmd.angles[2] as i32, 16)?;
    }
    if bits & CM_FORWARD != 0 {
        bw.write_signed(cmd.forwardmove.clamp(-512, 511), 10)?;
    }
    if bits & CM_SIDE != 0 {
        bw.write_signed(cmd.sidemove.clamp(-512, 511), 10)?;
    }
    if bits & CM_UP != 0 {
        bw.write_signed(cmd.upmove.clamp(-512, 511), 10)?;
    }
    if bits & CM_BUTTONS != 0 {
        bw.write_unsigned(cmd.buttons as u32, 8)?;
    }
    bw.write_unsigned(cmd.msec as u32, 8)
}

/// `writeBatchMoveFrames` + `makeWriteBatchMove`.
pub fn write_batch_move(
    buf: &mut Q2SzBuf,
    lastframe: Option<i32>,
    frames: &[BatchMoveFrame],
    classic_fields: bool,
) -> Result<(), ComError> {
    if let Some(lastframe) = lastframe {
        msg_write_long(buf, lastframe)?;
    }
    msg_write_byte(buf, (frames.len() as i32) - 1)?;
    let mut lightlevel: i32 = 0;
    if classic_fields {
        for frame in frames {
            for cmd in &frame.cmds {
                lightlevel = cmd.lightlevel;
            }
        }
    }
    msg_write_byte(buf, lightlevel & 0xff)?;
    let mut bw = BitWriter::new(buf);
    let mut prev: Option<Q2Usercmd> = None;
    for frame in frames {
        bw.write_unsigned(frame.cmds.len() as u32, 5)?;
        for cmd in &frame.cmds {
            encode_batch_cmd(&mut bw, cmd, prev.as_ref(), classic_fields)?;
            prev = Some(cmd.clone());
        }
    }
    bw.flush()
}

/// `readBatchMoveFrames` + `makeReadBatchMove`.
pub fn read_batch_move(
    buf: &mut Q2SzBuf,
    nodelta: bool,
    classic_fields: bool,
) -> Result<BatchMove, ClcBatchMoveError> {
    let lastframe = if nodelta { -1 } else { msg_read_long(buf) };
    let num_dups = msg_read_byte(buf);
    if num_dups < 0 {
        return Err(ClcBatchMoveError::new(
            "clc_q2pro_move_batched (1038): truncated message (num_dups)".to_string(),
        ));
    }
    if (num_dups as usize) >= MAX_CLC_BATCH_MOVE_FRAMES - 1 {
        return Err(ClcBatchMoveError::new(
            "clc_q2pro_move_batched (1038): num_dups out of range".to_string(),
        ));
    }
    let lightlevel = msg_read_byte(buf);
    if lightlevel < 0 {
        return Err(ClcBatchMoveError::new(
            "clc_q2pro_move_batched (1038): truncated message (lightlevel)".to_string(),
        ));
    }
    let mut br = BitReader::new(buf);
    let mut frames = Vec::new();
    let mut prev: Option<Q2Usercmd> = None;
    for _ in 0..=(num_dups as usize) {
        let num_cmds = br.read_unsigned(5)? as usize;
        let mut cmds = Vec::new();
        for _ in 0..num_cmds {
            let cmd = decode_batch_cmd(&mut br, prev.as_ref(), classic_fields)?;
            cmds.push(cmd.clone());
            prev = Some(cmd);
        }
        frames.push(BatchMoveFrame { cmds });
    }
    if classic_fields {
        for frame in &mut frames {
            for cmd in &mut frame.cmds {
                cmd.lightlevel = lightlevel;
            }
        }
    }
    Ok(BatchMove {
        lastframe,
        num_dups,
        frames,
    })
}

/// `ServerDataParamsT` subset for the rerelease wire.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseServerDataParams {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i32,
    pub levelname: String,
    pub protocol_revision: i32,
    pub server_state: i32,
    pub wire_flags: i32,
    pub server_fps: i32,
}

/// `ServerDataReadResultT` subset for the rerelease wire.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseServerData {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i32,
    pub levelname: String,
    pub protocol_revision: i32,
    pub server_state: i32,
    pub wire_flags: i32,
    pub server_fps: i32,
}

fn write_server_data_as(
    buf: &mut Q2SzBuf,
    protocol: i32,
    params: &RereleaseServerDataParams,
) -> Result<(), ComError> {
    msg_write_byte(buf, SVC_SERVERDATA)?;
    msg_write_long(buf, protocol)?;
    msg_write_long(buf, params.servercount)?;
    msg_write_byte(buf, if params.attractloop { 1 } else { 0 })?;
    msg_write_string(buf, Some(&params.gamedir))?;
    msg_write_short(buf, params.clientnum)?;
    msg_write_string(buf, Some(&params.levelname))?;
    msg_write_short(buf, params.protocol_revision)?;
    msg_write_byte(buf, params.server_state & 0xff)?;
    msg_write_short(buf, params.wire_flags)?;
    msg_write_byte(buf, params.server_fps)
}

/// `writeServerData` (protocol 1038).
pub fn write_server_data(
    buf: &mut Q2SzBuf,
    params: &RereleaseServerDataParams,
) -> Result<(), ComError> {
    write_server_data_as(buf, PROTOCOL_VERSION_RERELEASE, params)
}

/// `writeServerDataClassic` (protocol 4038).
pub fn write_server_data_classic(
    buf: &mut Q2SzBuf,
    params: &RereleaseServerDataParams,
) -> Result<(), ComError> {
    write_server_data_as(buf, PROTOCOL_VERSION_RERELEASE_CLASSIC, params)
}

/// `readServerData` (q2repro).
pub fn read_server_data(buf: &mut Q2SzBuf) -> RereleaseServerData {
    RereleaseServerData {
        servercount: msg_read_long(buf),
        attractloop: msg_read_byte(buf) != 0,
        gamedir: msg_read_string(buf),
        clientnum: msg_read_short(buf),
        levelname: msg_read_string(buf),
        protocol_revision: msg_read_word(buf),
        server_state: msg_read_byte(buf),
        wire_flags: msg_read_word(buf),
        server_fps: msg_read_byte(buf),
    }
}

/// `encodeFrameFlags` / `decodeFrameFlags`.
pub fn encode_frame_flags(surpress_count: i32) -> i32 {
    if surpress_count != 0 {
        FF_SUPPRESSED
    } else {
        0
    }
}

/// `decodeFrameFlags`.
pub fn decode_frame_flags(frame_flags: i32) -> i32 {
    if frame_flags & FF_SUPPRESSED != 0 {
        1
    } else {
        0
    }
}

/// `writePacketEntitiesBegin` (no-op on the rerelease wire).
pub fn write_packet_entities_begin(_buf: &mut Q2SzBuf) {}

/// `readPacketEntitiesBegin` (no-op on the rerelease wire).
pub fn read_packet_entities_begin() {}

/// Frame header read result (`FrameHeaderT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHeader {
    pub serverframe: i32,
    pub deltaframe: i32,
    pub suppress_count: i32,
    pub areabytes: i32,
}

/// Stateful frame codec: `pendingFrameExtraflags` crosses the header
/// into `readFramePlayerstate`.
#[derive(Clone, Debug, Default)]
pub struct RereleaseFrameCodec {
    pub pending_extraflags: i32,
}

impl RereleaseFrameCodec {
    pub fn new() -> Self {
        Self {
            pending_extraflags: 0,
        }
    }

    /// `writeFrame` (q2repro): header, extended playerstate flags+body;
    /// entities follow through the caller's delta writes.
    pub fn write_frame(
        &mut self,
        buf: &mut Q2SzBuf,
        framenum: i32,
        lastframe: i32,
        suppress_count: i32,
        areabits: &[u8],
        ps_from: Option<&Q2PlayerState>,
        ps_to: &Q2PlayerState,
    ) -> Result<(), ComError> {
        msg_write_byte(buf, SVC_FRAME)?;
        let offset = if lastframe == -1 {
            31
        } else {
            framenum - lastframe
        };
        let encoded = (framenum & 0x07ffffff) | ((offset & 0x1f) << 27);
        msg_write_long(buf, encoded)?;
        msg_write_byte(buf, encode_frame_flags(suppress_count))?;
        let from_owned = ps_from.cloned().unwrap_or_default();
        let from = ps_from.unwrap_or(&from_owned);
        let enc = encode_player_state_delta(from, ps_to);
        self.pending_extraflags = enc.extraflags;
        msg_write_byte(buf, enc.extraflags)?;
        msg_write_byte(buf, areabits.len() as i32)?;
        crate::q2_message::sz_write(buf, areabits)?;
        msg_write_short(buf, enc.flags)?;
        write_player_state_body(buf, from, ps_to, enc)
    }

    /// `readFrameHeader` (q2repro).
    pub fn read_frame_header(&mut self, buf: &mut Q2SzBuf, areabits: &mut [u8]) -> FrameHeader {
        let encoded = msg_read_long(buf);
        let offset = ((encoded as u32) >> 27) as i32;
        let serverframe = encoded & 0x07ffffff;
        let deltaframe = if offset == 31 {
            -1
        } else {
            serverframe - offset
        };
        let frame_flags = msg_read_byte(buf) & 0x0f;
        self.pending_extraflags = msg_read_byte(buf);
        let len = msg_read_byte(buf);
        let bytes = msg_read_data(buf, len.max(0) as usize);
        let len = len.min(areabits.len() as i32);
        if len > 0 {
            areabits[..len as usize].copy_from_slice(&bytes[..len as usize]);
        }
        FrameHeader {
            serverframe,
            deltaframe,
            suppress_count: decode_frame_flags(frame_flags),
            areabytes: len,
        }
    }

    /// `readFramePlayerstate` (q2repro): flags word + pending extraflags.
    pub fn read_frame_playerstate(
        &self,
        buf: &mut Q2SzBuf,
        from: &Q2PlayerState,
        to: &mut Q2PlayerState,
    ) {
        let flags = msg_read_word(buf);
        read_player_state_fields(buf, from, to, flags, self.pending_extraflags);
    }
}

/// `readFog` (q2repro): rerelease fog payload; delegates to the shared
/// fog kernel in `q2_server_messages`.
pub fn read_fog(buf: &mut Q2SzBuf) -> Result<crate::q2_server_messages::SvcFogData, ComError> {
    crate::q2_server_messages::read_q2_fog(buf)
}

/// `readUserinfoDelta`.
pub fn read_userinfo_delta(buf: &mut Q2SzBuf) -> (String, String) {
    let name = msg_read_string(buf);
    let value = msg_read_string(buf);
    (name, value)
}

/// `writeUserinfoDelta`.
pub fn write_userinfo_delta(buf: &mut Q2SzBuf, name: &str, value: &str) -> Result<(), ComError> {
    msg_write_string(buf, Some(name))?;
    msg_write_string(buf, Some(value))
}

/// `readClientSetting`.
pub fn read_client_setting(buf: &mut Q2SzBuf) -> (i32, i32) {
    let index = msg_read_short(buf);
    let value = msg_read_short(buf);
    (index, value)
}

/// `writeClientSetting`.
pub fn write_client_setting(buf: &mut Q2SzBuf, index: i32, value: i32) -> Result<(), ComError> {
    msg_write_short(buf, index)?;
    msg_write_short(buf, value)
}

/// `U_KEX_EFFECTS64 = 1 << 29` (`codecs/kexdemo.ts`). Same bit position
/// as rerelease `U_MOREFX8`, but the KEX wire repurposes it: when set the
/// delta carries 64-bit effects as a low long plus an 8/16/32-bit hi word
/// that lands in `morefx`. The rerelease `read_delta_entity` decodes this
/// bit as a morefx byte; the two kernels are not interchangeable.
pub const U_KEX_EFFECTS64: i32 = 1 << 29;
/// `HI_KEX_OWNER` hi-word owner-present flag (`codecs/kexdemo.ts`).
pub const HI_KEX_OWNER: u32 = 4;
/// `HI_KEX_OLDFRAME` hi-word old-frame-present flag (`codecs/kexdemo.ts`).
pub const HI_KEX_OLDFRAME: u32 = 8;
/// `HI_KEX_INSTANCE = HI_MOREFX16` (`codecs/kexdemo.ts`): hi-word
/// instance-bits-present flag (a rerelease morefx-wide flag on the
/// rerelease wire).
pub const HI_KEX_INSTANCE: u32 = HI_MOREFX16;

/// KEX entity state (`EntityStateT` in `src/network/q2/state.ts`).
/// `q2pro_entity::EntityState` has no address for `owner`/`old_frame`/
/// `instance_bits`, so the KEX spawn-baseline blast decodes into this
/// shape.
#[derive(Clone, Debug, PartialEq)]
pub struct KexEntityState {
    pub number: i32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub old_origin: [f64; 3],
    pub modelindex: i32,
    pub modelindex2: i32,
    pub modelindex3: i32,
    pub modelindex4: i32,
    pub frame: i32,
    pub skinnum: i32,
    pub effects: i32,
    pub morefx: i32,
    pub renderfx: i32,
    pub solid: i32,
    pub sound: i32,
    pub event: i32,
    pub alpha: f64,
    pub scale: f64,
    pub loop_volume: f64,
    pub loop_attenuation: f64,
    pub instance_bits: i32,
    pub owner: i32,
    pub old_frame: i32,
}

impl Default for KexEntityState {
    fn default() -> Self {
        KexEntityState {
            number: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            old_origin: [0.0; 3],
            modelindex: 0,
            modelindex2: 0,
            modelindex3: 0,
            modelindex4: 0,
            frame: 0,
            skinnum: 0,
            effects: 0,
            morefx: 0,
            renderfx: 0,
            solid: 0,
            sound: 0,
            event: 0,
            alpha: 0.0,
            scale: 0.0,
            loop_volume: 0.0,
            loop_attenuation: 0.0,
            instance_bits: 0,
            owner: 0,
            old_frame: 0,
        }
    }
}

/// Stateful KEX entity codec (`createKexContext` in
/// `src/network/q2/codecs/kexdemo.ts`): the live server protocol plus the
/// `kexDemoEdictNonzeroSolid` history that selects the float vs short
/// origin encoding on the 2022 demo wire.
#[derive(Clone, Debug)]
pub struct KexEntityCodec {
    /// `kexServerProtocol`: `PROTOCOL_KEX` live, `PROTOCOL_KEX_DEMOS` for
    /// demos.
    pub protocol: i32,
    /// `kexDemoEdictNonzeroSolid`: entity number to whether its last
    /// `U_SOLID` read was nonzero.
    pub demo_edict_nonzero_solid: HashMap<i32, bool>,
}

impl KexEntityCodec {
    /// `createKexContext` initial state (`kexServerProtocol =
    /// PROTOCOL_KEX`).
    pub fn new() -> Self {
        KexEntityCodec {
            protocol: PROTOCOL_KEX,
            demo_edict_nonzero_solid: HashMap::new(),
        }
    }

    /// `setKexProtocol`.
    pub fn set_protocol(&mut self, protocol: i32) {
        self.protocol = protocol;
    }

    /// `isKexDemoProtocol`.
    pub fn is_demo_protocol(&self) -> bool {
        self.protocol == PROTOCOL_KEX_DEMOS
    }

    /// `readDeltaEntity` (kexdemo): copy `from` then apply the flagged
    /// fields. Unlike the rerelease kernel, KEX angles are always floats,
    /// effects split 64-bit on `U_KEX_EFFECTS64`, and origins switch
    /// between floats and `COORD_SHORT_SCALE` shorts on the demo wire.
    pub fn read_delta_entity(
        &mut self,
        buf: &mut Q2SzBuf,
        from: &KexEntityState,
        to: &mut KexEntityState,
        number: i32,
        bits: u64,
    ) {
        *to = from.clone();
        to.number = number;
        let model16 = bits & U_MODEL16 as u64 != 0;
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
        if bits & U_FRAME8 as u64 != 0 {
            to.frame = msg_read_byte(buf);
        } else if bits & U_FRAME16 as u64 != 0 {
            to.frame = msg_read_word(buf);
        }
        if bits & (U_SKIN8 | U_SKIN16) as u64 == (U_SKIN8 | U_SKIN16) as u64 {
            to.skinnum = msg_read_long(buf);
        } else if bits & U_SKIN16 as u64 != 0 {
            to.skinnum = msg_read_word(buf);
        } else if bits & U_SKIN8 as u64 != 0 {
            to.skinnum = msg_read_byte(buf);
        }
        let mut low_effects: u32 = 0;
        if bits & U_KEX_EFFECTS64 as u64 != 0 {
            low_effects = msg_read_long(buf) as u32;
        }
        let mut effects32: u32 = 0;
        if bits & (U_EFFECTS8 | U_EFFECTS16) as u64 == (U_EFFECTS8 | U_EFFECTS16) as u64 {
            effects32 = msg_read_long(buf) as u32;
        } else if bits & U_EFFECTS16 as u64 != 0 {
            effects32 = msg_read_word(buf) as u32;
        } else if bits & U_EFFECTS8 as u64 != 0 {
            effects32 = msg_read_byte(buf) as u32;
        }
        if bits & ((U_KEX_EFFECTS64 | U_EFFECTS8 | U_EFFECTS16) as u64) != 0 {
            if bits & U_KEX_EFFECTS64 as u64 != 0 {
                to.effects = low_effects as i32;
                to.morefx = effects32 as i32;
            } else {
                to.effects = effects32 as i32;
                to.morefx = 0;
            }
        }
        if bits & (U_RENDERFX8 | U_RENDERFX16) as u64 == (U_RENDERFX8 | U_RENDERFX16) as u64 {
            to.renderfx = msg_read_long(buf);
        } else if bits & U_RENDERFX16 as u64 != 0 {
            to.renderfx = msg_read_word(buf);
        } else if bits & U_RENDERFX8 as u64 != 0 {
            to.renderfx = msg_read_byte(buf);
        }
        let nonzero_solid = if bits & U_SOLID as u64 != 0 {
            to.solid = msg_read_long(buf);
            let nonzero = to.solid != 0;
            self.demo_edict_nonzero_solid.insert(number, nonzero);
            nonzero
        } else {
            self.demo_edict_nonzero_solid
                .get(&number)
                .copied()
                .unwrap_or(false)
        };
        let high_precision_origin = self.protocol != PROTOCOL_KEX_DEMOS || nonzero_solid;
        if high_precision_origin {
            if bits & U_ORIGIN1 as u64 != 0 {
                to.origin[0] = msg_read_float(buf) as f64;
            }
            if bits & U_ORIGIN2 as u64 != 0 {
                to.origin[1] = msg_read_float(buf) as f64;
            }
            if bits & U_ORIGIN3 as u64 != 0 {
                to.origin[2] = msg_read_float(buf) as f64;
            }
            if bits & U_OLDORIGIN as u64 != 0 {
                to.old_origin[0] = msg_read_float(buf) as f64;
                to.old_origin[1] = msg_read_float(buf) as f64;
                to.old_origin[2] = msg_read_float(buf) as f64;
            }
        } else {
            if bits & U_ORIGIN1 as u64 != 0 {
                to.origin[0] = msg_read_short(buf) as f64 * COORD_SHORT_SCALE;
            }
            if bits & U_ORIGIN2 as u64 != 0 {
                to.origin[1] = msg_read_short(buf) as f64 * COORD_SHORT_SCALE;
            }
            if bits & U_ORIGIN3 as u64 != 0 {
                to.origin[2] = msg_read_short(buf) as f64 * COORD_SHORT_SCALE;
            }
            if bits & U_OLDORIGIN as u64 != 0 {
                to.old_origin[0] = msg_read_short(buf) as f64 * COORD_SHORT_SCALE;
                to.old_origin[1] = msg_read_short(buf) as f64 * COORD_SHORT_SCALE;
                to.old_origin[2] = msg_read_short(buf) as f64 * COORD_SHORT_SCALE;
            }
        }
        if bits & U_ANGLE1 as u64 != 0 {
            to.angles[0] = msg_read_float(buf) as f64;
        }
        if bits & U_ANGLE2 as u64 != 0 {
            to.angles[1] = msg_read_float(buf) as f64;
        }
        if bits & U_ANGLE3 as u64 != 0 {
            to.angles[2] = msg_read_float(buf) as f64;
        }
        if bits & U_SOUND as u64 != 0 {
            let sound_word = msg_read_word(buf);
            to.sound = sound_word & 0x3fff;
            if sound_word & SOUND_FLAG_VOLUME != 0 {
                to.loop_volume = decode_loop_volume(msg_read_byte(buf));
            }
            if sound_word & SOUND_FLAG_ATTENUATION != 0 {
                to.loop_attenuation = decode_loop_attenuation(msg_read_byte(buf));
            }
        }
        if bits & U_EVENT as u64 != 0 {
            to.event = msg_read_byte(buf);
        } else {
            to.event = 0;
        }
        if bits & U_ALPHA as u64 != 0 {
            to.alpha = decode_alpha(msg_read_byte(buf));
        }
        if bits_has_hi(bits, HI_SCALE) {
            to.scale = decode_scale(msg_read_byte(buf));
        }
        if bits_has_hi(bits, HI_KEX_INSTANCE) {
            to.instance_bits = msg_read_byte(buf);
        }
        if bits_has_hi(bits, HI_KEX_OWNER) {
            to.owner = msg_read_word(buf);
        }
        if bits_has_hi(bits, HI_KEX_OLDFRAME) {
            to.old_frame = msg_read_word(buf);
        }
    }
}

impl Default for KexEntityCodec {
    fn default() -> Self {
        Self::new()
    }
}

/// One spawn-baseline blast row (`{entnum, state}` in
/// `readSpawnbaselineblastKex`).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnBaselineBlastItem {
    pub entnum: i32,
    pub state: KexEntityState,
}

/// zlib-decompress (RFC 1950) bounded by the expected uncompressed
/// length, like `inflateSync`'s `maxOutputLength` in `inflateInternal`.
fn kex_zlib_inflate(compressed: &[u8], uncompressed_len: usize) -> Result<Vec<u8>, ComError> {
    use std::io::Read as _;
    let decoder = flate2::read::ZlibDecoder::new(compressed);
    let mut inflated = Vec::new();
    let mut limited = decoder.take(uncompressed_len as u64 + 1);
    limited
        .read_to_end(&mut inflated)
        .map_err(|e| ComError::new(ERR_DROP, format!("kexdemo: zlib inflate failed: {e}")))?;
    if inflated.len() != uncompressed_len {
        return Err(ComError::new(
            ERR_DROP,
            "kexdemo: zlib inflate failed: length mismatch".to_string(),
        ));
    }
    Ok(inflated)
}

/// `readSpawnbaselineblastKex` (`createKexContext` in
/// `src/network/q2/codecs/kexdemo.ts`): two `MSG_ReadWord` lengths, a
/// zlib blob, then `(entity bits, KEX delta)` rows decoded from empty
/// state. The TS implementation swaps the shared `net_message` onto the
/// inflated payload; this port decodes a separate buffer instead, so the
/// caller's buffer stays positioned after the compressed blob.
pub fn read_spawnbaselineblast_kex(
    buf: &mut Q2SzBuf,
    codec: &mut KexEntityCodec,
) -> Result<Vec<SpawnBaselineBlastItem>, ComError> {
    let compressed_len_word = msg_read_word(buf);
    let uncompressed_len_word = msg_read_word(buf);
    if compressed_len_word < 0 || uncompressed_len_word < 0 {
        return Err(ComError::new(
            ERR_DROP,
            "kexdemo: zlib inflate failed: truncated blast header".to_string(),
        ));
    }
    let compressed = msg_read_data(buf, compressed_len_word as usize);
    let inflated = kex_zlib_inflate(&compressed, uncompressed_len_word as usize)?;
    let mut inner = load_message(inflated);
    let empty_state = KexEntityState::default();
    let mut results = Vec::new();
    while inner.readcount < inner.cursize {
        let (number, bits) = read_entity_bits_wide(&mut inner);
        let mut state = KexEntityState::default();
        codec.read_delta_entity(&mut inner, &empty_state, &mut state, number, bits);
        state.number = number;
        results.push(SpawnBaselineBlastItem {
            entnum: number,
            state,
        });
    }
    Ok(results)
}
