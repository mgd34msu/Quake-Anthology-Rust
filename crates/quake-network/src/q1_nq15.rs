// SPDX-License-Identifier: GPL-2.0-or-later
//! NQ15 tail primitives.
//! Port of the classic-flavor readers/writers in
//! `src/network/q1/codecs/nq15.ts`: non-extended entity
//! bits, baseline, clientdata bits/tail, sound header,
//! and static sound index.

use crate::coord::{MessageReader, SizeBuf};
use crate::q1_constants::{
    DEFAULT_VIEWHEIGHT, ENTALPHA_DEFAULT, ENTSCALE_DEFAULT, SU_ONGROUND, SU_PUNCH1, SU_VELOCITY1,
    SU_VIEWHEIGHT,
};
use crate::q1_wide_clientdata::{ClientdataTail, EntityUpdateTail, WideClientdata};
use crate::q1_wire::EntityState;

/// `readEntityBits` (NQ15: identity).
pub fn read_entity_bits_nq15(bits: i64) -> i64 {
    bits
}

/// `readEntityUpdateTail` (NQ15: clears).
pub fn read_entity_update_tail_nq15() -> EntityUpdateTail {
    EntityUpdateTail::default()
}

/// `readBaseline` (NQ15 flavor).
pub fn read_baseline_nq15(reader: &mut MessageReader<'_>) -> EntityState {
    let mut baseline = EntityState {
        modelindex: reader.byte() as i32,
        frame: reader.byte() as i32,
        colormap: reader.byte() as i32,
        skin: reader.byte() as i32,
        alpha: ENTALPHA_DEFAULT,
        scale: ENTSCALE_DEFAULT,
        ..Default::default()
    };
    for i in 0..3 {
        baseline.origin.set(i, reader.coord() as f64);
        baseline.angles.set(i, reader.angle() as f64);
    }
    baseline
}

/// `readClientdataBits` (NQ15 flavor).
pub fn read_clientdata_bits_nq15(reader: &mut MessageReader<'_>) -> i64 {
    reader.short() as u32 as i64 & 0xffff
}

/// `readClientdataTail` (NQ15: clears).
pub fn read_clientdata_tail_nq15() -> ClientdataTail {
    ClientdataTail::default()
}

/// `readSoundHeader` (NQ15 flavor).
pub fn read_sound_header_nq15(reader: &mut MessageReader<'_>) -> (i32, i32, i32) {
    let channel = reader.short() as u32 as i32 & 0xffff;
    (channel >> 3, channel & 7, reader.byte() as i32)
}

/// `readStaticSoundIndex` (NQ15 flavor).
pub fn read_static_sound_index_nq15(reader: &mut MessageReader<'_>) -> i32 {
    reader.byte() as i32
}

/// Classic clientdata writer core (NQ15 flavor).
pub fn write_clientdata_nq15(buf: &mut SizeBuf, cd: &WideClientdata) {
    let mut bits: i64 = 0;
    if cd.viewheight != DEFAULT_VIEWHEIGHT {
        bits |= SU_VIEWHEIGHT as i64;
    }
    bits |= 0x200; // SU_ITEMS
    if cd.onground {
        bits |= SU_ONGROUND as i64;
    }
    for i in 0..3 {
        if cd.punchangle[i] != 0 {
            bits |= (SU_PUNCH1 as i64) << i;
        }
        if cd.velocity[i] != 0 {
            bits |= (SU_VELOCITY1 as i64) << i;
        }
    }
    if cd.weaponframe != 0 {
        bits |= 1 << 12;
    }
    if cd.armorvalue != 0 {
        bits |= 1 << 13;
    }
    bits |= 1 << 14;
    buf.write_byte(15);
    buf.write_short(bits as i16);
    if bits & SU_VIEWHEIGHT as i64 != 0 {
        buf.write_byte(cd.viewheight as u8);
    }
    for i in 0..3 {
        if bits & (SU_PUNCH1 as i64) << i != 0 {
            buf.write_byte(cd.punchangle[i] as u8);
        }
        if bits & (SU_VELOCITY1 as i64) << i != 0 {
            buf.write_byte((cd.velocity[i] / 16) as u8);
        }
    }
    buf.write_long(cd.items);
    if bits & (1 << 12) != 0 {
        buf.write_byte(cd.weaponframe as u8);
    }
    if bits & (1 << 13) != 0 {
        buf.write_byte(cd.armorvalue as u8);
    }
    buf.write_byte(cd.weaponmodelindex as u8);
    buf.write_short(cd.health as i16);
    buf.write_byte(cd.currentammo as u8);
    buf.write_byte(cd.ammo_shells as u8);
    buf.write_byte(cd.ammo_nails as u8);
    buf.write_byte(cd.ammo_rockets as u8);
    buf.write_byte(cd.ammo_cells as u8);
    if cd.standard_quake {
        buf.write_byte(cd.weapon as u8);
    } else {
        let mut weapon = 0;
        for i in 0..32 {
            if cd.weapon & (1 << i) != 0 {
                weapon = i;
                break;
            }
        }
        buf.write_byte(weapon as u8);
    }
}
