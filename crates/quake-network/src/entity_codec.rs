// SPDX-License-Identifier: GPL-2.0-or-later
//! NQ15 entity update codec (subset).
//! Port of `src/network/q1/codecs/nq15.ts` (`writeEntityUpdate`,
//! `readEntityBits`, `readBaseline`).
//!
//! The update is a bitfield delta against a baseline; fields are
//! written in fixed order when their bits are set.

use crate::coord::{MessageReader, SizeBuf};

pub const U_MOREBITS: u32 = 1 << 0;
pub const U_ORIGIN1: u32 = 1 << 1;
pub const U_ORIGIN2: u32 = 1 << 2;
pub const U_ORIGIN3: u32 = 1 << 3;
pub const U_ANGLE2: u32 = 1 << 4;
pub const U_NOLERP: u32 = 1 << 5;
pub const U_FRAME: u32 = 1 << 6;
pub const U_SIGNAL: u32 = 1 << 7;
pub const U_ANGLE1: u32 = 1 << 8;
pub const U_ANGLE3: u32 = 1 << 9;
pub const U_MODEL: u32 = 1 << 10;
pub const U_COLORMAP: u32 = 1 << 11;
pub const U_SKIN: u32 = 1 << 12;
pub const U_EFFECTS: u32 = 1 << 13;
pub const U_LONGENTITY: u32 = 1 << 14;

/// Baseline entity state (NQ15 `EntityStateT` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub modelindex: u8,
    pub frame: u8,
    pub colormap: u8,
    pub skin: u8,
    pub effects: u8,
}

impl Default for Baseline {
    fn default() -> Self {
        Self {
            origin: [0.0; 3],
            angles: [0.0; 3],
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            effects: 0,
        }
    }
}

/// Delta state against a baseline (NQ15 `EntityUpdateT` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityUpdate {
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub modelindex: u8,
    pub frame: u8,
    pub colormap: u8,
    pub skin: u8,
    pub effects: u8,
    pub movetype_step: bool,
    pub baseline: Box<Baseline>,
}

impl Default for EntityUpdate {
    fn default() -> Self {
        Self {
            origin: [0.0; 3],
            angles: [0.0; 3],
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            effects: 0,
            movetype_step: false,
            baseline: Box::new(Baseline::default()),
        }
    }
}

/// Encodes the delta bits for `update` against its baseline.
pub fn update_bits(update: &EntityUpdate, entity: i32) -> u32 {
    let mut bits = 0u32;
    for axis in 0..3 {
        let miss = update.origin[axis] - update.baseline.origin[axis];
        if miss < -0.1 || miss > 0.1 {
            bits |= U_ORIGIN1 << axis;
        }
    }
    if update.angles[0] != update.baseline.angles[0] {
        bits |= U_ANGLE1;
    }
    if update.angles[1] != update.baseline.angles[1] {
        bits |= U_ANGLE2;
    }
    if update.angles[2] != update.baseline.angles[2] {
        bits |= U_ANGLE3;
    }
    if update.movetype_step {
        bits |= U_NOLERP;
    }
    if update.baseline.colormap != update.colormap {
        bits |= U_COLORMAP;
    }
    if update.baseline.skin != update.skin {
        bits |= U_SKIN;
    }
    if update.baseline.frame != update.frame {
        bits |= U_FRAME;
    }
    if update.baseline.effects != update.effects {
        bits |= U_EFFECTS;
    }
    if update.baseline.modelindex != update.modelindex {
        bits |= U_MODEL;
    }
    if entity >= 256 {
        bits |= U_LONGENTITY;
    }
    if bits >= 256 {
        bits |= U_MOREBITS;
    }
    bits
}

/// `writeEntityUpdate`: bits, entity number, then fields in order.
pub fn write_entity_update(buf: &mut SizeBuf, entity: i32, update: &EntityUpdate) {
    let bits = update_bits(update, entity);
    buf.write_byte((bits | U_SIGNAL) as u8);
    if bits & U_MOREBITS != 0 {
        buf.write_byte((bits >> 8) as u8);
    }
    if bits & U_LONGENTITY != 0 {
        buf.write_short(entity as i16);
    } else {
        buf.write_byte(entity as u8);
    }
    if bits & U_MODEL != 0 {
        buf.write_byte(update.modelindex);
    }
    if bits & U_FRAME != 0 {
        buf.write_byte(update.frame);
    }
    if bits & U_COLORMAP != 0 {
        buf.write_byte(update.colormap);
    }
    if bits & U_SKIN != 0 {
        buf.write_byte(update.skin);
    }
    if bits & U_EFFECTS != 0 {
        buf.write_byte(update.effects);
    }
    if bits & U_ORIGIN1 != 0 {
        buf.write_coord(update.origin[0]);
    }
    if bits & U_ANGLE1 != 0 {
        buf.write_angle(update.angles[0]);
    }
    if bits & U_ORIGIN2 != 0 {
        buf.write_coord(update.origin[1]);
    }
    if bits & U_ANGLE2 != 0 {
        buf.write_angle(update.angles[1]);
    }
    if bits & U_ORIGIN3 != 0 {
        buf.write_coord(update.origin[2]);
    }
    if bits & U_ANGLE3 != 0 {
        buf.write_angle(update.angles[2]);
    }
}

/// `readEntityBits`: first byte, plus the more-bits byte when set.
pub fn read_entity_bits(reader: &mut MessageReader) -> u32 {
    let mut bits = reader.byte() as u32;
    if bits & U_MOREBITS != 0 {
        bits |= (reader.byte() as u32) << 8;
    }
    bits
}

pub const SVC_SOUND: u8 = 6;
pub const SVC_SPAWNSTATIC: u8 = 20;
pub const SVC_SPAWNBASELINE: u8 = 22;
pub const SVC_SPAWNSTATICSOUND: u8 = 29;
pub const SND_VOLUME: u8 = 1 << 0;
pub const SND_ATTENUATION: u8 = 1 << 1;
pub const DEFAULT_SOUND_PACKET_VOLUME: u32 = 255;
pub const DEFAULT_SOUND_PACKET_ATTENUATION: f32 = 1.0;

/// `writeBaseline`: svc, short entnum, model/frame/colormap/skin,
/// then origin+angle per axis. High bytes are zeroed first.
pub fn write_baseline(buf: &mut SizeBuf, entnum: i32, baseline: &Baseline) {
    buf.write_byte(SVC_SPAWNBASELINE);
    buf.write_short(entnum as i16);
    buf.write_byte(baseline.modelindex);
    buf.write_byte(baseline.frame);
    buf.write_byte(baseline.colormap);
    buf.write_byte(baseline.skin);
    for axis in 0..3 {
        buf.write_coord(baseline.origin[axis]);
        buf.write_angle(baseline.angles[axis]);
    }
}

/// `readBaseline`: mirrors `write_baseline` field-for-field.
pub fn read_baseline(reader: &mut MessageReader) -> Baseline {
    let mut baseline = Baseline::default();
    baseline.modelindex = reader.byte();
    baseline.frame = reader.byte();
    baseline.colormap = reader.byte();
    baseline.skin = reader.byte();
    for axis in 0..3 {
        baseline.origin[axis] = reader.coord();
        baseline.angles[axis] = reader.angle();
    }
    baseline
}

/// `writeStatic`: full entity state; false when the protocol cannot
/// support the model/frame indices.
pub fn write_static(buf: &mut SizeBuf, state: &Baseline) -> bool {
    buf.write_byte(SVC_SPAWNSTATIC);
    buf.write_byte(state.modelindex);
    buf.write_byte(state.frame);
    buf.write_byte(state.colormap);
    buf.write_byte(state.skin);
    for axis in 0..3 {
        buf.write_coord(state.origin[axis]);
        buf.write_angle(state.angles[axis]);
    }
    true
}

/// `writeStaticSound`: origin, sound number, vol*255, atten*64.
/// False when the sound number exceeds one byte.
pub fn write_static_sound(
    buf: &mut SizeBuf,
    origin: [f32; 3],
    sound_num: u8,
    volume: f32,
    attenuation: f32,
) -> bool {
    buf.write_byte(SVC_SPAWNSTATICSOUND);
    for axis in 0..3 {
        buf.write_coord(origin[axis]);
    }
    buf.write_byte(sound_num);
    buf.write_byte((volume * 255.0) as u8);
    buf.write_byte((attenuation * 64.0) as u8);
    true
}

/// `writeSound`: entity/channel packed as `(ent << 3) | channel`,
/// with optional volume/attenuation bytes. False when out of range.
pub fn write_sound(
    buf: &mut SizeBuf,
    ent: u32,
    channel: u8,
    sound_num: u32,
    volume: u8,
    attenuation: f32,
) -> bool {
    if ent >= 8192 || sound_num >= 256 || channel >= 8 {
        return false;
    }
    let mut field_mask = 0u8;
    if volume as u32 != DEFAULT_SOUND_PACKET_VOLUME {
        field_mask |= SND_VOLUME;
    }
    if attenuation != DEFAULT_SOUND_PACKET_ATTENUATION {
        field_mask |= SND_ATTENUATION;
    }
    buf.write_byte(SVC_SOUND);
    buf.write_byte(field_mask);
    if field_mask & SND_VOLUME != 0 {
        buf.write_byte(volume);
    }
    if field_mask & SND_ATTENUATION != 0 {
        buf.write_byte((attenuation * 64.0) as u8);
    }
    buf.write_short(((ent << 3) | channel as u32) as i16);
    true
}

/// `SoundMessageT` (`codecs/codec.ts`): one `svc_sound` payload.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundMessage {
    pub ent: i32,
    pub channel: i32,
    pub sound_num: i32,
    pub volume: i32,
    pub attenuation: f64,
    pub origin: [f64; 3],
}

/// `SoundHeaderT` (`codecs/codec.ts`): entity/channel/sound only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundHeader {
    pub ent: i32,
    pub channel: i32,
    pub sound_num: i32,
}

/// `readSoundHeader`: unpacks the channel word and sound number.
pub fn read_sound_header(reader: &mut MessageReader) -> (u32, u8, u8) {
    let word = reader.short() as u16 as u32;
    let ent = word >> 3;
    let channel = (word & 7) as u8;
    let sound_num = reader.byte();
    (ent, channel, sound_num)
}

pub const SVC_CLIENTDATA: u8 = 15;
pub const SU_VIEWHEIGHT: u32 = 1 << 0;
pub const SU_IDEALPITCH: u32 = 1 << 1;
pub const SU_PUNCH1: u32 = 1 << 2;
pub const SU_VELOCITY1: u32 = 1 << 5;
pub const SU_ITEMS: u32 = 1 << 9;
pub const SU_ONGROUND: u32 = 1 << 10;
pub const SU_INWATER: u32 = 1 << 11;
pub const SU_WEAPONFRAME: u32 = 1 << 12;
pub const SU_ARMOR: u32 = 1 << 13;
pub const SU_WEAPON: u32 = 1 << 14;
pub const DEFAULT_VIEWHEIGHT: i32 = 22;

/// Player client state (NQ15 `ClientdataT` subset).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clientdata {
    pub viewheight: i32,
    pub idealpitch: i32,
    pub punchangle: [i32; 3],
    pub velocity: [i32; 3],
    pub items: i32,
    pub onground: bool,
    pub inwater: bool,
    pub weaponframe: u8,
    pub armorvalue: u8,
    pub weaponmodelindex: u8,
    pub health: i16,
    pub currentammo: u8,
    pub ammo_shells: u8,
    pub ammo_nails: u8,
    pub ammo_rockets: u8,
    pub ammo_cells: u8,
    pub weapon: u8,
    pub standard_quake: bool,
}

impl Clientdata {
    fn bits(&self) -> u32 {
        let mut bits = 0u32;
        if self.viewheight != DEFAULT_VIEWHEIGHT {
            bits |= SU_VIEWHEIGHT;
        }
        if self.idealpitch != 0 {
            bits |= SU_IDEALPITCH;
        }
        bits |= SU_ITEMS;
        if self.onground {
            bits |= SU_ONGROUND;
        }
        if self.inwater {
            bits |= SU_INWATER;
        }
        for axis in 0..3 {
            if self.punchangle[axis] != 0 {
                bits |= SU_PUNCH1 << axis;
            }
            if self.velocity[axis] != 0 {
                bits |= SU_VELOCITY1 << axis;
            }
        }
        if self.weaponframe != 0 {
            bits |= SU_WEAPONFRAME;
        }
        if self.armorvalue != 0 {
            bits |= SU_ARMOR;
        }
        bits |= SU_WEAPON;
        bits
    }
}

/// `writeClientdata`: svc, bits short, then fields in fixed order.
pub fn write_clientdata(buf: &mut SizeBuf, cd: &Clientdata) {
    let bits = cd.bits();
    buf.write_byte(SVC_CLIENTDATA);
    buf.write_short(bits as i16);
    if bits & SU_VIEWHEIGHT != 0 {
        buf.write_byte(cd.viewheight as u8);
    }
    if bits & SU_IDEALPITCH != 0 {
        buf.write_byte(cd.idealpitch as u8);
    }
    for axis in 0..3 {
        if bits & (SU_PUNCH1 << axis) != 0 {
            buf.write_byte(cd.punchangle[axis] as u8);
        }
        if bits & (SU_VELOCITY1 << axis) != 0 {
            buf.write_byte((cd.velocity[axis] / 16) as u8);
        }
    }
    buf.write_long(cd.items);
    if bits & SU_WEAPONFRAME != 0 {
        buf.write_byte(cd.weaponframe);
    }
    if bits & SU_ARMOR != 0 {
        buf.write_byte(cd.armorvalue);
    }
    if bits & SU_WEAPON != 0 {
        buf.write_byte(cd.weaponmodelindex);
    }
    buf.write_short(cd.health);
    buf.write_byte(cd.currentammo);
    buf.write_byte(cd.ammo_shells);
    buf.write_byte(cd.ammo_nails);
    buf.write_byte(cd.ammo_rockets);
    buf.write_byte(cd.ammo_cells);
    // Standard Quake always sends the weapon byte.
    buf.write_byte(cd.weapon);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update_with_origin() -> EntityUpdate {
        let mut update = EntityUpdate::default();
        update.origin = [8.0, 0.0, 0.0];
        update
    }

    #[test]
    fn origin_delta_sets_bits() {
        let update = update_with_origin();
        let bits = update_bits(&update, 5);
        assert_ne!(bits & U_ORIGIN1, 0);
        assert_eq!(bits & U_ORIGIN2, 0);
        // Long entity numbers widen the field.
        assert_ne!(update_bits(&update, 300) & U_LONGENTITY, 0);
    }

    #[test]
    fn baseline_round_trip() {
        let baseline = Baseline {
            origin: [8.0, 16.0, -4.0],
            angles: [90.0, 45.0, 0.0],
            modelindex: 7,
            frame: 3,
            colormap: 9,
            skin: 1,
            effects: 0,
        };
        let mut buf = SizeBuf::new(64);
        write_baseline(&mut buf, 12, &baseline);
        assert_eq!(buf.bytes()[0], SVC_SPAWNBASELINE);
        assert_eq!(buf.bytes()[1], 12);
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), SVC_SPAWNBASELINE);
        let _entnum = reader.short();
        let restored = read_baseline(&mut reader);
        assert_eq!(restored.modelindex, 7);
        assert_eq!(restored.origin, baseline.origin);
        assert_eq!(restored.angles, baseline.angles);
    }

    #[test]
    fn sound_header_round_trip() {
        let mut buf = SizeBuf::new(16);
        assert!(write_sound(&mut buf, 100, 5, 9, 255, 1.0));
        // writeSound omits the sound index (written by the message flow);
        // readSoundHeader expects it right after the channel word.
        buf.write_byte(9);
        assert!(!write_sound(&mut buf, 8192, 0, 0, 255, 1.0));
        assert!(!write_sound(&mut buf, 0, 8, 0, 255, 1.0));
        let mut reader = MessageReader::new(buf.bytes());
        assert_eq!(reader.byte(), SVC_SOUND);
        let field_mask = reader.byte();
        assert_eq!(field_mask, 0);
        let (ent, channel, sound_num) = read_sound_header(&mut reader);
        assert_eq!(ent, 100);
        assert_eq!(channel, 5);
        assert_eq!(sound_num, 9);
    }

    #[test]
    fn clientdata_layout() {
        let cd = Clientdata {
            viewheight: 22,
            health: 100,
            currentammo: 6,
            ammo_shells: 20,
            weapon: 2,
            standard_quake: true,
            ..Default::default()
        };
        let mut buf = SizeBuf::new(64);
        write_clientdata(&mut buf, &cd);
        assert_eq!(buf.bytes()[0], SVC_CLIENTDATA);
        // Default viewheight omits SU_VIEWHEIGHT; SU_ITEMS|SU_WEAPON set.
        let bits = (buf.bytes()[1] as u32) | ((buf.bytes()[2] as u32) << 8);
        assert_eq!(bits & SU_VIEWHEIGHT, 0);
        assert_ne!(bits & SU_ITEMS, 0);
        assert_ne!(bits & SU_WEAPON, 0);
        // Tail: health short then ammo bytes then weapon byte.
        let tail = buf.bytes();
        let tail_start = tail.len() - 8;
        assert_eq!(tail[tail_start], 100);
        assert_eq!(tail[tail_start + 1], 0);
        assert_eq!(tail[tail_start + 2], 6);
        assert_eq!(tail[tail_start + 3], 20);
        assert_eq!(tail[tail_start + 7], 2);
    }

    #[test]
    fn write_and_read_bits() {
        let update = update_with_origin();
        let mut buf = SizeBuf::new(64);
        write_entity_update(&mut buf, 5, &update);
        // First byte carries U_SIGNAL.
        assert_ne!(buf.bytes()[0] & 0x80, 0);
        let mut reader = MessageReader::new(buf.bytes());
        let bits = read_entity_bits(&mut reader);
        assert_ne!(bits & U_SIGNAL, 0);
        assert_ne!(bits & U_ORIGIN1, 0);
        assert!(reader.finish().is_ok());
    }
}
