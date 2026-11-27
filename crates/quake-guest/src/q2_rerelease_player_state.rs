// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease player-state byte codecs.
//! Port of `src/compat/q2/rerelease/player-state.ts` (movement state and
//! user command byte layouts; `readRereleasePlayerState` reads a full
//! player-state buffer).
//!
//! Buffers are raw little-endian guest images, so offsets match the
//! source field layout exactly.

use quake_contracts::math::{Vec3, Vec4};
use quake_contracts::protocol::{
    Q2RereleaseMovementState, Q2RereleasePlayerState, Q2RereleaseUserCommand,
};

fn read_vec3(bytes: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
    }
}

fn read_vec4(bytes: &[u8], offset: usize) -> Vec4 {
    Vec4 {
        x: f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
        w: f32::from_le_bytes(bytes[offset + 12..offset + 16].try_into().unwrap()),
    }
}

fn write_vec3(bytes: &mut [u8], offset: usize, value: &Vec3) {
    bytes[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
    bytes[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
    bytes[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
}

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_i16(bytes: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_u8(bytes: &[u8], offset: usize) -> u8 {
    bytes[offset]
}

fn read_i8(bytes: &[u8], offset: usize) -> i8 {
    bytes[offset] as i8
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// `readRereleaseMovementState` (49+ bytes of the player view).
pub fn read_rerelease_movement_state(bytes: &[u8]) -> Q2RereleaseMovementState {
    Q2RereleaseMovementState {
        state_type: read_i32(bytes, 0),
        origin: read_vec3(bytes, 4),
        velocity: read_vec3(bytes, 16),
        flags: read_u16(bytes, 28) as i32,
        time_milliseconds: read_u16(bytes, 30) as i32,
        gravity: read_i16(bytes, 32) as f64,
        delta_angles: read_vec3(bytes, 36),
        view_height: read_i8(bytes, 48) as f64,
    }
}

/// `writeRereleaseMovementState`.
pub fn write_rerelease_movement_state(bytes: &mut [u8], value: &Q2RereleaseMovementState) {
    bytes[0..4].copy_from_slice(&value.state_type.to_le_bytes());
    write_vec3(bytes, 4, &value.origin);
    write_vec3(bytes, 16, &value.velocity);
    bytes[28..30].copy_from_slice(&(value.flags as u16).to_le_bytes());
    bytes[30..32].copy_from_slice(&(value.time_milliseconds as u16).to_le_bytes());
    bytes[32..34].copy_from_slice(&(value.gravity as i16).to_le_bytes());
    write_vec3(bytes, 36, &value.delta_angles);
    bytes[48] = value.view_height as i8 as u8;
}

/// `readRereleasePlayerState` (296 bytes: `teamId` is the last field).
pub fn read_rerelease_player_state(bytes: &[u8]) -> Q2RereleasePlayerState {
    Q2RereleasePlayerState {
        movement: read_rerelease_movement_state(bytes),
        view_angles: read_vec3(bytes, 52),
        view_offset: read_vec3(bytes, 64),
        kick_angles: read_vec3(bytes, 76),
        gun_angles: read_vec3(bytes, 88),
        gun_offset: read_vec3(bytes, 100),
        gun_index: read_i32(bytes, 112),
        gun_skin: read_i32(bytes, 116),
        gun_frame: read_i32(bytes, 120),
        gun_rate: read_i32(bytes, 124),
        screen_blend: read_vec4(bytes, 128),
        damage_blend: read_vec4(bytes, 144),
        fov: read_f32(bytes, 160),
        render_flags: read_u8(bytes, 164),
        stats: (0..64)
            .map(|index| read_i16(bytes, 166 + index * 2))
            .collect(),
        team_id: read_u8(bytes, 294),
    }
}

/// `readRereleaseUserCommand` (28 bytes).
pub fn read_rerelease_user_command(bytes: &[u8]) -> Q2RereleaseUserCommand {
    Q2RereleaseUserCommand {
        milliseconds: read_u8(bytes, 0) as f64,
        buttons: read_u8(bytes, 1) as f64,
        angles: read_vec3(bytes, 4),
        forward_move: read_f32(bytes, 16) as f64,
        side_move: read_f32(bytes, 20) as f64,
        server_frame: u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as f64,
    }
}

/// `writeRereleaseUserCommand`.
pub fn write_rerelease_user_command(bytes: &mut [u8], value: &Q2RereleaseUserCommand) {
    bytes[0] = value.milliseconds as u8;
    bytes[1] = value.buttons as u8;
    write_vec3(bytes, 4, &value.angles);
    bytes[16..20].copy_from_slice(&(value.forward_move as f32).to_le_bytes());
    bytes[20..24].copy_from_slice(&(value.side_move as f32).to_le_bytes());
    bytes[24..28].copy_from_slice(&(value.server_frame as u32).to_le_bytes());
}
