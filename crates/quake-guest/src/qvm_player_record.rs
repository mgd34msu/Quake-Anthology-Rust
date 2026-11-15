// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM player state layout.
//! Port of `src/compat/qvm/player-record.ts` (owned reads and
//! writes): `playerState_t` from `code/game/q_shared.h`.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::math::Vec3;

use crate::legacy_presentation::{qvm_event, qvm_persistent, qvm_powerups};
use crate::qvm_user_command::QvmAbiProfile;

/// Physical bytes of one modern `playerState_t`.
pub const QVM_PLAYER_STATE_BYTES: usize = 468;

/// Selected 32-bit QVM ABI size.
pub fn qvm_player_state_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => 468,
        QvmAbiProfile::LegacyBase => 444,
    }
}

fn profile_name(profile: QvmAbiProfile) -> &'static str {
    match profile {
        QvmAbiProfile::Modern => "q3-modern",
        QvmAbiProfile::LegacyBase => "q3-1.16n-base",
    }
}

/// `playerState_t` fields (source values, 16-slot arrays).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPlayerState {
    pub command_time_milliseconds: i32,
    pub movement_type: i32,
    pub bob_cycle: i32,
    pub movement_flags: i32,
    pub movement_time_milliseconds: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub weapon_time_milliseconds: i32,
    pub gravity: i32,
    pub speed: i32,
    pub delta_angle_words: [i32; 3],
    pub ground_entity_number: i32,
    pub legs_timer_milliseconds: i32,
    pub legs_animation: i32,
    pub torso_timer_milliseconds: i32,
    pub torso_animation: i32,
    pub movement_direction: i32,
    pub grapple_point: Vec3,
    pub flags: i32,
    pub event_sequence: i32,
    pub events: [i32; 2],
    pub event_parameters: [i32; 2],
    pub external_event: i32,
    pub external_event_parameter: i32,
    pub external_event_time_milliseconds: i32,
    pub client_number: i32,
    pub weapon: i32,
    pub weapon_state: i32,
    pub view_angles: Vec3,
    pub view_height: i32,
    pub damage_event: i32,
    pub damage_yaw: i32,
    pub damage_pitch: i32,
    pub damage_count: i32,
    pub stats: [i32; 16],
    pub persistent: [i32; 16],
    pub powerups: [i32; 16],
    pub ammo: [i32; 16],
    pub generic1: i32,
    pub loop_sound: i32,
    pub jump_pad_entity: i32,
    pub ping_milliseconds: i32,
    pub movement_frame_count: i32,
    pub jump_pad_frame: i32,
    pub entity_event_sequence: i32,
}

fn check_record(view: &[u8], profile: QvmAbiProfile) -> Result<(), String> {
    let bytes = qvm_player_state_bytes(profile);
    if view.len() < bytes {
        return Err(format!(
            "QVM playerState_t: requires {bytes} bytes, got {}",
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

fn read_slots(view: &[u8], offset: usize) -> [i32; 16] {
    let mut out = [0i32; 16];
    for (index, slot) in out.iter_mut().enumerate() {
        *slot = read_i32(view, offset + index * 4);
    }
    out
}

/// Retains the original module's enum values and private slots
/// without presentation translation.
pub fn read_source_qvm_player_state(
    view: &[u8],
    profile: QvmAbiProfile,
) -> Result<QvmPlayerState, String> {
    check_record(view, profile)?;
    let modern = profile == QvmAbiProfile::Modern;
    Ok(QvmPlayerState {
        command_time_milliseconds: read_i32(view, 0),
        movement_type: read_i32(view, 4),
        bob_cycle: read_i32(view, 8),
        movement_flags: read_i32(view, 12),
        movement_time_milliseconds: read_i32(view, 16),
        origin: read_vector(view, 20),
        velocity: read_vector(view, 32),
        weapon_time_milliseconds: read_i32(view, 44),
        gravity: read_i32(view, 48),
        speed: read_i32(view, 52),
        delta_angle_words: [read_i32(view, 56), read_i32(view, 60), read_i32(view, 64)],
        ground_entity_number: read_i32(view, 68),
        legs_timer_milliseconds: read_i32(view, 72),
        legs_animation: read_i32(view, 76),
        torso_timer_milliseconds: read_i32(view, 80),
        torso_animation: read_i32(view, 84),
        movement_direction: read_i32(view, 88),
        grapple_point: read_vector(view, 92),
        flags: read_i32(view, 104),
        event_sequence: read_i32(view, 108),
        events: [read_i32(view, 112), read_i32(view, 116)],
        event_parameters: [read_i32(view, 120), read_i32(view, 124)],
        external_event: read_i32(view, 128),
        external_event_parameter: read_i32(view, 132),
        external_event_time_milliseconds: read_i32(view, 136),
        client_number: read_i32(view, 140),
        weapon: read_i32(view, 144),
        weapon_state: read_i32(view, 148),
        view_angles: read_vector(view, 152),
        view_height: read_i32(view, 164),
        damage_event: read_i32(view, 168),
        damage_yaw: read_i32(view, 172),
        damage_pitch: read_i32(view, 176),
        damage_count: read_i32(view, 180),
        stats: read_slots(view, 184),
        persistent: read_slots(view, 248),
        powerups: read_slots(view, 312),
        ammo: read_slots(view, 376),
        generic1: if modern { read_i32(view, 440) } else { 0 },
        loop_sound: if modern { read_i32(view, 444) } else { 0 },
        jump_pad_entity: if modern { read_i32(view, 448) } else { 0 },
        ping_milliseconds: read_i32(view, if modern { 452 } else { 440 }),
        movement_frame_count: if modern { read_i32(view, 456) } else { 0 },
        jump_pad_frame: if modern { read_i32(view, 460) } else { 0 },
        entity_event_sequence: if modern { read_i32(view, 464) } else { 0 },
    })
}

/// Presentation-translated read (modern identity, legacy mapped).
pub fn read_qvm_player_state(
    view: &[u8],
    profile: QvmAbiProfile,
) -> Result<QvmPlayerState, String> {
    let mut source = read_source_qvm_player_state(view, profile)?;
    let name = profile_name(profile);
    source.events = [
        qvm_event(source.events[0] as i64, name, false, false)? as i32,
        qvm_event(source.events[1] as i64, name, false, false)? as i32,
    ];
    source.external_event = qvm_event(source.external_event as i64, name, false, false)? as i32;
    source.persistent = {
        let mapped = qvm_persistent(&source.persistent.iter().map(|v| *v as i64).collect::<Vec<_>>(), name);
        let mut out = [0i32; 16];
        for (index, slot) in out.iter_mut().enumerate() {
            *slot = mapped[index] as i32;
        }
        out
    };
    source.powerups = {
        let mapped = qvm_powerups(&source.powerups.iter().map(|v| *v as i64).collect::<Vec<_>>(), name, false)?;
        let mut out = [0i32; 16];
        for (index, slot) in out.iter_mut().enumerate() {
            *slot = mapped[index] as i32;
        }
        out
    };
    Ok(source)
}

fn write_i32(view: &mut [u8], offset: usize, value: i32) {
    view[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_vector(view: &mut [u8], offset: usize, value: Vec3) {
    view[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
    view[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
    view[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
}

fn write_slots(view: &mut [u8], offset: usize, slots: &[i32; 16]) {
    for (index, value) in slots.iter().enumerate() {
        write_i32(view, offset + 4 * index, *value);
    }
}

/// Writes original enum values and private slots directly,
/// without stock presentation translation.
pub fn write_source_qvm_player_state(
    view: &mut [u8],
    state: &QvmPlayerState,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    check_record(view, profile)?;
    write_i32(view, 0, state.command_time_milliseconds);
    write_i32(view, 4, state.movement_type);
    write_i32(view, 8, state.bob_cycle);
    write_i32(view, 12, state.movement_flags);
    write_i32(view, 16, state.movement_time_milliseconds);
    write_vector(view, 20, state.origin);
    write_vector(view, 32, state.velocity);
    write_i32(view, 44, state.weapon_time_milliseconds);
    write_i32(view, 48, state.gravity);
    write_i32(view, 52, state.speed);
    write_i32(view, 56, state.delta_angle_words[0]);
    write_i32(view, 60, state.delta_angle_words[1]);
    write_i32(view, 64, state.delta_angle_words[2]);
    write_i32(view, 68, state.ground_entity_number);
    write_i32(view, 72, state.legs_timer_milliseconds);
    write_i32(view, 76, state.legs_animation);
    write_i32(view, 80, state.torso_timer_milliseconds);
    write_i32(view, 84, state.torso_animation);
    write_i32(view, 88, state.movement_direction);
    write_vector(view, 92, state.grapple_point);
    write_i32(view, 104, state.flags);
    write_i32(view, 108, state.event_sequence);
    write_i32(view, 112, state.events[0]);
    write_i32(view, 116, state.events[1]);
    write_i32(view, 120, state.event_parameters[0]);
    write_i32(view, 124, state.event_parameters[1]);
    write_i32(view, 128, state.external_event);
    write_i32(view, 132, state.external_event_parameter);
    write_i32(view, 136, state.external_event_time_milliseconds);
    write_i32(view, 140, state.client_number);
    write_i32(view, 144, state.weapon);
    write_i32(view, 148, state.weapon_state);
    write_vector(view, 152, state.view_angles);
    write_i32(view, 164, state.view_height);
    write_i32(view, 168, state.damage_event);
    write_i32(view, 172, state.damage_yaw);
    write_i32(view, 176, state.damage_pitch);
    write_i32(view, 180, state.damage_count);
    write_slots(view, 184, &state.stats);
    write_slots(view, 248, &state.persistent);
    write_slots(view, 312, &state.powerups);
    write_slots(view, 376, &state.ammo);
    if profile != QvmAbiProfile::Modern {
        write_i32(view, 440, state.ping_milliseconds);
        return Ok(());
    }
    write_i32(view, 440, state.generic1);
    write_i32(view, 444, state.loop_sound);
    write_i32(view, 448, state.jump_pad_entity);
    write_i32(view, 452, state.ping_milliseconds);
    write_i32(view, 456, state.movement_frame_count);
    write_i32(view, 460, state.jump_pad_frame);
    write_i32(view, 464, state.entity_event_sequence);
    Ok(())
}

/// Writes `playerState_t`; borrowed records retain source-only
/// persistent slots. `preserve_private` keeps legacy slots from
/// the view; `lenient` ignores unmapped values.
pub fn write_qvm_player_state(
    view: &mut [u8],
    state: &QvmPlayerState,
    profile: QvmAbiProfile,
    preserve_private: bool,
    lenient: bool,
) -> Result<(), String> {
    check_record(view, profile)?;
    let name = profile_name(profile);
    let mut persistent = state.persistent;
    if profile != QvmAbiProfile::Modern {
        if preserve_private {
            persistent = read_slots(view, 248);
        } else {
            persistent = [0i32; 16];
        }
        for index in [0usize, 1, 2, 3, 4, 8, 9, 10] {
            persistent[index] = state.persistent[index];
        }
        persistent[7] = state.persistent[6];
        persistent[11] = state.persistent[13];
    }
    let mut translated = state.clone();
    translated.persistent = persistent;
    translated.events = [
        qvm_event(state.events[0] as i64, name, true, lenient)? as i32,
        qvm_event(state.events[1] as i64, name, true, lenient)? as i32,
    ];
    translated.external_event =
        qvm_event(state.external_event as i64, name, true, lenient)? as i32;
    translated.powerups = {
        let mapped = qvm_powerups(
            &state.powerups.iter().map(|v| *v as i64).collect::<Vec<_>>(),
            name,
            lenient,
        )?;
        let mut out = [0i32; 16];
        for (index, slot) in out.iter_mut().enumerate() {
            *slot = mapped[index] as i32;
        }
        out
    };
    write_source_qvm_player_state(view, &translated, profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> QvmPlayerState {
        QvmPlayerState {
            command_time_milliseconds: 1,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            velocity: Vec3::default(),
            weapon_time_milliseconds: 0,
            gravity: 0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            ground_entity_number: 0,
            legs_timer_milliseconds: 0,
            legs_animation: 0,
            torso_timer_milliseconds: 0,
            torso_animation: 0,
            movement_direction: 0,
            grapple_point: Vec3::default(),
            flags: 0,
            event_sequence: 0,
            events: [0, 0],
            event_parameters: [0, 0],
            external_event: 0,
            external_event_parameter: 0,
            external_event_time_milliseconds: 0,
            client_number: 0,
            weapon: 0,
            weapon_state: 0,
            view_angles: Vec3::default(),
            view_height: 0,
            damage_event: 0,
            damage_yaw: 0,
            damage_pitch: 0,
            damage_count: 0,
            stats: [0i32; 16],
            persistent: [0i32; 16],
            powerups: [0i32; 16],
            ammo: [0i32; 16],
            generic1: 0,
            loop_sound: 0,
            jump_pad_entity: 0,
            ping_milliseconds: 7,
            movement_frame_count: 0,
            jump_pad_frame: 0,
            entity_event_sequence: 0,
        }
    }

    #[test]
    fn round_trips_source() {
        let mut out = [0u8; 468];
        write_source_qvm_player_state(&mut out, &state(), QvmAbiProfile::Modern).unwrap();
        assert_eq!(
            read_source_qvm_player_state(&out, QvmAbiProfile::Modern).unwrap(),
            state()
        );
    }

    #[test]
    fn sizes_by_profile() {
        assert_eq!(qvm_player_state_bytes(QvmAbiProfile::Modern), 468);
        assert_eq!(qvm_player_state_bytes(QvmAbiProfile::LegacyBase), 444);
        let mut short = [0u8; 100];
        assert!(read_source_qvm_player_state(&short, QvmAbiProfile::Modern).is_err());
    }
}
