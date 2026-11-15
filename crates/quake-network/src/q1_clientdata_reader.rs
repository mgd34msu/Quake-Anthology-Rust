// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake clientdata reader.
//! Port of `NetQuakeDecoder.readClientData` in
//! `src/network/q1/netquake.ts`: SU_ bit dispatch with
//! defaults, tail high-bytes, and the standard/nonstandard
//! weapon mapping.

use crate::coord::MessageReader;
use crate::q1_constants::{
    SU_ARMOR, SU_IDEALPITCH, SU_INWATER, SU_ONGROUND, SU_PUNCH1, SU_VELOCITY1,
    SU_VIEWHEIGHT, SU_WEAPON,
    SU_WEAPONFRAME,
};
use crate::q1_wide_clientdata::{read_clientdata_bits, read_clientdata_tail};

/// Decoded client-data message.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientData {
    pub view_height: i32,
    pub ideal_pitch: i32,
    pub punch_angles: [i32; 3],
    pub velocity: [i32; 3],
    pub items: i32,
    pub on_ground: bool,
    pub in_water: bool,
    pub weapon_frame: i32,
    pub armor: i32,
    pub weapon_model: i32,
    pub health: i32,
    pub ammo: i32,
    pub shells: i32,
    pub nails: i32,
    pub rockets: i32,
    pub cells: i32,
    pub active_weapon: i32,
    pub weapon_alpha: i32,
}

/// `readClientData` in `NetQuakeDecoder`.
pub fn read_client_data(reader: &mut MessageReader<'_>, standard_quake: bool) -> ClientData {
    let bits = read_clientdata_bits(reader);
    let view_height = if bits & SU_VIEWHEIGHT as i64 != 0 {
        reader.char() as i32
    } else {
        22
    };
    let ideal_pitch = if bits & SU_IDEALPITCH as i64 != 0 {
        reader.char() as i32
    } else {
        0
    };
    let mut punch_angles = [0; 3];
    let mut velocity = [0; 3];
    for axis in 0..3 {
        if bits & (SU_PUNCH1 as i64) << axis != 0 {
            punch_angles[axis] = reader.char() as i32;
        }
        if bits & (SU_VELOCITY1 as i64) << axis != 0 {
            velocity[axis] = reader.char() as i32 * 16;
        }
    }
    let items = reader.long();
    let weapon_frame = if bits & SU_WEAPONFRAME as i64 != 0 {
        reader.byte() as i32
    } else {
        0
    };
    let armor = if bits & SU_ARMOR as i64 != 0 {
        reader.byte() as i32
    } else {
        0
    };
    let weapon_model = if bits & SU_WEAPON as i64 != 0 {
        reader.byte() as i32
    } else {
        0
    };
    let health = reader.short() as i32;
    let ammo = reader.byte() as i32;
    let shells = reader.byte() as i32;
    let nails = reader.byte() as i32;
    let rockets = reader.byte() as i32;
    let cells = reader.byte() as i32;
    let weapon = reader.byte() as i32;
    let tail = read_clientdata_tail(reader, bits);
    ClientData {
        view_height,
        ideal_pitch,
        punch_angles,
        velocity,
        items,
        on_ground: bits & SU_ONGROUND as i64 != 0,
        in_water: bits & SU_INWATER as i64 != 0,
        weapon_frame: weapon_frame | (tail.weaponframe_high << 8),
        armor: armor | (tail.armor_high << 8),
        weapon_model: weapon_model | (tail.weapon_high << 8),
        health,
        ammo: ammo | (tail.ammo_high << 8),
        shells: shells | (tail.shells_high << 8),
        nails: nails | (tail.nails_high << 8),
        rockets: rockets | (tail.rockets_high << 8),
        cells: cells | (tail.cells_high << 8),
        active_weapon: if standard_quake { weapon } else { 1 << weapon },
        weapon_alpha: tail.weaponalpha,
    }
}



#[cfg(test)]
mod q1_clientdata_reader_tests {
    use super::*;
    use crate::q1_wide_clientdata::{write_wide_clientdata, WideClientdata};

    #[test]
    fn roundtrip() {
        let cd = WideClientdata {
            viewheight: 22,
            idealpitch: 0,
            punchangle: [0; 3],
            velocity: [0; 3],
            items: 0x1ff,
            onground: true,
            inwater: false,
            weaponframe: 0x1234,
            armorvalue: 100,
            weaponmodelindex: 0x567,
            health: 100,
            currentammo: 50,
            ammo_shells: 20,
            ammo_nails: 30,
            ammo_rockets: 40,
            ammo_cells: 60,
            weapon: 4,
            alpha: 0,
            standard_quake: true,
        };
        let mut buf = crate::coord::SizeBuf::new(128);
        write_wide_clientdata(&mut buf, &cd);
        let mut reader = MessageReader::new(&buf.data[1..buf.offset]);
        let back = read_client_data(&mut reader, true);
        assert_eq!(back.view_height, 22);
        assert!(back.on_ground);
        assert_eq!(back.items, 0x1ff);
        assert_eq!(back.health, 100);
        assert_eq!(back.weapon_model, 0x567);
        assert_eq!(back.weapon_frame, 0x1234);
        assert_eq!(back.active_weapon, 4);
    }
}
