// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 vanilla entity delta codec.
//! Port of `src/network/q2/codecs/vanilla.ts` entity paths and
//! `MSG_WriteDeltaEntity` from `src/network/q2/message.ts`, with the
//! update bits from `src/network/q2/constants.ts`.

use crate::coord::{MessageReader, SizeBuf};

/// `MSG_WriteDeltaEntity` entity-number guard (`state.ts`).
pub const Q2_MAX_EDICTS: usize = 1024;

/// `renderfx` bit selecting the old-origin path (`state.ts`).
pub const Q2_RF_BEAM: i32 = 128;

/// `svc_spawnbaseline` (`constants.ts`, `SvcOpsT`).
pub const Q2_SVC_SPAWNBASELINE: u8 = 14;
/// `svc_packetentities` (`constants.ts`, `SvcOpsT`).
pub const Q2_SVC_PACKETENTITIES: u8 = 18;

/// Update bit: origin x changed.
pub const U_ORIGIN1: u32 = 1 << 0;
/// Update bit: origin y changed.
pub const U_ORIGIN2: u32 = 1 << 1;
/// Update bit: angles y changed.
pub const U_ANGLE2: u32 = 1 << 2;
/// Update bit: angles z changed.
pub const U_ANGLE3: u32 = 1 << 3;
/// Update bit: frame fits one byte.
pub const U_FRAME8: u32 = 1 << 4;
/// Update bit: event present.
pub const U_EVENT: u32 = 1 << 5;
/// Update bit: entity removed.
pub const U_REMOVE: u32 = 1 << 6;
/// Update bit: second bits byte follows.
pub const U_MOREBITS1: u32 = 1 << 7;
/// Update bit: entity number is 16-bit.
pub const U_NUMBER16: u32 = 1 << 8;
/// Update bit: origin z changed.
pub const U_ORIGIN3: u32 = 1 << 9;
/// Update bit: angles x changed.
pub const U_ANGLE1: u32 = 1 << 10;
/// Update bit: `modelindex` changed.
pub const U_MODEL: u32 = 1 << 11;
/// Update bit: `renderfx` fits one byte.
pub const U_RENDERFX8: u32 = 1 << 12;
/// Update bit: `effects` fits one byte.
pub const U_EFFECTS8: u32 = 1 << 14;
/// Update bit: third bits byte follows.
pub const U_MOREBITS2: u32 = 1 << 15;
/// Update bit: `skinnum` fits one byte.
pub const U_SKIN8: u32 = 1 << 16;
/// Update bit: frame is 16-bit.
pub const U_FRAME16: u32 = 1 << 17;
/// Update bit: `renderfx` fits 16 bits.
pub const U_RENDERFX16: u32 = 1 << 18;
/// Update bit: `effects` fits 16 bits.
pub const U_EFFECTS16: u32 = 1 << 19;
/// Update bit: `modelindex2` changed.
pub const U_MODEL2: u32 = 1 << 20;
/// Update bit: `modelindex3` changed.
pub const U_MODEL3: u32 = 1 << 21;
/// Update bit: `modelindex4` changed.
pub const U_MODEL4: u32 = 1 << 22;
/// Update bit: fourth bits byte follows.
pub const U_MOREBITS3: u32 = 1 << 23;
/// Update bit: `old_origin` follows.
pub const U_OLDORIGIN: u32 = 1 << 24;
/// Update bit: `skinnum` fits 16 bits.
pub const U_SKIN16: u32 = 1 << 25;
/// Update bit: `sound` changed.
pub const U_SOUND: u32 = 1 << 26;
/// Update bit: `solid` changed.
pub const U_SOLID: u32 = 1 << 27;

/// Wire-relevant Q2 entity state (`state.ts` `EntityStateT`).
#[derive(Debug, Clone, PartialEq)]
pub struct Q2EntityState {
    pub number: usize,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub old_origin: [f32; 3],
    pub modelindex: u8,
    pub modelindex2: u8,
    pub modelindex3: u8,
    pub modelindex4: u8,
    pub frame: i32,
    pub skinnum: i32,
    pub effects: i32,
    pub renderfx: i32,
    pub solid: u32,
    pub sound: u8,
    pub event: u8,
}

impl Default for Q2EntityState {
    fn default() -> Self {
        Self {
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
            renderfx: 0,
            solid: 0,
            sound: 0,
            event: 0,
        }
    }
}

/// `MSG_WriteDeltaEntity` `ComError(ERR_FATAL)` guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Q2VanillaError {
    /// `to.number == 0`.
    UnsetEntityNumber,
    /// `to.number >= MAX_EDICTS`.
    EntityNumberTooLarge,
}

impl std::fmt::Display for Q2VanillaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsetEntityNumber => write!(f, "Unset entity number"),
            Self::EntityNumberTooLarge => write!(f, "Entity number >= MAX_EDICTS"),
        }
    }
}

impl std::error::Error for Q2VanillaError {}

fn write_angle(writer: &mut SizeBuf, value: f32) {
    writer.write_byte((((value * 256.0) / 360.0).trunc() as i32) as u8);
}

/// Port of `MSG_WriteDeltaEntity`; returns the bytes written.
pub fn write_delta_entity(
    from: &Q2EntityState,
    to: &Q2EntityState,
    writer: &mut SizeBuf,
    force: bool,
    newentity: bool,
) -> Result<usize, Q2VanillaError> {
    if to.number == 0 {
        return Err(Q2VanillaError::UnsetEntityNumber);
    }
    if to.number >= Q2_MAX_EDICTS {
        return Err(Q2VanillaError::EntityNumberTooLarge);
    }
    let start = writer.offset;
    let mut bits: u32 = 0;
    if to.number >= 256 {
        bits |= U_NUMBER16;
    }
    if to.origin[0] != from.origin[0] {
        bits |= U_ORIGIN1;
    }
    if to.origin[1] != from.origin[1] {
        bits |= U_ORIGIN2;
    }
    if to.origin[2] != from.origin[2] {
        bits |= U_ORIGIN3;
    }
    if to.angles[0] != from.angles[0] {
        bits |= U_ANGLE1;
    }
    if to.angles[1] != from.angles[1] {
        bits |= U_ANGLE2;
    }
    if to.angles[2] != from.angles[2] {
        bits |= U_ANGLE3;
    }
    if to.skinnum != from.skinnum {
        if (to.skinnum as u32) < 256 {
            bits |= U_SKIN8;
        } else if (to.skinnum as u32) < 0x10000 {
            bits |= U_SKIN16;
        } else {
            bits |= U_SKIN8 | U_SKIN16;
        }
    }
    if to.frame != from.frame {
        if to.frame < 256 {
            bits |= U_FRAME8;
        } else {
            bits |= U_FRAME16;
        }
    }
    if (to.effects as u32) != (from.effects as u32) {
        if (to.effects as u32) < 256 {
            bits |= U_EFFECTS8;
        } else if (to.effects as u32) < 0x8000 {
            bits |= U_EFFECTS16;
        } else {
            bits |= U_EFFECTS8 | U_EFFECTS16;
        }
    }
    if to.renderfx != from.renderfx {
        if to.renderfx < 256 {
            bits |= U_RENDERFX8;
        } else if to.renderfx < 0x8000 {
            bits |= U_RENDERFX16;
        } else {
            bits |= U_RENDERFX8 | U_RENDERFX16;
        }
    }
    if to.solid != from.solid {
        bits |= U_SOLID;
    }
    if to.event != 0 {
        bits |= U_EVENT;
    }
    if to.modelindex != from.modelindex {
        bits |= U_MODEL;
    }
    if to.modelindex2 != from.modelindex2 {
        bits |= U_MODEL2;
    }
    if to.modelindex3 != from.modelindex3 {
        bits |= U_MODEL3;
    }
    if to.modelindex4 != from.modelindex4 {
        bits |= U_MODEL4;
    }
    if to.sound != from.sound {
        bits |= U_SOUND;
    }
    if newentity || (to.renderfx & Q2_RF_BEAM) != 0 {
        bits |= U_OLDORIGIN;
    }
    if bits == 0 && !force {
        return Ok(0);
    }
    if bits & 0xff00_0000 != 0 {
        bits |= U_MOREBITS3 | U_MOREBITS2 | U_MOREBITS1;
    } else if bits & 0x00ff_0000 != 0 {
        bits |= U_MOREBITS2 | U_MOREBITS1;
    } else if bits & 0x0000_ff00 != 0 {
        bits |= U_MOREBITS1;
    }
    writer.write_byte(bits as u8);
    if bits & 0xff00_0000 != 0 {
        writer.write_byte((bits >> 8) as u8);
        writer.write_byte((bits >> 16) as u8);
        writer.write_byte((bits >> 24) as u8);
    } else if bits & 0x00ff_0000 != 0 {
        writer.write_byte((bits >> 8) as u8);
        writer.write_byte((bits >> 16) as u8);
    } else if bits & 0x0000_ff00 != 0 {
        writer.write_byte((bits >> 8) as u8);
    }
    if bits & U_NUMBER16 != 0 {
        writer.write_short(to.number as i16);
    } else {
        writer.write_byte(to.number as u8);
    }
    if bits & U_MODEL != 0 {
        writer.write_byte(to.modelindex);
    }
    if bits & U_MODEL2 != 0 {
        writer.write_byte(to.modelindex2);
    }
    if bits & U_MODEL3 != 0 {
        writer.write_byte(to.modelindex3);
    }
    if bits & U_MODEL4 != 0 {
        writer.write_byte(to.modelindex4);
    }
    if bits & U_FRAME8 != 0 {
        writer.write_byte(to.frame as u8);
    }
    if bits & U_FRAME16 != 0 {
        writer.write_short(to.frame as i16);
    }
    if bits & U_SKIN8 != 0 && bits & U_SKIN16 != 0 {
        writer.write_long(to.skinnum);
    } else if bits & U_SKIN8 != 0 {
        writer.write_byte(to.skinnum as u8);
    } else if bits & U_SKIN16 != 0 {
        writer.write_short(to.skinnum as i16);
    }
    if bits & (U_EFFECTS8 | U_EFFECTS16) == (U_EFFECTS8 | U_EFFECTS16) {
        writer.write_long(to.effects);
    } else if bits & U_EFFECTS8 != 0 {
        writer.write_byte(to.effects as u8);
    } else if bits & U_EFFECTS16 != 0 {
        writer.write_short(to.effects as i16);
    }
    if bits & (U_RENDERFX8 | U_RENDERFX16) == (U_RENDERFX8 | U_RENDERFX16) {
        writer.write_long(to.renderfx);
    } else if bits & U_RENDERFX8 != 0 {
        writer.write_byte(to.renderfx as u8);
    } else if bits & U_RENDERFX16 != 0 {
        writer.write_short(to.renderfx as i16);
    }
    if bits & U_ORIGIN1 != 0 {
        writer.write_coord(to.origin[0]);
    }
    if bits & U_ORIGIN2 != 0 {
        writer.write_coord(to.origin[1]);
    }
    if bits & U_ORIGIN3 != 0 {
        writer.write_coord(to.origin[2]);
    }
    if bits & U_ANGLE1 != 0 {
        write_angle(writer, to.angles[0]);
    }
    if bits & U_ANGLE2 != 0 {
        write_angle(writer, to.angles[1]);
    }
    if bits & U_ANGLE3 != 0 {
        write_angle(writer, to.angles[2]);
    }
    if bits & U_OLDORIGIN != 0 {
        writer.write_coord(to.old_origin[0]);
        writer.write_coord(to.old_origin[1]);
        writer.write_coord(to.old_origin[2]);
    }
    if bits & U_SOUND != 0 {
        writer.write_byte(to.sound);
    }
    if bits & U_EVENT != 0 {
        writer.write_byte(to.event);
    }
    if bits & U_SOLID != 0 {
        writer.write_short(to.solid as i16);
    }
    Ok(writer.offset - start)
}

/// Port of vanilla `readEntityBits`; updates the diagnostic bit counters
/// and returns `(number, bits)`.
pub fn read_entity_bits(reader: &mut MessageReader<'_>, bitcounts: &mut [i32; 32]) -> (u16, u32) {
    let mut total = reader.byte() as u32;
    if total & U_MOREBITS1 != 0 {
        total |= (reader.byte() as u32) << 8;
    }
    if total & U_MOREBITS2 != 0 {
        total |= (reader.byte() as u32) << 16;
    }
    if total & U_MOREBITS3 != 0 {
        total |= (reader.byte() as u32) << 24;
    }
    for (i, count) in bitcounts.iter_mut().enumerate() {
        if total & (1u32 << i) != 0 {
            *count += 1;
        }
    }
    let number = if total & U_NUMBER16 != 0 {
        reader.short() as u16
    } else {
        reader.byte() as u16
    };
    (number, total)
}

/// Port of vanilla `readDeltaEntity`.
pub fn read_delta_entity(
    from: &Q2EntityState,
    to: &mut Q2EntityState,
    number: u16,
    bits: u32,
    reader: &mut MessageReader<'_>,
) {
    *to = from.clone();
    to.old_origin = from.origin;
    to.number = number as usize;
    if bits & U_MODEL != 0 {
        to.modelindex = reader.byte();
    }
    if bits & U_MODEL2 != 0 {
        to.modelindex2 = reader.byte();
    }
    if bits & U_MODEL3 != 0 {
        to.modelindex3 = reader.byte();
    }
    if bits & U_MODEL4 != 0 {
        to.modelindex4 = reader.byte();
    }
    if bits & U_FRAME8 != 0 {
        to.frame = reader.byte() as i32;
    }
    if bits & U_FRAME16 != 0 {
        to.frame = reader.short() as i32;
    }
    if bits & U_SKIN8 != 0 && bits & U_SKIN16 != 0 {
        to.skinnum = reader.long();
    } else if bits & U_SKIN8 != 0 {
        to.skinnum = reader.byte() as i32;
    } else if bits & U_SKIN16 != 0 {
        to.skinnum = reader.short() as i32;
    }
    if bits & (U_EFFECTS8 | U_EFFECTS16) == (U_EFFECTS8 | U_EFFECTS16) {
        to.effects = reader.long() as u32 as i32;
    } else if bits & U_EFFECTS8 != 0 {
        to.effects = reader.byte() as i32;
    } else if bits & U_EFFECTS16 != 0 {
        to.effects = reader.short() as i32;
    }
    if bits & (U_RENDERFX8 | U_RENDERFX16) == (U_RENDERFX8 | U_RENDERFX16) {
        to.renderfx = reader.long();
    } else if bits & U_RENDERFX8 != 0 {
        to.renderfx = reader.byte() as i32;
    } else if bits & U_RENDERFX16 != 0 {
        to.renderfx = reader.short() as i32;
    }
    if bits & U_ORIGIN1 != 0 {
        to.origin[0] = reader.coord();
    }
    if bits & U_ORIGIN2 != 0 {
        to.origin[1] = reader.coord();
    }
    if bits & U_ORIGIN3 != 0 {
        to.origin[2] = reader.coord();
    }
    if bits & U_ANGLE1 != 0 {
        to.angles[0] = reader.angle();
    }
    if bits & U_ANGLE2 != 0 {
        to.angles[1] = reader.angle();
    }
    if bits & U_ANGLE3 != 0 {
        to.angles[2] = reader.angle();
    }
    if bits & U_OLDORIGIN != 0 {
        to.old_origin = [reader.coord(), reader.coord(), reader.coord()];
    }
    if bits & U_SOUND != 0 {
        to.sound = reader.byte();
    }
    if bits & U_EVENT != 0 {
        to.event = reader.byte();
    } else {
        to.event = 0;
    }
    if bits & U_SOLID != 0 {
        to.solid = reader.short() as u16 as u32;
    }
}

/// Port of vanilla `writeEntityRemove`.
pub fn write_entity_remove(oldnum: usize, writer: &mut SizeBuf) {
    let mut bits = U_REMOVE;
    if oldnum >= 256 {
        bits |= U_NUMBER16 | U_MOREBITS1;
    }
    writer.write_byte(bits as u8);
    if bits & 0x0000_ff00 != 0 {
        writer.write_byte((bits >> 8) as u8);
    }
    if bits & U_NUMBER16 != 0 {
        writer.write_short(oldnum as i16);
    } else {
        writer.write_byte(oldnum as u8);
    }
}

/// Port of vanilla `writeSpawnBaseline` framing (opcode + forced delta).
pub fn write_spawn_baseline(
    base: &Q2EntityState,
    writer: &mut SizeBuf,
) -> Result<usize, Q2VanillaError> {
    writer.write_byte(Q2_SVC_SPAWNBASELINE);
    write_delta_entity(&Q2EntityState::default(), base, writer, true, true)
}

/// Port of vanilla `writePacketEntitiesBegin` (`svc_packetentities`).
pub fn write_packet_entities_begin(writer: &mut SizeBuf) {
    writer.write_byte(Q2_SVC_PACKETENTITIES);
}

/// Port of `writePacketEntities` (`frames.ts`): merge `old`/`current`
/// entity lists, writing updates, baseline-forced additions, and
/// removals in number order.
pub fn write_packet_entities(
    old: &[Q2EntityState],
    current: &[Q2EntityState],
    baseline: &dyn Fn(usize) -> Option<Q2EntityState>,
    max_clients: usize,
    writer: &mut SizeBuf,
) -> Result<(), String> {
    fn ordered(entities: &[Q2EntityState]) -> Result<(), String> {
        let mut previous = 0usize;
        for entity in entities {
            if entity.number <= previous || entity.number > 65535 {
                return Err("Q2 frame entity numbers must be unique and sorted".to_string());
            }
            previous = entity.number;
        }
        Ok(())
    }
    ordered(old)?;
    ordered(current)?;
    write_packet_entities_begin(writer);
    let mut before = 0usize;
    let mut after = 0usize;
    while before < old.len() || after < current.len() {
        let from = old.get(before);
        let to = current.get(after);
        let old_number = from.map(|entity| entity.number).unwrap_or(usize::MAX);
        let new_number = to.map(|entity| entity.number).unwrap_or(usize::MAX);
        if let (Some(from), Some(to)) = (from, to) {
            if old_number == new_number {
                write_delta_entity(from, to, writer, false, to.number <= max_clients)
                    .map_err(|error| error.to_string())?;
                before += 1;
                after += 1;
                continue;
            }
        }
        if let Some(to) = to {
            if new_number < old_number {
                let from = baseline(to.number).unwrap_or_default();
                write_delta_entity(&from, to, writer, true, true)
                    .map_err(|error| error.to_string())?;
                after += 1;
                continue;
            }
        }
        if let Some(from) = from {
            write_entity_remove(from.number, writer);
            before += 1;
            continue;
        }
        return Err("Invalid Q2 packet entity merge".to_string());
    }
    write_packet_entities_end(writer);
    Ok(())
}

/// Port of vanilla `writePacketEntitiesEnd` (`short 0` terminator).
pub fn write_packet_entities_end(writer: &mut SizeBuf) {
    writer.write_short(0);
}

/// `svc_playerinfo` (`constants.ts`, `SvcOpsT`).
pub const Q2_SVC_PLAYERINFO: u8 = 17;
/// `svc_frame` (`constants.ts`, `SvcOpsT`).
pub const Q2_SVC_FRAME: u8 = 20;

/// `MAX_STATS` wire count (`state.ts`).
pub const Q2_MAX_STATS: usize = 32;
/// `MAX_STATS_STORAGE` storage count (`state.ts`).
pub const Q2_MAX_STATS_STORAGE: usize = 64;

/// Player-state flag: `pmove.pm_type` changed.
pub const PS_M_TYPE: u16 = 1 << 0;
/// Player-state flag: `pmove.origin` changed.
pub const PS_M_ORIGIN: u16 = 1 << 1;
/// Player-state flag: `pmove.velocity` changed.
pub const PS_M_VELOCITY: u16 = 1 << 2;
/// Player-state flag: `pmove.pm_time` changed.
pub const PS_M_TIME: u16 = 1 << 3;
/// Player-state flag: `pmove.pm_flags` changed.
pub const PS_M_FLAGS: u16 = 1 << 4;
/// Player-state flag: `pmove.gravity` changed.
pub const PS_M_GRAVITY: u16 = 1 << 5;
/// Player-state flag: `pmove.delta_angles` changed.
pub const PS_M_DELTA_ANGLES: u16 = 1 << 6;
/// Player-state flag: `viewoffset` changed.
pub const PS_VIEWOFFSET: u16 = 1 << 7;
/// Player-state flag: `viewangles` changed.
pub const PS_VIEWANGLES: u16 = 1 << 8;
/// Player-state flag: `kick_angles` changed.
pub const PS_KICKANGLES: u16 = 1 << 9;
/// Player-state flag: `blend` changed.
pub const PS_BLEND: u16 = 1 << 10;
/// Player-state flag: `fov` changed.
pub const PS_FOV: u16 = 1 << 11;
/// Player-state flag: `gunindex` present (always written).
pub const PS_WEAPONINDEX: u16 = 1 << 12;
/// Player-state flag: `gunframe`/`gunoffset`/`gunangles` changed.
pub const PS_WEAPONFRAME: u16 = 1 << 13;
/// Player-state flag: `rdflags` changed.
pub const PS_RDFLAGS: u16 = 1 << 14;

/// `PmTypeT` (`state.ts`): player movement type with exact wire values.
/// Explicit discriminants preserve `PM_GRAPPLE = 5` and `PM_NOCLIP = 6`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum PmTypeT {
    #[default]
    Normal = 0,
    Spectator = 1,
    Dead = 2,
    Gib = 3,
    Freeze = 4,
    Grapple = 5,
    Noclip = 6,
}

impl PmTypeT {
    /// Wire value (as stored in `Q2PmoveState.pm_type`).
    pub fn as_i32(self) -> i32 {
        self as i32
    }

    /// Inverse of `as_i32`; `None` for values outside `0..=6`.
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Normal),
            1 => Some(Self::Spectator),
            2 => Some(Self::Dead),
            3 => Some(Self::Gib),
            4 => Some(Self::Freeze),
            5 => Some(Self::Grapple),
            6 => Some(Self::Noclip),
            _ => None,
        }
    }
}

impl From<PmTypeT> for i32 {
    fn from(value: PmTypeT) -> i32 {
        value as i32
    }
}

/// Wire-relevant Q2 player movement state (`state.ts` `PmoveStateT`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Q2PmoveState {
    pub pm_type: i32,
    pub origin: [i32; 3],
    pub velocity: [i32; 3],
    pub pm_flags: i32,
    pub pm_time: i32,
    pub gravity: i32,
    pub delta_angles: [i16; 3],
    /// Float travel coordinates (rerelease).
    pub origin_f: [f32; 3],
    pub velocity_f: [f32; 3],
    pub delta_angles_f: [f32; 3],
    /// True when delta angles use float encoding.
    pub delta_angle_float: bool,
    pub viewheight: i32,
}

/// Wire-relevant Q2 player state (`state.ts` `PlayerStateT`).
#[derive(Debug, Clone, PartialEq)]
pub struct Q2PlayerState {
    pub pmove: Q2PmoveState,
    pub viewangles: [f32; 3],
    pub viewoffset: [f32; 3],
    pub kick_angles: [f32; 3],
    pub gunangles: [f32; 3],
    pub gunoffset: [f32; 3],
    pub gunindex: i32,
    pub gunframe: i32,
    pub blend: [f32; 4],
    pub fov: i32,
    pub rdflags: i32,
    pub stats: [i16; Q2_MAX_STATS_STORAGE],
    /// Rerelease additions (wire-carried; the vanilla deltas ignore them).
    pub gunskin: i32,
    pub gunrate: i32,
    pub team_id: i32,
    pub damage_blend: [f32; 4],
}

impl Default for Q2PlayerState {
    fn default() -> Self {
        Self {
            pmove: Q2PmoveState::default(),
            viewangles: [0.0; 3],
            viewoffset: [0.0; 3],
            kick_angles: [0.0; 3],
            gunangles: [0.0; 3],
            gunoffset: [0.0; 3],
            gunindex: 0,
            gunframe: 0,
            blend: [0.0; 4],
            fov: 0,
            rdflags: 0,
            stats: [0; Q2_MAX_STATS_STORAGE],
            gunskin: 0,
            gunrate: 0,
            team_id: 0,
            damage_blend: [0.0; 4],
        }
    }
}

fn write_char(writer: &mut SizeBuf, value: f32) {
    writer.write_byte(((value * 4.0).trunc() as i32) as u8);
}

fn write_angle16(writer: &mut SizeBuf, value: f32) {
    // TS ANGLE2SHORT masks to u16; Rust `as i16` would saturate.
    let masked = (((value * 65536.0) / 360.0).trunc() as i32) as u16;
    writer.write_short(masked as i16);
}

fn read_angle16(reader: &mut MessageReader<'_>) -> f32 {
    reader.short() as f32 * (360.0 / 65536.0)
}

/// Port of vanilla `writePlayerStateDelta`; returns the bytes written.
pub fn write_player_state_delta(
    from: &Q2PlayerState,
    to: &Q2PlayerState,
    writer: &mut SizeBuf,
) -> usize {
    let start = writer.offset;
    let mut pflags: u16 = 0;
    if to.pmove.pm_type != from.pmove.pm_type {
        pflags |= PS_M_TYPE;
    }
    if to.pmove.origin != from.pmove.origin {
        pflags |= PS_M_ORIGIN;
    }
    if to.pmove.velocity != from.pmove.velocity {
        pflags |= PS_M_VELOCITY;
    }
    if to.pmove.pm_time != from.pmove.pm_time {
        pflags |= PS_M_TIME;
    }
    if to.pmove.pm_flags != from.pmove.pm_flags {
        pflags |= PS_M_FLAGS;
    }
    if to.pmove.gravity != from.pmove.gravity {
        pflags |= PS_M_GRAVITY;
    }
    if to.pmove.delta_angles != from.pmove.delta_angles {
        pflags |= PS_M_DELTA_ANGLES;
    }
    if to.viewoffset != from.viewoffset {
        pflags |= PS_VIEWOFFSET;
    }
    if to.viewangles != from.viewangles {
        pflags |= PS_VIEWANGLES;
    }
    if to.kick_angles != from.kick_angles {
        pflags |= PS_KICKANGLES;
    }
    if to.blend != from.blend {
        pflags |= PS_BLEND;
    }
    if to.fov != from.fov {
        pflags |= PS_FOV;
    }
    if to.rdflags != from.rdflags {
        pflags |= PS_RDFLAGS;
    }
    if to.gunframe != from.gunframe {
        pflags |= PS_WEAPONFRAME;
    }
    pflags |= PS_WEAPONINDEX;
    writer.write_byte(Q2_SVC_PLAYERINFO);
    writer.write_short(pflags as i16);
    if pflags & PS_M_TYPE != 0 {
        writer.write_byte(to.pmove.pm_type as u8);
    }
    if pflags & PS_M_ORIGIN != 0 {
        for axis in to.pmove.origin {
            writer.write_short(axis as i16);
        }
    }
    if pflags & PS_M_VELOCITY != 0 {
        for axis in to.pmove.velocity {
            writer.write_short(axis as i16);
        }
    }
    if pflags & PS_M_TIME != 0 {
        writer.write_byte(to.pmove.pm_time as u8);
    }
    if pflags & PS_M_FLAGS != 0 {
        writer.write_byte(to.pmove.pm_flags as u8);
    }
    if pflags & PS_M_GRAVITY != 0 {
        writer.write_short(to.pmove.gravity as i16);
    }
    if pflags & PS_M_DELTA_ANGLES != 0 {
        for axis in to.pmove.delta_angles {
            writer.write_short(axis);
        }
    }
    if pflags & PS_VIEWOFFSET != 0 {
        for axis in to.viewoffset {
            write_char(writer, axis);
        }
    }
    if pflags & PS_VIEWANGLES != 0 {
        for axis in to.viewangles {
            write_angle16(writer, axis);
        }
    }
    if pflags & PS_KICKANGLES != 0 {
        for axis in to.kick_angles {
            write_char(writer, axis);
        }
    }
    if pflags & PS_WEAPONINDEX != 0 {
        writer.write_byte(to.gunindex as u8);
    }
    if pflags & PS_WEAPONFRAME != 0 {
        writer.write_byte(to.gunframe as u8);
        for axis in to.gunoffset {
            write_char(writer, axis);
        }
        for axis in to.gunangles {
            write_char(writer, axis);
        }
    }
    if pflags & PS_BLEND != 0 {
        for component in to.blend {
            writer.write_byte(((component * 255.0).trunc() as i32) as u8);
        }
    }
    if pflags & PS_FOV != 0 {
        writer.write_byte(to.fov as u8);
    }
    if pflags & PS_RDFLAGS != 0 {
        writer.write_byte(to.rdflags as u8);
    }
    let mut statbits: u32 = 0;
    for i in 0..Q2_MAX_STATS {
        if to.stats[i] != from.stats[i] {
            statbits |= 1u32 << i;
        }
    }
    writer.write_long(statbits as i32);
    for i in 0..Q2_MAX_STATS {
        if statbits & (1u32 << i) != 0 {
            writer.write_short(to.stats[i]);
        }
    }
    writer.offset - start
}

/// Port of vanilla `readPlayerStateDelta` (no opcode handled here);
/// returns the bytes read.
pub fn read_player_state_delta(
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    reader: &mut MessageReader<'_>,
) -> usize {
    let start = reader.offset;
    *to = from.clone();
    let flags = reader.short() as u16;
    if flags & PS_M_TYPE != 0 {
        to.pmove.pm_type = reader.byte() as i32;
    }
    if flags & PS_M_ORIGIN != 0 {
        for axis in &mut to.pmove.origin {
            *axis = reader.short() as i32;
        }
    }
    if flags & PS_M_VELOCITY != 0 {
        for axis in &mut to.pmove.velocity {
            *axis = reader.short() as i32;
        }
    }
    if flags & PS_M_TIME != 0 {
        to.pmove.pm_time = reader.byte() as i32;
    }
    if flags & PS_M_FLAGS != 0 {
        to.pmove.pm_flags = reader.byte() as i32;
    }
    if flags & PS_M_GRAVITY != 0 {
        to.pmove.gravity = reader.short() as i32;
    }
    if flags & PS_M_DELTA_ANGLES != 0 {
        for axis in &mut to.pmove.delta_angles {
            *axis = reader.short();
        }
    }
    if flags & PS_VIEWOFFSET != 0 {
        for axis in &mut to.viewoffset {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if flags & PS_VIEWANGLES != 0 {
        for axis in &mut to.viewangles {
            *axis = read_angle16(reader);
        }
    }
    if flags & PS_KICKANGLES != 0 {
        for axis in &mut to.kick_angles {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if flags & PS_WEAPONINDEX != 0 {
        to.gunindex = reader.byte() as i32;
    }
    if flags & PS_WEAPONFRAME != 0 {
        to.gunframe = reader.byte() as i32;
        for axis in &mut to.gunoffset {
            *axis = reader.char() as f32 * 0.25;
        }
        for axis in &mut to.gunangles {
            *axis = reader.char() as f32 * 0.25;
        }
    }
    if flags & PS_BLEND != 0 {
        for component in &mut to.blend {
            *component = reader.byte() as f32 / 255.0;
        }
    }
    if flags & PS_FOV != 0 {
        to.fov = reader.byte() as i32;
    }
    if flags & PS_RDFLAGS != 0 {
        to.rdflags = reader.byte() as i32;
    }
    let statbits = reader.long() as u32;
    for i in 0..Q2_MAX_STATS {
        if statbits & (1u32 << i) != 0 {
            to.stats[i] = reader.short();
        }
    }
    reader.offset - start
}

/// `Com_Error(ERR_DROP)` guards for frame sub-opcodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Q2FrameError {
    /// Frame player-state opcode was not `svc_playerinfo`.
    NotPlayerinfo {
        /// The byte found.
        got: u8,
    },
    /// Packet-entities opcode was not `svc_packetentities`.
    NotPacketentities {
        /// The byte found.
        got: u8,
    },
}

impl std::fmt::Display for Q2FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPlayerinfo { got } => {
                write!(f, "CL_ParseFrame: not playerinfo (opcode {got})")
            }
            Self::NotPacketentities { got } => {
                write!(f, "CL_ParseFrame: not packetentities (opcode {got})")
            }
        }
    }
}

impl std::error::Error for Q2FrameError {}

/// Frame header read by vanilla `readFrameHeader`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Q2FrameHeader {
    pub serverframe: i32,
    pub deltaframe: i32,
    pub suppress_count: u8,
    pub area_bytes: u8,
}

/// Port of vanilla `readFrameHeader`; the area bytes are copied out.
pub fn read_frame_header(
    areabits: &mut [u8],
    read_suppress_byte: bool,
    reader: &mut MessageReader<'_>,
) -> Q2FrameHeader {
    let serverframe = reader.long();
    let deltaframe = reader.long();
    let suppress_count = if read_suppress_byte { reader.byte() } else { 0 };
    let len = reader.byte();
    for i in 0..len as usize {
        let byte = reader.byte();
        if let Some(slot) = areabits.get_mut(i) {
            *slot = byte;
        }
    }
    for slot in areabits.iter_mut().skip(len as usize) {
        *slot = 0;
    }
    Q2FrameHeader {
        serverframe,
        deltaframe,
        suppress_count,
        area_bytes: len,
    }
}

/// Vanilla frame-write parameters (`codecs/codec.ts` `FrameWriteParamsT`).
pub struct Q2FrameWriteParams<'a> {
    pub framenum: i32,
    pub lastframe: i32,
    pub suppress_count: u8,
    pub areabits: &'a [u8],
    pub ps_from: Option<&'a Q2PlayerState>,
    pub ps_to: &'a Q2PlayerState,
}

/// Port of vanilla `writeFrame` (entity bytes supplied by `write_entities`).
pub fn write_frame(
    params: &Q2FrameWriteParams<'_>,
    write_entities: &mut dyn FnMut(&mut SizeBuf),
    writer: &mut SizeBuf,
) -> usize {
    let start = writer.offset;
    writer.write_byte(Q2_SVC_FRAME);
    writer.write_long(params.framenum);
    writer.write_long(params.lastframe);
    writer.write_byte(params.suppress_count);
    writer.write_byte(params.areabits.len() as u8);
    for byte in params.areabits {
        writer.write_byte(*byte);
    }
    write_player_state_delta(
        params.ps_from.unwrap_or(&Q2PlayerState::default()),
        params.ps_to,
        writer,
    );
    write_entities(writer);
    writer.offset - start
}

/// Port of vanilla `readFramePlayerstate` (opcode check + delta).
pub fn read_frame_playerstate(
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    reader: &mut MessageReader<'_>,
) -> Result<usize, Q2FrameError> {
    let start = reader.offset;
    let cmd = reader.byte();
    if cmd != Q2_SVC_PLAYERINFO {
        return Err(Q2FrameError::NotPlayerinfo { got: cmd });
    }
    read_player_state_delta(from, to, reader);
    Ok(reader.offset - start)
}

/// Port of vanilla `readPacketEntitiesBegin` (opcode check).
pub fn read_packet_entities_begin(reader: &mut MessageReader<'_>) -> Result<(), Q2FrameError> {
    let cmd = reader.byte();
    if cmd != Q2_SVC_PACKETENTITIES {
        return Err(Q2FrameError::NotPacketentities { got: cmd });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// `createVanillaContext` (`codecs/vanilla.ts`): the vanilla
// `ProtocolCodec` bundled as one context object.
// ---------------------------------------------------------------------------

/// Vanilla codec name (`VANILLA_CODEC.name`).
pub const VANILLA_CODEC_NAME: &str = "vanilla";
/// `VANILLA_CODEC.clcMoveHasChecksum`.
pub const VANILLA_CLC_MOVE_HAS_CHECKSUM: bool = true;
/// `svc_serverdata` (`constants.ts`, `SvcOpsT`).
pub const Q2_SVC_SERVERDATA: u8 = 12;

/// `ServerDataParamsT` subset written by vanilla `writeServerData`.
#[derive(Clone, Debug)]
pub struct Q2ServerDataParams {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i16,
    pub levelname: String,
}

/// `ServerDataReadResultT` subset from vanilla `readServerData`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ServerDataRead {
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i16,
    pub levelname: String,
    pub server_state: i32,
}

/// Vanilla `writeServerData`.
pub fn write_server_data(params: &Q2ServerDataParams, writer: &mut SizeBuf) {
    writer.write_byte(Q2_SVC_SERVERDATA);
    writer.write_long(crate::q2_constants::PROTOCOL_VERSION);
    writer.write_long(params.servercount);
    writer.write_byte(if params.attractloop { 1 } else { 0 });
    writer.write_string(Some(&params.gamedir));
    writer.write_short(params.clientnum);
    writer.write_string(Some(&params.levelname));
}

/// Vanilla `readServerData`.
pub fn read_server_data(reader: &mut MessageReader<'_>) -> Q2ServerDataRead {
    let servercount = reader.long();
    let attractloop = reader.byte() != 0;
    let gamedir = reader.string(256);
    let clientnum = reader.short();
    let levelname = reader.string(256);
    Q2ServerDataRead {
        servercount,
        attractloop,
        gamedir,
        clientnum,
        levelname,
        server_state: 0,
    }
}

/// `createVanillaContext` return (`codecs/vanilla.ts`): the vanilla
/// `ProtocolCodec` (`VANILLA_CODEC`) as one stateful context. The
/// entity-bit reader's `bitcounts` table is the only state.
#[derive(Debug)]
pub struct VanillaContext {
    bitcounts: [i32; 32],
}

impl VanillaContext {
    /// `createVanillaContext(net_message)`.
    pub fn new() -> Self {
        VanillaContext { bitcounts: [0; 32] }
    }

    /// `VANILLA_CODEC.name`.
    pub fn name(&self) -> &'static str {
        VANILLA_CODEC_NAME
    }

    /// `VANILLA_CODEC.clcMoveHasChecksum`.
    pub fn clc_move_has_checksum(&self) -> bool {
        VANILLA_CLC_MOVE_HAS_CHECKSUM
    }

    /// `writeServerData`.
    pub fn write_server_data(&self, params: &Q2ServerDataParams, writer: &mut SizeBuf) {
        write_server_data(params, writer);
    }

    /// `writeDeltaEntity`.
    pub fn write_delta_entity(
        &self,
        from: &Q2EntityState,
        to: &Q2EntityState,
        force: bool,
        new_entity: bool,
        writer: &mut SizeBuf,
    ) -> Result<usize, Q2VanillaError> {
        write_delta_entity(from, to, writer, force, new_entity)
    }

    /// `writeEntityRemove`.
    pub fn write_entity_remove(&self, oldnum: usize, writer: &mut SizeBuf) {
        write_entity_remove(oldnum, writer);
    }

    /// `writePacketEntitiesEnd`.
    pub fn write_packet_entities_end(&self, writer: &mut SizeBuf) {
        write_packet_entities_end(writer);
    }

    /// `writeSpawnBaseline`.
    pub fn write_spawn_baseline(
        &self,
        base: &Q2EntityState,
        writer: &mut SizeBuf,
    ) -> Result<usize, Q2VanillaError> {
        write_spawn_baseline(base, writer)
    }

    /// `writePlayerStateDelta`.
    pub fn write_player_state_delta(
        &self,
        from: &Q2PlayerState,
        to: &Q2PlayerState,
        writer: &mut SizeBuf,
    ) -> usize {
        write_player_state_delta(from, to, writer)
    }

    /// `writePacketEntitiesBegin`.
    pub fn write_packet_entities_begin(&self, writer: &mut SizeBuf) {
        write_packet_entities_begin(writer);
    }

    /// `writeFrame` (entity bytes supplied by `write_entities`).
    pub fn write_frame(
        &self,
        params: &Q2FrameWriteParams<'_>,
        write_entities: &mut dyn FnMut(&mut SizeBuf),
        writer: &mut SizeBuf,
    ) -> usize {
        write_frame(params, write_entities, writer)
    }

    /// `readServerData`.
    pub fn read_server_data(&self, reader: &mut MessageReader<'_>) -> Q2ServerDataRead {
        read_server_data(reader)
    }

    /// `readEntityBits` (the context's `bitcounts` accumulate).
    pub fn read_entity_bits(&mut self, reader: &mut MessageReader<'_>) -> (u16, u32) {
        read_entity_bits(reader, &mut self.bitcounts)
    }

    /// `readDeltaEntity`.
    pub fn read_delta_entity(
        &self,
        from: &Q2EntityState,
        to: &mut Q2EntityState,
        number: u16,
        bits: u32,
        reader: &mut MessageReader<'_>,
    ) {
        read_delta_entity(from, to, number, bits, reader)
    }

    /// `readPlayerStateDelta`.
    pub fn read_player_state_delta(
        &self,
        from: &Q2PlayerState,
        to: &mut Q2PlayerState,
        reader: &mut MessageReader<'_>,
    ) -> usize {
        read_player_state_delta(from, to, reader)
    }

    /// `readFrameHeader`.
    pub fn read_frame_header(
        &self,
        areabits: &mut [u8],
        read_suppress_byte: bool,
        reader: &mut MessageReader<'_>,
    ) -> Q2FrameHeader {
        read_frame_header(areabits, read_suppress_byte, reader)
    }

    /// `readFramePlayerstate`.
    pub fn read_frame_playerstate(
        &self,
        from: &Q2PlayerState,
        to: &mut Q2PlayerState,
        reader: &mut MessageReader<'_>,
    ) -> Result<usize, Q2FrameError> {
        read_frame_playerstate(from, to, reader)
    }

    /// `readPacketEntitiesBegin`.
    pub fn read_packet_entities_begin(
        &self,
        reader: &mut MessageReader<'_>,
    ) -> Result<(), Q2FrameError> {
        read_packet_entities_begin(reader)
    }
}

/// `createVanillaContext` (`codecs/vanilla.ts`).
pub fn create_vanilla_context() -> VanillaContext {
    VanillaContext::new()
}
