// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: add `pub mod q2_client_messages;` to crates/quake-network/src/lib.rs
//! Q2 client message dispatch (`readQ2ClientMessages`) and move/batch
//! encoders.
//! Port of `src/network/q2/client-messages.ts` (`readQ2ClientMessages`,
//! `encodeQ2Move`, `encodeQ2BatchMove`). Control-string encoding is
//! reused from [`crate::q2_client_control`]; checksum seeding reuses
//! [`crate::q2_checksum`]. Per-protocol move readers reuse the vanilla
//! (`msg_read_delta_usercmd`), R1q2 and KEX usercmd kernels through a
//! `MessageReader` bridge; the rerelease reader rejects the reserved
//! `CM_UP` bit exactly like `q2repro`.

use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_constants::{
    CM_ANGLE1, CM_ANGLE2, CM_ANGLE3, CM_BUTTONS, CM_FORWARD, CM_IMPULSE, CM_SIDE, CM_UP,
};
use crate::q2_message::{
    check_message_read, create_message, message_bytes, msg_read_byte, msg_read_long,
    msg_read_short, msg_read_string, msg_write_byte, msg_write_long, Q2SzBuf, Q2Usercmd,
};
use crate::q2_rerelease_codec::ClcBatchMoveError;
use crate::q2_wire::Q2WireCodec;

/// One batch-move frame (`ClcBatchMoveFrameT`).
#[derive(Clone, Debug, PartialEq)]
pub struct BatchMoveFrame {
    pub cmds: Vec<Q2Usercmd>,
}

/// Batched move payload (`ClcBatchMoveT`).
#[derive(Clone, Debug, PartialEq)]
pub struct BatchMove {
    pub lastframe: i32,
    pub num_dups: i32,
    pub frames: Vec<BatchMoveFrame>,
}

/// Client event (`Q2ClientEvent` in `client-messages.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ClientEvent {
    Nop,
    Userinfo(String),
    Command(String),
    UserinfoDelta {
        name: String,
        value: String,
    },
    Setting {
        index: i16,
        value: i16,
    },
    Move {
        last_frame: i32,
        commands: [Q2Usercmd; 3],
    },
    BatchMove {
        batch: BatchMove,
    },
}

/// One decoded client record (`Q2ClientRecord`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClientRecord {
    pub seat: i32,
    pub event: Q2ClientEvent,
    pub raw: Vec<u8>,
}

fn is_kex(protocol: Q2ChannelProtocol) -> bool {
    protocol.kind == Q2ChannelProtocolKind::Kex
}

fn read_kex_control_string(buf: &mut Q2SzBuf) -> Result<String, String> {
    let mut bytes = Vec::new();
    loop {
        let byte = msg_read_byte(buf);
        if byte < 0 {
            return Err("Truncated KEX control string".to_string());
        }
        if byte == 0 {
            break;
        }
        bytes.push(byte as u8);
    }
    String::from_utf8(bytes).map_err(|_| "Truncated KEX control string".to_string())
}

/// `clcMoveHasChecksum`: only the vanilla codec sets it.
fn clc_move_has_checksum(protocol: Q2ChannelProtocol) -> bool {
    protocol.kind == Q2ChannelProtocolKind::Classic
}

/// Read one delta usercmd for the selected protocol.
fn read_delta_usercmd(
    kind: Q2ChannelProtocolKind,
    buf: &mut Q2SzBuf,
    from: &Q2Usercmd,
    minor_version: i32,
) -> Result<Q2Usercmd, String> {
    match kind {
        Q2ChannelProtocolKind::Classic | Q2ChannelProtocolKind::Q2pro => {
            Ok(crate::q2_message::msg_read_delta_usercmd(buf, from))
        }
        Q2ChannelProtocolKind::R1q2 => {
            let from_r1 = crate::q2_r1_codec::R1Q2Usercmd {
                angles: [
                    from.angles[0] as i32,
                    from.angles[1] as i32,
                    from.angles[2] as i32,
                ],
                forwardmove: from.forwardmove,
                sidemove: from.sidemove,
                upmove: from.upmove,
                buttons: from.buttons,
                impulse: from.impulse,
                msec: from.msec,
                lightlevel: from.lightlevel,
            };
            let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
            let mut reader = crate::coord::MessageReader::new(&remaining);
            let mut out = crate::q2_r1_codec::R1Q2Usercmd::default();
            crate::q2_r1_codec::read_r1q2_delta_usercmd(
                &mut reader,
                &from_r1,
                &mut out,
                minor_version,
            );
            buf.readcount += reader.offset;
            Ok(Q2Usercmd {
                angles: [
                    out.angles[0] as i16,
                    out.angles[1] as i16,
                    out.angles[2] as i16,
                ],
                forwardmove: out.forwardmove,
                sidemove: out.sidemove,
                upmove: out.upmove,
                buttons: out.buttons,
                impulse: out.impulse,
                msec: out.msec,
                lightlevel: out.lightlevel,
                ..Default::default()
            })
        }
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
            let bits = buf.data.get(buf.readcount).copied().unwrap_or(0) as i32;
            if bits & CM_UP != 0 {
                return Err(
                    "q2repro (1038) non-batched movement has reserved CM_UP bit".to_string()
                );
            }
            Ok(crate::q2_message::msg_read_delta_usercmd(buf, from))
        }
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
            let from_kex = crate::kex_usercmd::Usercmd {
                server_frame: from.server_frame,
                msec: from.msec as u8,
                buttons: from.buttons as u8,
                angles: from.angles,
                forwardmove: from.forwardmove as f32,
                sidemove: from.sidemove as f32,
                upmove: from.upmove as f32,
                impulse: from.impulse,
                lightlevel: from.lightlevel,
            };
            let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
            let mut reader = crate::coord::MessageReader::new(&remaining);
            let mut out = crate::kex_usercmd::Usercmd::default();
            crate::kex_usercmd::read_kex_usercmd(&mut reader, &from_kex, &mut out);
            buf.readcount += reader.offset;
            Ok(Q2Usercmd {
                server_frame: out.server_frame,
                msec: out.msec as i32,
                buttons: out.buttons as i32,
                angles: out.angles,
                forwardmove: out.forwardmove.trunc() as i32,
                sidemove: out.sidemove.trunc() as i32,
                upmove: out.upmove.trunc() as i32,
                impulse: out.impulse,
                lightlevel: out.lightlevel,
            })
        }
    }
}

/// `readQ2ClientMessages` (`client-messages.ts`).
pub fn read_q2_client_messages(
    wire: &mut Q2WireCodec,
    bytes: &[u8],
    sequence: u32,
    seats: i32,
) -> Result<Vec<Q2ClientRecord>, String> {
    wire.begin(bytes);
    let protocol = wire.protocol;
    let kind = protocol.kind;
    let mut records = Vec::new();
    let mut moved = false;
    let mut string_commands = 0i32;
    loop {
        let buf = &mut wire.message;
        if buf.readcount >= buf.cursize {
            break;
        }
        let start = buf.readcount;
        let raw = msg_read_byte(buf);
        let op = crate::q2_wire::q2_opcode(kind, raw as u8).0 as i32;
        let mut selected_seat = 0i32;
        let event: Q2ClientEvent = match op {
            1 => Q2ClientEvent::Nop,
            3 => {
                let text = if kind == Q2ChannelProtocolKind::Kex {
                    read_kex_control_string(buf)?
                } else {
                    msg_read_string(buf)
                };
                Q2ClientEvent::Userinfo(text)
            }
            4 => {
                if kind == Q2ChannelProtocolKind::Kex {
                    selected_seat = msg_read_byte(buf) - 1;
                    if selected_seat < 0 || selected_seat >= seats {
                        return Err(
                            "Q2 connection does not own the selected split player".to_string()
                        );
                    }
                }
                let text = if kind == Q2ChannelProtocolKind::Kex {
                    read_kex_control_string(buf)?
                } else {
                    msg_read_string(buf)
                };
                Q2ClientEvent::Command(text)
            }
            5 => {
                let index = msg_read_short(buf) as i16;
                let value = msg_read_short(buf) as i16;
                Q2ClientEvent::Setting { index, value }
            }
            12 => {
                let name = msg_read_string(buf);
                let value = msg_read_string(buf);
                Q2ClientEvent::UserinfoDelta { name, value }
            }
            2 => {
                if moved {
                    return Err("Multiple Q2 move commands in one packet".to_string());
                }
                moved = true;
                let has_checksum = clc_move_has_checksum(protocol);
                let checksum = if has_checksum { msg_read_byte(buf) } else { 0 };
                let checksum_start = buf.readcount;
                let seat_count = if kind == Q2ChannelProtocolKind::Kex {
                    seats
                } else {
                    1
                };
                // lastFrame precedes the per-seat triples.
                let last_frame = msg_read_long(buf);
                for seat in 0..seat_count {
                    let default_cmd = Q2Usercmd::default();
                    let lightlevel = if kind == Q2ChannelProtocolKind::Kex {
                        msg_read_byte(buf)
                    } else {
                        0
                    };
                    let oldest =
                        read_delta_usercmd(kind, buf, &default_cmd, protocol.version as i32)?;
                    let old = read_delta_usercmd(kind, buf, &oldest, protocol.version as i32)?;
                    let mut current = read_delta_usercmd(kind, buf, &old, protocol.version as i32)?;
                    if kind == Q2ChannelProtocolKind::Kex {
                        let mut oldest = oldest;
                        let mut old = old;
                        oldest.lightlevel = lightlevel;
                        old.lightlevel = lightlevel;
                        current.lightlevel = lightlevel;
                        check_message_read(buf)
                            .map_err(|_| "Truncated Q2 client message".to_string())?;
                        if has_checksum
                            && crate::q2_checksum::block_sequence_checksum(
                                &buf.data[checksum_start..buf.readcount],
                                sequence,
                            ) != checksum as u8
                        {
                            return Err("Q2 command sequence checksum mismatch".to_string());
                        }
                        records.push(Q2ClientRecord {
                            seat,
                            event: Q2ClientEvent::Move {
                                last_frame,
                                commands: [oldest, old, current],
                            },
                            raw: buf.data[start..buf.readcount].to_vec(),
                        });
                        continue;
                    }
                    check_message_read(buf)
                        .map_err(|_| "Truncated Q2 client message".to_string())?;
                    if has_checksum
                        && crate::q2_checksum::block_sequence_checksum(
                            &buf.data[checksum_start..buf.readcount],
                            sequence,
                        ) != checksum as u8
                    {
                        return Err("Q2 command sequence checksum mismatch".to_string());
                    }
                    records.push(Q2ClientRecord {
                        seat,
                        event: Q2ClientEvent::Move {
                            last_frame,
                            commands: [oldest, old, current],
                        },
                        raw: buf.data[start..buf.readcount].to_vec(),
                    });
                }
                continue;
            }
            10 | 11 => {
                if moved {
                    return Err("Multiple Q2 move commands in one packet".to_string());
                }
                moved = true;
                let batch =
                    read_batch_move(buf, op == 10, raw >> 5, kind).map_err(|e| e.to_string())?;
                Q2ClientEvent::BatchMove { batch }
            }
            other => return Err(format!("Unknown Q2 client opcode {other}")),
        };
        check_message_read(buf).map_err(|_| "Truncated Q2 client message".to_string())?;
        // sv_user.c MAX_STRINGCMDS: past the seventh string command
        // in a packet, the rest are read and ignored.
        if let Q2ClientEvent::Command(_) = event {
            string_commands += 1;
            if string_commands >= 8 {
                continue;
            }
        }
        records.push(Q2ClientRecord {
            seat: selected_seat,
            event,
            raw: buf.data[start..buf.readcount].to_vec(),
        });
    }
    Ok(records)
}

/// `encodeQ2Move` (`client-messages.ts`).
pub fn encode_q2_move(
    protocol: Q2ChannelProtocol,
    sequence: u32,
    last_frame: i32,
    commands: [Q2Usercmd; 3],
) -> Result<Vec<u8>, String> {
    let mut buf = create_message(4096);
    buf.readcount = 0;
    msg_write_byte(&mut buf, 2).map_err(|e| e.to_string())?;
    let has_checksum = clc_move_has_checksum(protocol);
    if has_checksum {
        msg_write_byte(&mut buf, 0).map_err(|e| e.to_string())?;
    }
    let checksum_start = buf.cursize;
    msg_write_long(&mut buf, last_frame).map_err(|e| e.to_string())?;
    if is_kex(protocol) {
        msg_write_byte(&mut buf, commands[2].lightlevel).map_err(|e| e.to_string())?;
    }
    let default_cmd = Q2Usercmd::default();
    write_delta_usercmd(protocol.kind, &mut buf, &default_cmd, &commands[0])?;
    write_delta_usercmd(protocol.kind, &mut buf, &commands[0], &commands[1])?;
    write_delta_usercmd(protocol.kind, &mut buf, &commands[1], &commands[2])?;
    if has_checksum {
        let sum = crate::q2_checksum::block_sequence_checksum(
            &buf.data[checksum_start..buf.cursize],
            sequence,
        );
        buf.data[1] = sum;
    }
    Ok(message_bytes(&buf))
}

/// Write one delta usercmd for the selected protocol.
fn write_delta_usercmd(
    kind: Q2ChannelProtocolKind,
    buf: &mut Q2SzBuf,
    from: &Q2Usercmd,
    cmd: &Q2Usercmd,
) -> Result<(), String> {
    match kind {
        Q2ChannelProtocolKind::Classic | Q2ChannelProtocolKind::Q2pro => {
            crate::q2_message::msg_write_delta_usercmd(buf, from, cmd).map_err(|e| e.to_string())
        }
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
            if cmd.upmove != from.upmove {
                return Err(
                    "q2repro (1038) non-batched clc_move cannot encode upmove changes; use batched movement"
                        .to_string(),
                );
            }
            crate::q2_message::msg_write_delta_usercmd(buf, from, cmd).map_err(|e| e.to_string())
        }
        Q2ChannelProtocolKind::R1q2 => {
            let from_r1 = crate::q2_r1_codec::R1Q2Usercmd {
                angles: [
                    from.angles[0] as i32,
                    from.angles[1] as i32,
                    from.angles[2] as i32,
                ],
                forwardmove: from.forwardmove,
                sidemove: from.sidemove,
                upmove: from.upmove,
                buttons: from.buttons,
                impulse: from.impulse,
                msec: from.msec,
                lightlevel: from.lightlevel,
            };
            let cmd_r1 = crate::q2_r1_codec::R1Q2Usercmd {
                angles: [
                    cmd.angles[0] as i32,
                    cmd.angles[1] as i32,
                    cmd.angles[2] as i32,
                ],
                forwardmove: cmd.forwardmove,
                sidemove: cmd.sidemove,
                upmove: cmd.upmove,
                buttons: cmd.buttons,
                impulse: cmd.impulse,
                msec: cmd.msec,
                lightlevel: cmd.lightlevel,
            };
            let mut builder = crate::coord::SizeBuf::new(512);
            crate::q2_r1_codec::write_r1q2_delta_usercmd(&mut builder, &from_r1, &cmd_r1, 1905);
            crate::q2_message::sz_write(buf, builder.bytes()).map_err(|e| e.to_string())
        }
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
            let from_kex = crate::kex_usercmd::Usercmd {
                server_frame: from.server_frame,
                msec: from.msec as u8,
                buttons: from.buttons as u8,
                angles: from.angles,
                forwardmove: from.forwardmove as f32,
                sidemove: from.sidemove as f32,
                upmove: from.upmove as f32,
                impulse: from.impulse,
                lightlevel: from.lightlevel,
            };
            let cmd_kex = crate::kex_usercmd::Usercmd {
                server_frame: cmd.server_frame,
                msec: cmd.msec as u8,
                buttons: cmd.buttons as u8,
                angles: cmd.angles,
                forwardmove: cmd.forwardmove as f32,
                sidemove: cmd.sidemove as f32,
                upmove: cmd.upmove as f32,
                impulse: cmd.impulse,
                lightlevel: cmd.lightlevel,
            };
            let mut builder = crate::coord::SizeBuf::new(512);
            crate::kex_usercmd::write_kex_usercmd(&mut builder, &from_kex, &cmd_kex);
            crate::q2_message::sz_write(buf, builder.bytes()).map_err(|e| e.to_string())
        }
    }
}

/// LSB-first bit reader (`BitReader` in `clc_batch_move.ts`).
struct BitReader<'a> {
    buf: &'a mut Q2SzBuf,
    bitbuf: u32,
    left: u32,
}

impl BitReader<'_> {
    fn new(buf: &mut Q2SzBuf) -> BitReader<'_> {
        BitReader {
            buf,
            bitbuf: 0,
            left: 0,
        }
    }

    fn fill(&mut self, bits: u32) -> Result<(), ClcBatchMoveError> {
        while self.left < bits {
            let byte = msg_read_byte(self.buf);
            if byte < 0 {
                return Err(ClcBatchMoveError::new(
                    "clc batch move: truncated message (bitreader ran past end of buffer)"
                        .to_string(),
                ));
            }
            self.bitbuf |= (byte as u32) << self.left;
            self.left += 8;
        }
        Ok(())
    }

    fn unsigned(&mut self, bits: u32) -> Result<u32, ClcBatchMoveError> {
        self.fill(bits)?;
        let value = self.bitbuf & ((1u32 << bits) - 1);
        self.bitbuf >>= bits;
        self.left -= bits;
        Ok(value)
    }

    fn signed(&mut self, bits: u32) -> Result<i32, ClcBatchMoveError> {
        let value = self.unsigned(bits)? as i32;
        let sign_bit = 1i32 << (bits - 1);
        Ok((value ^ sign_bit) - sign_bit)
    }
}

fn batch_angle_component(br: &mut BitReader, prev_angle: i32) -> Result<i32, ClcBatchMoveError> {
    if br.unsigned(1)? != 0 {
        Ok(prev_angle + br.signed(8)?)
    } else {
        br.signed(16)
    }
}

fn seed_from_prev(prev: Option<&Q2Usercmd>) -> Q2Usercmd {
    let mut cmd = Q2Usercmd::default();
    if let Some(prev) = prev {
        cmd.angles = prev.angles;
        cmd.forwardmove = prev.forwardmove;
        cmd.sidemove = prev.sidemove;
        cmd.upmove = prev.upmove;
        cmd.buttons = prev.buttons;
        cmd.impulse = prev.impulse;
        cmd.msec = prev.msec;
        cmd.lightlevel = prev.lightlevel;
    }
    cmd
}

/// Q2PRO batch decode (`decodeQ2ProBatchCmd`).
fn decode_batch_cmd_q2pro(
    br: &mut BitReader,
    prev: Option<&Q2Usercmd>,
) -> Result<Q2Usercmd, ClcBatchMoveError> {
    let mut cmd = seed_from_prev(prev);
    if br.unsigned(1)? == 0 {
        return Ok(cmd);
    }
    let bits = br.unsigned(8)? as i32;
    if bits & CM_ANGLE1 != 0 {
        cmd.angles[0] =
            batch_angle_component(br, prev.map(|p| p.angles[0] as i32).unwrap_or(0))? as i16;
    }
    if bits & CM_ANGLE2 != 0 {
        cmd.angles[1] =
            batch_angle_component(br, prev.map(|p| p.angles[1] as i32).unwrap_or(0))? as i16;
    }
    if bits & CM_ANGLE3 != 0 {
        cmd.angles[2] = br.signed(16)? as i16;
    }
    if bits & CM_FORWARD != 0 {
        cmd.forwardmove = br.signed(10)?;
    }
    if bits & CM_SIDE != 0 {
        cmd.sidemove = br.signed(10)?;
    }
    if bits & CM_UP != 0 {
        cmd.upmove = br.signed(10)?;
    }
    if bits & CM_BUTTONS != 0 {
        let raw = br.unsigned(3)? as i32;
        cmd.buttons = (raw & 3) | ((raw & 4) << 5);
    }
    if bits & CM_IMPULSE != 0 {
        cmd.msec = br.unsigned(8)? as i32;
    } else {
        cmd.msec = prev.map(|p| p.msec).unwrap_or(0);
    }
    Ok(cmd)
}

/// Q2repro batch decode (1038: reserved CM_UP rejects).
fn decode_batch_cmd_rerelease(
    br: &mut BitReader,
    prev: Option<&Q2Usercmd>,
) -> Result<Q2Usercmd, ClcBatchMoveError> {
    let mut cmd = seed_from_prev(prev);
    if br.unsigned(1)? == 0 {
        return Ok(cmd);
    }
    let bits = br.unsigned(8)? as i32;
    if bits & CM_ANGLE1 != 0 {
        cmd.angles[0] =
            batch_angle_component(br, prev.map(|p| p.angles[0] as i32).unwrap_or(0))? as i16;
    }
    if bits & CM_ANGLE2 != 0 {
        cmd.angles[1] =
            batch_angle_component(br, prev.map(|p| p.angles[1] as i32).unwrap_or(0))? as i16;
    }
    if bits & CM_ANGLE3 != 0 {
        cmd.angles[2] = br.signed(16)? as i16;
    }
    if bits & CM_FORWARD != 0 {
        cmd.forwardmove = br.signed(10)?;
    }
    if bits & CM_SIDE != 0 {
        cmd.sidemove = br.signed(10)?;
    }
    if bits & CM_UP != 0 {
        return Err(ClcBatchMoveError::new(
            "clc_q2pro_move_batched (1038): CM_UP bit set -- q2repro's own decoder rejects this"
                .to_string(),
        ));
    }
    if bits & CM_BUTTONS != 0 {
        cmd.buttons = br.unsigned(8)? as i32;
    }
    if bits & CM_IMPULSE != 0 {
        cmd.msec = br.unsigned(8)? as i32;
    } else {
        cmd.msec = prev.map(|p| p.msec).unwrap_or(0);
    }
    Ok(cmd)
}

/// `readBatchMove` dispatch (q2pro vs rerelease field packs).
fn read_batch_move(
    buf: &mut Q2SzBuf,
    nodelta: bool,
    _opcode_extra: i32,
    kind: Q2ChannelProtocolKind,
) -> Result<BatchMove, ClcBatchMoveError> {
    let lastframe = if nodelta { -1 } else { msg_read_long(buf) };
    let num_dups = msg_read_byte(buf);
    if num_dups < 0 {
        return Err(ClcBatchMoveError::new(
            "truncated message (num_dups)".to_string(),
        ));
    }
    if (num_dups as usize) >= 4 - 1 {
        return Err(ClcBatchMoveError::new("num_dups out of range".to_string()));
    }
    let _lightlevel = msg_read_byte(buf);
    if _lightlevel < 0 {
        return Err(ClcBatchMoveError::new(
            "truncated message (lightlevel)".to_string(),
        ));
    }
    let rerelease = matches!(
        kind,
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic
    );
    let mut br = BitReader::new(buf);
    let mut frames = Vec::new();
    let mut prev: Option<Q2Usercmd> = None;
    for _ in 0..=(num_dups as usize) {
        let num_cmds = br.unsigned(5)? as usize;
        let mut cmds = Vec::new();
        for _ in 0..num_cmds {
            let cmd = if rerelease {
                decode_batch_cmd_rerelease(&mut br, prev.as_ref())?
            } else {
                decode_batch_cmd_q2pro(&mut br, prev.as_ref())?
            };
            cmds.push(cmd.clone());
            prev = Some(cmd);
        }
        frames.push(BatchMoveFrame { cmds });
    }
    Ok(BatchMove {
        lastframe,
        num_dups,
        frames,
    })
}

/// LSB-first bit writer (`BitWriter`).
struct BitWriter<'a> {
    buf: &'a mut Q2SzBuf,
    bitbuf: u32,
    left: u32,
}

impl BitWriter<'_> {
    fn new(buf: &mut Q2SzBuf) -> BitWriter<'_> {
        BitWriter {
            buf,
            bitbuf: 0,
            left: 0,
        }
    }

    fn unsigned(&mut self, value: u32, bits: u32) -> Result<(), String> {
        self.bitbuf |= (value & ((1u32 << bits) - 1)) << self.left;
        self.left += bits;
        while self.left >= 8 {
            msg_write_byte(self.buf, (self.bitbuf & 0xff) as i32).map_err(|e| e.to_string())?;
            self.bitbuf >>= 8;
            self.left -= 8;
        }
        Ok(())
    }

    fn signed(&mut self, value: i32, bits: u32) -> Result<(), String> {
        self.unsigned((value as u32) & ((1u32 << bits) - 1), bits)
    }

    fn flush(&mut self) -> Result<(), String> {
        if self.left > 0 {
            msg_write_byte(self.buf, (self.bitbuf & 0xff) as i32).map_err(|e| e.to_string())?;
            self.bitbuf = 0;
            self.left = 0;
        }
        Ok(())
    }
}

fn encode_batch_cmd_q2pro(
    bw: &mut BitWriter,
    cmd: &Q2Usercmd,
    prev: Option<&Q2Usercmd>,
) -> Result<(), String> {
    let from = prev.cloned().unwrap_or_default();
    let mut bits: i32 = 0;
    if cmd.angles[0] != from.angles[0] {
        bits |= CM_ANGLE1;
    }
    if cmd.angles[1] != from.angles[1] {
        bits |= CM_ANGLE2;
    }
    if cmd.angles[2] != from.angles[2] {
        bits |= CM_ANGLE3;
    }
    if cmd.forwardmove != from.forwardmove {
        bits |= CM_FORWARD;
    }
    if cmd.sidemove != from.sidemove {
        bits |= CM_SIDE;
    }
    if cmd.upmove != from.upmove {
        bits |= CM_UP;
    }
    if cmd.buttons != from.buttons {
        bits |= CM_BUTTONS;
    }
    if cmd.msec != from.msec {
        bits |= CM_IMPULSE;
    }
    bw.unsigned(if bits == 0 { 0 } else { 1 }, 1)?;
    if bits == 0 {
        return Ok(());
    }
    bw.unsigned(bits as u32, 8)?;
    let angle = |bw: &mut BitWriter, value: i32, prev_value: i32| -> Result<(), String> {
        let delta = value - prev_value;
        let small = (-128..=127).contains(&delta);
        bw.unsigned(if small { 1 } else { 0 }, 1)?;
        bw.signed(
            if small { delta } else { value },
            if small { 8 } else { 16 },
        )
    };
    if bits & CM_ANGLE1 != 0 {
        angle(bw, cmd.angles[0] as i32, from.angles[0] as i32)?;
    }
    if bits & CM_ANGLE2 != 0 {
        angle(bw, cmd.angles[1] as i32, from.angles[1] as i32)?;
    }
    if bits & CM_ANGLE3 != 0 {
        bw.signed(cmd.angles[2] as i32, 16)?;
    }
    if bits & CM_FORWARD != 0 {
        bw.signed(cmd.forwardmove.clamp(-512, 511), 10)?;
    }
    if bits & CM_SIDE != 0 {
        bw.signed(cmd.sidemove.clamp(-512, 511), 10)?;
    }
    if bits & CM_UP != 0 {
        bw.signed(cmd.upmove.clamp(-512, 511), 10)?;
    }
    if bits & CM_BUTTONS != 0 {
        bw.unsigned(((cmd.buttons & 3) | ((cmd.buttons >> 5) & 4)) as u32, 3)?;
    }
    if bits & CM_IMPULSE != 0 {
        bw.unsigned(cmd.msec as u32, 8)?;
    }
    Ok(())
}

fn encode_batch_cmd_rerelease(
    bw: &mut BitWriter,
    cmd: &Q2Usercmd,
    prev: Option<&Q2Usercmd>,
) -> Result<(), String> {
    bw.unsigned(1, 1)?;
    let mut bits: i32 = CM_IMPULSE;
    let p0 = prev.map(|p| p.angles[0] as i32).unwrap_or(0);
    let p1 = prev.map(|p| p.angles[1] as i32).unwrap_or(0);
    let p2 = prev.map(|p| p.angles[2] as i32).unwrap_or(0);
    if cmd.angles[0] as i32 != p0 {
        bits |= CM_ANGLE1;
    }
    if cmd.angles[1] as i32 != p1 {
        bits |= CM_ANGLE2;
    }
    if cmd.angles[2] as i32 != p2 {
        bits |= CM_ANGLE3;
    }
    if cmd.forwardmove != prev.map(|p| p.forwardmove).unwrap_or(0) {
        bits |= CM_FORWARD;
    }
    if cmd.sidemove != prev.map(|p| p.sidemove).unwrap_or(0) {
        bits |= CM_SIDE;
    }
    if cmd.buttons != prev.map(|p| p.buttons).unwrap_or(0) {
        bits |= CM_BUTTONS;
    }
    bw.unsigned(bits as u32, 8)?;
    if bits & CM_ANGLE1 != 0 {
        bw.unsigned(0, 1)?;
        bw.signed(cmd.angles[0] as i32, 16)?;
    }
    if bits & CM_ANGLE2 != 0 {
        bw.unsigned(0, 1)?;
        bw.signed(cmd.angles[1] as i32, 16)?;
    }
    if bits & CM_ANGLE3 != 0 {
        bw.signed(cmd.angles[2] as i32, 16)?;
    }
    if bits & CM_FORWARD != 0 {
        bw.signed(cmd.forwardmove.clamp(-512, 511), 10)?;
    }
    if bits & CM_SIDE != 0 {
        bw.signed(cmd.sidemove.clamp(-512, 511), 10)?;
    }
    if bits & CM_BUTTONS != 0 {
        bw.unsigned(cmd.buttons as u32, 8)?;
    }
    bw.unsigned(cmd.msec as u32, 8)
}

/// `encodeQ2BatchMove` (`client-messages.ts`).
pub fn encode_q2_batch_move(
    protocol: Q2ChannelProtocol,
    last_frame: Option<i32>,
    frames: &[BatchMoveFrame],
) -> Result<Vec<u8>, String> {
    let mut buf = create_message(8192);
    buf.readcount = 0;
    let extra = if protocol.kind == Q2ChannelProtocolKind::Q2pro {
        ((frames.len() as i32) - 1) << 5
    } else {
        0
    };
    let opcode = (if last_frame.is_none() { 10 } else { 11 }) | extra;
    msg_write_byte(&mut buf, opcode).map_err(|e| e.to_string())?;
    if let Some(last_frame) = last_frame {
        msg_write_long(&mut buf, last_frame).map_err(|e| e.to_string())?;
    }
    msg_write_byte(&mut buf, (frames.len() as i32) - 1).map_err(|e| e.to_string())?;
    msg_write_byte(&mut buf, 0).map_err(|e| e.to_string())?;
    let rerelease = matches!(
        protocol.kind,
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic
    );
    let mut bw = BitWriter::new(&mut buf);
    let mut prev: Option<Q2Usercmd> = None;
    for frame in frames {
        bw.unsigned(frame.cmds.len() as u32, 5)?;
        for cmd in &frame.cmds {
            if rerelease {
                encode_batch_cmd_rerelease(&mut bw, cmd, prev.as_ref())?;
            } else {
                encode_batch_cmd_q2pro(&mut bw, cmd, prev.as_ref())?;
            }
            prev = Some(cmd.clone());
        }
    }
    bw.flush()?;
    Ok(message_bytes(&buf))
}
