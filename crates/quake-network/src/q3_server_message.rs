// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server message envelope codec (`sv_net.c`/`cl_parse.c`
//! server message operations).
//! Port of `src/network/q3/server-message.ts`, including the
//! `SourceParseEntities` client ring decode path (snapshots decode
//! through the ring when one is bound).

use std::collections::HashMap;

use crate::q3_message::{MessageReader, MessageWriter};
use crate::q3_snapshot::Snapshot;
use crate::q3_state::{EntityState, PlayerState, Product};
use crate::q3_state_delta::{
    read_delta_entity, read_delta_player_state, write_delta_entity, write_delta_player_state,
    DeltaDiagnostics,
};

pub const SERVER_OPCODE_BAD: i32 = 0;
pub const SERVER_OPCODE_NOP: i32 = 1;
pub const SERVER_OPCODE_GAMESTATE: i32 = 2;
pub const SERVER_OPCODE_CONFIGSTRING: i32 = 3;
pub const SERVER_OPCODE_BASELINE: i32 = 4;
pub const SERVER_OPCODE_COMMAND: i32 = 5;
pub const SERVER_OPCODE_DOWNLOAD: i32 = 6;
pub const SERVER_OPCODE_SNAPSHOT: i32 = 7;
pub const SERVER_OPCODE_EOF: i32 = 8;

pub const ENTITY_SENTINEL: i32 = 1023;
pub const MAX_CONFIGSTRINGS: i32 = 1024;
pub const MAX_GAMESTATE_CHARS: i32 = 16000;
pub const MAX_AREA_BYTES: usize = 32;
pub const MAX_DOWNLOAD_BLOCK: usize = 2048;
pub const MAX_PARSE_ENTITIES: i32 = 2048;

const SERVER_OPCODE_NAMES: [&str; 8] = [
    "svc_bad",
    "svc_nop",
    "svc_gamestate",
    "svc_configstring",
    "svc_baseline",
    "svc_serverCommand",
    "svc_download",
    "svc_snapshot",
];

#[derive(Clone, Debug)]
pub enum GamestateEntry {
    Configstring { index: i32, value: String },
    Baseline { number: i32, entity: EntityState },
}

#[derive(Clone, Debug)]
pub struct Gamestate {
    pub command_sequence: i32,
    pub entries: Vec<GamestateEntry>,
    pub client_number: i32,
    pub checksum_feed: i32,
}

#[derive(Clone, Debug)]
pub struct SnapshotHistoryEntry {
    pub valid: bool,
    pub snapshot: Snapshot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnapshotValidity {
    Valid,
    Invalid(&'static str),
}

#[derive(Clone, Debug)]
pub enum Download {
    Start { file_size: i64, data: Vec<u8> },
    Chunk { number: i32, data: Vec<u8> },
    Error { file_size: i64, message: String },
}

#[derive(Clone, Debug)]
pub enum ServerOperation {
    Nop,
    Command {
        sequence: i32,
        text: String,
    },
    Gamestate(Gamestate),
    Download(Download),
    Snapshot {
        validity: SnapshotValidity,
        snapshot: Snapshot,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Terminal {
    Eof,
    DownloadError,
}

#[derive(Clone, Debug)]
pub struct ServerMessage {
    pub reliable_acknowledge: i32,
    pub server_command_sequence: i32,
    pub parse_entities_number: i32,
    pub operations: Vec<ServerOperation>,
    pub terminal: Terminal,
}

pub struct ServerMessageContext<'a> {
    pub product: Product,
    pub message_number: i32,
    pub reliable_sequence: i32,
    pub server_command_sequence: i32,
    pub parse_entities_number: i32,
    pub baseline: &'a (dyn Fn(i32) -> Option<EntityState> + 'a),
    pub history: &'a (dyn Fn(i32) -> Option<SnapshotHistoryEntry> + 'a),
}

fn validate_entities(entities: &[EntityState]) -> std::result::Result<(), String> {
    if entities.len() > ENTITY_SENTINEL as usize {
        return Err("Too many snapshot entities".to_string());
    }
    let mut previous = -1i32;
    for entity in entities {
        if entity.number <= previous || entity.number >= ENTITY_SENTINEL {
            return Err("Snapshot entities must have sorted unique numbers below 1023".to_string());
        }
        previous = entity.number;
    }
    Ok(())
}

fn show_net(
    reader: &MessageReader,
    label: &str,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) {
    if let Some(diagnostics) = diagnostics.as_mut() {
        if diagnostics.shownet >= 2 {
            let count = reader.read_count() + diagnostics.offset - 1;
            (diagnostics.print)(format!("{count:3}:{label}\n"));
        }
    }
}

fn show_packet_entity(
    reader: &MessageReader,
    label: &str,
    number: i32,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) {
    if let Some(diagnostics) = diagnostics.as_mut() {
        if diagnostics.shownet == 3 {
            let count = reader.read_count() + diagnostics.offset;
            (diagnostics.print)(format!("{count:3}:  {label}: {number}\n"));
        }
    }
}

fn delta_snapshot_entity(
    reader: &mut MessageReader,
    number: i32,
    from: &EntityState,
    unchanged: bool,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
) -> std::result::Result<EntityState, String> {
    if unchanged {
        Ok(from.clone())
    } else {
        read_delta_entity(reader, from, number, diagnostics)
    }
}

fn read_packet_entities(
    reader: &mut MessageReader,
    previous: Option<&Snapshot>,
    baseline: &(dyn Fn(i32) -> Option<EntityState>),
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
    parse_entities: &mut Option<&mut crate::q3_parse_entities::SourceParseEntities>,
) -> std::result::Result<Vec<EntityState>, String> {
    let mut output: Vec<EntityState> = Vec::new();
    let previous_entities: &[EntityState] = previous
        .map(|snapshot| snapshot.entities.as_slice())
        .unwrap_or(&[]);
    // `oldState` (`server-message.ts`): with a ring, previous cells are
    // read back by absolute index; otherwise the snapshot records are
    // the source.
    let old_state = |parse_entities: &Option<&mut crate::q3_parse_entities::SourceParseEntities>,
                      index: usize|
     -> Option<EntityState> {
        if let Some(ring) = parse_entities.as_ref() {
            if index >= previous_entities.len() {
                return None;
            }
            let base = previous.map(|snapshot| snapshot.parse_entities_number).unwrap_or(0);
            let cell = ring.at(base.wrapping_add(index as i32));
            Some(cell.clone())
        } else {
            previous_entities.get(index).cloned()
        }
    };
    let mut old_index = 0usize;
    let mut old = old_state(parse_entities, old_index);
    let mut old_number = old.as_ref().map(|entity| entity.number).unwrap_or(99999);
    // `deltaEntity` (`server-message.ts`): decode into the ring cell at
    // `parseEntities.number`, then advance; output is a copy of the cell.
    let mut emit = |old: &EntityState,
                    number: i32,
                    unchanged: bool,
                    reader: &mut MessageReader,
                    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
                    parse_entities: &mut Option<
                        &mut crate::q3_parse_entities::SourceParseEntities,
                    >|
     -> std::result::Result<(), String> {
        match parse_entities.as_deref_mut() {
            Some(ring) => {
                let target_number = ring.number;
                let cell = ring.at_mut(target_number);
                if unchanged {
                    cell.copy_from(old);
                    cell.number = number;
                } else {
                    crate::q3_state_delta::read_delta_entity_into(
                        reader, old, number, diagnostics, cell,
                    )?;
                }
                if cell.number == ENTITY_SENTINEL {
                    return Ok(());
                }
                let decoded = cell.clone();
                ring.advance();
                output.push(decoded);
            }
            None => {
                let entity = delta_snapshot_entity(reader, number, old, unchanged, diagnostics)?;
                if entity.number != ENTITY_SENTINEL {
                    output.push(entity);
                }
            }
        }
        Ok(())
    };
    loop {
        let number = reader.read_bits(10)? as i32;
        if number == ENTITY_SENTINEL {
            break;
        }
        if reader.read_count() > reader.data_len() {
            return Err("CL_ParsePacketEntities: end of message".to_string());
        }
        while old.is_some() && old_number < number {
            show_packet_entity(reader, "unchanged", old_number, diagnostics);
            let old_ref = old.clone().unwrap();
            emit(
                &old_ref,
                old_number,
                true,
                reader,
                diagnostics,
                parse_entities,
            )?;
            old_index += 1;
            old = old_state(parse_entities, old_index);
            old_number = old.as_ref().map(|entity| entity.number).unwrap_or(99999);
        }
        if old.is_some() && old_number == number {
            show_packet_entity(reader, "delta", number, diagnostics);
            let old_ref = old.clone().unwrap();
            emit(
                &old_ref,
                number,
                false,
                reader,
                diagnostics,
                parse_entities,
            )?;
            old_index += 1;
            old = old_state(parse_entities, old_index);
            old_number = old.as_ref().map(|entity| entity.number).unwrap_or(99999);
        } else {
            show_packet_entity(reader, "baseline", number, diagnostics);
            let from = baseline(number).unwrap_or_else(|| EntityState::zero(0));
            emit(
                &from,
                number,
                false,
                reader,
                diagnostics,
                parse_entities,
            )?;
        }
    }
    while old.is_some() {
        show_packet_entity(reader, "unchanged", old_number, diagnostics);
        let old_ref = old.clone().unwrap();
        emit(
            &old_ref,
            old_number,
            true,
            reader,
            diagnostics,
            parse_entities,
        )?;
        old_index += 1;
        old = old_state(parse_entities, old_index);
        old_number = old.as_ref().map(|entity| entity.number).unwrap_or(99999);
    }
    Ok(output)
}

fn write_packet_entities(
    writer: &mut MessageWriter,
    previous: &[EntityState],
    current: &[EntityState],
    baseline: &(dyn Fn(i32) -> Option<EntityState>),
) -> std::result::Result<(), String> {
    validate_entities(previous)?;
    validate_entities(current)?;
    let mut old_index = 0usize;
    let mut new_index = 0usize;
    while old_index < previous.len() || new_index < current.len() {
        let old = previous.get(old_index);
        let next = current.get(new_index);
        if let (Some(old), Some(next)) = (old, next) {
            if old.number == next.number {
                write_delta_entity(writer, Some(old), Some(next), false)?;
                old_index += 1;
                new_index += 1;
                continue;
            }
        }
        if let Some(next) = next {
            if old.is_none() || next.number < old.unwrap().number {
                let baseline = baseline(next.number).unwrap_or_else(|| EntityState::zero(0));
                write_delta_entity(writer, Some(&baseline), Some(next), true)?;
                new_index += 1;
                continue;
            }
        }
        if let Some(old) = old {
            write_delta_entity(writer, Some(old), None, true)?;
            old_index += 1;
            continue;
        }
        return Err("Missing packet entity during merge".to_string());
    }
    writer.write_bits(ENTITY_SENTINEL, 10)?;
    Ok(())
}

fn gamestate_baselines(gamestate: &Gamestate) -> Box<dyn Fn(i32) -> Option<EntityState>> {
    let mut entries: HashMap<i32, EntityState> = HashMap::new();
    for entry in &gamestate.entries {
        if let GamestateEntry::Baseline { number, entity } = entry {
            entries.insert(*number, entity.clone());
        }
    }
    Box::new(move |number| entries.get(&number).cloned())
}

fn read_download(
    reader: &mut MessageReader,
    publish_size: Option<&(dyn Fn(i32) -> i32 + '_)>,
) -> std::result::Result<Download, String> {
    let number = reader.read_short()?;
    let mut file_size: i64 = 0;
    if number == 0 {
        file_size = reader.read_long()?;
        if let Some(publish) = publish_size {
            file_size = publish(file_size as i32) as i64;
        }
        if file_size < 0 {
            return Ok(Download::Error {
                file_size,
                message: reader.read_string()?,
            });
        }
    }
    let size = reader.read_short()?;
    if size < 0 || size as usize > crate::q3_message::MAX_MESSAGE_LENGTH {
        return Err(format!("Invalid download block length {size}"));
    }
    let data = reader.read_data(size as usize)?;
    if number == 0 {
        Ok(Download::Start { file_size, data })
    } else {
        Ok(Download::Chunk { number, data })
    }
}

#[derive(Clone, Copy)]
struct SnapshotHeader {
    server_time: i32,
    delta_number: i32,
    flags: i32,
}

fn read_snapshot(
    reader: &mut MessageReader,
    header: &SnapshotHeader,
    context: &ServerMessageContext,
    diagnostics: &mut Option<&mut DeltaDiagnostics<'_>>,
    parse_entities: &mut Option<&mut crate::q3_parse_entities::SourceParseEntities>,
) -> std::result::Result<ServerOperation, String> {
    let slot = if header.delta_number <= 0 {
        None
    } else {
        (context.history)(header.delta_number)
    };
    let mut validity = SnapshotValidity::Valid;
    if header.delta_number > 0 {
        match &slot {
            None => validity = SnapshotValidity::Invalid("missing-delta"),
            Some(entry) => {
                if !entry.valid {
                    validity = SnapshotValidity::Invalid("invalid-delta");
                } else if entry.snapshot.message_number as i32 != header.delta_number {
                    validity = SnapshotValidity::Invalid("stale-delta");
                } else if (context.parse_entities_number as i64
                    - entry.snapshot.parse_entities_number as i64)
                    > (MAX_PARSE_ENTITIES - 128) as i64
                {
                    validity = SnapshotValidity::Invalid("stale-entities");
                }
            }
        }
    }
    if let SnapshotValidity::Invalid(reason) = validity {
        if let Some(diagnostics) = diagnostics.as_mut() {
            let message = match reason {
                "missing-delta" | "invalid-delta" => {
                    "Delta from invalid frame (not supposed to happen!).\n"
                }
                "stale-delta" => "Delta frame too old.\n",
                _ => "Delta parseEntitiesNum too old.\n",
            };
            (diagnostics.print)(message.to_string());
        }
    }
    let length = reader.read_byte()?;
    if length > MAX_AREA_BYTES as i64 {
        return Err("Snapshot area mask exceeds 32 bytes".to_string());
    }
    let area_mask = reader.read_data(length as usize)?;
    show_net(reader, "playerstate", diagnostics);
    let player_state = read_delta_player_state(
        reader,
        slot.as_ref().map(|entry| &entry.snapshot.player_state),
        context.product,
        diagnostics,
    )?;
    show_net(reader, "packet entities", diagnostics);
    let entities = read_packet_entities(
        reader,
        slot.as_ref().map(|entry| &entry.snapshot),
        context.baseline,
        diagnostics,
        parse_entities,
    )?;
    Ok(ServerOperation::Snapshot {
        validity,
        snapshot: Snapshot {
            message_number: context.message_number,
            server_time: header.server_time,
            delta_number: header.delta_number,
            flags: header.flags,
            server_command_number: context.server_command_sequence,
            parse_entities_number: context.parse_entities_number,
            area_mask,
            player_state,
            entities,
        },
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Header,
    Opcode,
    Sequence,
    Entries,
    Client,
    Checksum,
    GamestateEnd,
    End,
}

#[derive(Clone, Debug)]
pub enum ServerMessageStep {
    Acknowledge { sequence: i32 },
    GamestateStart,
    GamestateSequence { sequence: i32 },
    GamestateEntry { entry: GamestateEntry },
    GamestateClient { number: i32 },
    GamestateChecksum { checksum: i32 },
    GamestateEnd,
    SnapshotHeader { delta_number: i32 },
    Operation(ServerOperation),
    End(Terminal),
}

/// One incremental decoder.
pub struct ServerMessageCursor<'a> {
    reader: MessageReader<'a>,
    diagnostics: Option<DeltaDiagnostics<'a>>,
    read_offset: usize,
    phase: Phase,
    terminal: Terminal,
    data_count: i64,
    exhausted: bool,
    snapshot_header: Option<SnapshotHeader>,
    publish_download_size: Option<Box<dyn Fn(i32) -> i32 + 'a>>,
    parse_entities: Option<&'a mut crate::q3_parse_entities::SourceParseEntities>,
}

impl<'a> ServerMessageCursor<'a> {
    pub fn new(
        bytes: &'a [u8],
        diagnostics: Option<DeltaDiagnostics<'a>>,
        read_offset: usize,
        publish_download_size: Option<Box<dyn Fn(i32) -> i32 + 'a>>,
    ) -> Self {
        ServerMessageCursor {
            reader: MessageReader::new(bytes),
            diagnostics,
            read_offset,
            phase: Phase::Header,
            terminal: Terminal::Eof,
            data_count: 1,
            exhausted: false,
            snapshot_header: None,
            publish_download_size,
            parse_entities: None,
        }
    }

    pub fn new_with_parse_entities(
        bytes: &'a [u8],
        diagnostics: Option<DeltaDiagnostics<'a>>,
        read_offset: usize,
        publish_download_size: Option<Box<dyn Fn(i32) -> i32 + 'a>>,
        parse_entities: &'a mut crate::q3_parse_entities::SourceParseEntities,
    ) -> Self {
        let mut cursor = Self::new(bytes, diagnostics, read_offset, publish_download_size);
        cursor.parse_entities = Some(parse_entities);
        cursor
    }

    /// MSG_ReadLong returns -1 after exhaustion (scalar side effects kept).
    fn source_long(&mut self) -> i32 {
        if self.exhausted {
            return -1;
        }
        match self.reader.read_long() {
            Ok(value) => {
                if self.reader.read_count() > self.reader.data_len() {
                    self.exhausted = true;
                }
                value as i32
            }
            Err(_) => {
                self.exhausted = true;
                -1
            }
        }
    }

    pub fn next(
        &mut self,
        context: &ServerMessageContext,
    ) -> std::result::Result<ServerMessageStep, String> {
        if let Some(header) = self.snapshot_header.take() {
            let mut diagnostics = self.diagnostics.as_mut();
            let operation = read_snapshot(
                &mut self.reader,
                &header,
                context,
                &mut diagnostics,
                &mut self.parse_entities,
            )?;
            return Ok(ServerMessageStep::Operation(operation));
        }
        match self.phase {
            Phase::Header => {
                if let Some(diagnostics) = self.diagnostics.as_mut() {
                    if diagnostics.shownet == 1 {
                        let total = self.reader.data_len() + self.read_offset;
                        (diagnostics.print)(format!("{total} "));
                    } else if diagnostics.shownet >= 2 {
                        (diagnostics.print)("------------------\n".to_string());
                    }
                }
                let wire = self.source_long();
                self.phase = Phase::Opcode;
                let sequence = if wire < context.reliable_sequence - 64 {
                    context.reliable_sequence
                } else {
                    wire
                };
                return Ok(ServerMessageStep::Acknowledge { sequence });
            }
            Phase::Sequence => {
                let sequence = self.source_long();
                self.data_count = 1;
                self.phase = Phase::Entries;
                return Ok(ServerMessageStep::GamestateSequence { sequence });
            }
            Phase::Entries => {
                let opcode = if self.exhausted {
                    -1
                } else {
                    self.reader.read_byte()?
                };
                if opcode == SERVER_OPCODE_EOF as i64 {
                    self.phase = Phase::Client;
                    return self.next(context);
                }
                if opcode == SERVER_OPCODE_CONFIGSTRING as i64 {
                    let index = self.reader.read_short()?;
                    if !(0..MAX_CONFIGSTRINGS).contains(&index) {
                        return Err("Invalid configstring index".to_string());
                    }
                    let value = self.reader.read_big_string()?;
                    if self.data_count + value.len() as i64 + 1 > MAX_GAMESTATE_CHARS as i64 {
                        return Err("Gamestate string storage exceeded".to_string());
                    }
                    self.data_count += value.len() as i64 + 1;
                    return Ok(ServerMessageStep::GamestateEntry {
                        entry: GamestateEntry::Configstring { index, value },
                    });
                }
                if opcode == SERVER_OPCODE_BASELINE as i64 {
                    let number = self.reader.read_bits(10)? as i32;
                    let target = (context.baseline)(number).unwrap_or_else(|| EntityState::zero(0));
                    let mut diagnostics = self.diagnostics.as_mut();
                    read_delta_entity(
                        &mut self.reader,
                        &EntityState::zero(0),
                        number,
                        &mut diagnostics,
                    )?;
                    return Ok(ServerMessageStep::GamestateEntry {
                        entry: GamestateEntry::Baseline {
                            number,
                            entity: target,
                        },
                    });
                }
                return Err(format!("Invalid gamestate opcode {opcode}"));
            }
            Phase::Client => {
                let number = self.source_long();
                self.phase = Phase::Checksum;
                return Ok(ServerMessageStep::GamestateClient { number });
            }
            Phase::Checksum => {
                let checksum = self.source_long();
                self.phase = Phase::GamestateEnd;
                return Ok(ServerMessageStep::GamestateChecksum { checksum });
            }
            Phase::GamestateEnd => {
                self.phase = Phase::Opcode;
                return Ok(ServerMessageStep::GamestateEnd);
            }
            Phase::End => {
                return Ok(ServerMessageStep::End(self.terminal.clone()));
            }
            Phase::Opcode => {}
        }
        loop {
            if self.exhausted || self.reader.read_count() > self.reader.data_len() {
                return Err("CL_ParseServerMessage: read past end of server message".to_string());
            }
            let opcode = self.reader.read_byte()?;
            if opcode == SERVER_OPCODE_EOF as i64 {
                let mut diagnostics = self.diagnostics.as_mut();
                show_net(&self.reader, "END OF MESSAGE", &mut diagnostics);
                self.phase = Phase::End;
                return Ok(ServerMessageStep::End(Terminal::Eof));
            }
            if let Some(diagnostics) = self.diagnostics.as_mut() {
                if diagnostics.shownet >= 2 {
                    if let Some(name) = SERVER_OPCODE_NAMES.get(opcode as usize) {
                        let count = self.reader.read_count() + self.read_offset - 1;
                        (diagnostics.print)(format!("{count:3}:{name}\n"));
                    } else {
                        let count = self.reader.read_count() + self.read_offset - 1;
                        (diagnostics.print)(format!("{count:3}:BAD CMD {opcode}\n"));
                    }
                }
            }
            match opcode as i32 {
                SERVER_OPCODE_NOP => {
                    return Ok(ServerMessageStep::Operation(ServerOperation::Nop));
                }
                SERVER_OPCODE_COMMAND => {
                    let sequence = self.reader.read_long()? as i32;
                    let text = self.reader.read_string()?;
                    if sequence <= context.server_command_sequence {
                        continue;
                    }
                    return Ok(ServerMessageStep::Operation(ServerOperation::Command {
                        sequence,
                        text,
                    }));
                }
                SERVER_OPCODE_GAMESTATE => {
                    self.phase = Phase::Sequence;
                    return Ok(ServerMessageStep::GamestateStart);
                }
                SERVER_OPCODE_DOWNLOAD => {
                    let block =
                        read_download(&mut self.reader, self.publish_download_size.as_deref())?;
                    let is_error = matches!(block, Download::Error { .. });
                    if is_error {
                        self.phase = Phase::End;
                        self.terminal = Terminal::DownloadError;
                    }
                    return Ok(ServerMessageStep::Operation(ServerOperation::Download(
                        block,
                    )));
                }
                SERVER_OPCODE_SNAPSHOT => {
                    let server_time = self.reader.read_long()? as i32;
                    let distance = self.reader.read_byte()?;
                    let delta_number = if distance == 0 {
                        -1
                    } else {
                        (context.message_number as i64 - distance) as i32
                    };
                    let flags = self.reader.read_byte()? as i32;
                    self.snapshot_header = Some(SnapshotHeader {
                        server_time,
                        delta_number,
                        flags,
                    });
                    return Ok(ServerMessageStep::SnapshotHeader { delta_number });
                }
                other => return Err(format!("Invalid server opcode {other}")),
            }
        }
    }
}

/// Pure consumer of the incremental decoder.
pub fn decode_server_message(
    bytes: &[u8],
    context: &ServerMessageContext,
) -> std::result::Result<ServerMessage, String> {
    let mut cursor = ServerMessageCursor::new(bytes, None, 0, None);
    let mut reliable_acknowledge = 0i32;
    let mut command_sequence = context.server_command_sequence;
    let mut parse_entities_number = context.parse_entities_number;
    // Mode 0: context callbacks; mode 1: gamestate-derived closures.
    let mut mode = 0u8;
    let mut gamestate_baseline: Box<dyn Fn(i32) -> Option<EntityState>> = Box::new(|_| None);
    let mut gamestate_history: Box<dyn Fn(i32) -> Option<SnapshotHistoryEntry>> =
        Box::new(|_| None);
    let mut entries: Vec<GamestateEntry> = Vec::new();
    let mut gamestate_sequence = 0i32;
    let mut client_number = 0i32;
    let mut checksum_feed = 0i32;
    let mut operations: Vec<ServerOperation> = Vec::new();
    loop {
        let active = ServerMessageContext {
            product: context.product,
            message_number: context.message_number,
            reliable_sequence: context.reliable_sequence,
            server_command_sequence: command_sequence,
            parse_entities_number,
            baseline: if mode == 0 {
                context.baseline
            } else {
                &*gamestate_baseline
            },
            history: if mode == 0 {
                context.history
            } else {
                &*gamestate_history
            },
        };
        let step = cursor.next(&active)?;
        match step {
            ServerMessageStep::Acknowledge { sequence } => reliable_acknowledge = sequence,
            ServerMessageStep::GamestateStart => {
                entries = Vec::new();
                parse_entities_number = 0;
                mode = 1;
                gamestate_baseline = Box::new(|_| None);
                gamestate_history = Box::new(|_| None);
            }
            ServerMessageStep::GamestateSequence { sequence } => {
                gamestate_sequence = sequence;
                command_sequence = sequence;
            }
            ServerMessageStep::GamestateEntry { entry } => entries.push(entry),
            ServerMessageStep::GamestateClient { number } => client_number = number,
            ServerMessageStep::GamestateChecksum { checksum } => checksum_feed = checksum,
            ServerMessageStep::SnapshotHeader { .. } => {}
            ServerMessageStep::GamestateEnd => {
                let gamestate = Gamestate {
                    command_sequence: gamestate_sequence,
                    entries: entries.clone(),
                    client_number,
                    checksum_feed,
                };
                gamestate_baseline = gamestate_baselines(&gamestate);
                gamestate_history = Box::new(|_| None);
                operations.push(ServerOperation::Gamestate(gamestate));
            }
            ServerMessageStep::Operation(operation) => {
                if let ServerOperation::Command { sequence, .. } = operation {
                    command_sequence = sequence;
                }
                if let ServerOperation::Snapshot { snapshot, .. } = &operation {
                    parse_entities_number =
                        parse_entities_number.wrapping_add(snapshot.entities.len() as i32);
                }
                operations.push(operation);
            }
            ServerMessageStep::End(terminal) => {
                return Ok(ServerMessage {
                    reliable_acknowledge,
                    server_command_sequence: command_sequence,
                    parse_entities_number,
                    operations,
                    terminal,
                });
            }
        }
    }
}

fn write_gamestate(
    writer: &mut MessageWriter,
    gamestate: &Gamestate,
) -> std::result::Result<(), String> {
    writer.write_byte(SERVER_OPCODE_GAMESTATE)?;
    writer.write_long(gamestate.command_sequence)?;
    let mut data_count = 1i32;
    for entry in &gamestate.entries {
        match entry {
            GamestateEntry::Configstring { index, value } => {
                if !(0..MAX_CONFIGSTRINGS).contains(index) {
                    return Err("Invalid configstring index".to_string());
                }
                let nul = value.find('\0');
                let length = nul.unwrap_or(value.len());
                if length >= 8192 {
                    return Err("Configstring exceeds BIG_INFO_STRING".to_string());
                }
                data_count += length as i32 + 1;
                if data_count > MAX_GAMESTATE_CHARS {
                    return Err("Gamestate string storage exceeded".to_string());
                }
                writer.write_byte(SERVER_OPCODE_CONFIGSTRING)?;
                writer.write_short(*index)?;
                writer.write_big_string(Some(value))?;
            }
            GamestateEntry::Baseline { number, entity } => {
                if !(0..ENTITY_SENTINEL).contains(number) {
                    return Err("Invalid baseline number".to_string());
                }
                writer.write_byte(SERVER_OPCODE_BASELINE)?;
                if entity.number == ENTITY_SENTINEL && *number != ENTITY_SENTINEL {
                    let mut removed = EntityState::zero(0);
                    removed.number = *number;
                    write_delta_entity(writer, Some(&removed), None, false)?;
                } else {
                    if entity.number != *number {
                        return Err("Baseline index differs from entity number".to_string());
                    }
                    write_delta_entity(writer, Some(&EntityState::zero(0)), Some(entity), true)?;
                }
            }
        }
    }
    writer.write_byte(SERVER_OPCODE_EOF)?;
    writer.write_long(gamestate.client_number)?;
    writer.write_long(gamestate.checksum_feed)?;
    Ok(())
}

fn write_download(writer: &mut MessageWriter, block: &Download) -> std::result::Result<(), String> {
    writer.write_byte(SERVER_OPCODE_DOWNLOAD)?;
    match block {
        Download::Error { file_size, message } => {
            if *file_size < -0x8000_0000 || *file_size >= 0 {
                return Err("Invalid download error file size".to_string());
            }
            writer.write_short(0)?;
            writer.write_long(*file_size as i32)?;
            writer.write_string(Some(message))?;
            return Ok(());
        }
        Download::Start { file_size, data } => {
            if *file_size < 0 || *file_size > 0x7fff_ffff {
                return Err("Invalid download file size".to_string());
            }
            if data.len() > MAX_DOWNLOAD_BLOCK {
                return Err("Download block exceeds 2048 bytes".to_string());
            }
            writer.write_short(0)?;
            writer.write_long(*file_size as i32)?;
            writer.write_short(data.len() as i32)?;
            writer.write_data(data)?;
            return Ok(());
        }
        Download::Chunk { number, data } => {
            if *number == 0 || !(-32768..=32767).contains(number) {
                return Err("Invalid download block number".to_string());
            }
            if data.len() > MAX_DOWNLOAD_BLOCK {
                return Err("Download block exceeds 2048 bytes".to_string());
            }
            writer.write_short(*number)?;
            writer.write_short(data.len() as i32)?;
            writer.write_data(data)?;
            return Ok(());
        }
    }
}

fn write_snapshot(
    writer: &mut MessageWriter,
    snapshot: &Snapshot,
    context: &ServerMessageContext,
    baseline: &(dyn Fn(i32) -> Option<EntityState>),
    history: &(dyn Fn(i32) -> Option<SnapshotHistoryEntry>),
) -> std::result::Result<(), String> {
    if snapshot.message_number != context.message_number {
        if (snapshot.message_number as i64) != (context.message_number as i64) {
            return Err("Snapshot message number differs from envelope".to_string());
        }
    }
    if snapshot.player_state.product != context.product {
        return Err("Snapshot product differs from envelope".to_string());
    }
    let distance: i64 = if snapshot.delta_number <= 0 {
        0
    } else {
        (snapshot.message_number as i64 - snapshot.delta_number as i64) & 0xffff_ffff
    };
    if !(0..=255).contains(&distance) || (distance == 0 && snapshot.delta_number > 0) {
        return Err("Invalid snapshot delta distance".to_string());
    }
    let old: Option<SnapshotHistoryEntry> = if distance == 0 {
        None
    } else {
        let entry = history(snapshot.delta_number);
        match entry {
            Some(entry)
                if entry.valid && entry.snapshot.message_number == snapshot.delta_number =>
            {
                Some(entry)
            }
            _ => return Err("Missing valid snapshot baseline for encoding".to_string()),
        }
    };
    if snapshot.area_mask.len() > MAX_AREA_BYTES {
        return Err("Snapshot area mask exceeds 32 bytes".to_string());
    }
    if !(0..=255).contains(&snapshot.flags) {
        return Err("Invalid snapshot flags".to_string());
    }
    writer.write_byte(SERVER_OPCODE_SNAPSHOT)?;
    writer.write_long(snapshot.server_time)?;
    writer.write_byte(distance as i32)?;
    writer.write_byte(snapshot.flags)?;
    writer.write_byte(snapshot.area_mask.len() as i32)?;
    writer.write_data(&snapshot.area_mask)?;
    write_delta_player_state(
        writer,
        old.as_ref().map(|entry| &entry.snapshot.player_state),
        &snapshot.player_state,
    )?;
    write_packet_entities(
        writer,
        old.as_ref()
            .map(|entry| entry.snapshot.entities.as_slice())
            .unwrap_or(&[]),
        &snapshot.entities,
        baseline,
    )?;
    Ok(())
}

/// Writes an unfinished server envelope (owner appends EOF).
pub fn write_server_message(
    writer: &mut MessageWriter,
    reliable_acknowledge: i32,
    operations: &[ServerOperation],
    context: &ServerMessageContext,
) -> std::result::Result<(), String> {
    writer.write_long(reliable_acknowledge)?;
    let mut baseline: Box<dyn Fn(i32) -> Option<EntityState>> =
        Box::new(|number| (context.baseline)(number));
    let mut history: Box<dyn Fn(i32) -> Option<SnapshotHistoryEntry>> =
        Box::new(|number| (context.history)(number));
    let mut download_error = false;
    for operation in operations {
        if download_error {
            return Err("Operations cannot follow a terminal download error".to_string());
        }
        match operation {
            ServerOperation::Nop => writer.write_byte(SERVER_OPCODE_NOP)?,
            ServerOperation::Command { sequence, text } => {
                if text.len() >= 1024 {
                    return Err("Server command exceeds MAX_STRING_CHARS".to_string());
                }
                writer.write_byte(SERVER_OPCODE_COMMAND)?;
                writer.write_long(*sequence)?;
                writer.write_string(Some(text))?;
            }
            ServerOperation::Gamestate(gamestate) => {
                write_gamestate(writer, gamestate)?;
                baseline = gamestate_baselines(gamestate);
                history = Box::new(|_| None);
            }
            ServerOperation::Download(block) => {
                write_download(writer, block)?;
                download_error = matches!(block, Download::Error { .. });
            }
            ServerOperation::Snapshot { validity, snapshot } => {
                if *validity != SnapshotValidity::Valid {
                    return Err("Cannot encode an invalid decoded snapshot".to_string());
                }
                write_snapshot(writer, snapshot, context, &baseline, &history)?;
            }
        }
    }
    Ok(())
}

/// Encodes the full envelope (appends EOF).
pub fn encode_server_message(
    reliable_acknowledge: i32,
    operations: &[ServerOperation],
    context: &ServerMessageContext,
) -> std::result::Result<Vec<u8>, String> {
    let mut writer = MessageWriter::new(crate::q3_message::MAX_MESSAGE_LENGTH);
    write_server_message(&mut writer, reliable_acknowledge, operations, context)?;
    writer.write_byte(SERVER_OPCODE_EOF)?;
    if writer.overflowed {
        return Err("Server message exceeds MAX_MSGLEN".to_string());
    }
    Ok(writer.to_bytes())
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn zero_entity(number: i32) -> EntityState {
    let mut state = EntityState::zero(0);
    state.number = number;
    state
}

fn baseline_fn(number: i32) -> Option<EntityState> {
    if number == 7 {
        let mut state = zero_entity(7);
        state.e_type = 3;
        state.origin = quake_contracts::math::Vec3 {
            x: 5.0,
            y: 0.0,
            z: 0.0,
        };
        Some(state)
    } else {
        None
    }
}

fn no_history(_: i32) -> Option<SnapshotHistoryEntry> {
    None
}

fn oracle_context<'a>() -> ServerMessageContext<'a> {
    ServerMessageContext {
        product: Product::Baseq3,
        message_number: 100,
        reliable_sequence: 10,
        server_command_sequence: 5,
        parse_entities_number: 0,
        baseline: &baseline_fn,
        history: &no_history,
    }
}

fn oracle_operations() -> Vec<ServerOperation> {
    let mut snapshot_player = PlayerState::zero(Product::Baseq3, 0, 0, 0);
    snapshot_player.command_time = 555;
    let mut snap_entity = zero_entity(1);
    snap_entity.e_type = 4;
    vec![
        ServerOperation::Nop,
        ServerOperation::Command {
            sequence: 6,
            text: "print hi".to_string(),
        },
        ServerOperation::Gamestate(Gamestate {
            command_sequence: 42,
            entries: vec![
                GamestateEntry::Configstring {
                    index: 0,
                    value: "Test Map".to_string(),
                },
                GamestateEntry::Configstring {
                    index: 3,
                    value: "sv_maprotation".to_string(),
                },
                GamestateEntry::Baseline {
                    number: 7,
                    entity: baseline_fn(7).unwrap(),
                },
            ],
            client_number: 2,
            checksum_feed: 777,
        }),
        ServerOperation::Download(Download::Start {
            file_size: 1000,
            data: vec![1, 2, 3, 4],
        }),
        ServerOperation::Snapshot {
            validity: SnapshotValidity::Valid,
            snapshot: Snapshot {
                message_number: 100,
                server_time: 4242,
                delta_number: 0,
                flags: 0,
                server_command_number: 42,
                parse_entities_number: 0,
                area_mask: vec![255, 0, 128],
                player_state: snapshot_player,
                entities: vec![snap_entity],
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_matches_oracle() {
        let context = oracle_context();
        let bytes = encode_server_message(9, &oracle_operations(), &context).unwrap();
        assert_eq!(
            hex_bytes(&bytes),
            "34754740d4c2231486eccda1889c4165eb74b0bcecbd2a4fa16cb67917d88f780a8f66b33c5994590643df360680d900b0f255a44a632b44936c0d7523d9a13fe0922a9bf4db2940aa74028043272b"
        );
    }

    #[test]
    fn decode_round_trip_matches_oracle() {
        let context = oracle_context();
        let bytes = encode_server_message(9, &oracle_operations(), &context).unwrap();
        let decoded = decode_server_message(&bytes, &context).unwrap();
        assert_eq!(decoded.reliable_acknowledge, 9);
        assert_eq!(decoded.server_command_sequence, 42);
        assert_eq!(decoded.parse_entities_number, 1);
        assert_eq!(decoded.terminal, Terminal::Eof);
        let command = decoded
            .operations
            .iter()
            .find_map(|op| match op {
                ServerOperation::Command { sequence, text } => Some((*sequence, text.clone())),
                _ => None,
            })
            .unwrap();
        assert_eq!(command, (6, "print hi".to_string()));
        let gamestate = decoded
            .operations
            .iter()
            .find_map(|op| match op {
                ServerOperation::Gamestate(gamestate) => Some(gamestate),
                _ => None,
            })
            .unwrap();
        assert_eq!(gamestate.command_sequence, 42);
        assert_eq!(gamestate.client_number, 2);
        assert_eq!(gamestate.checksum_feed, 777);
        assert_eq!(gamestate.entries.len(), 3);
        let snapshot = decoded
            .operations
            .iter()
            .find_map(|op| match op {
                ServerOperation::Snapshot { snapshot, .. } => Some(snapshot),
                _ => None,
            })
            .unwrap();
        assert_eq!(snapshot.server_time, 4242);
        assert_eq!(snapshot.entities.len(), 1);
        assert_eq!(snapshot.entities[0].number, 1);
        assert_eq!(snapshot.player_state.command_time, 555);
        assert_eq!(snapshot.area_mask, vec![255, 0, 128]);
    }

    #[test]
    fn parse_entities_ring_decode() {
        let context = oracle_context();
        let bytes = encode_server_message(9, &oracle_operations(), &context).unwrap();
        let mut ring = crate::q3_parse_entities::SourceParseEntities::new();
        let mut cursor =
            ServerMessageCursor::new_with_parse_entities(&bytes, None, 0, None, &mut ring);
        let mut snapshot: Option<Snapshot> = None;
        loop {
            match cursor.next(&context).unwrap() {
                ServerMessageStep::Operation(ServerOperation::Snapshot { snapshot: snap, .. }) => {
                    snapshot = Some(snap);
                }
                ServerMessageStep::End(_) => break,
                _ => {}
            }
        }
        let snapshot = snapshot.expect("snapshot op");
        assert_eq!(snapshot.entities.len(), 1);
        // Decoded entities landed in the ring cells.
        let ring_ref = cursor.parse_entities.as_deref_mut().unwrap();
        assert_eq!(ring_ref.number, 1);
        assert_eq!(ring_ref.at(0), &snapshot.entities[0]);
        assert_eq!(ring_ref.at(2048), &snapshot.entities[0]);
    }

    #[test]
    fn download_error_round_trip() {
        let context = oracle_context();
        let bytes = encode_server_message(
            9,
            &[ServerOperation::Download(Download::Error {
                file_size: -5,
                message: "no file".to_string(),
            })],
            &context,
        )
        .unwrap();
        assert_eq!(hex_bytes(&bytes), "3415a2a89124c9307b07a160c2ac00");
        let decoded = decode_server_message(&bytes, &context).unwrap();
        assert_eq!(decoded.terminal, Terminal::DownloadError);
        assert!(matches!(
            decoded.operations[0],
            ServerOperation::Download(Download::Error { .. })
        ));
    }
}
