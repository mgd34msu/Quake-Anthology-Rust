// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client message codec (`CL_WritePacket`,
//! `SV_ExecuteClientMessage` front end).
//! Port of `src/network/q3/client-message.ts`.

use crate::q3_message::{
    read_delta_user_command, write_delta_user_command, MessageReader, MessageWriter,
    WireUserCommand, MAX_MESSAGE_LENGTH,
};
use crate::q3_reliable::ReliableCommand;

pub const CLIENT_OPCODE_NOP: i32 = 1;
pub const CLIENT_OPCODE_MOVE: i32 = 2;
pub const CLIENT_OPCODE_MOVE_NO_DELTA: i32 = 3;
pub const CLIENT_OPCODE_COMMAND: i32 = 4;
pub const CLIENT_OPCODE_EOF: i32 = 5;

pub const MAX_PACKET_USER_COMMANDS: usize = 32;

/// `ClientOpcode` (`client-message.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ClientOpcode {
    Nop = 1,
    Move = 2,
    MoveNoDelta = 3,
    Command = 4,
    Eof = 5,
}

impl ClientOpcode {
    /// Opcode value from the wire.
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Nop),
            2 => Some(Self::Move),
            3 => Some(Self::MoveNoDelta),
            4 => Some(Self::Command),
            5 => Some(Self::Eof),
            _ => None,
        }
    }
}

/// `InvalidClientOpcodeError` (`client-message.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidClientOpcodeError {
    pub source: String,
    pub offset: usize,
    pub opcode: i32,
}

impl std::fmt::Display for InvalidClientOpcodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid client opcode {}", self.opcode)
    }
}

impl std::error::Error for InvalidClientOpcodeError {}

/// `InvalidClientCommandCountError` (`client-message.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidClientCommandCountError {
    pub source: String,
    pub offset: usize,
    pub count: i32,
}

impl std::fmt::Display for InvalidClientCommandCountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid user command count {}", self.count)
    }
}

impl std::error::Error for InvalidClientCommandCountError {}

/// `ClientKeyContext` (`client-message.ts`): the checksum feed
/// and the server's reliable-command lookup by acknowledgement.
#[derive(Clone, Debug)]
pub struct ClientKeyContext {
    pub checksum_feed: i32,
    pub server_command: String,
}

/// `ClientDecodeContext` (`client-message.ts`): the key context
/// plus the decoder's sequence and time state.
#[derive(Clone, Debug)]
pub struct ClientDecodeContext {
    pub checksum_feed: i32,
    pub server_command: String,
    pub reliable_sequence: i32,
    pub last_client_command: i32,
    pub last_user_command_time: i32,
}

impl ClientDecodeContext {
    /// The `ClientKeyContext` view (`checksum_feed`,
    /// `serverCommand`).
    pub fn key_context(&self) -> ClientKeyContext {
        ClientKeyContext {
            checksum_feed: self.checksum_feed,
            server_command: self.server_command.clone(),
        }
    }
}

/// `ClientMessage` (`client-message.ts`): a full client packet
/// (header + reliable commands + optional movement).
#[derive(Clone, Debug)]
pub struct ClientMessage {
    pub header: ClientHeader,
    pub commands: Vec<ReliableCommand>,
    pub movement: Option<ClientMovement>,
}

#[derive(Clone, Debug)]
pub struct ClientHeader {
    pub server_id: i32,
    pub message_acknowledge: i32,
    pub reliable_acknowledge: i32,
}

impl ClientHeader {
    pub fn new(
        server_id: i32,
        message_acknowledge: i32,
        reliable_acknowledge: i32,
    ) -> std::result::Result<Self, String> {
        // int32 is the Rust type, so the source int32 range check is
        // enforced by construction.
        for acknowledge in [message_acknowledge, reliable_acknowledge] {
            if !(0..=0x7fff_ffff).contains(&acknowledge) {
                return Err("Client acknowledgements must be nonnegative int32 values".to_string());
            }
        }
        Ok(ClientHeader {
            server_id,
            message_acknowledge,
            reliable_acknowledge,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MovementKind {
    Move,
    MoveNoDelta,
}

#[derive(Clone, Debug)]
pub struct ClientMovement {
    pub kind: MovementKind,
    pub commands: Vec<WireUserCommand>,
}

impl ClientMovement {
    pub fn new(
        kind: MovementKind,
        commands: Vec<WireUserCommand>,
    ) -> std::result::Result<Self, String> {
        if commands.is_empty() || commands.len() > MAX_PACKET_USER_COMMANDS {
            return Err("Movement needs 1 through 32 backup commands".to_string());
        }
        Ok(ClientMovement { kind, commands })
    }
}

/// `Com_HashKey` (signed bytes, x86 arithmetic shifts).
pub fn command_hash(text: &str, max_length: usize) -> std::result::Result<i32, String> {
    let mut hash: i32 = 0;
    for (index, byte) in text.bytes().take(max_length).enumerate() {
        if byte == 0 {
            break;
        }
        let signed = byte as i8 as i32;
        hash = hash.wrapping_add(signed.wrapping_mul(119 + index as i32));
    }
    Ok(hash ^ (hash >> 10) ^ (hash >> 20))
}

fn move_key(
    header: &ClientHeader,
    checksum_feed: i32,
    server_command: &str,
) -> std::result::Result<i32, String> {
    Ok(checksum_feed ^ header.message_acknowledge ^ command_hash(server_command, 32)?)
}

/// CL_WritePacket prefix (header + reliable commands).
pub fn begin_client_message(
    header: &ClientHeader,
    commands: &[ReliableCommand],
) -> std::result::Result<MessageWriter<'static>, String> {
    let mut writer = MessageWriter::new(MAX_MESSAGE_LENGTH);
    writer.write_long(header.server_id)?;
    writer.write_long(header.message_acknowledge)?;
    writer.write_long(header.reliable_acknowledge)?;
    let mut previous_sequence: Option<i32> = None;
    for command in commands {
        if !(i32::MIN..=i32::MAX).contains(&command.sequence)
            || previous_sequence.is_some_and(|previous| command.sequence <= previous)
        {
            return Err(
                "Client reliable commands must have increasing int32 sequences".to_string(),
            );
        }
        writer.write_byte(CLIENT_OPCODE_COMMAND)?;
        writer.write_long(command.sequence)?;
        writer.write_string(Some(&command.text))?;
        previous_sequence = Some(command.sequence);
    }
    Ok(writer)
}

pub fn write_client_movement(
    writer: &mut MessageWriter,
    movement: &ClientMovement,
    header: &ClientHeader,
    checksum_feed: i32,
    server_command: &str,
) -> std::result::Result<(), String> {
    let key = move_key(header, checksum_feed, server_command)?;
    writer.write_byte(match movement.kind {
        MovementKind::Move => CLIENT_OPCODE_MOVE,
        MovementKind::MoveNoDelta => CLIENT_OPCODE_MOVE_NO_DELTA,
    })?;
    writer.write_byte(movement.commands.len() as i32)?;
    let mut old = WireUserCommand::zero();
    for command in &movement.commands {
        write_delta_user_command(writer, &old, command, Some(key as i64))?;
        old = command.clone();
    }
    Ok(())
}

pub fn finish_client_message(mut writer: MessageWriter) -> std::result::Result<Vec<u8>, String> {
    writer.write_byte(CLIENT_OPCODE_EOF)?;
    if writer.overflowed {
        return Err("Client message exceeds MAX_MSGLEN".to_string());
    }
    Ok(writer.to_bytes())
}

/// Encodes the full plaintext client message.
pub fn encode_client_message(
    header: &ClientHeader,
    commands: &[ReliableCommand],
    movement: Option<&ClientMovement>,
    checksum_feed: i32,
    server_command: &str,
) -> std::result::Result<Vec<u8>, String> {
    let mut writer = begin_client_message(header, commands)?;
    if let Some(movement) = movement {
        write_client_movement(&mut writer, movement, header, checksum_feed, server_command)?;
    }
    finish_client_message(writer)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Header,
    Commands,
    Movement,
    Terminal,
    Done,
    Failed,
}

#[derive(Clone, Debug)]
pub enum ClientMessagePart {
    Command { sequence: i32, text: String },
    Movement { delta_message: i32 },
    Eof,
}

#[derive(Clone, Debug)]
pub struct UnfilteredClientMovement {
    pub kind: MovementKind,
    pub commands: Vec<WireUserCommand>,
    pub delta_message: i32,
}

#[derive(Clone, Debug)]
pub struct DecodedClientMovement {
    pub kind: MovementKind,
    pub commands: Vec<WireUserCommand>,
    pub executable_commands: Vec<WireUserCommand>,
    pub delta_message: i32,
    pub last_user_command_time: i32,
}

#[derive(Clone, Debug)]
pub enum DecodedClientMessage {
    Accepted {
        header: ClientHeader,
        commands: Vec<ReliableCommand>,
        last_client_command: i32,
        movement: Option<DecodedClientMovement>,
    },
    Rejected {
        header: ClientHeader,
        commands: Vec<ReliableCommand>,
        last_client_command: i32,
        reason: &'static str,
    },
}

/// Incremental client message reader.
pub struct ClientMessageReader<'a> {
    reader: MessageReader<'a>,
    phase: Phase,
    prefix: ClientHeader,
    movement_kind: Option<MovementKind>,
    movement_header: Option<ClientHeader>,
}

impl<'a> ClientMessageReader<'a> {
    pub fn new(bytes: &'a [u8], source: &str) -> std::result::Result<Self, String> {
        if bytes.len() > MAX_MESSAGE_LENGTH {
            return Err(format!("{source}: message exceeds maximum length"));
        }
        let mut reader = MessageReader::new(bytes);
        let server_id = reader.read_long()? as i32;
        let message_acknowledge = reader.read_long()? as i32;
        let prefix = ClientHeader {
            server_id,
            message_acknowledge,
            reliable_acknowledge: 0,
        };
        Ok(ClientMessageReader {
            reader,
            phase: Phase::Header,
            prefix,
            movement_kind: None,
            movement_header: None,
        })
    }

    pub fn read_count(&self) -> usize {
        self.reader.read_count()
    }

    pub fn read_header(&mut self) -> std::result::Result<ClientHeader, String> {
        if self.phase != Phase::Header {
            return Err(format!("Cannot read client header during {:?}", self.phase));
        }
        self.phase = Phase::Failed;
        let mut header = self.prefix.clone();
        header.reliable_acknowledge = self.reader.read_long()? as i32;
        self.phase = Phase::Commands;
        self.movement_header = Some(header.clone());
        Ok(header)
    }

    pub fn next(&mut self) -> std::result::Result<ClientMessagePart, String> {
        if self.phase != Phase::Commands {
            return Err(format!(
                "Cannot read next client part during {:?}",
                self.phase
            ));
        }
        self.phase = Phase::Failed;
        let opcode = self.reader.read_byte()?;
        if opcode == CLIENT_OPCODE_COMMAND as i64 {
            let sequence = self.reader.read_long()? as i32;
            let text = self.reader.read_string()?;
            self.phase = Phase::Commands;
            return Ok(ClientMessagePart::Command { sequence, text });
        }
        if opcode == CLIENT_OPCODE_EOF as i64 {
            self.phase = Phase::Done;
            return Ok(ClientMessagePart::Eof);
        }
        if opcode != CLIENT_OPCODE_MOVE as i64 && opcode != CLIENT_OPCODE_MOVE_NO_DELTA as i64 {
            return Err(format!("Invalid client opcode {opcode}"));
        }
        let kind = if opcode == CLIENT_OPCODE_MOVE as i64 {
            MovementKind::Move
        } else {
            MovementKind::MoveNoDelta
        };
        let delta_message = if kind == MovementKind::Move {
            self.movement_header.as_ref().unwrap().message_acknowledge
        } else {
            -1
        };
        self.movement_kind = Some(kind);
        self.phase = Phase::Movement;
        Ok(ClientMessagePart::Movement { delta_message })
    }

    pub fn read_movement(
        &mut self,
        checksum_feed: i32,
        server_command: &str,
    ) -> std::result::Result<UnfilteredClientMovement, String> {
        if self.phase != Phase::Movement {
            return Err(format!(
                "Cannot read client movement during {:?}",
                self.phase
            ));
        }
        self.phase = Phase::Failed;
        let count = self.reader.read_byte()?;
        if !(1..=MAX_PACKET_USER_COMMANDS as i64).contains(&count) {
            return Err(format!("Invalid user command count {count}"));
        }
        let kind = self.movement_kind.unwrap();
        let header = self.movement_header.clone().unwrap();
        let key = move_key(&header, checksum_feed, server_command)?;
        let mut old =
            read_delta_user_command(&mut self.reader, &WireUserCommand::zero(), Some(key as i64))?;
        let mut commands = vec![old.clone()];
        for _ in 1..count {
            old = read_delta_user_command(&mut self.reader, &old, Some(key as i64))?;
            commands.push(old.clone());
        }
        self.phase = Phase::Terminal;
        Ok(UnfilteredClientMovement {
            kind,
            commands,
            delta_message: if kind == MovementKind::Move {
                header.message_acknowledge
            } else {
                -1
            },
        })
    }

    pub fn validate_terminal(&mut self) -> std::result::Result<(), String> {
        if self.phase != Phase::Terminal {
            return Err(format!(
                "Cannot validate client terminal during {:?}",
                self.phase
            ));
        }
        self.phase = Phase::Failed;
        if self.reader.read_byte()? != CLIENT_OPCODE_EOF as i64 {
            return Err("Missing terminal clc_EOF after movement".to_string());
        }
        self.phase = Phase::Done;
        Ok(())
    }
}

/// Time-filters backup commands after lastUserCommandTime.
pub fn filter_client_movement(
    movement: &UnfilteredClientMovement,
    last_user_command_time: i32,
) -> DecodedClientMovement {
    let latest = movement.commands.last().unwrap();
    let mut executable_commands = Vec::new();
    let mut last = last_user_command_time;
    for command in &movement.commands {
        if command.server_time > latest.server_time || command.server_time <= last {
            continue;
        }
        executable_commands.push(command.clone());
        last = command.server_time;
    }
    DecodedClientMovement {
        kind: movement.kind,
        commands: movement.commands.clone(),
        executable_commands,
        delta_message: movement.delta_message,
        last_user_command_time: last,
    }
}

/// Strict complete-codec decode.
pub fn decode_client_message(
    bytes: &[u8],
    checksum_feed: i32,
    server_command: &str,
    reliable_sequence: i32,
    last_client_command: i32,
    last_user_command_time: i32,
) -> std::result::Result<DecodedClientMessage, String> {
    let mut reader = ClientMessageReader::new(bytes, "<client-message>")?;
    let header = reader.read_header()?;
    let mut commands: Vec<ReliableCommand> = Vec::new();
    let mut last_client = last_client_command;
    if header.message_acknowledge < 0 {
        return Ok(reject(
            "negative-message-acknowledge",
            &header,
            &commands,
            last_client,
        ));
    }
    if header.reliable_acknowledge < 0 {
        return Ok(reject(
            "negative-reliable-acknowledge",
            &header,
            &commands,
            last_client,
        ));
    }
    if header.reliable_acknowledge < reliable_sequence - 64 {
        let mut clamped = header.clone();
        clamped.reliable_acknowledge = reliable_sequence;
        return Ok(reject(
            "stale-reliable-acknowledge",
            &clamped,
            &commands,
            last_client,
        ));
    }
    if header.reliable_acknowledge > reliable_sequence {
        return Ok(reject(
            "future-reliable-acknowledge",
            &header,
            &commands,
            last_client,
        ));
    }
    loop {
        match reader.next()? {
            ClientMessagePart::Command { sequence, text } => {
                if sequence > last_client {
                    if sequence > last_client + 1 {
                        return Ok(DecodedClientMessage::Rejected {
                            header,
                            commands,
                            last_client_command: last_client,
                            reason: "lost-reliable-command",
                        });
                    }
                    commands.push(ReliableCommand { sequence, text });
                    last_client = sequence;
                }
            }
            ClientMessagePart::Eof => {
                return Ok(DecodedClientMessage::Accepted {
                    header,
                    commands,
                    last_client_command: last_client,
                    movement: None,
                });
            }
            ClientMessagePart::Movement { .. } => {
                let movement = reader.read_movement(checksum_feed, server_command)?;
                reader.validate_terminal()?;
                return Ok(DecodedClientMessage::Accepted {
                    header,
                    commands,
                    last_client_command: last_client,
                    movement: Some(filter_client_movement(&movement, last_user_command_time)),
                });
            }
        }
    }
}

fn reject(
    reason: &'static str,
    header: &ClientHeader,
    commands: &[ReliableCommand],
    last_client_command: i32,
) -> DecodedClientMessage {
    DecodedClientMessage::Rejected {
        header: header.clone(),
        commands: commands.to_vec(),
        last_client_command,
        reason,
    }
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn oracle_command(
    server_time: i32,
    angles: [i32; 3],
    forward: i32,
    right: i32,
    buttons: i32,
    weapon: i32,
) -> WireUserCommand {
    WireUserCommand {
        server_time,
        angles,
        forwardmove: forward,
        rightmove: right,
        upmove: 0,
        buttons,
        weapon,
    }
}

fn oracle_message_bytes() -> Vec<u8> {
    let header = ClientHeader::new(42, 77, 11).unwrap();
    let movement = ClientMovement::new(
        MovementKind::Move,
        vec![
            oracle_command(1000, [0, 0, 0], 0, 0, 0, 0),
            oracle_command(1050, [1, 45, 0], 57, -20, 3, 1),
            oracle_command(1100, [1, 45, 0], 57, -20, 3, 2),
        ],
    )
    .unwrap();
    encode_client_message(
        &header,
        &[
            ReliableCommand {
                sequence: 1,
                text: "cmd_hi".to_string(),
            },
            ReliableCommand {
                sequence: 2,
                text: "team message".to_string(),
            },
        ],
        Some(&movement),
        777,
        "echo hi",
    )
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_matches_oracle() {
        let bytes = oracle_message_bytes();
        assert_eq!(
            hex_bytes(&bytes),
            "33a8abaa0b3574ab8f1f5dc2e6500c45aa5918cfa3fb112c2f8fe7294c245b92adbe5f9eefdaf3092760d1f32d7f0f384304"
        );
    }

    #[test]
    fn decode_round_trip_matches_oracle() {
        let bytes = unhex(
            "33a8abaa0b3574ab8f1f5dc2e6500c45aa5918cfa3fb112c2f8fe7294c245b92adbe5f9eefdaf3092760d1f32d7f0f384304",
        );
        let decoded = decode_client_message(&bytes, 777, "echo hi", 11, 0, 0).unwrap();
        match decoded {
            DecodedClientMessage::Accepted {
                header,
                commands,
                movement,
                ..
            } => {
                assert_eq!(
                    (
                        header.server_id,
                        header.message_acknowledge,
                        header.reliable_acknowledge
                    ),
                    (42, 77, 11)
                );
                assert_eq!(
                    commands
                        .iter()
                        .map(|c| (c.sequence, c.text.clone()))
                        .collect::<Vec<_>>(),
                    vec![(1, "cmd_hi".to_string()), (2, "team message".to_string())]
                );
                let movement = movement.unwrap();
                assert_eq!(movement.kind, MovementKind::Move);
                assert_eq!(movement.commands.len(), 3);
                assert_eq!(movement.delta_message, 77);
                assert_eq!(
                    movement
                        .executable_commands
                        .iter()
                        .map(|c| c.server_time)
                        .collect::<Vec<_>>(),
                    vec![1000, 1050, 1100]
                );
                let latest = movement.commands.last().unwrap();
                assert_eq!(latest.server_time, 1100);
                assert_eq!(latest.angles, [65537, 65581, 0]);
                assert_eq!(latest.forwardmove, 57);
                assert_eq!(latest.rightmove, -20);
                assert_eq!(latest.buttons, 65539);
                assert_eq!(latest.weapon, 2);
            }
            DecodedClientMessage::Rejected { .. } => panic!("expected accepted"),
        }
    }

    #[test]
    fn bare_no_movement() {
        let header = ClientHeader::new(42, 77, 11).unwrap();
        let bytes = encode_client_message(
            &header,
            &[
                ReliableCommand {
                    sequence: 1,
                    text: "cmd_hi".to_string(),
                },
                ReliableCommand {
                    sequence: 2,
                    text: "team message".to_string(),
                },
            ],
            None,
            777,
            "echo hi",
        )
        .unwrap();
        assert_eq!(
            hex_bytes(&bytes),
            "33a8abaa0b3574ab8f1f5dc2e6500c45aa5918cfa3fb112c2f8fe729cc08"
        );
        let decoded = decode_client_message(&bytes, 777, "echo hi", 11, 0, 0).unwrap();
        match decoded {
            DecodedClientMessage::Accepted { movement, .. } => assert!(movement.is_none()),
            DecodedClientMessage::Rejected { .. } => panic!("expected accepted"),
        }
    }
}
