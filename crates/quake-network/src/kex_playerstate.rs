// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX playerstate reader.
//! Port of `readKexFlags` and
//! `readKexPlayerStateFields` in
//! `src/network/q2/codecs/kexdemo.ts`, over the MVD
//! playerstate shape extended in phase 1089.

use crate::coord::MessageReader;
use crate::kex_usercmd::angle2short;

/// PS_ flag bits (wire order from the rerelease reader;
/// the pmove extras are unused here and kept for clarity).
pub const PS_M_TYPE: i32 = 1 << 0;
pub const PS_M_ORIGIN: i32 = 1 << 1;
pub const PS_M_VELOCITY: i32 = 1 << 2;
pub const PS_M_TIME: i32 = 1 << 3;
pub const PS_M_FLAGS: i32 = 1 << 4;
pub const PS_M_GRAVITY: i32 = 1 << 5;
pub const PS_M_DELTA_ANGLES: i32 = 1 << 6;
pub const PS_VIEWOFFSET: i32 = 1 << 7;
pub const PS_VIEWANGLES: i32 = 1 << 8;
pub const PS_KICKANGLES: i32 = 1 << 9;
pub const PS_BLEND: i32 = 1 << 10;
pub const PS_FOV: i32 = 1 << 11;
pub const PS_WEAPONINDEX: i32 = 1 << 12;
pub const PS_WEAPONFRAME: i32 = 1 << 13;
pub const PS_RDFLAGS: i32 = 1 << 14;
pub const PS_MOREBITS: i32 = 1 << 15;
pub const PS_KEX_DAMAGE_BLEND: i32 = 1 << 16;
pub const PS_KEX_TEAM_ID: i32 = 1 << 17;

/// `readKexFlags`.
pub fn read_kex_flags(reader: &mut MessageReader<'_>) -> u32 {
    let mut flags = reader.short() as u32 as u64 & 0xffff;
    if flags & PS_MOREBITS as u64 != 0 {
        flags |= (reader.short() as u32 as u64 & 0xffff) << 16;
    }
    flags as u32
}

/// `pmFloatToShort`.
pub fn pm_float_to_short(x: f64) -> i32 {
    (x * 8.0).trunc() as i32
}

// Forward the MVD playerstate writer's reader struct:
use crate::mvd::PlayerState;

/// `readKexPlayerStateFields`.
pub fn read_kex_playerstate_fields(
    reader: &mut MessageReader<'_>,
    from: &PlayerState,
    to: &mut PlayerState,
    flags: i32,
) {
    *to = from.clone();
    if flags & PS_M_TYPE != 0 {
        to.pm_type = reader.byte() as i32;
    }
    if flags & PS_M_ORIGIN != 0 {
        for i in 0..3 {
            let value = reader.float() as f64;
            to.origin[i] = pm_float_to_short(value);
        }
    }
    if flags & PS_M_VELOCITY != 0 {
        for i in 0..3 {
            to.velocity[i] = pm_float_to_short(reader.float() as f64);
        }
    }
    if flags & PS_M_TIME != 0 {
        to.pm_time = reader.short() as u32 as i32 & 0xffff;
    }
    if flags & PS_M_FLAGS != 0 {
        to.pm_flags = reader.short() as u32 as i32 & 0xffff;
    }
    if flags & PS_M_GRAVITY != 0 {
        to.gravity = reader.short() as i32;
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        let _ = angle2short(0.0);
        for i in 0..3 {
            to.viewangles[i] = reader.float() as f64;
        }
    }
    if flags & PS_VIEWOFFSET != 0 {
        for i in 0..3 {
            to.viewoffset[i] = reader.short() as f64 / 16.0;
        }
        to.viewheight = reader.char() as i32;
    }
    if flags & PS_VIEWANGLES != 0 {
        for i in 0..3 {
            to.viewangles[i] = reader.float() as f64;
        }
    }
    if flags & PS_KICKANGLES != 0 {
        for i in 0..3 {
            to.kick_angles[i] = reader.short() as f64 / 1024.0;
        }
    }
    if flags & PS_WEAPONINDEX != 0 {
        let word = reader.short() as u32 as u64 & 0xffff;
        to.gunindex = (word & 0x1fff) as i32;
        to.gunskin = ((word >> 13) & 0x7) as i32;
    }
    if flags & PS_WEAPONFRAME != 0 {
        let gunbits = reader.short() as u32 as u64 & 0xffff;
        to.gunframe = (gunbits & 0x1ff) as i32;
        let gunbits = gunbits >> 9;
        if gunbits & 1 != 0 {
            to.gunoffset[0] = reader.float() as f64;
        }
        if gunbits & 2 != 0 {
            to.gunoffset[1] = reader.float() as f64;
        }
        if gunbits & 4 != 0 {
            to.gunoffset[2] = reader.float() as f64;
        }
        if gunbits & 8 != 0 {
            to.gunangles[0] = reader.float() as f64;
        }
        if gunbits & 16 != 0 {
            to.gunangles[1] = reader.float() as f64;
        }
        if gunbits & 32 != 0 {
            to.gunangles[2] = reader.float() as f64;
        }
        if gunbits & 64 != 0 {
            to.gunrate = reader.byte() as i32;
        }
    }
    if flags & PS_BLEND != 0 {
        for i in 0..4 {
            to.blend[i] = reader.byte() as f64 / 255.0;
        }
    }
    if flags & PS_FOV != 0 {
        to.fov = reader.byte() as i64;
    }
    if flags & PS_RDFLAGS != 0 {
        to.rdflags = reader.byte() as i64;
    }
    let statbits1 = reader.long() as u32 as u64;
    for i in 0..32 {
        if statbits1 & (1u64 << i) != 0 {
            to.stats[i] = reader.short() as i32;
        }
    }
    let statbits2 = reader.long() as u32 as u64;
    for i in 0..32 {
        if statbits2 & (1u64 << i) != 0 {
            to.stats[32 + i] = reader.short() as i32;
        }
    }
    if flags & PS_KEX_DAMAGE_BLEND != 0 {
        for i in 0..4 {
            to.damage_blend[i] = reader.byte() as f64 / 255.0;
        }
    }
    if flags & PS_KEX_TEAM_ID != 0 {
        to.team_id = reader.byte() as i32;
    }
}

#[cfg(test)]
mod kex_playerstate_tests {
    use super::*;

    #[test]
    fn flags_and_pm() {
        assert_eq!(pm_float_to_short(1.5), 12);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0x1801i16.to_le_bytes());
        bytes.extend_from_slice(&0x0002i16.to_le_bytes());
        let mut reader = MessageReader::new(&bytes);
        let flags = read_kex_flags(&mut reader) as i32;
        assert_eq!(flags, 0x1801);
    }

    #[test]
    fn fields() {
        let from = PlayerState::default();
        let mut to = from.clone();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&90.0f32.to_le_bytes());
        bytes.extend_from_slice(&45.0f32.to_le_bytes());
        bytes.extend_from_slice(&0.0f32.to_le_bytes());
        // Unconditional statbit longs (both zero here).
        bytes.extend_from_slice(&[0u8; 8]);
        let mut reader = MessageReader::new(&bytes);
        let flags = PS_VIEWANGLES;
        read_kex_playerstate_fields(&mut reader, &from, &mut to, flags);
        assert_eq!(to.viewangles, [90.0, 45.0, 0.0]);
        let _ = angle2short(0.0);
    }
}
