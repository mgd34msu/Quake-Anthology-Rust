// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM entity state layout.
//! Port of `src/compat/qvm/entity-record.ts` (owned reads and
//! writes): `trajectory_t` and `entityState_t` from
//! `code/game/q_shared.h`. Copyright (C) 1999-2005 Id Software,
//! Inc. GPL-2.0-or-later.

use quake_contracts::math::Vec3;

use crate::legacy_presentation::{qvm_entity_type, qvm_event, qvm_powerup_bits};
use crate::qvm_user_command::QvmAbiProfile;

/// Physical bytes of one modern `entityState_t`.
pub const QVM_ENTITY_STATE_BYTES: usize = 208;

/// Selected 32-bit QVM ABI size.
pub fn qvm_entity_state_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => 208,
        QvmAbiProfile::LegacyBase => 204,
    }
}

fn profile_name(profile: QvmAbiProfile) -> &'static str {
    match profile {
        QvmAbiProfile::Modern => "q3-modern",
        QvmAbiProfile::LegacyBase => "q3-1.16n-base",
    }
}

fn convert(
    value: i32,
    profile: QvmAbiProfile,
    source: bool,
    reverse: bool,
    lenient: bool,
    kind: u8,
) -> Result<i32, String> {
    if source {
        return Ok(value);
    }
    let name = profile_name(profile);
    let mapped = match kind {
        0 => qvm_entity_type(value as i64, name, reverse, lenient)?,
        1 => qvm_event(value as i64, name, reverse, lenient)?,
        _ => qvm_powerup_bits(value as i64, name, lenient)?,
    };
    Ok(mapped as i32)
}

/// `trajectory_t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmTrajectory {
    pub type_code: i32,
    pub time: i32,
    pub duration: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

/// `entityState_t` fields.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmEntityState {
    pub number: i32,
    pub e_type: i32,
    pub e_flags: i32,
    pub pos: QvmTrajectory,
    pub apos: QvmTrajectory,
    pub time: i32,
    pub time2: i32,
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub other_entity_num: i32,
    pub other_entity_num2: i32,
    pub ground_entity_num: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub client_num: i32,
    pub frame: i32,
    pub solid: i32,
    pub event: i32,
    pub event_parm: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub generic1: i32,
}

fn require_record(view: &[u8], profile: QvmAbiProfile) -> Result<(), String> {
    let bytes = qvm_entity_state_bytes(profile);
    if view.len() < bytes {
        return Err(format!(
            "QVM entityState_t: record requires {bytes} bytes, received {}",
            view.len()
        ));
    }
    Ok(())
}

fn read_i32(view: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(view[offset..offset + 4].try_into().unwrap())
}

fn read_vector(view: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: f32::from_le_bytes(view[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(view[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(view[offset + 8..offset + 12].try_into().unwrap()),
    }
}

fn read_trajectory(view: &[u8], offset: usize) -> QvmTrajectory {
    QvmTrajectory {
        type_code: read_i32(view, offset),
        time: read_i32(view, offset + 4),
        duration: read_i32(view, offset + 8),
        base: read_vector(view, offset + 12),
        delta: read_vector(view, offset + 24),
    }
}

fn read_state(view: &[u8], profile: QvmAbiProfile, source: bool) -> Result<QvmEntityState, String> {
    require_record(view, profile)?;
    let generic1 = match profile {
        QvmAbiProfile::Modern => read_i32(view, 204),
        QvmAbiProfile::LegacyBase => 0,
    };
    Ok(QvmEntityState {
        number: read_i32(view, 0),
        e_type: convert(read_i32(view, 4), profile, source, false, false, 0)?,
        e_flags: read_i32(view, 8),
        pos: read_trajectory(view, 12),
        apos: read_trajectory(view, 48),
        time: read_i32(view, 84),
        time2: read_i32(view, 88),
        origin: read_vector(view, 92),
        origin2: read_vector(view, 104),
        angles: read_vector(view, 116),
        angles2: read_vector(view, 128),
        other_entity_num: read_i32(view, 140),
        other_entity_num2: read_i32(view, 144),
        ground_entity_num: read_i32(view, 148),
        constant_light: read_i32(view, 152),
        loop_sound: read_i32(view, 156),
        modelindex: read_i32(view, 160),
        modelindex2: read_i32(view, 164),
        client_num: read_i32(view, 168),
        frame: read_i32(view, 172),
        solid: read_i32(view, 176),
        event: convert(read_i32(view, 180), profile, source, false, false, 1)?,
        event_parm: read_i32(view, 184),
        powerups: convert(read_i32(view, 188), profile, source, false, false, 2)?,
        weapon: read_i32(view, 192),
        legs_anim: read_i32(view, 196),
        torso_anim: read_i32(view, 200),
        generic1,
    })
}

/// Reads owned state from a view beginning at the record.
pub fn read_qvm_entity_state(view: &[u8]) -> Result<QvmEntityState, String> {
    read_state(view, QvmAbiProfile::Modern, false)
}

/// A gameplay module and its matched cgame exchange source
/// tags without protocol translation.
pub fn read_source_qvm_entity_state(
    view: &[u8],
    profile: QvmAbiProfile,
) -> Result<QvmEntityState, String> {
    read_state(view, profile, true)
}

fn write_i32(view: &mut [u8], offset: usize, value: i32) {
    view[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_vector(view: &mut [u8], offset: usize, value: Vec3) {
    view[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
    view[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
    view[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
}

fn write_trajectory(view: &mut [u8], offset: usize, value: &QvmTrajectory) {
    write_i32(view, offset, value.type_code);
    write_i32(view, offset + 4, value.time);
    write_i32(view, offset + 8, value.duration);
    write_vector(view, offset + 12, value.base);
    write_vector(view, offset + 24, value.delta);
}

fn write_state(
    view: &mut [u8],
    state: &QvmEntityState,
    profile: QvmAbiProfile,
    source: bool,
    lenient: bool,
) -> Result<(), String> {
    require_record(view, profile)?;
    if profile == QvmAbiProfile::LegacyBase && state.generic1 != 0 && !lenient {
        return Err("Legacy QVM entity has no generic1 field".to_string());
    }
    write_i32(view, 0, state.number);
    write_i32(view, 4, convert(state.e_type, profile, source, true, lenient, 0)?);
    write_i32(view, 8, state.e_flags);
    write_trajectory(view, 12, &state.pos);
    write_trajectory(view, 48, &state.apos);
    write_i32(view, 84, state.time);
    write_i32(view, 88, state.time2);
    write_vector(view, 92, state.origin);
    write_vector(view, 104, state.origin2);
    write_vector(view, 116, state.angles);
    write_vector(view, 128, state.angles2);
    write_i32(view, 140, state.other_entity_num);
    write_i32(view, 144, state.other_entity_num2);
    write_i32(view, 148, state.ground_entity_num);
    write_i32(view, 152, state.constant_light);
    write_i32(view, 156, state.loop_sound);
    write_i32(view, 160, state.modelindex);
    write_i32(view, 164, state.modelindex2);
    write_i32(view, 168, state.client_num);
    write_i32(view, 172, state.frame);
    write_i32(view, 176, state.solid);
    write_i32(view, 180, convert(state.event, profile, source, true, lenient, 1)?);
    write_i32(view, 184, state.event_parm);
    write_i32(view, 188, convert(state.powerups, profile, source, true, lenient, 2)?);
    write_i32(view, 192, state.weapon);
    write_i32(view, 196, state.legs_anim);
    write_i32(view, 200, state.torso_anim);
    if profile == QvmAbiProfile::Modern {
        write_i32(view, 204, state.generic1);
    }
    Ok(())
}

/// Writes exactly one source ABI record, checking its extent
/// before mutation.
pub fn write_source_qvm_entity_state(
    view: &mut [u8],
    state: &QvmEntityState,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    write_state(view, state, profile, true, false)
}

/// Writes exactly one record; `lenient` ignores unmapped values.
pub fn write_qvm_entity_state(
    view: &mut [u8],
    state: &QvmEntityState,
    profile: QvmAbiProfile,
    lenient: bool,
) -> Result<(), String> {
    write_state(view, state, profile, false, lenient)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> QvmEntityState {
        QvmEntityState {
            number: 5,
            e_type: 1,
            e_flags: 0,
            pos: QvmTrajectory {
                type_code: 0,
                time: 0,
                duration: 0,
                base: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                delta: Vec3::default(),
            },
            apos: QvmTrajectory {
                type_code: 0,
                time: 0,
                duration: 0,
                base: Vec3::default(),
                delta: Vec3::default(),
            },
            time: 0,
            time2: 0,
            origin: Vec3 { x: 4.0, y: 5.0, z: 6.0 },
            origin2: Vec3::default(),
            angles: Vec3::default(),
            angles2: Vec3::default(),
            other_entity_num: 0,
            other_entity_num2: 0,
            ground_entity_num: 1,
            constant_light: 0,
            loop_sound: 0,
            modelindex: 2,
            modelindex2: 0,
            client_num: 0,
            frame: 0,
            solid: 1,
            event: 0,
            event_parm: 0,
            powerups: 0,
            weapon: 0,
            legs_anim: 0,
            torso_anim: 0,
            generic1: 9,
        }
    }

    #[test]
    fn round_trips_modern() {
        let mut out = [0u8; 208];
        write_qvm_entity_state(&mut out, &state(), QvmAbiProfile::Modern, false).unwrap();
        assert_eq!(read_qvm_entity_state(&out).unwrap(), state());
    }

    #[test]
    fn sizes_by_profile() {
        assert_eq!(qvm_entity_state_bytes(QvmAbiProfile::Modern), 208);
        assert_eq!(qvm_entity_state_bytes(QvmAbiProfile::LegacyBase), 204);
        let mut out = [0u8; 204];
        let mut legacy = state();
        legacy.generic1 = 0;
        write_qvm_entity_state(&mut out, &legacy, QvmAbiProfile::LegacyBase, false).unwrap();
        let mut modern = state();
        modern.generic1 = 1;
        assert!(write_qvm_entity_state(&mut out, &modern, QvmAbiProfile::LegacyBase, false).is_err());
    }
}
