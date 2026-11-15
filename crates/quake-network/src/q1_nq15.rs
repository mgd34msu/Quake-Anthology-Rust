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
    let mut baseline = EntityState::default();
    baseline.modelindex = reader.byte() as i32;
    baseline.frame = reader.byte() as i32;
    baseline.colormap = reader.byte() as i32;
    baseline.skin = reader.byte() as i32;
    for i in 0..3 {
        baseline.origin.set(i, reader.coord() as f64);
        baseline.angles.set(i, reader.angle() as f64);
    }
    baseline.alpha = ENTALPHA_DEFAULT;
    baseline.scale = ENTSCALE_DEFAULT;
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

#[cfg(test)]
mod q1_nq15_tests {
    use super::*;

    #[test]
    fn tails() {
        assert_eq!(read_entity_bits_nq15(0x1234), 0x1234);
        assert!(!read_entity_update_tail_nq15().has_alpha);
        let tail = read_clientdata_tail_nq15();
        assert_eq!(tail.weaponalpha, ENTALPHA_DEFAULT);
    }

    #[test]
    fn baseline() {
        let mut bytes = vec![5u8, 42, 1, 7];
        for value in [8i16, 16, 24, 32, 40, 48] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let mut reader = MessageReader::new(&bytes);
        let baseline = read_baseline_nq15(&mut reader);
        assert_eq!(baseline.modelindex, 5);
        assert_eq!(baseline.origin.get(0), 1.0);
        assert_eq!(baseline.angles.get(0), 22.5);
        assert_eq!(baseline.alpha, ENTALPHA_DEFAULT);
    }

    #[test]
    fn clientdata() {
        let cd = WideClientdata {
            viewheight: 22,
            idealpitch: 0,
            punchangle: [0; 3],
            velocity: [0; 3],
            items: 0x1ff,
            onground: true,
            inwater: false,
            weaponframe: 9,
            armorvalue: 100,
            weaponmodelindex: 3,
            health: 100,
            currentammo: 50,
            ammo_shells: 20,
            ammo_nails: 30,
            ammo_rockets: 40,
            ammo_cells: 60,
            weapon: 4,
            alpha: 0,
            standard_quake: false,
        };
        let mut buf = SizeBuf::new(64);
        write_clientdata_nq15(&mut buf, &cd);
        assert_eq!(buf.data[0], 15);
        let mut reader = MessageReader::new(&buf.data[1..3]);
        let bits = read_clientdata_bits_nq15(&mut reader);
        assert_ne!(bits & 0x200, 0);
        let mut buf = SizeBuf::new(8);
        buf.write_short((33 << 3 | 2) as i16);
        buf.write_byte(9);
        let (ent, channel, sound) = read_sound_header_nq15(&mut MessageReader::new(&buf.data));
        assert_eq!((ent, channel, sound), (33, 2, 9));
    }
}
