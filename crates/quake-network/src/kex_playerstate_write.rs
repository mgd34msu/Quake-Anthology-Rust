// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX playerstate writer.
//! Port of `writePlayerStateDelta` in
//! `createKexWriter` in
//! `src/network/q2/codecs/kex-write.ts` (the inverse of
//! the phase-1149 reader).

use crate::coord::SizeBuf;
use crate::kex_playerstate::{
    PS_BLEND, PS_FOV, PS_KICKANGLES, PS_KEX_DAMAGE_BLEND, PS_KEX_TEAM_ID, PS_M_FLAGS, PS_M_GRAVITY,
    PS_M_ORIGIN, PS_M_TIME, PS_M_TYPE, PS_M_VELOCITY, PS_MOREBITS, PS_RDFLAGS, PS_VIEWOFFSET,
    PS_VIEWANGLES, PS_WEAPONFRAME, PS_WEAPONINDEX,
};
use crate::mvd::{MAX_STATS_NEW, PlayerState};

fn byte_color(value: f64) -> u8 {
    (value * 255.0).trunc().clamp(0.0, 255.0) as u8
}

fn fixed(value: f64, scale: f64) -> i16 {
    (value * scale).trunc().clamp(-32768.0, 32767.0) as i16
}

/// `writePlayerStateDelta`.
pub fn write_kex_playerstate(
    buf: &mut SizeBuf,
    from: &PlayerState,
    to: &PlayerState,
) -> Result<bool, String> {
    let mut flags: i64 = 0;
    let mut gunbits: i64 = 0;
    if to.pm_type != from.pm_type {
        flags |= PS_M_TYPE as i64;
    }
    if to.origin != from.origin {
        flags |= PS_M_ORIGIN as i64;
    }
    if to.velocity != from.velocity {
        flags |= PS_M_VELOCITY as i64;
    }
    if to.pm_time != from.pm_time {
        flags |= PS_M_TIME as i64;
    }
    if to.pm_flags != from.pm_flags {
        flags |= PS_M_FLAGS as i64;
    }
    if to.gravity != from.gravity {
        flags |= PS_M_GRAVITY as i64;
    }
    if to.viewoffset != from.viewoffset || to.viewheight != from.viewheight {
        flags |= PS_VIEWOFFSET as i64;
    }
    if to.viewangles != from.viewangles {
        flags |= PS_VIEWANGLES as i64;
    }
    if to.kick_angles != from.kick_angles {
        flags |= PS_KICKANGLES as i64;
    }
    if to.blend != from.blend {
        flags |= PS_BLEND as i64;
    }
    if to.damage_blend != from.damage_blend {
        flags |= PS_KEX_DAMAGE_BLEND as i64;
    }
    if to.team_id != from.team_id {
        flags |= PS_KEX_TEAM_ID as i64;
    }
    if to.fov != from.fov {
        flags |= PS_FOV as i64;
    }
    if to.rdflags != from.rdflags {
        flags |= PS_RDFLAGS as i64;
    }
    if to.gunindex != from.gunindex || to.gunskin != from.gunskin {
        flags |= PS_WEAPONINDEX as i64;
    }
    for i in 0..3 {
        if to.gunoffset[i] != from.gunoffset[i] {
            gunbits |= 1 << i;
        }
        if to.gunangles[i] != from.gunangles[i] {
            gunbits |= 1 << (i + 3);
        }
    }
    if to.gunrate != from.gunrate {
        gunbits |= 64;
    }
    if to.gunframe != from.gunframe || gunbits != 0 {
        flags |= PS_WEAPONFRAME as i64;
    }
    let mut wrote_any = false;
    if flags != 0 || to.stats != from.stats {
        let stats_flags = {
            let mut mask = 0u64;
            for i in 0..MAX_STATS_NEW {
                if to.stats[i] != from.stats[i] {
                    mask |= 1u64 << i;
                }
            }
            mask
        };
        if stats_flags != 0 {
            flags |= 1 << 14;
        }
        if flags > 65535 {
            flags |= PS_MOREBITS as i64;
        }
        buf.write_short(flags as i16);
        if flags & PS_MOREBITS as i64 != 0 {
            buf.write_short((flags >> 16) as i16);
        }
        if flags & PS_M_TYPE as i64 != 0 {
            buf.write_byte(to.pm_type as u8);
        }
        if flags & PS_M_ORIGIN as i64 != 0 {
            for i in 0..3 {
                buf.write_float(to.origin[i] as f32);
            }
        }
        if flags & PS_M_VELOCITY as i64 != 0 {
            for i in 0..3 {
                buf.write_float(to.velocity[i] as f32);
            }
        }
        if flags & PS_M_TIME as i64 != 0 {
            buf.write_short(to.pm_time as i16);
        }
        if flags & PS_M_FLAGS as i64 != 0 {
            buf.write_short(to.pm_flags as i16);
        }
        if flags & PS_M_GRAVITY as i64 != 0 {
            buf.write_short(to.gravity as i16);
        }
        if flags & PS_VIEWOFFSET as i64 != 0 {
            for i in 0..3 {
                buf.write_short(fixed(to.viewoffset[i], 16.0));
            }
            buf.write_byte(to.viewheight as i8 as u8);
        }
        if flags & PS_VIEWANGLES as i64 != 0 {
            for i in 0..3 {
                buf.write_float(to.viewangles[i] as f32);
            }
        }
        if flags & PS_KICKANGLES as i64 != 0 {
            for i in 0..3 {
                buf.write_short(fixed(to.kick_angles[i], 1024.0));
            }
        }
        if flags & PS_WEAPONINDEX as i64 != 0 {
            buf.write_short(((to.gunindex & 0x1fff) | (to.gunskin << 13)) as i16);
        }
        if flags & PS_WEAPONFRAME as i64 != 0 {
            if !(0..=511).contains(&to.gunframe) {
                return Err("KEX gun frame exceeds nine bits".to_string());
            }
            buf.write_short(((to.gunframe as i64) | (gunbits << 9)) as i16);
            for i in 0..3 {
                if gunbits & (1 << i) != 0 {
                    buf.write_float(to.gunoffset[i] as f32);
                }
            }
            for i in 0..3 {
                if gunbits & (1 << (i + 3)) != 0 {
                    buf.write_float(to.gunangles[i] as f32);
                }
            }
            if gunbits & 64 != 0 {
                buf.write_byte(to.gunrate as u8);
            }
        }
        if flags & PS_BLEND as i64 != 0 {
            for value in to.blend {
                buf.write_byte(byte_color(value));
            }
        }
        if flags & PS_FOV as i64 != 0 {
            buf.write_byte(to.fov as u8);
        }
        if flags & PS_RDFLAGS as i64 != 0 {
            buf.write_byte(to.rdflags as u8);
        }
        for half in 0..2 {
            let mut mask = 0u64;
            for i in 0..32 {
                if to.stats[i + half * 32] != from.stats[i + half * 32] {
                    mask |= 1u64 << i;
                }
            }
            buf.write_long(mask as u32 as i32);
            for i in 0..32 {
                if mask & (1u64 << i) != 0 {
                    buf.write_short(to.stats[i + half * 32] as i16);
                }
            }
        }
        if flags & PS_KEX_DAMAGE_BLEND as i64 != 0 {
            for value in to.damage_blend {
                buf.write_byte(byte_color(value));
            }
        }
        if flags & PS_KEX_TEAM_ID as i64 != 0 {
            buf.write_byte(to.team_id as u8);
        }
        wrote_any = true;
    }
    Ok(wrote_any)
}

#[cfg(test)]
mod kex_playerstate_write_tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let from = PlayerState::default();
        let mut to = PlayerState::default();
        to.viewangles = [90.0, 45.0, 0.0];
        to.gunindex = 42;
        to.gunskin = 3;
        to.stats[40] = 99;
        let mut buf = SizeBuf::new(256);
        assert!(write_kex_playerstate(&mut buf, &from, &to).unwrap());
        let mut reader = crate::coord::MessageReader::new(&buf.data[..buf.offset]);
        let flags = crate::kex_playerstate::read_kex_flags(&mut reader) as i32;
        let mut back = PlayerState::default();
        crate::kex_playerstate::read_kex_playerstate_fields(&mut reader, &from, &mut back, flags);
        assert_eq!(back.viewangles, [90.0, 45.0, 0.0]);
        assert_eq!((back.gunindex, back.gunskin), (42, 3));
        assert_eq!(back.stats[40], 99);
        // No change writes nothing.
        let same = PlayerState::default();
        assert!(!write_kex_playerstate(&mut SizeBuf::new(256), &same, &same).unwrap());
        // Gun frame gate.
        let mut bad = PlayerState::default();
        bad.gunframe = 512;
        assert!(write_kex_playerstate(&mut SizeBuf::new(256), &from, &bad).is_err());
    }
}
