// SPDX-License-Identifier: GPL-2.0-or-later
//! Wide clientdata and sound headers.
//! Port of the wide-flavor `writeClientdata`, the
//! `readClientdataBits`/`readClientdataTail`,
//! `readEntityBits`/`readEntityUpdateTail`,
//! `readSoundHeader`, and `readBaseline` helpers from
//! `src/network/q1/codecs/wide.ts`.

use crate::coord::{MessageReader, SizeBuf};
use crate::prfl::{read_angle_flags, read_coord_flags};
use crate::q1_constants::{
    B_ALPHA, B_LARGEMODEL, B_LARGEFRAME, B_SCALE, DEFAULT_SOUND_PACKET_ATTENUATION,
    DEFAULT_SOUND_PACKET_VOLUME, DEFAULT_VIEWHEIGHT, ENTALPHA_DEFAULT, ENTSCALE_DEFAULT,
    SND_ATTENUATION, SND_LARGEENTITY, SND_LARGESOUND, SND_VOLUME, SU_AMMO2, SU_ARMOR, SU_ARMOR2,
    SU_CELLS2, SU_EXTEND1, SU_EXTEND2, SU_IDEALPITCH, SU_INWATER, SU_ITEMS, SU_NAILS2, SU_ONGROUND,
    SU_PUNCH1, SU_ROCKETS2, SU_SHELLS2, SU_VELOCITY1, SU_VIEWHEIGHT, SU_WEAPON, SU_WEAPON2,
    SU_WEAPONALPHA, SU_WEAPONFRAME, SU_WEAPONFRAME2, U_ALPHA, U_EXTEND1 as U_EXTEND1_QW,
    U_EXTEND2 as U_EXTEND2_QW, U_FRAME2, U_LERPFINISH, U_MODEL2, U_SCALE,
};

/// Wide clientdata.
#[derive(Clone, Debug, PartialEq)]
pub struct WideClientdata {
    pub viewheight: i32,
    pub idealpitch: i32,
    pub punchangle: [i32; 3],
    pub velocity: [i32; 3],
    pub items: i32,
    pub onground: bool,
    pub inwater: bool,
    pub weaponframe: i32,
    pub armorvalue: i32,
    pub weaponmodelindex: i32,
    pub health: i32,
    pub currentammo: i32,
    pub ammo_shells: i32,
    pub ammo_nails: i32,
    pub ammo_rockets: i32,
    pub ammo_cells: i32,
    pub weapon: i32,
    pub alpha: i32,
    pub standard_quake: bool,
}

/// `writeClientdata` (wide flavor).
pub fn write_wide_clientdata(buf: &mut SizeBuf, cd: &WideClientdata) {
    let mut bits: i64 = 0;
    if cd.viewheight != DEFAULT_VIEWHEIGHT {
        bits |= SU_VIEWHEIGHT as i64;
    }
    if cd.idealpitch != 0 {
        bits |= SU_IDEALPITCH as i64;
    }
    bits |= SU_ITEMS as i64;
    if cd.onground {
        bits |= SU_ONGROUND as i64;
    }
    if cd.inwater {
        bits |= SU_INWATER as i64;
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
        bits |= SU_WEAPONFRAME as i64;
    }
    if cd.armorvalue != 0 {
        bits |= SU_ARMOR as i64;
    }
    bits |= SU_WEAPON as i64;
    if cd.weaponmodelindex & 0xff00 != 0 {
        bits |= SU_WEAPON2 as i64;
    }
    if cd.armorvalue & 0xff00 != 0 {
        bits |= SU_ARMOR2 as i64;
    }
    if cd.currentammo & 0xff00 != 0 {
        bits |= SU_AMMO2 as i64;
    }
    if cd.ammo_shells & 0xff00 != 0 {
        bits |= SU_SHELLS2 as i64;
    }
    if cd.ammo_nails & 0xff00 != 0 {
        bits |= SU_NAILS2 as i64;
    }
    if cd.ammo_rockets & 0xff00 != 0 {
        bits |= SU_ROCKETS2 as i64;
    }
    if cd.ammo_cells & 0xff00 != 0 {
        bits |= SU_CELLS2 as i64;
    }
    if bits & SU_WEAPONFRAME as i64 != 0 && cd.weaponframe & 0xff00 != 0 {
        bits |= SU_WEAPONFRAME2 as i64;
    }
    if cd.alpha != ENTALPHA_DEFAULT {
        bits |= SU_WEAPONALPHA as i64;
    }
    if bits >= 65536 {
        bits |= SU_EXTEND1 as i64;
    }
    if bits >= 16777216 {
        bits |= SU_EXTEND2 as i64;
    }
    buf.write_byte(15);
    buf.write_short(bits as i16);
    if bits & SU_EXTEND1 as i64 != 0 {
        buf.write_byte((bits >> 16) as u8);
    }
    if bits & SU_EXTEND2 as i64 != 0 {
        buf.write_byte((bits >> 24) as u8);
    }
    if bits & SU_VIEWHEIGHT as i64 != 0 {
        buf.write_byte(cd.viewheight as u8);
    }
    if bits & SU_IDEALPITCH as i64 != 0 {
        buf.write_byte(cd.idealpitch as u8);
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
    if bits & SU_WEAPONFRAME as i64 != 0 {
        buf.write_byte(cd.weaponframe as u8);
    }
    if bits & SU_ARMOR as i64 != 0 {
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
    if bits & SU_WEAPON2 as i64 != 0 {
        buf.write_byte((cd.weaponmodelindex >> 8) as u8);
    }
    if bits & SU_ARMOR2 as i64 != 0 {
        buf.write_byte((cd.armorvalue >> 8) as u8);
    }
    if bits & SU_AMMO2 as i64 != 0 {
        buf.write_byte((cd.currentammo >> 8) as u8);
    }
    if bits & SU_SHELLS2 as i64 != 0 {
        buf.write_byte((cd.ammo_shells >> 8) as u8);
    }
    if bits & SU_NAILS2 as i64 != 0 {
        buf.write_byte((cd.ammo_nails >> 8) as u8);
    }
    if bits & SU_ROCKETS2 as i64 != 0 {
        buf.write_byte((cd.ammo_rockets >> 8) as u8);
    }
    if bits & SU_CELLS2 as i64 != 0 {
        buf.write_byte((cd.ammo_cells >> 8) as u8);
    }
    if bits & SU_WEAPONFRAME2 as i64 != 0 {
        buf.write_byte((cd.weaponframe >> 8) as u8);
    }
    if bits & SU_WEAPONALPHA as i64 != 0 {
        buf.write_byte(cd.alpha as u8);
    }
}

/// `readClientdataBits`.
pub fn read_clientdata_bits(reader: &mut MessageReader<'_>) -> i64 {
    let mut bits = reader.short() as u32 as u64 & 0xffff;
    if bits & (SU_EXTEND1 as u64) != 0 {
        bits |= (reader.byte() as u64) << 16;
    }
    if bits & (SU_EXTEND2 as u64) != 0 {
        bits |= (reader.byte() as u64) << 24;
    }
    bits as i64
}

/// `readClientdataTail` output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientdataTail {
    pub weapon_high: i32,
    pub armor_high: i32,
    pub ammo_high: i32,
    pub shells_high: i32,
    pub nails_high: i32,
    pub rockets_high: i32,
    pub cells_high: i32,
    pub weaponframe_high: i32,
    pub weaponalpha: i32,
}

/// `readClientdataTail`.
pub fn read_clientdata_tail(reader: &mut MessageReader<'_>, bits: i64) -> ClientdataTail {
    let mut tail = ClientdataTail::default();
    if bits & SU_WEAPON2 as i64 != 0 {
        tail.weapon_high = reader.byte() as i32;
    }
    if bits & SU_ARMOR2 as i64 != 0 {
        tail.armor_high = reader.byte() as i32;
    }
    if bits & SU_AMMO2 as i64 != 0 {
        tail.ammo_high = reader.byte() as i32;
    }
    if bits & SU_SHELLS2 as i64 != 0 {
        tail.shells_high = reader.byte() as i32;
    }
    if bits & SU_NAILS2 as i64 != 0 {
        tail.nails_high = reader.byte() as i32;
    }
    if bits & SU_ROCKETS2 as i64 != 0 {
        tail.rockets_high = reader.byte() as i32;
    }
    if bits & SU_CELLS2 as i64 != 0 {
        tail.cells_high = reader.byte() as i32;
    }
    if bits & SU_WEAPONFRAME2 as i64 != 0 {
        tail.weaponframe_high = reader.byte() as i32;
    }
    tail.weaponalpha = if bits & SU_WEAPONALPHA as i64 != 0 {
        reader.byte() as i32
    } else {
        ENTALPHA_DEFAULT
    };
    tail
}

/// `readEntityBits`.
pub fn read_entity_bits(reader: &mut MessageReader<'_>, bits_in: i64) -> i64 {
    let mut bits = bits_in;
    if bits & U_EXTEND1_QW as i64 != 0 {
        bits |= (reader.byte() as i64) << 16;
    }
    if bits & U_EXTEND2_QW as i64 != 0 {
        bits |= (reader.byte() as i64) << 24;
    }
    bits
}

/// `readEntityUpdateTail` output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityUpdateTail {
    pub has_alpha: bool,
    pub alpha: i32,
    pub has_scale: bool,
    pub scale: i32,
    pub has_frame2: bool,
    pub frame_high: i32,
    pub has_model2: bool,
    pub model_high: i32,
    pub has_lerpfinish: bool,
    pub lerpfinish: f64,
}

/// `readEntityUpdateTail`.
pub fn read_entity_update_tail(reader: &mut MessageReader<'_>, bits: i64) -> EntityUpdateTail {
    let mut tail = EntityUpdateTail::default();
    if bits & U_ALPHA as i64 != 0 {
        tail.has_alpha = true;
        tail.alpha = reader.byte() as i32;
    }
    if bits & U_SCALE as i64 != 0 {
        tail.has_scale = true;
        tail.scale = reader.byte() as i32;
    }
    if bits & U_FRAME2 as i64 != 0 {
        tail.has_frame2 = true;
        tail.frame_high = reader.byte() as i32;
    }
    if bits & U_MODEL2 as i64 != 0 {
        tail.has_model2 = true;
        tail.model_high = reader.byte() as i32;
    }
    if bits & U_LERPFINISH as i64 != 0 {
        tail.has_lerpfinish = true;
        tail.lerpfinish = reader.byte() as f64 / 255.0;
    }
    tail
}

/// `readSoundHeader` output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundHeader {
    pub ent: i32,
    pub channel: i32,
    pub sound_num: i32,
}

/// `readSoundHeader`.
pub fn read_sound_header(reader: &mut MessageReader<'_>, field_mask: i32) -> SoundHeader {
    let mut header = SoundHeader::default();
    if field_mask & SND_LARGEENTITY != 0 {
        header.ent = reader.short() as u32 as i32 & 0xffff;
        header.channel = reader.byte() as i32;
    } else {
        let channel = reader.short() as u32 as i32 & 0xffff;
        header.ent = channel >> 3;
        header.channel = channel & 7;
    }
    header.sound_num = if field_mask & SND_LARGESOUND != 0 {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    };
    header
}

/// `writeSound` (wide flavor).
pub fn write_wide_sound(
    buf: &mut SizeBuf,
    ent: i32,
    channel: i32,
    sound_num: i32,
    volume: i32,
    attenuation: f64,
    origin: [f64; 3],
    flags: i32,
) {
    let mut field_mask: i32 = 0;
    if volume != DEFAULT_SOUND_PACKET_VOLUME {
        field_mask |= SND_VOLUME;
    }
    if attenuation != DEFAULT_SOUND_PACKET_ATTENUATION {
        field_mask |= SND_ATTENUATION;
    }
    if ent >= 8192 {
        field_mask |= SND_LARGEENTITY;
    }
    if sound_num >= 256 || channel >= 8 {
        field_mask |= SND_LARGESOUND;
    }
    buf.write_byte(6);
    buf.write_byte(field_mask as u8);
    if field_mask & SND_VOLUME != 0 {
        buf.write_byte(volume as u8);
    }
    if field_mask & SND_ATTENUATION != 0 {
        buf.write_byte((attenuation * 64.0) as u8);
    }
    if field_mask & SND_LARGEENTITY != 0 {
        buf.write_short(ent as i16);
        buf.write_byte(channel as u8);
    } else {
        buf.write_short(((ent << 3) | channel) as i16);
    }
    if field_mask & SND_LARGESOUND != 0 {
        buf.write_short(sound_num as i16);
    } else {
        buf.write_byte(sound_num as u8);
    }
    for value in origin {
        crate::prfl::write_coord_flags(buf, value, flags);
    }
}

/// `readBaseline` output.
#[derive(Clone, Debug, PartialEq)]
pub struct BaselineRead {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skin: i32,
    pub alpha: i32,
    pub scale: i32,
}

/// `readBaseline`.
pub fn read_baseline(reader: &mut MessageReader<'_>, version: i32, flags: i32) -> BaselineRead {
    let bits = if version == 2 { reader.byte() as i32 } else { 0 };
    let mut baseline = BaselineRead {
        origin: [0.0; 3],
        angles: [0.0; 3],
        modelindex: if bits & B_LARGEMODEL != 0 {
            reader.short() as u32 as i32 & 0xffff
        } else {
            reader.byte() as i32
        },
        frame: if bits & B_LARGEFRAME != 0 {
            reader.short() as u32 as i32 & 0xffff
        } else {
            reader.byte() as i32
        },
        colormap: reader.byte() as i32,
        skin: reader.byte() as i32,
        alpha: ENTALPHA_DEFAULT,
        scale: ENTSCALE_DEFAULT as i32,
    };
    for i in 0..3 {
        baseline.origin[i] = read_coord_flags(reader, flags);
        baseline.angles[i] = read_angle_flags(reader, flags);
    }
    if bits & B_ALPHA != 0 {
        baseline.alpha = reader.byte() as i32;
    }
    if bits & B_SCALE != 0 {
        baseline.scale = reader.byte() as i32;
    }
    baseline
}

#[cfg(test)]
mod q1_wide_clientdata_tests {
    use super::*;

    fn clientdata() -> WideClientdata {
        WideClientdata {
            viewheight: 22,
            idealpitch: 0,
            punchangle: [0; 3],
            velocity: [0; 3],
            items: 0x1ff,
            onground: true,
            inwater: false,
            weaponframe: 0x1234,
            armorvalue: 0x1a,
            weaponmodelindex: 0x567,
            health: 100,
            currentammo: 50,
            ammo_shells: 20,
            ammo_nails: 30,
            ammo_rockets: 40,
            ammo_cells: 60,
            weapon: 4,
            alpha: 0,
            standard_quake: false,
        }
    }

    #[test]
    fn clientdata_writer() {
        let cd = clientdata();
        let mut buf = SizeBuf::new(128);
        write_wide_clientdata(&mut buf, &cd);
        assert_eq!(buf.data[0], 15);
        // Extend1 bit set by high ammo bytes.
        let bits: u32 = buf.data[1] as u32 | ((buf.data[2] as u32) << 8);
        assert_ne!(bits & 0x8000, 0);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        reader.offset = 1;
        let extended = read_clientdata_bits(&mut reader);
        assert_ne!(extended & SU_WEAPON2 as i64, 0);
        let tail = read_clientdata_tail(&mut reader, extended);
        assert_eq!(tail.ammo_high, 0);
        assert_eq!(tail.weaponalpha, 0);
    }

    #[test]
    fn tail_readers() {
        let mut buf = SizeBuf::new(16);
        buf.write_byte(0x05);
        buf.write_byte(0x09);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let bits = read_entity_bits(&mut reader, 0x10000);
        assert_eq!(bits, 0x10000);
        let mut buf = SizeBuf::new(16);
        buf.write_short((33 << 3 | 2) as i16);
        buf.write_byte(9);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let header = read_sound_header(&mut reader, 0);
        assert_eq!((header.ent, header.channel), (33, 2));
        assert_eq!(header.sound_num, 9);
        // Wide sound write default field mask.
        let mut buf = SizeBuf::new(32);
        write_wide_sound(&mut buf, 5, 1, 9, 255, 1.0, [0.0, 0.0, 0.0], 0);
        assert_eq!(buf.data[0], 6);
        assert_eq!(buf.data[1], 0);
    }
}
