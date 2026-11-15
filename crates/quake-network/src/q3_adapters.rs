// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 wire adapters (user-command slice).
//! Port of the `toQ3UserCommand`/`fromQ3UserCommand`/`requireQ3Protocol`
//! functions in `src/network/q3/adapters.ts`.
//!
//! The entity/player-state adapters stay staged until the contracts
//! `Q3EntityState`/`Q3PlayerState` layer ports.

use quake_contracts::protocol::Q3UserCommand;

use crate::q3_message::WireUserCommand;

/// `Q3_PROTOCOL` (kind q3, version 68).
pub const Q3_PROTOCOL_VERSION: i32 = 68;

/// `requireQ3Protocol`.
pub fn require_q3_protocol(version: i32) -> Result<(), String> {
    if version != Q3_PROTOCOL_VERSION {
        return Err("Quake 3 source codec requires protocol 68".to_string());
    }
    Ok(())
}

const TRAJECTORY_KINDS: [&str; 6] = ["stationary", "interpolate", "linear", "linear-stop", "sine", "gravity"];

fn trajectory_type(temp_type: i32) -> Result<&'static str, String> {
    TRAJECTORY_KINDS
        .get(temp_type as usize)
        .filter(|_| temp_type >= 0)
        .copied()
        .ok_or_else(|| "Cannot write Q3 contract from non-finite source state".to_string())
}

fn check_finite_vec3(value: &quake_contracts::math::Vec3) -> Result<(), String> {
    if value.x.is_finite() && value.y.is_finite() && value.z.is_finite() {
        Ok(())
    } else {
        Err("Cannot write Q3 contract from non-finite source state".to_string())
    }
}

use quake_contracts::protocol::{Q3EntityState, Q3PlayerState, Q3Trajectory};
use crate::q3_state::{EntityState, PlayerState};

fn to_q3_trajectory(value: &crate::q3_state::Trajectory) -> Result<Q3Trajectory, String> {
    check_finite_vec3(&value.base)?;
    check_finite_vec3(&value.delta)?;
    Ok(Q3Trajectory {
        kind: trajectory_type(value.temp_type)?.to_string(),
        time_milliseconds: value.time,
        duration_milliseconds: value.duration,
        base: value.base,
        delta: value.delta,
    })
}

fn from_q3_trajectory(value: &Q3Trajectory) -> Result<crate::q3_state::Trajectory, String> {
    check_finite_vec3(&value.base)?;
    check_finite_vec3(&value.delta)?;
    let temp_type = TRAJECTORY_KINDS
        .iter()
        .position(|kind| *kind == value.kind)
        .ok_or_else(|| "Cannot write Q3 contract from non-finite source state".to_string())? as i32;
    Ok(crate::q3_state::Trajectory {
        temp_type,
        time: value.time_milliseconds,
        duration: value.duration_milliseconds,
        base: value.base,
        delta: value.delta,
    })
}

/// `ToQ3EntityState`: finite-checked field-for-field copy.
pub fn to_q3_entity_state(value: &EntityState) -> Result<Q3EntityState, String> {
    for vector in [&value.origin, &value.origin2, &value.angles, &value.angles2] {
        check_finite_vec3(vector)?;
    }
    Ok(Q3EntityState {
        number: value.number,
        state_type: value.e_type,
        flags: value.e_flags,
        position: to_q3_trajectory(&value.pos)?,
        angular_position: to_q3_trajectory(&value.apos)?,
        time_milliseconds: value.time,
        time2_milliseconds: value.time2,
        origin: value.origin,
        origin2: value.origin2,
        angles: value.angles,
        angles2: value.angles2,
        other_entity_number: value.other_entity_num,
        other_entity_number2: value.other_entity_num2,
        ground_entity_number: value.ground_entity_num,
        constant_light: value.constant_light,
        loop_sound: value.loop_sound,
        model_index: value.modelindex,
        model_index2: value.modelindex2,
        client_number: value.client_num,
        frame: value.frame,
        solid: value.solid,
        event: value.event,
        event_parameter: value.event_parm,
        powerups: value.powerups,
        weapon: value.weapon,
        legs_animation: value.legs_anim,
        torso_animation: value.torso_anim,
        generic1: value.generic1,
    })
}

/// `FromQ3EntityState`.
pub fn from_q3_entity_state(value: &Q3EntityState) -> Result<EntityState, String> {
    for vector in [&value.origin, &value.origin2, &value.angles, &value.angles2] {
        check_finite_vec3(vector)?;
    }
    Ok(EntityState {
        number: value.number,
        e_type: value.state_type,
        e_flags: value.flags,
        pos: from_q3_trajectory(&value.position)?,
        apos: from_q3_trajectory(&value.angular_position)?,
        time: value.time_milliseconds,
        time2: value.time2_milliseconds,
        origin: value.origin,
        origin2: value.origin2,
        angles: value.angles,
        angles2: value.angles2,
        other_entity_num: value.other_entity_number,
        other_entity_num2: value.other_entity_number2,
        ground_entity_num: value.ground_entity_number,
        constant_light: value.constant_light,
        loop_sound: value.loop_sound,
        modelindex: value.model_index,
        modelindex2: value.model_index2,
        client_num: value.client_number,
        frame: value.frame,
        solid: value.solid,
        event: value.event,
        event_parm: value.event_parameter,
        powerups: value.powerups,
        weapon: value.weapon,
        legs_anim: value.legs_animation,
        torso_anim: value.torso_animation,
        generic1: value.generic1,
    })
}

fn slot_values(slots: &crate::q3_state::PlayerSlots) -> Vec<i32> {
    slots
        .values
        .iter()
        .rposition(|value| *value != 0)
        .map(|last| slots.values[..=last].to_vec())
        .unwrap_or_default()
}

fn write_slots(values: &[i32]) -> Result<crate::q3_state::PlayerSlots, String> {
    if values.len() > 16 {
        return Err("Q3 player slot array exceeds its product bound".to_string());
    }
    if values.iter().any(|value| !(*value as f64).is_finite()) {
        return Err("Cannot write Q3 contract from non-finite source state".to_string());
    }
    let mut slots = crate::q3_state::PlayerSlots::zero();
    for (index, value) in values.iter().enumerate() {
        slots.values[index] = *value;
    }
    Ok(slots)
}

/// `toQ3PlayerState`.
pub fn to_q3_player_state(value: &PlayerState) -> Result<Q3PlayerState, String> {
    for vector in [&value.origin, &value.velocity, &value.grapple_point, &value.viewangles] {
        check_finite_vec3(vector)?;
    }
    for word in [value.gravity, value.damage_yaw, value.damage_pitch, value.viewheight] {
        if !(word as f64).is_finite() {
            return Err("Cannot write Q3 contract from non-finite source state".to_string());
        }
    }
    Ok(Q3PlayerState {
        command_time_milliseconds: value.command_time,
        movement_type: value.pm_type,
        bob_cycle: value.bob_cycle,
        movement_flags: value.pm_flags,
        movement_time_milliseconds: value.pm_time,
        origin: value.origin,
        velocity: value.velocity,
        weapon_time_milliseconds: value.weapon_time,
        gravity: value.gravity as f32,
        speed: value.speed,
        delta_angle_words: [value.delta_angles.x as i32, value.delta_angles.y as i32, value.delta_angles.z as i32],
        ground_entity_number: value.ground_entity_num,
        legs_timer_milliseconds: value.legs_timer,
        legs_animation: value.legs_anim,
        torso_timer_milliseconds: value.torso_timer,
        torso_animation: value.torso_anim,
        movement_direction: value.movement_dir,
        grapple_point: value.grapple_point,
        flags: value.e_flags,
        event_sequence: value.event_sequence,
        events: value.events.values,
        event_parameters: value.event_parms.values,
        external_event: value.external_event,
        external_event_parameter: value.external_event_parm,
        external_event_time_milliseconds: value.external_event_time,
        client_number: value.client_num,
        weapon: value.weapon,
        weapon_state: value.weapon_state,
        view_angles: value.viewangles,
        view_height: value.viewheight as f32,
        damage_event: value.damage_event,
        damage_yaw: value.damage_yaw as f32,
        damage_pitch: value.damage_pitch as f32,
        damage_count: value.damage_count,
        stats: slot_values(&value.stats),
        persistent: slot_values(&value.persistant),
        powerups: slot_values(&value.powerups),
        ammo: slot_values(&value.ammo),
        generic1: value.generic1,
        loop_sound: value.loop_sound,
        jump_pad_entity: value.jumppad_ent,
        ping_milliseconds: value.ping,
        movement_frame_count: value.pmove_framecount,
        jump_pad_frame: value.jumppad_frame,
        entity_event_sequence: value.entity_event_sequence,
    })
}

/// `fromQ3PlayerState`.
pub fn from_q3_player_state(value: &Q3PlayerState) -> Result<PlayerState, String> {
    for vector in [&value.origin, &value.velocity, &value.grapple_point, &value.view_angles] {
        check_finite_vec3(vector)?;
    }
    Ok(PlayerState {
        command_time: value.command_time_milliseconds,
        pm_type: value.movement_type,
        bob_cycle: value.bob_cycle,
        pm_flags: value.movement_flags,
        pm_time: value.movement_time_milliseconds,
        origin: value.origin,
        velocity: value.velocity,
        weapon_time: value.weapon_time_milliseconds,
        gravity: value.gravity as i32,
        speed: value.speed,
        delta_angles: quake_contracts::math::Vec3 {
            x: value.delta_angle_words[0] as f32,
            y: value.delta_angle_words[1] as f32,
            z: value.delta_angle_words[2] as f32,
        },
        ground_entity_num: value.ground_entity_number,
        legs_timer: value.legs_timer_milliseconds,
        legs_anim: value.legs_animation,
        torso_timer: value.torso_timer_milliseconds,
        torso_anim: value.torso_animation,
        movement_dir: value.movement_direction,
        grapple_point: value.grapple_point,
        e_flags: value.flags,
        event_sequence: value.event_sequence,
        events: crate::q3_state::PlayerSmallSlots { values: value.events },
        event_parms: crate::q3_state::PlayerSmallSlots { values: value.event_parameters },
        external_event: value.external_event,
        external_event_parm: value.external_event_parameter,
        external_event_time: value.external_event_time_milliseconds,
        client_num: value.client_number,
        weapon: value.weapon,
        weapon_state: value.weapon_state,
        viewangles: value.view_angles,
        viewheight: value.view_height as i32,
        damage_event: value.damage_event,
        damage_yaw: value.damage_yaw as i32,
        damage_pitch: value.damage_pitch as i32,
        damage_count: value.damage_count,
        stats: write_slots(&value.stats)?,
        persistant: write_slots(&value.persistent)?,
        powerups: write_slots(&value.powerups)?,
        ammo: write_slots(&value.ammo)?,
        generic1: value.generic1,
        loop_sound: value.loop_sound,
        jumppad_ent: value.jump_pad_entity,
        ping: value.ping_milliseconds,
        pmove_framecount: value.movement_frame_count,
        jumppad_frame: value.jump_pad_frame,
        entity_event_sequence: value.entity_event_sequence,
        product: crate::q3_state::Product::Baseq3,
    })
}

/// `toQ3UserCommand`.
pub fn to_q3_user_command(value: &WireUserCommand) -> Q3UserCommand {
    Q3UserCommand {
        server_time_milliseconds: value.server_time as f64,
        angle_words: value.angles,
        buttons: value.buttons as f64,
        weapon: value.weapon as f64,
        forward_move: value.forwardmove as f64,
        right_move: value.rightmove as f64,
        up_move: value.upmove as f64,
    }
}

/// `fromQ3UserCommand`.
pub fn from_q3_user_command(value: &Q3UserCommand) -> WireUserCommand {
    WireUserCommand {
        server_time: value.server_time_milliseconds as i32,
        angles: value.angle_words,
        forwardmove: value.forward_move as i32,
        rightmove: value.right_move as i32,
        upmove: value.up_move as i32,
        buttons: value.buttons as i32,
        weapon: value.weapon as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire() -> WireUserCommand {
        WireUserCommand {
            server_time: 16000,
            angles: [1, -2, 3],
            forwardmove: 127,
            rightmove: -127,
            upmove: 64,
            buttons: 32,
            weapon: 5,
        }
    }

    #[test]
    fn user_command_round_trip() {
        let command = to_q3_user_command(&wire());
        assert_eq!(command.server_time_milliseconds, 16000.0);
        assert_eq!(command.angle_words, [1, -2, 3]);
        assert_eq!(command.forward_move, 127.0);
        assert_eq!(command.right_move, -127.0);
        let back = from_q3_user_command(&command);
        assert_eq!(back.server_time, 16000);
        assert_eq!(back.angles, [1, -2, 3]);
        assert_eq!(back.forwardmove, 127);
        assert_eq!(back.buttons, 32);
        assert_eq!(back.weapon, 5);
    }

    #[test]
    fn protocol_gate() {
        assert!(require_q3_protocol(68).is_ok());
        assert!(require_q3_protocol(67).is_err());
    }

    #[test]
    fn entity_state_round_trip() {
        use crate::q3_state::{EntityState, Trajectory};
        use quake_contracts::math::Vec3;
        let mut entity = EntityState::zero(2);
        entity.number = 12;
        entity.pos = Trajectory { temp_type: 5, time: 100, duration: 200, base: Vec3 { x: 1.0, y: 2.0, z: 3.0 }, delta: Vec3 { x: 0.5, y: 0.0, z: -0.5 } };
        entity.origin = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let contract = to_q3_entity_state(&entity).unwrap();
        assert_eq!(contract.position.kind, "gravity");
        assert_eq!(contract.number, 12);
        let back = from_q3_entity_state(&contract).unwrap();
        assert_eq!(back.pos.temp_type, 5);
        assert_eq!(back.number, 12);
        assert_eq!(back.origin, entity.origin);
        // Out-of-range temp types are rejected.
        let mut bad = entity.clone();
        bad.pos.temp_type = 9;
        assert!(to_q3_entity_state(&bad).is_err());
    }

    #[test]
    fn player_state_round_trip() {
        use crate::q3_state::{PlayerState, Product};
        let mut record = PlayerState::zero(Product::Baseq3, 6, 5, 1);
        record.command_time = 16000;
        record.stats.values[3] = 42;
        record.ammo.values[5] = 50;
        let contract = to_q3_player_state(&record).unwrap();
        assert_eq!(contract.command_time_milliseconds, 16000);
        assert_eq!(contract.stats, vec![0, 0, 0, 42]);
        let back = from_q3_player_state(&contract).unwrap();
        assert_eq!(back.command_time, 16000);
        assert_eq!(back.stats.values[3], 42);
        assert_eq!(back.ammo.values[5], 50);
        // Trailing-zero slots round-trip as shorter vecs.
        let mut empty = contract.clone();
        empty.stats = vec![0, 0, 0, 42, 0];
        assert_eq!(from_q3_player_state(&empty).unwrap().stats.values[3], 42);
    }
}
