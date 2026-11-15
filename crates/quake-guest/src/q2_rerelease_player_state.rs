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
        stats: (0..64).map(|index| read_i16(bytes, 166 + index * 2)).collect(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn movement_state() -> Q2RereleaseMovementState {
        Q2RereleaseMovementState {
            state_type: 1,
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            velocity: Vec3 { x: 4.0, y: 5.0, z: 6.0 },
            flags: 0x1234,
            time_milliseconds: 100,
            gravity: 800.0,
            delta_angles: Vec3 { x: 0.5, y: 0.25, z: 0.125 },
            view_height: 26.0,
        }
    }

    #[test]
    fn movement_state_offsets_round_trip() {
        let mut bytes = vec![0u8; 52];
        let state = movement_state();
        write_rerelease_movement_state(&mut bytes, &state);
        // Source offsets: origin at 4, flags u16 at 28, gravity i16 at 32,
        // viewHeight i8 at 48.
        assert_eq!(read_vec3(&bytes, 4), state.origin);
        assert_eq!(read_u16(&bytes, 28), 0x1234);
        assert_eq!(read_i16(&bytes, 32), 800);
        assert_eq!(bytes[48], 26);
        let decoded = read_rerelease_movement_state(&bytes);
        assert_eq!(decoded.state_type, 1);
        assert_eq!(decoded.origin, state.origin);
        assert_eq!(decoded.velocity, state.velocity);
        assert_eq!(decoded.flags, 0x1234);
        assert_eq!(decoded.time_milliseconds, 100);
        assert_eq!(decoded.gravity, 800.0);
        assert_eq!(decoded.delta_angles, state.delta_angles);
        assert_eq!(decoded.view_height, 26.0);
    }

    #[test]
    fn user_command_offsets_round_trip() {
        let mut bytes = vec![0u8; 28];
        let command = Q2RereleaseUserCommand {
            milliseconds: 33.0,
            buttons: 5.0,
            angles: Vec3 { x: 10.0, y: 20.0, z: 30.0 },
            forward_move: 127.0,
            side_move: -127.0,
            server_frame: 66000.0,
        };
        write_rerelease_user_command(&mut bytes, &command);
        assert_eq!(bytes[0], 33);
        assert_eq!(bytes[1], 5);
        assert_eq!(read_vec3(&bytes, 4), command.angles);
        assert_eq!(read_f32(&bytes, 16), 127.0);
        assert_eq!(read_f32(&bytes, 20), -127.0);
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 66000);
        let decoded = read_rerelease_user_command(&bytes);
        assert_eq!(decoded.milliseconds, 33.0);
        assert_eq!(decoded.buttons, 5.0);
        assert_eq!(decoded.forward_move, 127.0);
        assert_eq!(decoded.side_move, -127.0);
        assert_eq!(decoded.server_frame, 66000.0);
    }

    #[test]
    fn player_state_reads_view_fields() {
        let mut bytes = vec![0u8; 296];
        let movement = movement_state();
        write_rerelease_movement_state(&mut bytes, &movement);
        bytes[52..56].copy_from_slice(&1.5f32.to_le_bytes());
        bytes[56..60].copy_from_slice(&2.5f32.to_le_bytes());
        bytes[60..64].copy_from_slice(&3.5f32.to_le_bytes());
        bytes[112..116].copy_from_slice(&7i32.to_le_bytes());
        bytes[160..164].copy_from_slice(&90.0f32.to_le_bytes());
        bytes[164] = 1;
        bytes[166..168].copy_from_slice(&42i16.to_le_bytes());
        bytes[294] = 2;
        let state = read_rerelease_player_state(&bytes);
        assert_eq!(state.movement.origin, movement.origin);
        assert_eq!(state.view_angles, Vec3 { x: 1.5, y: 2.5, z: 3.5 });
        assert_eq!(state.gun_index, 7);
        assert_eq!(state.fov, 90.0);
        assert_eq!(state.render_flags, 1);
        assert_eq!(state.stats[0], 42);
        assert_eq!(state.stats.len(), 64);
        assert_eq!(state.team_id, 2);
    }
}
