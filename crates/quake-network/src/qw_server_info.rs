// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld server info/download writers and the user-command
//! wire converter.
//! Port of `writeQuakeWorldServerData`, `writeQuakeWorldDownload`,
//! `qwWireCommand`, `qwCommand`, `qwEntity`, and `qwWireEntity`
/// in `src/network/q1/quakeworld.ts`.
use crate::coord::SizeBuf;
use crate::qw_delta::QwEntityState;
use crate::qw_delta::QwUsercmd;
use quake_contracts::math::Vec3;
use quake_contracts::protocol::Q1ExtendedEntityState;
use quake_contracts::protocol::QwUserCommand;

/// Move variables (server-data suffix).
#[derive(Clone, Debug, PartialEq)]
pub struct QwMoveVariables {
    pub gravity: f64,
    pub stop_speed: f64,
    pub max_speed: f64,
    pub spectator_max_speed: f64,
    pub accelerate: f64,
    pub air_accelerate: f64,
    pub water_accelerate: f64,
    pub friction: f64,
    pub water_friction: f64,
    pub entity_gravity: f64,
}

/// `writeQuakeWorldServerData`.
pub fn write_quake_world_server_data(
    buf: &mut SizeBuf,
    server_count: i32,
    game_directory: &str,
    player_slot: i32,
    spectator: bool,
    level: &str,
    variables: &QwMoveVariables,
) {
    buf.write_byte(11);
    buf.write_long(28);
    buf.write_long(server_count);
    buf.write_string(Some(game_directory));
    buf.write_byte((player_slot | if spectator { 128 } else { 0 }) as u8);
    buf.write_string(Some(level));
    for value in [
        variables.gravity,
        variables.stop_speed,
        variables.max_speed,
        variables.spectator_max_speed,
        variables.accelerate,
        variables.air_accelerate,
        variables.water_accelerate,
        variables.friction,
        variables.water_friction,
        variables.entity_gravity,
    ] {
        buf.write_float(value as f32);
    }
}

/// Download result.
#[derive(Clone, Debug, PartialEq)]
pub enum QwDownload {
    Missing,
    Block { percent: i32, bytes: Vec<u8> },
}

/// `writeQuakeWorldDownload`.
pub fn write_quake_world_download(buf: &mut SizeBuf, result: &QwDownload) -> Result<(), String> {
    buf.write_byte(41);
    match result {
        QwDownload::Missing => {
            buf.write_short(-1);
            buf.write_byte(0);
        }
        QwDownload::Block { percent, bytes } => {
            if bytes.len() > 768 {
                return Err("QuakeWorld download block exceeds source block size".to_string());
            }
            buf.write_short(bytes.len() as i16);
            buf.write_byte(*percent as u8);
            for byte in bytes {
                buf.write_byte(*byte);
            }
        }
    }
    Ok(())
}

/// `qwCommand`: wire user command back to the protocol form.
pub fn qw_command(command: &QwUsercmd) -> QwUserCommand {
    QwUserCommand {
        milliseconds: command.msec as f64,
        angles: Vec3 {
            x: command.angles[0],
            y: command.angles[1],
            z: command.angles[2],
        },
        forward_move: command.forwardmove as f64,
        side_move: command.sidemove as f64,
        up_move: command.upmove as f64,
        buttons: command.buttons as f64,
        impulse: command.impulse as f64,
    }
}

/// `QuakeWorldEntity`: an extended entity state carrying the raw
/// QuakeWorld `flags` word.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeWorldEntity {
    pub state: Q1ExtendedEntityState,
    pub quake_world_flags: u32,
}

/// `qwEntity`: wire entity state to the extended protocol form.
pub fn qw_entity(state: &QwEntityState) -> QuakeWorldEntity {
    QuakeWorldEntity {
        state: Q1ExtendedEntityState {
            number: state.number,
            origin: Vec3 {
                x: state.origin[0],
                y: state.origin[1],
                z: state.origin[2],
            },
            angles: Vec3 {
                x: state.angles[0],
                y: state.angles[1],
                z: state.angles[2],
            },
            model_index: state.modelindex,
            frame: state.frame,
            color_map: state.colormap as i32,
            skin: state.skinnum as i32,
            effects: state.effects as i32,
            alpha: state.alpha as f64,
            scale: state.scale as f64,
            lerp_finish_seconds: 0.0,
            step: false,
        },
        quake_world_flags: state.flags,
    }
}

/// `qwWireEntity`: extended protocol state back to the wire form.
pub fn qw_wire_entity(state: &Q1ExtendedEntityState, solid: bool) -> QwEntityState {
    QwEntityState {
        number: state.number,
        origin: [state.origin.x, state.origin.y, state.origin.z],
        angles: [state.angles.x, state.angles.y, state.angles.z],
        modelindex: state.model_index,
        frame: state.frame,
        colormap: state.color_map as u8,
        skinnum: state.skin as u8,
        effects: state.effects as u8,
        alpha: state.alpha as u8,
        scale: state.scale as u8,
        flags: if solid { crate::qw_delta::U_SOLID } else { 0 },
    }
}

/// `qwWireCommand`.
pub fn qw_wire_command(command: &QwUserCommand) -> QwUsercmd {
    QwUsercmd {
        msec: command.milliseconds as u8,
        angles: [command.angles.x, command.angles.y, command.angles.z],
        forwardmove: command.forward_move as i16,
        sidemove: command.side_move as i16,
        upmove: command.up_move as i16,
        buttons: command.buttons as u8,
        impulse: command.impulse as u8,
    }
}
