// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld client movement bundles.
//! Port of `src/network/q1/commands.ts` (`writeQuakeWorldMove`,
//! `decodeQuakeWorldClient`, `writeQuakeWorldUpload`,
//! `QuakeWorldCommandReplay`, `splitQuakeWorldCommand`).

use crate::coord::{MessageReader, SizeBuf, PRFL_24BITCOORD, PRFL_FLOATANGLE, PRFL_FLOATCOORD, PRFL_INT32COORD, PRFL_SHORTANGLE};
use crate::qw_delta::{read_delta_usercmd, write_delta_usercmd, QwUsercmd};
use quake_contracts::math::Vec3;
use quake_contracts::protocol::QwUserCommand;

/// `PRFL_SUPPORTED`: the protocol flags this build accepts.
pub const PRFL_EDICTSCALE: u32 = 1 << 5;

/// `PRFL_SUPPORTED` mask.
pub const PRFL_SUPPORTED: u32 = PRFL_SHORTANGLE | PRFL_FLOATANGLE | PRFL_24BITCOORD | PRFL_FLOATCOORD | PRFL_EDICTSCALE | PRFL_INT32COORD;

/// `QuakeWorldMove`
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeWorldMove {
    pub oldest: QwUserCommand,
    pub previous: QwUserCommand,
    pub current: QwUserCommand,
    pub loss_percent: f64,
}

/// `QuakeWorldClientMessage`
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeWorldClientMessage {
    Nop,
    StringCommand { text: String },
    Delta { sequence: u8 },
    SpectatorTeleport { origin: Vec3 },
    Upload { percent: u8, bytes: Vec<u8> },
    Move { bundle: QuakeWorldMove },
}

/// Wire form of a user command.
fn qw_wire(command: &QwUserCommand) -> QwUsercmd {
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

fn qw_command(command: &QwUsercmd) -> QwUserCommand {
    QwUserCommand {
        milliseconds: command.msec as f64,
        angles: Vec3 { x: command.angles[0], y: command.angles[1], z: command.angles[2] },
        forward_move: command.forwardmove as f64,
        side_move: command.sidemove as f64,
        up_move: command.upmove as f64,
        buttons: command.buttons as f64,
        impulse: command.impulse as f64,
    }
}

/// `writeQuakeWorldMove`: the delta-usercmd chain a+b+c with the
/// sequence check byte patched in after the walk.
pub fn write_quakeworld_move(buf: &mut SizeBuf, bundle: &QuakeWorldMove, sequence: u32) {
    buf.write_byte(3);
    let checksum_offset = buf.offset;
    buf.write_byte(0);
    buf.write_byte(bundle.loss_percent as u8);
    let a = qw_wire(&bundle.oldest);
    let b = qw_wire(&bundle.previous);
    let c = qw_wire(&bundle.current);
    write_delta_usercmd(buf, &QwUsercmd::default(), &a);
    write_delta_usercmd(buf, &a, &b);
    write_delta_usercmd(buf, &b, &c);
    buf.data[checksum_offset] = crate::checksum::quake_world_checksum(&buf.bytes()[checksum_offset + 1..], sequence) as u8;
}

/// `decodeQuakeWorldClient`: reads one client packet into messages. The
/// delta chain starts from a zeroed usercmd; the check byte covers the
/// packet tail from `lossPercent` on.
pub fn decode_quakeworld_client(bytes: &[u8], flags: u32, sequence: u32) -> Result<Vec<QuakeWorldClientMessage>, String> {
    let flags = if flags & !PRFL_SUPPORTED != 0 {
        return Err(format!("Unsupported RMQ flags {flags}"));
    } else {
        flags
    };
    let _ = flags;
    let mut reader = MessageReader::new(bytes);
    let mut out = Vec::new();
    let mut moved = false;
    while reader.offset < bytes.len() {
        match reader.byte() {
            1 => out.push(QuakeWorldClientMessage::Nop),
            4 => out.push(QuakeWorldClientMessage::StringCommand { text: reader.string(usize::MAX) }),
            5 => out.push(QuakeWorldClientMessage::Delta { sequence: reader.byte() }),
            6 => out.push(QuakeWorldClientMessage::SpectatorTeleport {
                origin: Vec3 { x: reader.coord_flags(flags), y: reader.coord_flags(flags), z: reader.coord_flags(flags) },
            }),
            7 => {
                let size = reader.short();
                let percent = reader.byte();
                let start = reader.offset;
                let payload = bytes[start..(start + size.max(0) as usize).min(bytes.len())].to_vec();
                reader.offset = start + size.max(0) as usize;
                out.push(QuakeWorldClientMessage::Upload { percent, bytes: payload });
            }
            3 => {
                if moved {
                    return Err("Multiple moves in one packet".to_string());
                }
                moved = true;
                let check = reader.byte();
                let start = reader.offset;
                let loss_percent = reader.byte();
                let a = read_delta_usercmd(&mut reader, &QwUsercmd::default());
                let b = read_delta_usercmd(&mut reader, &a);
                let c = read_delta_usercmd(&mut reader, &b);
                if crate::checksum::quake_world_checksum(&bytes[start..reader.offset], sequence) as u8 != check {
                    return Err("Invalid movement checksum".to_string());
                }
                out.push(QuakeWorldClientMessage::Move {
                    bundle: QuakeWorldMove {
                        oldest: qw_command(&a),
                        previous: qw_command(&b),
                        current: qw_command(&c),
                        loss_percent: loss_percent as f64,
                    },
                });
            }
            _ => return Err("Unknown QuakeWorld client message".to_string()),
        }
        reader.finish()?;
    }
    Ok(out)
}

/// `writeQuakeWorldUpload`
pub fn write_quakeworld_upload(buf: &mut SizeBuf, bytes: &[u8], percent: u8) -> Result<(), String> {
    if bytes.len() > 768 {
        return Err("QuakeWorld upload block too large".to_string());
    }
    buf.write_byte(7);
    buf.write_short(bytes.len() as i16);
    buf.write_byte(percent);
    for byte in bytes {
        buf.write_byte(*byte);
    }
    Ok(())
}

/// Server loss recovery: retains the source cutoff and suppresses
/// repeated fire on lastcmd.
#[derive(Clone, Debug)]
pub struct QuakeWorldCommandReplay {
    last: QwUserCommand,
}

impl Default for QuakeWorldCommandReplay {
    fn default() -> Self {
        Self {
            last: QwUserCommand {
                milliseconds: 0.0,
                angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            },
        }
    }
}

impl QuakeWorldCommandReplay {
    pub fn run(&mut self, bundle: &QuakeWorldMove, dropped: u32, paused: bool, apply: &mut dyn FnMut(QwUserCommand)) {
        if !paused {
            if dropped < 20 {
                let mut pending = dropped;
                while pending > 2 {
                    apply(self.last.clone());
                    pending -= 1;
                }
                if dropped > 1 {
                    apply(bundle.oldest.clone());
                }
                if dropped > 0 {
                    apply(bundle.previous.clone());
                }
            }
            apply(bundle.current.clone());
        }
        let mut last = bundle.current.clone();
        last.buttons = 0.0;
        self.last = last;
    }
}

/// `splitQuakeWorldCommand`
pub fn split_quakeworld_command(command: &QwUserCommand, apply: &mut dyn FnMut(QwUserCommand)) {
    if (command.milliseconds as i64) > 50 {
        let half = QwUserCommand {
            milliseconds: (command.milliseconds / 2.0).trunc(),
            ..command.clone()
        };
        split_quakeworld_command(&half, apply);
        split_quakeworld_command(&half, apply);
    } else {
        apply(command.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(msec: f64, buttons: f64) -> QwUserCommand {
        QwUserCommand {
            milliseconds: msec,
            angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            forward_move: 100.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons,
            impulse: 0.0,
        }
    }

    #[test]
    fn move_round_trips() {
        let bundle = QuakeWorldMove {
            oldest: command(10.0, 1.0),
            previous: command(11.0, 2.0),
            current: command(12.0, 3.0),
            loss_percent: 5.0,
        };
        let mut buf = SizeBuf::new(1024);
        write_quakeworld_move(&mut buf, &bundle, 7);
        let decoded = decode_quakeworld_client(buf.bytes(), 0, 7).unwrap();
        assert_eq!(decoded.len(), 1);
        let QuakeWorldClientMessage::Move { bundle: back } = &decoded[0] else {
            unreachable!()
        };
        assert_eq!(back.oldest.milliseconds, 10.0);
        assert_eq!(back.previous.buttons, 2.0);
        assert_eq!(back.current.buttons, 3.0);
        assert_eq!(back.loss_percent, 5.0);
    }

    #[test]
    fn bad_checksum_is_rejected() {
        let bundle = QuakeWorldMove {
            oldest: command(10.0, 0.0),
            previous: command(10.0, 0.0),
            current: command(10.0, 0.0),
            loss_percent: 0.0,
        };
        let mut buf = SizeBuf::new(1024);
        write_quakeworld_move(&mut buf, &bundle, 7);
        assert!(decode_quakeworld_client(buf.bytes(), 0, 8).is_err());
    }

    #[test]
    fn nop_and_upload_round_trip() {
        let mut buf = SizeBuf::new(1024);
        buf.write_byte(1);
        write_quakeworld_upload(&mut buf, b"hello", 50).unwrap();
        let decoded = decode_quakeworld_client(buf.bytes(), 0, 0).unwrap();
        assert_eq!(decoded.len(), 2);
        let QuakeWorldClientMessage::Upload { percent, bytes } = &decoded[1] else {
            unreachable!()
        };
        assert_eq!(bytes, &b"hello"[..]);
        assert_eq!(*percent, 50);
    }

    #[test]
    fn split_halves_long_commands() {
        let mut count = 0;
        {
            let mut apply = |_: QwUserCommand| count += 1;
            split_quakeworld_command(&command(200.0, 0.0), &mut apply);
        }
        assert_eq!(count, 4);
    }
}
