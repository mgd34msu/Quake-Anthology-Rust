// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake move and client messages.
//! Pure core of `writeNetQuakeMove` and
//! `decodeNetQuakeClient` in `src/network/q1/netquake.ts`,
//! plus `writeNetQuakeEntity` dispatch for client-typed
//! prefixes.

use crate::coord::{MessageReader, SizeBuf};
use crate::prfl::{read_angle_flags, read_move_angle16, write_angle16, write_angle_flags};

/// One NetQuake user command.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1UserCommand {
    pub acknowledged_server_time_seconds: f64,
    pub view_angles: [f64; 3],
    pub forward_move: i32,
    pub side_move: i32,
    pub up_move: i32,
    pub buttons: i32,
    pub impulse: i32,
}

/// One decoded client message.
#[derive(Clone, Debug, PartialEq)]
pub enum NetQuakeClientMessage {
    Nop,
    Disconnect,
    StringCommand(String),
    Move(Q1UserCommand),
}

/// `writeNetQuakeMove`.
pub fn write_net_quake_move(buf: &mut SizeBuf, command: &Q1UserCommand, version: i32, flags: i32) {
    buf.write_byte(3);
    buf.write_float(command.acknowledged_server_time_seconds as f32);
    for angle in command.view_angles {
        if version == 15 {
            write_angle_flags(buf, angle as f64, flags);
        } else {
            write_angle16(buf, angle as f64, flags);
        }
    }
    buf.write_short(command.forward_move as i16);
    buf.write_short(command.side_move as i16);
    buf.write_short(command.up_move as i16);
    buf.write_byte(command.buttons as u8);
    buf.write_byte(command.impulse as u8);
}

/// `decodeNetQuakeClient`.
pub fn decode_net_quake_client(
    bytes: &[u8],
    version: i32,
    flags: i32,
) -> Result<Vec<NetQuakeClientMessage>, String> {
    let mut reader = MessageReader::new(bytes);
    let mut out = Vec::new();
    while reader.offset < bytes.len() {
        match reader.byte() {
            1 => out.push(NetQuakeClientMessage::Nop),
            2 => out.push(NetQuakeClientMessage::Disconnect),
            4 => out.push(NetQuakeClientMessage::StringCommand(reader.string(2047))),
            3 => {
                let time = reader.float() as f64;
                let mut angles = [0.0; 3];
                for angle in &mut angles {
                    *angle = if version == 15 {
                        read_angle_flags(&mut reader, flags)
                    } else {
                        read_move_angle16(&mut reader, flags)
                    };
                }
                out.push(NetQuakeClientMessage::Move(Q1UserCommand {
                    acknowledged_server_time_seconds: time,
                    view_angles: angles,
                    forward_move: reader.short() as i32,
                    side_move: reader.short() as i32,
                    up_move: reader.short() as i32,
                    buttons: reader.byte() as i32,
                    impulse: reader.byte() as i32,
                }));
            }
            _ => return Err("Unknown client message".to_string()),
        }
        if reader.badread {
            return Err("Truncated message".to_string());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod q1_move_tests {
    use super::*;

    fn command() -> Q1UserCommand {
        Q1UserCommand {
            acknowledged_server_time_seconds: 12.5,
            view_angles: [90.0, 45.0, 0.0],
            forward_move: 127,
            side_move: -42,
            up_move: 0,
            buttons: 1,
            impulse: 9,
        }
    }

    #[test]
    fn roundtrip() {
        let command = command();
        let mut buf = SizeBuf::new(64);
        write_net_quake_move(&mut buf, &command, 15, 0);
        assert_eq!(buf.data[0], 3);
        let decoded = decode_net_quake_client(&buf.data[..buf.offset], 15, 0).unwrap();
        assert_eq!(decoded, vec![NetQuakeClientMessage::Move(command.clone())]);
        // Wide protocol uses angle16.
        let mut buf = SizeBuf::new(64);
        write_net_quake_move(&mut buf, &command, 666, 0);
        let decoded = decode_net_quake_client(&buf.data[..buf.offset], 666, 0).unwrap();
        match &decoded[0] {
            NetQuakeClientMessage::Move(back) => {
                assert_eq!(back.view_angles, command.view_angles);
            }
            other => panic!("wrong message: {other:?}"),
        }
        let decoded = decode_net_quake_client(&[1, 2], 15, 0).unwrap();
        assert_eq!(
            decoded,
            vec![
                NetQuakeClientMessage::Nop,
                NetQuakeClientMessage::Disconnect
            ]
        );
        assert!(decode_net_quake_client(&[99], 15, 0).is_err());
    }
}
