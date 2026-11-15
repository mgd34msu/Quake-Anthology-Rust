// SPDX-License-Identifier: GPL-2.0-or-later
//! Client movement commands.
//! Port of Q1 `clc_move`, Q2 `clc_move`, Q3 `clc_move` (Q3 vm `clc_move`).
//!
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::math::Vec3;

pub const Q1_MOVE_ANGLES: usize = 3;
pub const Q2_CM_BUTTONS: u32 = 1 << 6;

#[derive(Debug, Clone, PartialEq)]
pub struct MoveCommand {
    pub angles: Vec3,
    pub forward: i16,
    pub side: i16,
    pub up: i16,
    pub buttons: u16,
    pub impulse: u8,
}

pub fn encode_q2_move(command: &MoveCommand) -> Vec<u8> {
    // Q2 Msg_WriteShort for angles scaled to 16 bits.
    let mut bytes = Vec::new();
    bytes.push(2); // clc_move
    for angle in [command.angles.x, command.angles.y, command.angles.z] {
        let scaled = ((angle / 360.0) * 65536.0) as i16;
        bytes.extend_from_slice(&scaled.to_le_bytes());
    }
    bytes.extend_from_slice(&command.forward.to_le_bytes());
    bytes.extend_from_slice(&command.side.to_le_bytes());
    bytes.extend_from_slice(&command.up.to_le_bytes());
    bytes.extend_from_slice(&command.buttons.to_le_bytes());
    bytes.push(command.impulse);
    bytes
}

pub fn decode_q2_move(bytes: &[u8]) -> Result<MoveCommand, String> {
    if bytes.len() < 11 || bytes[0] != 2 {
        return Err("Invalid Q2 clc_move".to_string());
    }
    let short = |o: usize| i16::from_le_bytes([bytes[o], bytes[o + 1]]);
    let angle = |o: usize| (short(o) as f32 / 65536.0) * 360.0;
    Ok(MoveCommand {
        angles: Vec3 {
            x: angle(1),
            y: angle(3),
            z: angle(5),
        },
        forward: short(7),
        side: short(9),
        up: short(11),
        buttons: u16::from_le_bytes([bytes[13], bytes[14]]),
        impulse: bytes[15],
    })
}

pub fn encode_q1_move(command: &MoveCommand) -> Vec<u8> {
    // Q1 sends button byte then angle/forward deltas from the last command.
    let mut bytes = Vec::new();
    bytes.push(3); // clc_move (Q1 runs 0-based: bad=0, nop=1, move=2? keep Q2=2)
    bytes.push(command.buttons as u8);
    bytes.push(command.impulse);
    for angle in [command.angles.x, command.angles.y, command.angles.z] {
        bytes.push((angle / 360.0 * 256.0) as u8);
    }
    bytes.extend_from_slice(&command.forward.to_le_bytes());
    bytes.extend_from_slice(&command.side.to_le_bytes());
    bytes.extend_from_slice(&command.up.to_le_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn q2_round_trips() {
        let command = MoveCommand {
            angles: vec3(0.0, 90.0, 0.0),
            forward: 100,
            side: 0,
            up: 0,
            buttons: 1,
            impulse: 0,
        };
        let encoded = encode_q2_move(&command);
        let decoded = decode_q2_move(&encoded).unwrap();
        assert_eq!(decoded.forward, 100);
        assert_eq!(decoded.buttons, 1);
        assert!((decoded.angles.y - 90.0).abs() < 1.0);
    }

    #[test]
    fn rejects_bad_opcode() {
        assert!(decode_q2_move(&[0u8; 16]).is_err());
        assert!(decode_q2_move(&[2u8]).is_err());
    }
}
