// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 state field tables + delta codecs (`msg.c` state tables).
//! Port of `src/network/q3/state-delta.ts`, including the
//! `SourceMessageState` old-size accounting sites (via
//! `MessageWriter::add_oldsize`; not wire-visible).

use quake_contracts::math::Vec3;

use crate::q3_message::{MessageReader, MessageWriter};
use crate::q3_state::{EntityState, PlayerSlots, PlayerState, Product, ENTITYNUM_NONE};

pub const ENTITY_NUMBER_BITS: i32 = 10;
pub const MAX_ENTITIES: i32 = 1 << ENTITY_NUMBER_BITS;

const FLOAT_INT_BITS: i32 = 13;
const FLOAT_INT_BIAS: i32 = 4096;

/// Diagnostics hook for shownet prints.
pub struct DeltaDiagnostics<'a> {
    pub shownet: i32,
    pub offset: usize,
    pub print: Box<dyn FnMut(String) + 'a>,
}

impl DeltaDiagnostics<'_> {
    fn active_entity(&self) -> bool {
        self.shownet >= 2 || self.shownet == -1
    }

    fn active_player(&self) -> bool {
        self.shownet >= 2 || self.shownet == -2
    }
}

fn diagnostic_bit_position(reader: &MessageReader, offset: usize) -> i64 {
    // Source arithmetic runs on JS numbers; small bit positions go negative.
    let bit = reader.bit_position() as i64 + (offset * 8) as i64;
    let count = reader.read_count() as i64 + offset as i64;
    if bit == 0 {
        count * 8 - ENTITY_NUMBER_BITS as i64
    } else {
        (count - 1) * 8 + bit - ENTITY_NUMBER_BITS as i64
    }
}

/// C-locale %f: six decimals, correctly rounded.
fn diagnostic_float(bits: u32) -> String {
    let exponent = (bits >> 23) & 0xff;
    let fraction = bits & 0x7f_ffff;
    let sign = if bits >> 31 == 0 { "" } else { "-" };
    if exponent == 0xff {
        return format!("{sign}{}", if fraction == 0 { "inf" } else { "nan" });
    }
    format!("{:.6}", f32::from_bits(bits) as f64)
}

#[derive(Clone, Copy, Debug)]
enum Axis {
    X,
    Y,
    Z,
}

fn axis_get(vector: Vec3, axis: Axis) -> f32 {
    match axis {
        Axis::X => vector.x,
        Axis::Y => vector.y,
        Axis::Z => vector.z,
    }
}

fn axis_set(vector: Vec3, axis: Axis, component: f32) -> Vec3 {
    match axis {
        Axis::X => Vec3 {
            x: component,
            y: vector.y,
            z: vector.z,
        },
        Axis::Y => Vec3 {
            x: vector.x,
            y: component,
            z: vector.z,
        },
        Axis::Z => Vec3 {
            x: vector.x,
            y: vector.y,
            z: component,
        },
    }
}

use Axis::{X, Y, Z};

#[derive(Clone, Copy, Debug)]
enum EntityField {
    PosTime,
    PosBase(Axis),
    PosDelta(Axis),
    AposBase(Axis),
    AposDelta(Axis),
    PosType,
    PosDuration,
    AposType,
    AposTime,
    AposDuration,
    Event,
    EventParm,
    EType,
    EFlags,
    TorsoAnim,
    LegsAnim,
    GroundEntityNum,
    OtherEntityNum,
    OtherEntityNum2,
    Weapon,
    ClientNum,
    Angles(Axis),
    Angles2(Axis),
    Origin(Axis),
    Origin2(Axis),
    Solid,
    Powerups,
    Modelindex,
    Modelindex2,
    LoopSound,
    Generic1,
    Time,
    Time2,
    ConstantLight,
    Frame,
}

#[derive(Clone, Copy, Debug)]
enum PlayerField {
    CommandTime,
    BobCycle,
    WeaponTime,
    LegsTimer,
    PmTime,
    EventSequence,
    TorsoAnim,
    MovementDir,
    LegsAnim,
    PmFlags,
    GroundEntityNum,
    WeaponState,
    EFlags,
    ExternalEvent,
    Gravity,
    Speed,
    ExternalEventParm,
    Viewheight,
    DamageEvent,
    DamageYaw,
    DamagePitch,
    DamageCount,
    Generic1,
    PmType,
    TorsoTimer,
    ClientNum,
    Weapon,
    JumppadEnt,
    LoopSound,
    Origin(Axis),
    Velocity(Axis),
    Viewangles(Axis),
    DeltaAngles(Axis, i32),
    GrapplePoint(Axis),
    Events(usize),
    EventParms(usize),
}

struct FieldSpec<F> {
    field: F,
    name: &'static str,
    bits: i32,
}

const ENTITY_FIELDS: &[FieldSpec<EntityField>] = &[
    FieldSpec {
        field: EntityField::PosTime,
        name: "pos.trTime",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::PosBase(X),
        name: "pos.trBase[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::PosBase(Y),
        name: "pos.trBase[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::PosDelta(X),
        name: "pos.trDelta[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::PosDelta(Y),
        name: "pos.trDelta[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::PosBase(Z),
        name: "pos.trBase[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::AposBase(Y),
        name: "apos.trBase[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::PosDelta(Z),
        name: "pos.trDelta[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::AposBase(X),
        name: "apos.trBase[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Event,
        name: "event",
        bits: 10,
    },
    FieldSpec {
        field: EntityField::Angles2(Y),
        name: "angles2[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::EType,
        name: "eType",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::TorsoAnim,
        name: "torsoAnim",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::EventParm,
        name: "eventParm",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::LegsAnim,
        name: "legsAnim",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::GroundEntityNum,
        name: "groundEntityNum",
        bits: 10,
    },
    FieldSpec {
        field: EntityField::PosType,
        name: "pos.trType",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::EFlags,
        name: "eFlags",
        bits: 19,
    },
    FieldSpec {
        field: EntityField::OtherEntityNum,
        name: "otherEntityNum",
        bits: 10,
    },
    FieldSpec {
        field: EntityField::Weapon,
        name: "weapon",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::ClientNum,
        name: "clientNum",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::Angles(Y),
        name: "angles[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::PosDuration,
        name: "pos.trDuration",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::AposType,
        name: "apos.trType",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::Origin(X),
        name: "origin[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Origin(Y),
        name: "origin[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Origin(Z),
        name: "origin[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Solid,
        name: "solid",
        bits: 24,
    },
    FieldSpec {
        field: EntityField::Powerups,
        name: "powerups",
        bits: 16,
    },
    FieldSpec {
        field: EntityField::Modelindex,
        name: "modelindex",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::OtherEntityNum2,
        name: "otherEntityNum2",
        bits: 10,
    },
    FieldSpec {
        field: EntityField::LoopSound,
        name: "loopSound",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::Generic1,
        name: "generic1",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::Origin2(Z),
        name: "origin2[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Origin2(X),
        name: "origin2[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Origin2(Y),
        name: "origin2[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Modelindex2,
        name: "modelindex2",
        bits: 8,
    },
    FieldSpec {
        field: EntityField::Angles(X),
        name: "angles[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Time,
        name: "time",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::AposTime,
        name: "apos.trTime",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::AposDuration,
        name: "apos.trDuration",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::AposBase(Z),
        name: "apos.trBase[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::AposDelta(X),
        name: "apos.trDelta[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::AposDelta(Y),
        name: "apos.trDelta[1]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::AposDelta(Z),
        name: "apos.trDelta[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Time2,
        name: "time2",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::Angles(Z),
        name: "angles[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Angles2(X),
        name: "angles2[0]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::Angles2(Z),
        name: "angles2[2]",
        bits: 0,
    },
    FieldSpec {
        field: EntityField::ConstantLight,
        name: "constantLight",
        bits: 32,
    },
    FieldSpec {
        field: EntityField::Frame,
        name: "frame",
        bits: 16,
    },
];

const PLAYER_FIELDS: &[FieldSpec<PlayerField>] = &[
    FieldSpec {
        field: PlayerField::CommandTime,
        name: "commandTime",
        bits: 32,
    },
    FieldSpec {
        field: PlayerField::Origin(X),
        name: "origin[0]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::Origin(Y),
        name: "origin[1]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::BobCycle,
        name: "bobCycle",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::Velocity(X),
        name: "velocity[0]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::Velocity(Y),
        name: "velocity[1]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::Viewangles(Y),
        name: "viewangles[1]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::Viewangles(X),
        name: "viewangles[0]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::WeaponTime,
        name: "weaponTime",
        bits: -16,
    },
    FieldSpec {
        field: PlayerField::Origin(Z),
        name: "origin[2]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::Velocity(Z),
        name: "velocity[2]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::LegsTimer,
        name: "legsTimer",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::PmTime,
        name: "pm_time",
        bits: -16,
    },
    FieldSpec {
        field: PlayerField::EventSequence,
        name: "eventSequence",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::TorsoAnim,
        name: "torsoAnim",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::MovementDir,
        name: "movementDir",
        bits: 4,
    },
    FieldSpec {
        field: PlayerField::Events(0),
        name: "events[0]",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::LegsAnim,
        name: "legsAnim",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::Events(1),
        name: "events[1]",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::PmFlags,
        name: "pm_flags",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::GroundEntityNum,
        name: "groundEntityNum",
        bits: 10,
    },
    FieldSpec {
        field: PlayerField::WeaponState,
        name: "weaponstate",
        bits: 4,
    },
    FieldSpec {
        field: PlayerField::EFlags,
        name: "eFlags",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::ExternalEvent,
        name: "externalEvent",
        bits: 10,
    },
    FieldSpec {
        field: PlayerField::Gravity,
        name: "gravity",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::Speed,
        name: "speed",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::DeltaAngles(Y, 16),
        name: "delta_angles[1]",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::ExternalEventParm,
        name: "externalEventParm",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::Viewheight,
        name: "viewheight",
        bits: -8,
    },
    FieldSpec {
        field: PlayerField::DamageEvent,
        name: "damageEvent",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::DamageYaw,
        name: "damageYaw",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::DamagePitch,
        name: "damagePitch",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::DamageCount,
        name: "damageCount",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::Generic1,
        name: "generic1",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::PmType,
        name: "pm_type",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::DeltaAngles(X, 16),
        name: "delta_angles[0]",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::DeltaAngles(Z, 16),
        name: "delta_angles[2]",
        bits: 16,
    },
    FieldSpec {
        field: PlayerField::TorsoTimer,
        name: "torsoTimer",
        bits: 12,
    },
    FieldSpec {
        field: PlayerField::EventParms(0),
        name: "eventParms[0]",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::EventParms(1),
        name: "eventParms[1]",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::ClientNum,
        name: "clientNum",
        bits: 8,
    },
    FieldSpec {
        field: PlayerField::Weapon,
        name: "weapon",
        bits: 5,
    },
    FieldSpec {
        field: PlayerField::Viewangles(Z),
        name: "viewangles[2]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::GrapplePoint(X),
        name: "grapplePoint[0]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::GrapplePoint(Y),
        name: "grapplePoint[1]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::GrapplePoint(Z),
        name: "grapplePoint[2]",
        bits: 0,
    },
    FieldSpec {
        field: PlayerField::JumppadEnt,
        name: "jumppad_ent",
        bits: 10,
    },
    FieldSpec {
        field: PlayerField::LoopSound,
        name: "loopSound",
        bits: 16,
    },
];

/// Wire metadata without accessors.
pub fn state_delta_fields(kind: &str) -> Vec<(&'static str, i32)> {
    match kind {
        "entity" => ENTITY_FIELDS
            .iter()
            .map(|spec| (spec.name, spec.bits))
            .collect(),
        _ => PLAYER_FIELDS
            .iter()
            .map(|spec| (spec.name, spec.bits))
            .collect(),
    }
}

fn entity_raw(field: EntityField, state: &EntityState) -> i64 {
    match field {
        EntityField::PosTime => state.pos.time as i64,
        EntityField::PosBase(axis) => axis_get(state.pos.base, axis).to_bits() as i64,
        EntityField::PosDelta(axis) => axis_get(state.pos.delta, axis).to_bits() as i64,
        EntityField::AposBase(axis) => axis_get(state.apos.base, axis).to_bits() as i64,
        EntityField::AposDelta(axis) => axis_get(state.apos.delta, axis).to_bits() as i64,
        EntityField::PosType => state.pos.temp_type as i64,
        EntityField::PosDuration => state.pos.duration as i64,
        EntityField::AposType => state.apos.temp_type as i64,
        EntityField::AposTime => state.apos.time as i64,
        EntityField::AposDuration => state.apos.duration as i64,
        EntityField::Event => state.event as i64,
        EntityField::EventParm => state.event_parm as i64,
        EntityField::EType => state.e_type as i64,
        EntityField::EFlags => state.e_flags as i64,
        EntityField::TorsoAnim => state.torso_anim as i64,
        EntityField::LegsAnim => state.legs_anim as i64,
        EntityField::GroundEntityNum => state.ground_entity_num as i64,
        EntityField::OtherEntityNum => state.other_entity_num as i64,
        EntityField::OtherEntityNum2 => state.other_entity_num2 as i64,
        EntityField::Weapon => state.weapon as i64,
        EntityField::ClientNum => state.client_num as i64,
        EntityField::Angles(axis) => axis_get(state.angles, axis).to_bits() as i64,
        EntityField::Angles2(axis) => axis_get(state.angles2, axis).to_bits() as i64,
        EntityField::Origin(axis) => axis_get(state.origin, axis).to_bits() as i64,
        EntityField::Origin2(axis) => axis_get(state.origin2, axis).to_bits() as i64,
        EntityField::Solid => state.solid as i64,
        EntityField::Powerups => state.powerups as i64,
        EntityField::Modelindex => state.modelindex as i64,
        EntityField::Modelindex2 => state.modelindex2 as i64,
        EntityField::LoopSound => state.loop_sound as i64,
        EntityField::Generic1 => state.generic1 as i64,
        EntityField::Time => state.time as i64,
        EntityField::Time2 => state.time2 as i64,
        EntityField::ConstantLight => state.constant_light as i64,
        EntityField::Frame => state.frame as i64,
    }
}

fn entity_float_value(field: EntityField, state: &EntityState) -> f32 {
    match field {
        EntityField::PosBase(axis) => axis_get(state.pos.base, axis),
        EntityField::PosDelta(axis) => axis_get(state.pos.delta, axis),
        EntityField::AposBase(axis) => axis_get(state.apos.base, axis),
        EntityField::AposDelta(axis) => axis_get(state.apos.delta, axis),
        EntityField::Angles(axis) => axis_get(state.angles, axis),
        EntityField::Angles2(axis) => axis_get(state.angles2, axis),
        EntityField::Origin(axis) => axis_get(state.origin, axis),
        EntityField::Origin2(axis) => axis_get(state.origin2, axis),
        _ => unreachable!("not a float field"),
    }
}

fn copy_entity_field(field: EntityField, state: &mut EntityState, from: &EntityState) {
    // Direct typed copy (unchanged fields take `from` verbatim).
    match field {
        EntityField::PosTime => state.pos.time = from.pos.time,
        EntityField::PosBase(..)
        | EntityField::PosDelta(..)
        | EntityField::AposBase(..)
        | EntityField::AposDelta(..)
        | EntityField::Angles(..)
        | EntityField::Angles2(..)
        | EntityField::Origin(..)
        | EntityField::Origin2(..) => {
            let value = entity_float_value(field, from);
            entity_set(field, state, value as f64);
        }
        EntityField::PosType => state.pos.temp_type = from.pos.temp_type,
        EntityField::PosDuration => state.pos.duration = from.pos.duration,
        EntityField::AposType => state.apos.temp_type = from.apos.temp_type,
        EntityField::AposTime => state.apos.time = from.apos.time,
        EntityField::AposDuration => state.apos.duration = from.apos.duration,
        EntityField::Event => state.event = from.event,
        EntityField::EventParm => state.event_parm = from.event_parm,
        EntityField::EType => state.e_type = from.e_type,
        EntityField::EFlags => state.e_flags = from.e_flags,
        EntityField::TorsoAnim => state.torso_anim = from.torso_anim,
        EntityField::LegsAnim => state.legs_anim = from.legs_anim,
        EntityField::GroundEntityNum => state.ground_entity_num = from.ground_entity_num,
        EntityField::OtherEntityNum => state.other_entity_num = from.other_entity_num,
        EntityField::OtherEntityNum2 => state.other_entity_num2 = from.other_entity_num2,
        EntityField::Weapon => state.weapon = from.weapon,
        EntityField::ClientNum => state.client_num = from.client_num,
        EntityField::Solid => state.solid = from.solid,
        EntityField::Powerups => state.powerups = from.powerups,
        EntityField::Modelindex => state.modelindex = from.modelindex,
        EntityField::Modelindex2 => state.modelindex2 = from.modelindex2,
        EntityField::LoopSound => state.loop_sound = from.loop_sound,
        EntityField::Generic1 => state.generic1 = from.generic1,
        EntityField::Time => state.time = from.time,
        EntityField::Time2 => state.time2 = from.time2,
        EntityField::ConstantLight => state.constant_light = from.constant_light,
        EntityField::Frame => state.frame = from.frame,
    }
}

fn player_float_value(field: PlayerField, state: &PlayerState) -> f32 {
    match field {
        PlayerField::Origin(axis) => axis_get(state.origin, axis),
        PlayerField::Velocity(axis) => axis_get(state.velocity, axis),
        PlayerField::Viewangles(axis) => axis_get(state.viewangles, axis),
        PlayerField::DeltaAngles(axis, _) => axis_get(state.delta_angles, axis),
        PlayerField::GrapplePoint(axis) => axis_get(state.grapple_point, axis),
        _ => unreachable!("not a float field"),
    }
}

fn copy_player_field(field: PlayerField, state: &mut PlayerState, from: &PlayerState) {
    match field {
        PlayerField::Origin(..)
        | PlayerField::Velocity(..)
        | PlayerField::Viewangles(..)
        | PlayerField::DeltaAngles(..)
        | PlayerField::GrapplePoint(..) => {
            let value = player_float_value(field, from);
            player_set(field, state, value as f64);
        }
        PlayerField::CommandTime => state.command_time = from.command_time,
        PlayerField::BobCycle => state.bob_cycle = from.bob_cycle,
        PlayerField::WeaponTime => state.weapon_time = from.weapon_time,
        PlayerField::LegsTimer => state.legs_timer = from.legs_timer,
        PlayerField::PmTime => state.pm_time = from.pm_time,
        PlayerField::EventSequence => state.event_sequence = from.event_sequence,
        PlayerField::TorsoAnim => state.torso_anim = from.torso_anim,
        PlayerField::MovementDir => state.movement_dir = from.movement_dir,
        PlayerField::LegsAnim => state.legs_anim = from.legs_anim,
        PlayerField::PmFlags => state.pm_flags = from.pm_flags,
        PlayerField::GroundEntityNum => state.ground_entity_num = from.ground_entity_num,
        PlayerField::WeaponState => state.weapon_state = from.weapon_state,
        PlayerField::EFlags => state.e_flags = from.e_flags,
        PlayerField::ExternalEvent => state.external_event = from.external_event,
        PlayerField::Gravity => state.gravity = from.gravity,
        PlayerField::Speed => state.speed = from.speed,
        PlayerField::ExternalEventParm => state.external_event_parm = from.external_event_parm,
        PlayerField::Viewheight => state.viewheight = from.viewheight,
        PlayerField::DamageEvent => state.damage_event = from.damage_event,
        PlayerField::DamageYaw => state.damage_yaw = from.damage_yaw,
        PlayerField::DamagePitch => state.damage_pitch = from.damage_pitch,
        PlayerField::DamageCount => state.damage_count = from.damage_count,
        PlayerField::Generic1 => state.generic1 = from.generic1,
        PlayerField::PmType => state.pm_type = from.pm_type,
        PlayerField::TorsoTimer => state.torso_timer = from.torso_timer,
        PlayerField::ClientNum => state.client_num = from.client_num,
        PlayerField::Weapon => state.weapon = from.weapon,
        PlayerField::JumppadEnt => state.jumppad_ent = from.jumppad_ent,
        PlayerField::LoopSound => state.loop_sound = from.loop_sound,
        PlayerField::Events(index) => state.events.set(index, from.events.get(index)),
        PlayerField::EventParms(index) => state.event_parms.set(index, from.event_parms.get(index)),
    }
}

fn entity_set(field: EntityField, state: &mut EntityState, value: f64) {
    match field {
        EntityField::PosTime => state.pos.time = value as i32,
        EntityField::PosBase(axis) => state.pos.base = axis_set(state.pos.base, axis, value as f32),
        EntityField::PosDelta(axis) => {
            state.pos.delta = axis_set(state.pos.delta, axis, value as f32)
        }
        EntityField::AposBase(axis) => {
            state.apos.base = axis_set(state.apos.base, axis, value as f32)
        }
        EntityField::AposDelta(axis) => {
            state.apos.delta = axis_set(state.apos.delta, axis, value as f32)
        }
        EntityField::PosType => state.pos.temp_type = value as i32,
        EntityField::PosDuration => state.pos.duration = value as i32,
        EntityField::AposType => state.apos.temp_type = value as i32,
        EntityField::AposTime => state.apos.time = value as i32,
        EntityField::AposDuration => state.apos.duration = value as i32,
        EntityField::Event => state.event = value as i32,
        EntityField::EventParm => state.event_parm = value as i32,
        EntityField::EType => state.e_type = value as i32,
        EntityField::EFlags => state.e_flags = value as i32,
        EntityField::TorsoAnim => state.torso_anim = value as i32,
        EntityField::LegsAnim => state.legs_anim = value as i32,
        EntityField::GroundEntityNum => state.ground_entity_num = value as i32,
        EntityField::OtherEntityNum => state.other_entity_num = value as i32,
        EntityField::OtherEntityNum2 => state.other_entity_num2 = value as i32,
        EntityField::Weapon => state.weapon = value as i32,
        EntityField::ClientNum => state.client_num = value as i32,
        EntityField::Angles(axis) => state.angles = axis_set(state.angles, axis, value as f32),
        EntityField::Angles2(axis) => state.angles2 = axis_set(state.angles2, axis, value as f32),
        EntityField::Origin(axis) => state.origin = axis_set(state.origin, axis, value as f32),
        EntityField::Origin2(axis) => state.origin2 = axis_set(state.origin2, axis, value as f32),
        EntityField::Solid => state.solid = value as i32,
        EntityField::Powerups => state.powerups = value as i32,
        EntityField::Modelindex => state.modelindex = value as i32,
        EntityField::Modelindex2 => state.modelindex2 = value as i32,
        EntityField::LoopSound => state.loop_sound = value as i32,
        EntityField::Generic1 => state.generic1 = value as i32,
        EntityField::Time => state.time = value as i32,
        EntityField::Time2 => state.time2 = value as i32,
        EntityField::ConstantLight => state.constant_light = value as i32,
        EntityField::Frame => state.frame = value as i32,
    }
}

fn entity_last_changed(from: &EntityState, to: &EntityState) -> usize {
    let mut last = 0;
    for (index, spec) in ENTITY_FIELDS.iter().enumerate() {
        if entity_raw(spec.field, from) != entity_raw(spec.field, to) {
            last = index + 1;
        }
    }
    last
}

fn player_raw(field: PlayerField, state: &PlayerState) -> i64 {
    match field {
        PlayerField::CommandTime => state.command_time as i64,
        PlayerField::BobCycle => state.bob_cycle as i64,
        PlayerField::WeaponTime => state.weapon_time as i64,
        PlayerField::LegsTimer => state.legs_timer as i64,
        PlayerField::PmTime => state.pm_time as i64,
        PlayerField::EventSequence => state.event_sequence as i64,
        PlayerField::TorsoAnim => state.torso_anim as i64,
        PlayerField::MovementDir => state.movement_dir as i64,
        PlayerField::LegsAnim => state.legs_anim as i64,
        PlayerField::PmFlags => state.pm_flags as i64,
        PlayerField::GroundEntityNum => state.ground_entity_num as i64,
        PlayerField::WeaponState => state.weapon_state as i64,
        PlayerField::EFlags => state.e_flags as i64,
        PlayerField::ExternalEvent => state.external_event as i64,
        PlayerField::Gravity => state.gravity as i64,
        PlayerField::Speed => state.speed as i64,
        PlayerField::DeltaAngles(axis, _) => axis_get(state.delta_angles, axis).to_bits() as i64,
        PlayerField::ExternalEventParm => state.external_event_parm as i64,
        PlayerField::Viewheight => state.viewheight as i64,
        PlayerField::DamageEvent => state.damage_event as i64,
        PlayerField::DamageYaw => state.damage_yaw as i64,
        PlayerField::DamagePitch => state.damage_pitch as i64,
        PlayerField::DamageCount => state.damage_count as i64,
        PlayerField::Generic1 => state.generic1 as i64,
        PlayerField::PmType => state.pm_type as i64,
        PlayerField::TorsoTimer => state.torso_timer as i64,
        PlayerField::ClientNum => state.client_num as i64,
        PlayerField::Weapon => state.weapon as i64,
        PlayerField::JumppadEnt => state.jumppad_ent as i64,
        PlayerField::LoopSound => state.loop_sound as i64,
        PlayerField::Origin(axis) => axis_get(state.origin, axis).to_bits() as i64,
        PlayerField::Velocity(axis) => axis_get(state.velocity, axis).to_bits() as i64,
        PlayerField::Viewangles(axis) => axis_get(state.viewangles, axis).to_bits() as i64,
        PlayerField::GrapplePoint(axis) => axis_get(state.grapple_point, axis).to_bits() as i64,
        PlayerField::Events(index) => state.events.get(index) as i64,
        PlayerField::EventParms(index) => state.event_parms.get(index) as i64,
    }
}

fn player_set(field: PlayerField, state: &mut PlayerState, value: f64) {
    match field {
        PlayerField::CommandTime => state.command_time = value as i32,
        PlayerField::BobCycle => state.bob_cycle = value as i32,
        PlayerField::WeaponTime => state.weapon_time = value as i32,
        PlayerField::LegsTimer => state.legs_timer = value as i32,
        PlayerField::PmTime => state.pm_time = value as i32,
        PlayerField::EventSequence => state.event_sequence = value as i32,
        PlayerField::TorsoAnim => state.torso_anim = value as i32,
        PlayerField::MovementDir => state.movement_dir = value as i32,
        PlayerField::LegsAnim => state.legs_anim = value as i32,
        PlayerField::PmFlags => state.pm_flags = value as i32,
        PlayerField::GroundEntityNum => state.ground_entity_num = value as i32,
        PlayerField::WeaponState => state.weapon_state = value as i32,
        PlayerField::EFlags => state.e_flags = value as i32,
        PlayerField::ExternalEvent => state.external_event = value as i32,
        PlayerField::Gravity => state.gravity = value as i32,
        PlayerField::Speed => state.speed = value as i32,
        PlayerField::DeltaAngles(axis, _) => {
            state.delta_angles = axis_set(state.delta_angles, axis, value as f32)
        }
        PlayerField::ExternalEventParm => state.external_event_parm = value as i32,
        PlayerField::Viewheight => state.viewheight = value as i32,
        PlayerField::DamageEvent => state.damage_event = value as i32,
        PlayerField::DamageYaw => state.damage_yaw = value as i32,
        PlayerField::DamagePitch => state.damage_pitch = value as i32,
        PlayerField::DamageCount => state.damage_count = value as i32,
        PlayerField::Generic1 => state.generic1 = value as i32,
        PlayerField::PmType => state.pm_type = value as i32,
        PlayerField::TorsoTimer => state.torso_timer = value as i32,
        PlayerField::ClientNum => state.client_num = value as i32,
        PlayerField::Weapon => state.weapon = value as i32,
        PlayerField::JumppadEnt => state.jumppad_ent = value as i32,
        PlayerField::LoopSound => state.loop_sound = value as i32,
        PlayerField::Origin(axis) => state.origin = axis_set(state.origin, axis, value as f32),
        PlayerField::Velocity(axis) => {
            state.velocity = axis_set(state.velocity, axis, value as f32)
        }
        PlayerField::Viewangles(axis) => {
            state.viewangles = axis_set(state.viewangles, axis, value as f32)
        }
        PlayerField::GrapplePoint(axis) => {
            state.grapple_point = axis_set(state.grapple_point, axis, value as f32)
        }
        PlayerField::Events(index) => state.events.set(index, value as i32),
        PlayerField::EventParms(index) => state.event_parms.set(index, value as i32),
    }
}

fn player_last_changed(from: &PlayerState, to: &PlayerState) -> usize {
    let mut last = 0;
    for (index, spec) in PLAYER_FIELDS.iter().enumerate() {
        if player_raw(spec.field, from) != player_raw(spec.field, to) {
            last = index + 1;
        }
    }
    last
}

fn write_field_entity(
    writer: &mut MessageWriter,
    spec: &FieldSpec<EntityField>,
    from: &EntityState,
    to: &EntityState,
    entity: bool,
) -> std::result::Result<(), String> {
    let changed = entity_raw(spec.field, from) != entity_raw(spec.field, to);
    writer.write_bits(if changed { 1 } else { 0 }, 1)?;
    if !changed {
        return Ok(());
    }
    let value = entity_raw(spec.field, to) as u32;
    if entity {
        writer.write_bits(if value == 0 { 0 } else { 1 }, 1)?;
        if value == 0 {
            if spec.bits == 0 {
                writer.add_oldsize(FLOAT_INT_BITS as i64);
            }
            return Ok(());
        }
    }
    if spec.bits != 0 {
        writer.write_bits(value as i32, spec.bits)?;
        return Ok(());
    }
    let as_float = f32::from_bits(value);
    let compact = as_float.fract() == 0.0
        && as_float >= -(FLOAT_INT_BIAS as f32)
        && as_float < FLOAT_INT_BIAS as f32;
    writer.write_bits(if compact { 0 } else { 1 }, 1)?;
    if compact {
        writer.write_bits(as_float as i32 + FLOAT_INT_BIAS, FLOAT_INT_BITS)?;
    } else {
        writer.write_float(as_float)?;
    }
    Ok(())
}

fn write_field_player(
    writer: &mut MessageWriter,
    spec: &FieldSpec<PlayerField>,
    from: &PlayerState,
    to: &PlayerState,
) -> std::result::Result<(), String> {
    let changed = player_raw(spec.field, from) != player_raw(spec.field, to);
    writer.write_bits(if changed { 1 } else { 0 }, 1)?;
    if !changed {
        return Ok(());
    }
    let value = player_raw(spec.field, to) as u32;
    if spec.bits != 0 {
        writer.write_bits(value as i32, spec.bits)?;
        return Ok(());
    }
    let as_float = f32::from_bits(value);
    let compact = as_float.fract() == 0.0
        && as_float >= -(FLOAT_INT_BIAS as f32)
        && as_float < FLOAT_INT_BIAS as f32;
    writer.write_bits(if compact { 0 } else { 1 }, 1)?;
    if compact {
        writer.write_bits(as_float as i32 + FLOAT_INT_BIAS, FLOAT_INT_BITS)?;
    } else {
        writer.write_float(as_float)?;
    }
    Ok(())
}

fn read_field_entity(
    reader: &mut MessageReader,
    spec: &FieldSpec<EntityField>,
    from: &EntityState,
    state: &mut EntityState,
    entity: bool,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) -> std::result::Result<(), String> {
    if reader.read_bits(1)? == 0 {
        copy_entity_field(spec.field, state, from);
        return Ok(());
    }
    let mut text: Option<String> = None;
    let value: f64;
    if entity && reader.read_bits(1)? == 0 {
        value = 0.0;
    } else if spec.bits != 0 {
        let read = reader.read_bits(spec.bits)?;
        text = Some(format!("{}", read as i32));
        value = read as f64;
    } else if reader.read_bits(1)? == 0 {
        let read = reader.read_bits(FLOAT_INT_BITS)? - FLOAT_INT_BIAS as i64;
        text = Some(format!("{read}"));
        value = read as f64;
    } else {
        let bits = reader.read_bits(32)? as u32;
        value = f32::from_bits(bits) as f64;
        if diagnostics.is_some() {
            text = Some(diagnostic_float(bits));
        }
    }
    entity_set(spec.field, state, value);
    if let Some(diagnostics) = diagnostics.as_deref_mut() {
        if let Some(text) = text {
            (diagnostics.print)(format!("{}:{} ", spec.name, text));
        }
    }
    Ok(())
}

fn read_field_player(
    reader: &mut MessageReader,
    spec: &FieldSpec<PlayerField>,
    from: &PlayerState,
    state: &mut PlayerState,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) -> std::result::Result<(), String> {
    if reader.read_bits(1)? == 0 {
        copy_player_field(spec.field, state, from);
        return Ok(());
    }
    let mut text: Option<String> = None;
    let value: f64;
    if spec.bits != 0 {
        let read = reader.read_bits(spec.bits)?;
        text = Some(format!("{}", read as i32));
        value = read as f64;
    } else if reader.read_bits(1)? == 0 {
        let read = reader.read_bits(FLOAT_INT_BITS)? - FLOAT_INT_BIAS as i64;
        text = Some(format!("{read}"));
        value = read as f64;
    } else {
        let bits = reader.read_bits(32)? as u32;
        value = f32::from_bits(bits) as f64;
        if diagnostics.is_some() {
            text = Some(diagnostic_float(bits));
        }
    }
    player_set(spec.field, state, value);
    if let Some(diagnostics) = diagnostics.as_deref_mut() {
        if let Some(text) = text {
            (diagnostics.print)(format!("{}:{} ", spec.name, text));
        }
    }
    Ok(())
}

fn check_entity_number(number: i32) -> std::result::Result<(), String> {
    if !(0..MAX_ENTITIES).contains(&number) {
        return Err(format!("Bad delta entity number {number}"));
    }
    Ok(())
}

/// `writeDeltaEntity`.
pub fn write_delta_entity(
    writer: &mut MessageWriter,
    from: Option<&EntityState>,
    to: Option<&EntityState>,
    force: bool,
) -> std::result::Result<(), String> {
    if let Some(to) = to {
        check_entity_number(to.number)?;
        let zero = EntityState::zero(to.pos.temp_type);
        let baseline = from.unwrap_or(&zero);
        let last = entity_last_changed(baseline, to);
        if last == 0 && !force {
            return Ok(());
        }
        writer.write_bits(to.number, ENTITY_NUMBER_BITS)?;
        writer.write_bits(0, 1)?;
        writer.write_bits(if last == 0 { 0 } else { 1 }, 1)?;
        if last == 0 {
            return Ok(());
        }
        writer.write_byte(last as i32)?;
        writer.add_oldsize(ENTITY_FIELDS.len() as i64);
        for spec in &ENTITY_FIELDS[..last] {
            write_field_entity(writer, spec, baseline, to, true)?;
        }
        return Ok(());
    }
    if let Some(from) = from {
        check_entity_number(from.number)?;
        writer.write_bits(from.number, ENTITY_NUMBER_BITS)?;
        writer.write_bits(1, 1)?;
    }
    Ok(())
}

/// `readDeltaEntity` (caller consumed the entity number).
pub fn read_delta_entity(
    reader: &mut MessageReader,
    from: &EntityState,
    number: i32,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) -> std::result::Result<EntityState, String> {
    let mut destination = EntityState::zero(from.pos.temp_type);
    read_delta_entity_into(reader, from, number, diagnostics, &mut destination)?;
    Ok(destination)
}

/// `readDeltaEntity` with a caller-owned destination
/// (`parse-entities.ts` ring cell).
pub fn read_delta_entity_into(
    reader: &mut MessageReader,
    from: &EntityState,
    number: i32,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
    destination: &mut EntityState,
) -> std::result::Result<(), String> {
    check_entity_number(number)?;
    let offset = diagnostics.as_ref().map(|d| d.offset).unwrap_or(0);
    let start_bit = diagnostic_bit_position(reader, offset);
    *destination = EntityState::zero(from.pos.temp_type);
    if reader.read_bits(1)? != 0 {
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            if diagnostics.active_entity() {
                let read_count = reader.read_count() + offset;
                (diagnostics.print)(format!("{read_count:3}: #{number:<3} remove\n"));
            }
        }
        destination.number = ENTITYNUM_NONE;
        return Ok(());
    }
    if reader.read_bits(1)? == 0 {
        *destination = from.clone();
        destination.number = number;
        return Ok(());
    }
    let last = reader.read_byte()?;
    let printing_active = diagnostics
        .as_ref()
        .map(|d| d.active_entity())
        .unwrap_or(false);
    if printing_active {
        let read_count = reader.read_count() + offset;
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            (diagnostics.print)(format!("{read_count:3}: #{:<3} ", destination.number));
        }
    }
    destination.number = number;
    if last > ENTITY_FIELDS.len() as i64 {
        return Err(format!("Invalid entity last field {last}"));
    }
    let last = last as usize;
    for spec in &ENTITY_FIELDS[..last] {
        read_field_entity(reader, spec, from, destination, true, diagnostics)?;
    }
    for spec in &ENTITY_FIELDS[last..] {
        copy_entity_field(spec.field, destination, from);
    }
    if printing_active {
        let bit_count = diagnostic_bit_position(reader, offset) - start_bit;
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            (diagnostics.print)(format!(" ({bit_count} bits)\n"));
        }
    }
    Ok(())
}

struct SlotSpec {
    key: &'static str,
    width: i32,
}

const SLOT_FIELDS: &[SlotSpec] = &[
    SlotSpec {
        key: "stats",
        width: 16,
    },
    SlotSpec {
        key: "persistant",
        width: 16,
    },
    SlotSpec {
        key: "ammo",
        width: 16,
    },
    SlotSpec {
        key: "powerups",
        width: 32,
    },
];

fn slot_ref<'a>(state: &'a PlayerState, key: &str) -> &'a PlayerSlots {
    match key {
        "stats" => &state.stats,
        "persistant" => &state.persistant,
        "ammo" => &state.ammo,
        _ => &state.powerups,
    }
}

fn slot_ref_mut<'a>(state: &'a mut PlayerState, key: &str) -> &'a mut PlayerSlots {
    match key {
        "stats" => &mut state.stats,
        "persistant" => &mut state.persistant,
        "ammo" => &mut state.ammo,
        _ => &mut state.powerups,
    }
}

fn slot_mask(from: &PlayerSlots, to: &PlayerSlots) -> i32 {
    let mut bits = 0i32;
    for i in 0..16 {
        if from.get(i) != to.get(i) {
            bits |= 1 << i;
        }
    }
    bits
}

/// `writeDeltaPlayerState`.
pub fn write_delta_player_state(
    writer: &mut MessageWriter,
    from: Option<&PlayerState>,
    to: &PlayerState,
) -> std::result::Result<(), String> {
    if let Some(from) = from {
        if from.product != to.product {
            return Err("Player delta cannot cross products".to_string());
        }
    }
    let zero = PlayerState::zero(to.product, 0, 0, 0);
    let baseline = from.unwrap_or(&zero);
    let last = player_last_changed(baseline, to);
    writer.write_byte(last as i32)?;
    writer.add_oldsize((PLAYER_FIELDS.len() - last) as i64);
    for spec in &PLAYER_FIELDS[..last] {
        write_field_player(writer, spec, baseline, to)?;
    }
    let changed = SLOT_FIELDS
        .iter()
        .any(|spec| slot_mask(slot_ref(baseline, spec.key), slot_ref(to, spec.key)) != 0);
    writer.write_bits(if changed { 1 } else { 0 }, 1)?;
    if !changed {
        writer.add_oldsize(4);
        return Ok(());
    }
    for spec in SLOT_FIELDS {
        let mask = slot_mask(slot_ref(baseline, spec.key), slot_ref(to, spec.key));
        writer.write_bits(if mask == 0 { 0 } else { 1 }, 1)?;
        if mask == 0 {
            continue;
        }
        writer.write_short(mask)?;
        for i in 0..16 {
            if mask & (1 << i) != 0 {
                writer.write_bits(slot_ref(to, spec.key).get(i), spec.width)?;
            }
        }
    }
    Ok(())
}

/// `readDeltaPlayerState`.
pub fn read_delta_player_state(
    reader: &mut MessageReader,
    from: Option<&PlayerState>,
    product: Product,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) -> std::result::Result<PlayerState, String> {
    if let Some(from) = from {
        if from.product != product {
            return Err("Player delta cannot cross products".to_string());
        }
    }
    let zero = PlayerState::zero(product, 0, 0, 0);
    let baseline = from.unwrap_or(&zero);
    let mut result = baseline.clone();
    let offset = diagnostics.as_ref().map(|d| d.offset).unwrap_or(0);
    let start_bit = diagnostic_bit_position(reader, offset);
    let printing_active = diagnostics
        .as_ref()
        .map(|d| d.active_player())
        .unwrap_or(false);
    if printing_active {
        let read_count = reader.read_count() + offset;
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            (diagnostics.print)(format!("{read_count:3}: playerstate "));
        }
    }
    let last = reader.read_byte()?;
    if last > PLAYER_FIELDS.len() as i64 {
        return Err(format!("Invalid player last field {last}"));
    }
    let last = last as usize;
    for spec in &PLAYER_FIELDS[..last] {
        read_field_player(reader, spec, baseline, &mut result, diagnostics)?;
    }
    for spec in &PLAYER_FIELDS[last..] {
        copy_player_field(spec.field, &mut result, baseline);
    }
    if reader.read_bits(1)? != 0 {
        for spec in SLOT_FIELDS {
            if reader.read_bits(1)? == 0 {
                continue;
            }
            if let Some(diagnostics) = diagnostics.as_deref_mut() {
                if diagnostics.shownet == 4 {
                    (diagnostics.print)(format!("PS_{} ", spec.key.to_uppercase()));
                }
            }
            let mask = reader.read_short()?;
            for i in 0..16 {
                if mask & (1 << i) != 0 {
                    let value = if spec.width == 16 {
                        reader.read_short()? as i32
                    } else {
                        reader.read_long()? as i32
                    };
                    slot_ref_mut(&mut result, spec.key).set(i, value);
                }
            }
        }
    }
    if printing_active {
        let bit_count = diagnostic_bit_position(reader, offset) - start_bit;
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            (diagnostics.print)(format!(" ({bit_count} bits)\n"));
        }
    }
    Ok(result)
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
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

fn oracle_entity() -> EntityState {
    let mut state = EntityState::zero(0);
    state.number = 3;
    state.e_type = 5;
    state.e_flags = 512;
    state.origin = vec3(10.5, -20.25, 30.0);
    state.angles = vec3(45.0, 90.0, 0.0);
    state.pos.temp_type = 1;
    state.pos.time = 1000;
    state.pos.duration = 3000;
    state.pos.base = vec3(1.0, 2.0, 3.0);
    state.pos.delta = vec3(0.5, 0.25, -0.5);
    state.modelindex = 42;
    state.frame = 7;
    state.solid = 16777215;
    state.ground_entity_num = 1023;
    state.time = 500;
    state.event = 3;
    state.event_parm = 11;
    state.generic1 = 200;
    state
}

fn oracle_player() -> PlayerState {
    let mut state = PlayerState::zero(Product::Baseq3, 0, 0, 0);
    state.command_time = 1234;
    state.origin = vec3(1.0, 2.0, 3.0);
    state.velocity = vec3(10.0, 20.0, 30.0);
    state.viewangles = vec3(0.0, 45.0, 0.0);
    state.weapon_time = -5;
    state.pm_time = 12;
    state.bob_cycle = 200;
    state.pm_flags = 4;
    state.e_flags = 65535;
    state.stats.set(0, 100);
    state.stats.set(5, 200);
    state.ammo.set(3, 999);
    state.powerups.set(1, 123456);
    state.events.set(0, 255);
    state.ground_entity_num = 7;
    state.client_num = 3;
    state.weapon = 9;
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_new_matches_oracle() {
        let fresh = EntityState::zero(0);
        let to = oracle_entity();
        let mut writer = MessageWriter::new(1024);
        write_delta_entity(&mut writer, Some(&fresh), Some(&to), false).unwrap();
        assert_eq!(
            hex_bytes(&writer.to_bytes()),
            "ebe5936c5df826beabf35d3fa21b9fab8d781de18527dfe3594c339f7ea1ae94a0d79906ce7f9324e919383eaca58e7e2b00fe05"
        );
        let bytes = unhex(
            "ebe5936c5df826beabf35d3fa21b9fab8d781de18527dfe3594c339f7ea1ae94a0d79906ce7f9324e919383eaca58e7e2b00fe05",
        );
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(reader.read_bits(10).unwrap(), 3);
        let back = read_delta_entity(&mut reader, &fresh, 3, &mut None).unwrap();
        assert_eq!(back, to);
    }

    #[test]
    fn entity_remove_and_suppression() {
        let to = oracle_entity();
        let mut remover = MessageWriter::new(64);
        write_delta_entity(&mut remover, Some(&to), None, false).unwrap();
        assert_eq!(hex_bytes(&remover.to_bytes()), "1b");
        let bytes = unhex("1b");
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(reader.read_bits(10).unwrap(), 3);
        let back = read_delta_entity(&mut reader, &to, 3, &mut None).unwrap();
        assert_eq!(back.number, ENTITYNUM_NONE);

        let mut writer = MessageWriter::new(64);
        write_delta_entity(&mut writer, Some(&to), Some(&to), false).unwrap();
        assert_eq!(writer.to_bytes().len(), 0);
        let mut forced = MessageWriter::new(64);
        write_delta_entity(&mut forced, Some(&to), Some(&to), true).unwrap();
        assert_eq!(hex_bytes(&forced.to_bytes()), "0b");
    }

    #[test]
    fn entity_incremental_matches_oracle() {
        let to = oracle_entity();
        let mut to2 = to.clone();
        to2.e_type = 9;
        let mut writer = MessageWriter::new(64);
        write_delta_entity(&mut writer, Some(&to), Some(&to2), false).unwrap();
        assert_eq!(hex_bytes(&writer.to_bytes()), "eb0400d300");
        let bytes = unhex("eb0400d300");
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(reader.read_bits(10).unwrap(), 3);
        assert_eq!(
            read_delta_entity(&mut reader, &to, 3, &mut None).unwrap(),
            to2
        );
    }

    #[test]
    fn player_matches_oracle() {
        let fresh = PlayerState::zero(Product::Baseq3, 0, 0, 0);
        let to = oracle_player();
        let mut writer = MessageWriter::new(1024);
        write_delta_player_state(&mut writer, Some(&fresh), &to).unwrap();
        assert_eq!(
            hex_bytes(&writer.to_bytes()),
            "33ec26540b5fe21b3ff545bf5a4ad4c8c697ff9c882443fd96240100644f4fe325e36b357276a4cf996c01"
        );
        let bytes = unhex(
            "33ec26540b5fe21b3ff545bf5a4ad4c8c697ff9c882443fd96240100644f4fe325e36b357276a4cf996c01",
        );
        let mut reader = MessageReader::new(&bytes);
        let back =
            read_delta_player_state(&mut reader, Some(&fresh), Product::Baseq3, &mut None).unwrap();
        assert_eq!(back, to);
    }

    #[test]
    fn player_slots_only_matches_oracle() {
        let fresh = PlayerState::zero(Product::Baseq3, 0, 0, 0);
        let to = oracle_player();
        let mut to2 = to.clone();
        to2.stats.set(0, 101);
        let mut writer = MessageWriter::new(64);
        write_delta_player_state(&mut writer, Some(&to), &to2).unwrap();
        assert_eq!(hex_bytes(&writer.to_bytes()), "be8509");
        let bytes = unhex("be8509");
        let mut reader = MessageReader::new(&bytes);
        let back =
            read_delta_player_state(&mut reader, Some(&to), Product::Baseq3, &mut None).unwrap();
        assert_eq!(back, to2);
    }

    #[test]
    fn diagnostics_match_oracle() {
        let to = oracle_entity();
        let mut to3 = to.clone();
        to3.e_type = 12;
        to3.origin = vec3(11.5, -20.25, 30.0);
        let mut writer = MessageWriter::new(64);
        write_delta_entity(&mut writer, Some(&to), Some(&to3), false).unwrap();
        assert_eq!(hex_bytes(&writer.to_bytes()), "6b6300780200d70350");
        let bytes = writer.to_bytes();
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(reader.read_bits(10).unwrap(), 3);
        let prints: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
        let mut diagnostics = DeltaDiagnostics {
            shownet: 2,
            offset: 0,
            print: Box::new(|message: String| prints.borrow_mut().push(message)),
        };
        let back = read_delta_entity(&mut reader, &to, 3, &mut Some(&mut diagnostics)).unwrap();
        assert_eq!(back, to3);
        assert_eq!(
            *prints.borrow(),
            vec![
                "  3: #0   ".to_string(),
                "eType:12 ".to_string(),
                "origin[0]:11.500000 ".to_string(),
                " (131 bits)\n".to_string(),
            ]
        );
    }

    #[test]
    fn read_into_matches_allocating() {
        let fresh = EntityState::zero(0);
        let to = oracle_entity();
        let bytes = unhex(
            "ebe5936c5df826beabf35d3fa21b9fab8d781de18527dfe3594c339f7ea1ae94a0d79906ce7f9324e919383eaca58e7e2b00fe05",
        );
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(reader.read_bits(10).unwrap(), 3);
        // Stale cell contents must be fully overwritten.
        let mut cell = oracle_player_entity_stale();
        read_delta_entity_into(&mut reader, &fresh, 3, &mut None, &mut cell).unwrap();
        assert_eq!(cell, to);
    }

    #[test]
    fn oldsize_accounting_sites() {
        // Entity delta adds ENTITY_FIELDS.len() after the last-field byte.
        let to = oracle_entity();
        let mut writer = MessageWriter::new(1024)
            .with_source_state(crate::q3_message::SourceMessageState::new(Box::new(|_| {})));
        write_delta_entity(&mut writer, Some(&EntityState::zero(0)), Some(&to), false).unwrap();
        let oldsize = writer.source_state().unwrap().oldsize.unwrap();
        assert!(oldsize >= ENTITY_FIELDS.len() as i32);

        // Player delta adds PLAYER_FIELDS.len() - last; unchanged slots add 4.
        let fresh = PlayerState::zero(Product::Baseq3, 0, 0, 0);
        let mut writer = MessageWriter::new(1024)
            .with_source_state(crate::q3_message::SourceMessageState::new(Box::new(|_| {})));
        write_delta_player_state(&mut writer, Some(&fresh), &fresh).unwrap();
        let state = writer.source_state().unwrap();
        // PLAYER_FIELDS.len() + writeByte(8) + changed-bit(1) + addOldsize(4).
        assert_eq!(state.oldsize, Some(PLAYER_FIELDS.len() as i32 + 8 + 1 + 4));
    }

    fn oracle_player_entity_stale() -> EntityState {
        let mut stale = oracle_entity();
        stale.number = 999;
        stale.e_type = 99;
        stale
    }
}
