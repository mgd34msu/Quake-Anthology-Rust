// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 temporary entity (fx) stream decoding.
//! Port of `src/network/q2/temp-entities.ts`.

use quake_contracts::math::Vec3;

use crate::coord::MessageReader;

/// `Q2TempType` (`q2proto_internal_protocol.h`).
pub const TE_GUNSHOT: u8 = 0;
pub const TE_BLOOD: u8 = 1;
pub const TE_BLASTER: u8 = 2;
pub const TE_RAILTRAIL: u8 = 3;
pub const TE_SHOTGUN: u8 = 4;
pub const TE_EXPLOSION1: u8 = 5;
pub const TE_EXPLOSION2: u8 = 6;
pub const TE_ROCKET_EXPLOSION: u8 = 7;
pub const TE_GRENADE_EXPLOSION: u8 = 8;
pub const TE_SPARKS: u8 = 9;
pub const TE_SPLASH: u8 = 10;
pub const TE_BUBBLETRAIL: u8 = 11;
pub const TE_SCREEN_SPARKS: u8 = 12;
pub const TE_SHIELD_SPARKS: u8 = 13;
pub const TE_BULLET_SPARKS: u8 = 14;
pub const TE_LASER_SPARKS: u8 = 15;
pub const TE_PARASITE_ATTACK: u8 = 16;
pub const TE_ROCKET_EXPLOSION_WATER: u8 = 17;
pub const TE_GRENADE_EXPLOSION_WATER: u8 = 18;
pub const TE_MEDIC_CABLE_ATTACK: u8 = 19;
pub const TE_BFG_EXPLOSION: u8 = 20;
pub const TE_BFG_BIGEXPLOSION: u8 = 21;
pub const TE_BOSSTPORT: u8 = 22;
pub const TE_BFG_LASER: u8 = 23;
pub const TE_GRAPPLE_CABLE: u8 = 24;
pub const TE_WELDING_SPARKS: u8 = 25;
pub const TE_GREENBLOOD: u8 = 26;
pub const TE_BLUEHYPERBLASTER: u8 = 27;
pub const TE_PLASMA_EXPLOSION: u8 = 28;
pub const TE_TUNNEL_SPARKS: u8 = 29;
pub const TE_BLASTER2: u8 = 30;
pub const TE_RAILTRAIL2: u8 = 31;
pub const TE_FLAME: u8 = 32;
pub const TE_LIGHTNING: u8 = 33;
pub const TE_DEBUGTRAIL: u8 = 34;
pub const TE_PLAIN_EXPLOSION: u8 = 35;
pub const TE_FLASHLIGHT: u8 = 36;
pub const TE_FORCEWALL: u8 = 37;
pub const TE_HEATBEAM: u8 = 38;
pub const TE_MONSTER_HEATBEAM: u8 = 39;
pub const TE_STEAM: u8 = 40;
pub const TE_BUBBLETRAIL2: u8 = 41;
pub const TE_MOREBLOOD: u8 = 42;
pub const TE_HEATBEAM_SPARKS: u8 = 43;
pub const TE_HEATBEAM_STEAM: u8 = 44;
pub const TE_CHAINFIST_SMOKE: u8 = 45;
pub const TE_ELECTRIC_SPARKS: u8 = 46;
pub const TE_TRACKER_EXPLOSION: u8 = 47;
pub const TE_TELEPORT_EFFECT: u8 = 48;
pub const TE_DBALL_GOAL: u8 = 49;
pub const TE_WIDOWBEAMOUT: u8 = 50;
pub const TE_NUKEBLAST: u8 = 51;
pub const TE_WIDOWSPLASH: u8 = 52;
pub const TE_EXPLOSION1_BIG: u8 = 53;
pub const TE_EXPLOSION1_NP: u8 = 54;
pub const TE_FLECHETTE: u8 = 55;
pub const TE_BLUEHYPERBLASTER_2: u8 = 56;
pub const TE_BFG_ZAP: u8 = 57;
pub const TE_BERSERK_SLAM: u8 = 58;
pub const TE_GRAPPLE_CABLE_2: u8 = 59;
pub const TE_POWER_SPLASH: u8 = 60;
pub const TE_LIGHTNING_BEAM: u8 = 61;
pub const TE_EXPLOSION1_NL: u8 = 62;
pub const TE_EXPLOSION2_NL: u8 = 63;
pub const TE_Q2PRO_DAMAGE_DEALT: u8 = 128;

pub const NUM_VERTEX_NORMALS: usize = 162;

/// `bytedirs` from `q2/anorms.ts` (mechanical extraction).
pub const BYTCHAR_DIRS: [Vec3; NUM_VERTEX_NORMALS] = [
    Vec3 {
        x: -0.525731,
        y: 0.0,
        z: 0.850651,
    },
    Vec3 {
        x: -0.442863,
        y: 0.238856,
        z: 0.864188,
    },
    Vec3 {
        x: -0.295242,
        y: 0.0,
        z: 0.955423,
    },
    Vec3 {
        x: -0.309017,
        y: 0.5,
        z: 0.809017,
    },
    Vec3 {
        x: -0.16246,
        y: 0.262866,
        z: 0.951056,
    },
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    },
    Vec3 {
        x: 0.0,
        y: 0.850651,
        z: 0.525731,
    },
    Vec3 {
        x: -0.147621,
        y: 0.716567,
        z: 0.681718,
    },
    Vec3 {
        x: 0.147621,
        y: 0.716567,
        z: 0.681718,
    },
    Vec3 {
        x: 0.0,
        y: 0.525731,
        z: 0.850651,
    },
    Vec3 {
        x: 0.309017,
        y: 0.5,
        z: 0.809017,
    },
    Vec3 {
        x: 0.525731,
        y: 0.0,
        z: 0.850651,
    },
    Vec3 {
        x: 0.295242,
        y: 0.0,
        z: 0.955423,
    },
    Vec3 {
        x: 0.442863,
        y: 0.238856,
        z: 0.864188,
    },
    Vec3 {
        x: 0.16246,
        y: 0.262866,
        z: 0.951056,
    },
    Vec3 {
        x: -0.681718,
        y: 0.147621,
        z: 0.716567,
    },
    Vec3 {
        x: -0.809017,
        y: 0.309017,
        z: 0.5,
    },
    Vec3 {
        x: -0.587785,
        y: 0.425325,
        z: 0.688191,
    },
    Vec3 {
        x: -0.850651,
        y: 0.525731,
        z: 0.0,
    },
    Vec3 {
        x: -0.864188,
        y: 0.442863,
        z: 0.238856,
    },
    Vec3 {
        x: -0.716567,
        y: 0.681718,
        z: 0.147621,
    },
    Vec3 {
        x: -0.688191,
        y: 0.587785,
        z: 0.425325,
    },
    Vec3 {
        x: -0.5,
        y: 0.809017,
        z: 0.309017,
    },
    Vec3 {
        x: -0.238856,
        y: 0.864188,
        z: 0.442863,
    },
    Vec3 {
        x: -0.425325,
        y: 0.688191,
        z: 0.587785,
    },
    Vec3 {
        x: -0.716567,
        y: 0.681718,
        z: -0.147621,
    },
    Vec3 {
        x: -0.5,
        y: 0.809017,
        z: -0.309017,
    },
    Vec3 {
        x: -0.525731,
        y: 0.850651,
        z: 0.0,
    },
    Vec3 {
        x: 0.0,
        y: 0.850651,
        z: -0.525731,
    },
    Vec3 {
        x: -0.238856,
        y: 0.864188,
        z: -0.442863,
    },
    Vec3 {
        x: 0.0,
        y: 0.955423,
        z: -0.295242,
    },
    Vec3 {
        x: -0.262866,
        y: 0.951056,
        z: -0.16246,
    },
    Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    },
    Vec3 {
        x: 0.0,
        y: 0.955423,
        z: 0.295242,
    },
    Vec3 {
        x: -0.262866,
        y: 0.951056,
        z: 0.16246,
    },
    Vec3 {
        x: 0.238856,
        y: 0.864188,
        z: 0.442863,
    },
    Vec3 {
        x: 0.262866,
        y: 0.951056,
        z: 0.16246,
    },
    Vec3 {
        x: 0.5,
        y: 0.809017,
        z: 0.309017,
    },
    Vec3 {
        x: 0.238856,
        y: 0.864188,
        z: -0.442863,
    },
    Vec3 {
        x: 0.262866,
        y: 0.951056,
        z: -0.16246,
    },
    Vec3 {
        x: 0.5,
        y: 0.809017,
        z: -0.309017,
    },
    Vec3 {
        x: 0.850651,
        y: 0.525731,
        z: 0.0,
    },
    Vec3 {
        x: 0.716567,
        y: 0.681718,
        z: 0.147621,
    },
    Vec3 {
        x: 0.716567,
        y: 0.681718,
        z: -0.147621,
    },
    Vec3 {
        x: 0.525731,
        y: 0.850651,
        z: 0.0,
    },
    Vec3 {
        x: 0.425325,
        y: 0.688191,
        z: 0.587785,
    },
    Vec3 {
        x: 0.864188,
        y: 0.442863,
        z: 0.238856,
    },
    Vec3 {
        x: 0.688191,
        y: 0.587785,
        z: 0.425325,
    },
    Vec3 {
        x: 0.809017,
        y: 0.309017,
        z: 0.5,
    },
    Vec3 {
        x: 0.681718,
        y: 0.147621,
        z: 0.716567,
    },
    Vec3 {
        x: 0.587785,
        y: 0.425325,
        z: 0.688191,
    },
    Vec3 {
        x: 0.955423,
        y: 0.295242,
        z: 0.0,
    },
    Vec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    },
    Vec3 {
        x: 0.951056,
        y: 0.16246,
        z: 0.262866,
    },
    Vec3 {
        x: 0.850651,
        y: -0.525731,
        z: 0.0,
    },
    Vec3 {
        x: 0.955423,
        y: -0.295242,
        z: 0.0,
    },
    Vec3 {
        x: 0.864188,
        y: -0.442863,
        z: 0.238856,
    },
    Vec3 {
        x: 0.951056,
        y: -0.16246,
        z: 0.262866,
    },
    Vec3 {
        x: 0.809017,
        y: -0.309017,
        z: 0.5,
    },
    Vec3 {
        x: 0.681718,
        y: -0.147621,
        z: 0.716567,
    },
    Vec3 {
        x: 0.850651,
        y: 0.0,
        z: 0.525731,
    },
    Vec3 {
        x: 0.864188,
        y: 0.442863,
        z: -0.238856,
    },
    Vec3 {
        x: 0.809017,
        y: 0.309017,
        z: -0.5,
    },
    Vec3 {
        x: 0.951056,
        y: 0.16246,
        z: -0.262866,
    },
    Vec3 {
        x: 0.525731,
        y: 0.0,
        z: -0.850651,
    },
    Vec3 {
        x: 0.681718,
        y: 0.147621,
        z: -0.716567,
    },
    Vec3 {
        x: 0.681718,
        y: -0.147621,
        z: -0.716567,
    },
    Vec3 {
        x: 0.850651,
        y: 0.0,
        z: -0.525731,
    },
    Vec3 {
        x: 0.809017,
        y: -0.309017,
        z: -0.5,
    },
    Vec3 {
        x: 0.864188,
        y: -0.442863,
        z: -0.238856,
    },
    Vec3 {
        x: 0.951056,
        y: -0.16246,
        z: -0.262866,
    },
    Vec3 {
        x: 0.147621,
        y: 0.716567,
        z: -0.681718,
    },
    Vec3 {
        x: 0.309017,
        y: 0.5,
        z: -0.809017,
    },
    Vec3 {
        x: 0.425325,
        y: 0.688191,
        z: -0.587785,
    },
    Vec3 {
        x: 0.442863,
        y: 0.238856,
        z: -0.864188,
    },
    Vec3 {
        x: 0.587785,
        y: 0.425325,
        z: -0.688191,
    },
    Vec3 {
        x: 0.688191,
        y: 0.587785,
        z: -0.425325,
    },
    Vec3 {
        x: -0.147621,
        y: 0.716567,
        z: -0.681718,
    },
    Vec3 {
        x: -0.309017,
        y: 0.5,
        z: -0.809017,
    },
    Vec3 {
        x: 0.0,
        y: 0.525731,
        z: -0.850651,
    },
    Vec3 {
        x: -0.525731,
        y: 0.0,
        z: -0.850651,
    },
    Vec3 {
        x: -0.442863,
        y: 0.238856,
        z: -0.864188,
    },
    Vec3 {
        x: -0.295242,
        y: 0.0,
        z: -0.955423,
    },
    Vec3 {
        x: -0.16246,
        y: 0.262866,
        z: -0.951056,
    },
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: -1.0,
    },
    Vec3 {
        x: 0.295242,
        y: 0.0,
        z: -0.955423,
    },
    Vec3 {
        x: 0.16246,
        y: 0.262866,
        z: -0.951056,
    },
    Vec3 {
        x: -0.442863,
        y: -0.238856,
        z: -0.864188,
    },
    Vec3 {
        x: -0.309017,
        y: -0.5,
        z: -0.809017,
    },
    Vec3 {
        x: -0.16246,
        y: -0.262866,
        z: -0.951056,
    },
    Vec3 {
        x: 0.0,
        y: -0.850651,
        z: -0.525731,
    },
    Vec3 {
        x: -0.147621,
        y: -0.716567,
        z: -0.681718,
    },
    Vec3 {
        x: 0.147621,
        y: -0.716567,
        z: -0.681718,
    },
    Vec3 {
        x: 0.0,
        y: -0.525731,
        z: -0.850651,
    },
    Vec3 {
        x: 0.309017,
        y: -0.5,
        z: -0.809017,
    },
    Vec3 {
        x: 0.442863,
        y: -0.238856,
        z: -0.864188,
    },
    Vec3 {
        x: 0.16246,
        y: -0.262866,
        z: -0.951056,
    },
    Vec3 {
        x: 0.238856,
        y: -0.864188,
        z: -0.442863,
    },
    Vec3 {
        x: 0.5,
        y: -0.809017,
        z: -0.309017,
    },
    Vec3 {
        x: 0.425325,
        y: -0.688191,
        z: -0.587785,
    },
    Vec3 {
        x: 0.716567,
        y: -0.681718,
        z: -0.147621,
    },
    Vec3 {
        x: 0.688191,
        y: -0.587785,
        z: -0.425325,
    },
    Vec3 {
        x: 0.587785,
        y: -0.425325,
        z: -0.688191,
    },
    Vec3 {
        x: 0.0,
        y: -0.955423,
        z: -0.295242,
    },
    Vec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    },
    Vec3 {
        x: 0.262866,
        y: -0.951056,
        z: -0.16246,
    },
    Vec3 {
        x: 0.0,
        y: -0.850651,
        z: 0.525731,
    },
    Vec3 {
        x: 0.0,
        y: -0.955423,
        z: 0.295242,
    },
    Vec3 {
        x: 0.238856,
        y: -0.864188,
        z: 0.442863,
    },
    Vec3 {
        x: 0.262866,
        y: -0.951056,
        z: 0.16246,
    },
    Vec3 {
        x: 0.5,
        y: -0.809017,
        z: 0.309017,
    },
    Vec3 {
        x: 0.716567,
        y: -0.681718,
        z: 0.147621,
    },
    Vec3 {
        x: 0.525731,
        y: -0.850651,
        z: 0.0,
    },
    Vec3 {
        x: -0.238856,
        y: -0.864188,
        z: -0.442863,
    },
    Vec3 {
        x: -0.5,
        y: -0.809017,
        z: -0.309017,
    },
    Vec3 {
        x: -0.262866,
        y: -0.951056,
        z: -0.16246,
    },
    Vec3 {
        x: -0.850651,
        y: -0.525731,
        z: 0.0,
    },
    Vec3 {
        x: -0.716567,
        y: -0.681718,
        z: -0.147621,
    },
    Vec3 {
        x: -0.716567,
        y: -0.681718,
        z: 0.147621,
    },
    Vec3 {
        x: -0.525731,
        y: -0.850651,
        z: 0.0,
    },
    Vec3 {
        x: -0.5,
        y: -0.809017,
        z: 0.309017,
    },
    Vec3 {
        x: -0.238856,
        y: -0.864188,
        z: 0.442863,
    },
    Vec3 {
        x: -0.262866,
        y: -0.951056,
        z: 0.16246,
    },
    Vec3 {
        x: -0.864188,
        y: -0.442863,
        z: 0.238856,
    },
    Vec3 {
        x: -0.809017,
        y: -0.309017,
        z: 0.5,
    },
    Vec3 {
        x: -0.688191,
        y: -0.587785,
        z: 0.425325,
    },
    Vec3 {
        x: -0.681718,
        y: -0.147621,
        z: 0.716567,
    },
    Vec3 {
        x: -0.442863,
        y: -0.238856,
        z: 0.864188,
    },
    Vec3 {
        x: -0.587785,
        y: -0.425325,
        z: 0.688191,
    },
    Vec3 {
        x: -0.309017,
        y: -0.5,
        z: 0.809017,
    },
    Vec3 {
        x: -0.147621,
        y: -0.716567,
        z: 0.681718,
    },
    Vec3 {
        x: -0.425325,
        y: -0.688191,
        z: 0.587785,
    },
    Vec3 {
        x: -0.16246,
        y: -0.262866,
        z: 0.951056,
    },
    Vec3 {
        x: 0.442863,
        y: -0.238856,
        z: 0.864188,
    },
    Vec3 {
        x: 0.16246,
        y: -0.262866,
        z: 0.951056,
    },
    Vec3 {
        x: 0.309017,
        y: -0.5,
        z: 0.809017,
    },
    Vec3 {
        x: 0.147621,
        y: -0.716567,
        z: 0.681718,
    },
    Vec3 {
        x: 0.0,
        y: -0.525731,
        z: 0.850651,
    },
    Vec3 {
        x: 0.425325,
        y: -0.688191,
        z: 0.587785,
    },
    Vec3 {
        x: 0.587785,
        y: -0.425325,
        z: 0.688191,
    },
    Vec3 {
        x: 0.688191,
        y: -0.587785,
        z: 0.425325,
    },
    Vec3 {
        x: -0.955423,
        y: 0.295242,
        z: 0.0,
    },
    Vec3 {
        x: -0.951056,
        y: 0.16246,
        z: 0.262866,
    },
    Vec3 {
        x: -1.0,
        y: 0.0,
        z: 0.0,
    },
    Vec3 {
        x: -0.850651,
        y: 0.0,
        z: 0.525731,
    },
    Vec3 {
        x: -0.955423,
        y: -0.295242,
        z: 0.0,
    },
    Vec3 {
        x: -0.951056,
        y: -0.16246,
        z: 0.262866,
    },
    Vec3 {
        x: -0.864188,
        y: 0.442863,
        z: -0.238856,
    },
    Vec3 {
        x: -0.951056,
        y: 0.16246,
        z: -0.262866,
    },
    Vec3 {
        x: -0.809017,
        y: 0.309017,
        z: -0.5,
    },
    Vec3 {
        x: -0.864188,
        y: -0.442863,
        z: -0.238856,
    },
    Vec3 {
        x: -0.951056,
        y: -0.16246,
        z: -0.262866,
    },
    Vec3 {
        x: -0.809017,
        y: -0.309017,
        z: -0.5,
    },
    Vec3 {
        x: -0.681718,
        y: 0.147621,
        z: -0.716567,
    },
    Vec3 {
        x: -0.681718,
        y: -0.147621,
        z: -0.716567,
    },
    Vec3 {
        x: -0.850651,
        y: 0.0,
        z: -0.525731,
    },
    Vec3 {
        x: -0.688191,
        y: 0.587785,
        z: -0.425325,
    },
    Vec3 {
        x: -0.587785,
        y: 0.425325,
        z: -0.688191,
    },
    Vec3 {
        x: -0.425325,
        y: 0.688191,
        z: -0.587785,
    },
    Vec3 {
        x: -0.425325,
        y: -0.688191,
        z: -0.587785,
    },
    Vec3 {
        x: -0.587785,
        y: -0.425325,
        z: -0.688191,
    },
    Vec3 {
        x: -0.688191,
        y: -0.587785,
        z: -0.425325,
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IntFieldName {
    Entity1,
    Entity2,
    Count,
    Color,
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VecFieldName {
    Position1,
    Position2,
    Direction,
    Offset,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q2TempField {
    Integer { name: IntFieldName, value: i32 },
    Vector { name: VecFieldName, value: Vec3 },
}

#[derive(Clone, Debug)]
pub struct Q2TempEntity {
    pub temp_type: u8,
    pub fields: Vec<Q2TempField>,
    pub raw: Vec<u8>,
}

/// Q2PRO 23-bit coordinate word.
pub fn read_q2pro_int23(reader: &mut MessageReader, previous: i32) -> i32 {
    let word = reader.short() as i32;
    if word & 1 != 0 {
        let extended = reader.char() as i32;
        ((word & 0xffff) | (extended << 16)) >> 1
    } else {
        previous + (word >> 1)
    }
}

pub fn read_game_position(reader: &mut MessageReader, floating: bool, int23: bool) -> Vec3 {
    let read = |reader: &mut MessageReader| -> f32 {
        if int23 {
            read_q2pro_int23(reader, 0) as f32 / 8.0
        } else if floating {
            reader.float()
        } else {
            reader.short() as f32 / 8.0
        }
    };
    Vec3 {
        x: read(reader),
        y: read(reader),
        z: read(reader),
    }
}

fn push_int(fields: &mut Vec<Q2TempField>, name: IntFieldName, value: i32) {
    fields.push(Q2TempField::Integer { name, value });
}

fn push_pos(
    fields: &mut Vec<Q2TempField>,
    reader: &mut MessageReader,
    name: VecFieldName,
    floating: bool,
    int23: bool,
) {
    fields.push(Q2TempField::Vector {
        name,
        value: read_game_position(reader, floating, int23),
    });
}

fn push_dir(
    fields: &mut Vec<Q2TempField>,
    reader: &mut MessageReader,
) -> std::result::Result<(), String> {
    fields.push(Q2TempField::Vector {
        name: VecFieldName::Direction,
        value: read_dir(reader)?,
    });
    Ok(())
}

fn read_dir(reader: &mut MessageReader) -> std::result::Result<Vec3, String> {
    let index = reader.byte() as usize;
    if index >= NUM_VERTEX_NORMALS {
        return Err("MSF_ReadDir: out of range".to_string());
    }
    Ok(BYTCHAR_DIRS[index])
}

/// Decodes one temporary entity (q2proto_read_gamemsg.inc).
pub fn read_temp_entity(
    reader: &mut MessageReader,
    floating: bool,
    q2pro_extended: bool,
    int23: bool,
) -> std::result::Result<Q2TempEntity, String> {
    let start = reader.offset;
    let temp_type = reader.byte();
    let mut fields: Vec<Q2TempField> = Vec::new();
    match temp_type {
        TE_BLOOD
        | TE_GUNSHOT
        | TE_SPARKS
        | TE_BULLET_SPARKS
        | TE_SCREEN_SPARKS
        | TE_SHIELD_SPARKS
        | TE_SHOTGUN
        | TE_BLASTER
        | TE_GREENBLOOD
        | TE_BLASTER2
        | TE_FLECHETTE
        | TE_HEATBEAM_SPARKS
        | TE_HEATBEAM_STEAM
        | TE_MOREBLOOD
        | TE_ELECTRIC_SPARKS
        | TE_BLUEHYPERBLASTER_2
        | TE_BERSERK_SLAM => {
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_dir(&mut fields, reader)?;
        }
        TE_SPLASH | TE_LASER_SPARKS | TE_WELDING_SPARKS | TE_TUNNEL_SPARKS => {
            push_int(&mut fields, IntFieldName::Count, reader.byte() as i32);
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_dir(&mut fields, reader)?;
            push_int(&mut fields, IntFieldName::Color, reader.byte() as i32);
        }
        TE_BLUEHYPERBLASTER | TE_RAILTRAIL | TE_RAILTRAIL2 | TE_BUBBLETRAIL | TE_DEBUGTRAIL
        | TE_BUBBLETRAIL2 | TE_BFG_LASER | TE_BFG_ZAP => {
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position2,
                floating,
                int23,
            );
        }
        TE_GRENADE_EXPLOSION
        | TE_GRENADE_EXPLOSION_WATER
        | TE_EXPLOSION2
        | TE_PLASMA_EXPLOSION
        | TE_ROCKET_EXPLOSION
        | TE_ROCKET_EXPLOSION_WATER
        | TE_EXPLOSION1
        | TE_EXPLOSION1_NP
        | TE_EXPLOSION1_BIG
        | TE_BFG_EXPLOSION
        | TE_BFG_BIGEXPLOSION
        | TE_BOSSTPORT
        | TE_PLAIN_EXPLOSION
        | TE_CHAINFIST_SMOKE
        | TE_TRACKER_EXPLOSION
        | TE_TELEPORT_EFFECT
        | TE_DBALL_GOAL
        | TE_WIDOWSPLASH
        | TE_NUKEBLAST
        | TE_EXPLOSION1_NL
        | TE_EXPLOSION2_NL => {
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
        }
        TE_PARASITE_ATTACK
        | TE_MEDIC_CABLE_ATTACK
        | TE_HEATBEAM
        | TE_MONSTER_HEATBEAM
        | TE_GRAPPLE_CABLE_2
        | TE_LIGHTNING_BEAM => {
            push_int(&mut fields, IntFieldName::Entity1, reader.short() as i32);
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position2,
                floating,
                int23,
            );
        }
        TE_GRAPPLE_CABLE => {
            push_int(&mut fields, IntFieldName::Entity1, reader.short() as i32);
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position2,
                floating,
                int23,
            );
            push_pos(&mut fields, reader, VecFieldName::Offset, floating, int23);
        }
        TE_LIGHTNING => {
            push_int(&mut fields, IntFieldName::Entity1, reader.short() as i32);
            push_int(&mut fields, IntFieldName::Entity2, reader.short() as i32);
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position2,
                floating,
                int23,
            );
        }
        TE_FLASHLIGHT => {
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_int(&mut fields, IntFieldName::Entity1, reader.short() as i32);
        }
        TE_FORCEWALL => {
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position2,
                floating,
                int23,
            );
            push_int(&mut fields, IntFieldName::Color, reader.byte() as i32);
        }
        TE_STEAM => {
            let entity = reader.short() as i32;
            push_int(&mut fields, IntFieldName::Entity1, entity);
            push_int(&mut fields, IntFieldName::Count, reader.byte() as i32);
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
            push_dir(&mut fields, reader)?;
            push_int(&mut fields, IntFieldName::Color, reader.byte() as i32);
            push_int(&mut fields, IntFieldName::Entity2, reader.short() as i32);
            if entity != -1 {
                push_int(&mut fields, IntFieldName::Time, reader.long());
            }
        }
        TE_WIDOWBEAMOUT => {
            push_int(&mut fields, IntFieldName::Entity1, reader.short() as i32);
            push_pos(
                &mut fields,
                reader,
                VecFieldName::Position1,
                floating,
                int23,
            );
        }
        TE_POWER_SPLASH => {
            push_int(&mut fields, IntFieldName::Entity1, reader.short() as i32);
            push_int(&mut fields, IntFieldName::Count, reader.byte() as i32);
        }
        TE_Q2PRO_DAMAGE_DEALT => {
            if !q2pro_extended {
                return Err("Q2PRO damage event needs its game message dialect".to_string());
            }
            push_int(&mut fields, IntFieldName::Count, reader.short() as i32);
        }
        other => return Err(format!("Unknown Q2 temporary entity {other}")),
    }
    reader.finish()?;
    Ok(Q2TempEntity {
        temp_type,
        fields,
        raw: reader.data_slice(start, reader.offset).to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coord::SizeBuf;

    fn test_fields(bytes: &[u8]) -> (Q2TempEntity, Vec<u8>) {
        let mut reader = MessageReader::new(bytes);
        let entity = read_temp_entity(&mut reader, false, false, false).unwrap();
        (entity, bytes.to_vec())
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn blood_fields_match_oracle() {
        let bytes = unhex("014300e7ff800005");
        let (entity, _) = test_fields(&bytes);
        assert_eq!(entity.temp_type, TE_BLOOD);
        assert_eq!(
            entity.fields,
            vec![
                Q2TempField::Vector {
                    name: VecFieldName::Position1,
                    value: vec3(8.375, -3.125, 16.0),
                },
                Q2TempField::Vector {
                    name: VecFieldName::Direction,
                    value: vec3(0.0, 0.0, 1.0),
                },
            ]
        );
        assert_eq!(entity.raw, bytes);
    }

    #[test]
    fn splash_and_lightning() {
        let splash_bytes = unhex("0a14080010001800054d");
        let (splash, _) = test_fields(&splash_bytes);
        assert_eq!(
            splash.fields,
            vec![
                Q2TempField::Integer {
                    name: IntFieldName::Count,
                    value: 20
                },
                Q2TempField::Vector {
                    name: VecFieldName::Position1,
                    value: vec3(1.0, 2.0, 3.0),
                },
                Q2TempField::Vector {
                    name: VecFieldName::Direction,
                    value: vec3(0.0, 0.0, 1.0),
                },
                Q2TempField::Integer {
                    name: IntFieldName::Color,
                    value: 77
                },
            ]
        );
        let lightning_bytes = unhex("212c012d01080008000800100010001000");
        let (lightning, _) = test_fields(&lightning_bytes);
        assert_eq!(
            lightning.fields,
            vec![
                Q2TempField::Integer {
                    name: IntFieldName::Entity1,
                    value: 300
                },
                Q2TempField::Integer {
                    name: IntFieldName::Entity2,
                    value: 301
                },
                Q2TempField::Vector {
                    name: VecFieldName::Position1,
                    value: vec3(1.0, 1.0, 1.0),
                },
                Q2TempField::Vector {
                    name: VecFieldName::Position2,
                    value: vec3(2.0, 2.0, 2.0),
                },
            ]
        );
    }

    #[test]
    fn steam_time_conditional() {
        let no_time = unhex("28ffff0708000800080005423700");
        let (a, _) = test_fields(&no_time);
        assert!(!a.fields.iter().any(|f| matches!(
            f,
            Q2TempField::Integer {
                name: IntFieldName::Time,
                ..
            }
        )));
        let with_time = unhex("282a00070800080008000542370040e20100");
        let (b, _) = test_fields(&with_time);
        assert_eq!(
            b.fields.last().unwrap(),
            &Q2TempField::Integer {
                name: IntFieldName::Time,
                value: 123456
            }
        );
    }

    #[test]
    fn error_cases() {
        let unknown = unhex("c8");
        let mut reader = MessageReader::new(&unknown);
        let error = read_temp_entity(&mut reader, false, false, false).unwrap_err();
        assert_eq!(error, "Unknown Q2 temporary entity 200");
        let damage = unhex("803700");
        let mut reader = MessageReader::new(&damage);
        let error = read_temp_entity(&mut reader, false, false, false).unwrap_err();
        assert_eq!(error, "Q2PRO damage event needs its game message dialect");
    }

    #[test]
    fn sizebuf_round_trip_construction() {
        // Wire bytes built with SizeBuf decode identically to the oracle.
        let mut buffer = SizeBuf::new(64);
        buffer.write_byte(TE_RAILTRAIL);
        buffer.write_coord(0.0);
        buffer.write_coord(0.0);
        buffer.write_coord(0.0);
        buffer.write_coord(10.0);
        buffer.write_coord(20.0);
        buffer.write_coord(30.0);
        let mut reader = MessageReader::new(buffer.bytes());
        let entity = read_temp_entity(&mut reader, false, false, false).unwrap();
        assert_eq!(
            entity.fields,
            vec![
                Q2TempField::Vector {
                    name: VecFieldName::Position1,
                    value: vec3(0.0, 0.0, 0.0),
                },
                Q2TempField::Vector {
                    name: VecFieldName::Position2,
                    value: vec3(10.0, 20.0, 30.0),
                },
            ]
        );
        assert_eq!(entity.raw, unhex("030000000000005000a000f000"));
    }
}
