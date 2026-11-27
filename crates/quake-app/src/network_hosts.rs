// SPDX-License-Identifier: GPL-2.0-or-later
//! Application network host gates + the unified application server host.
//! Port of `network-q3.ts`/`network-q1.ts` (source admission subset),
//! `src/app/bootstrap/simulation/network-unified.ts`
//! (`createUnifiedApplicationServerHost`: admit/disconnect/input/frame),
//! `src/app/bootstrap/network/unified-server.ts` (`UnifiedServerNetwork`
//! over `UnifiedChannel`), and `src/app/bootstrap/network/unified-control.ts`
//! (control/input/handshake wire validation).
//!
//! The authoritative simulation seam (`SharedSimulation::admit_player`,
//! `disconnect_player`, `player_command` in `simulation_runtime.rs`) is
//! wired through the `*_with_simulation` host methods below: admit,
//! disconnect, userinfo, command and input delegate to the shared
//! simulation's admitted client records. The simulation-free methods
//! keep the player table, admission, input validation and frame
//! projection real for embedded use and route everything the
//! simulation must consume through `pending_commands` /
//! `UnifiedServerNetwork::poll` return values.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_content::q2_player::q2_userinfo;
use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::{ActorId, ClientId, IdentityOwner};
use quake_contracts::protocol::{
    Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand, UserCommand,
};
use quake_contracts::session::{
    ActorCommand, ActorCommandAngleSpace, CommandSource, SimulationEvent, SimulationEventPayload,
    SimulationPresentation,
};
use quake_network::common_kernels::MovementBudget;
use quake_network::endpoint::{address_key, same_address, NetworkAddress};
use quake_network::session::CompositionIdentity;
use quake_network::unified_packet::{
    decode_unified_packet, unified_token, UnifiedChannel, UnifiedDelivery,
};
use quake_persistence::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};
use quake_persistence::unified_frame_values::{
    Q3Weapon as UnifiedModelQ3Weapon, SimulationPresentation as UnifiedModelPresentation,
};
use serde_json::{json, Value};

use crate::network_unified::{
    assemble_frame, event_permitted, redact_presentation_events, resource_id,
    UnifiedPresentationFrame, UnifiedResourceKey, UNIFIED_CONTROL_MAX_BYTES,
    UNIFIED_CONTROL_SCHEMA, UNIFIED_CONTROL_VERSION,
};
use crate::simulation_runtime::{SharedSimulation, SourceRuntime, SourceRuntimeKind};

/// `createQ3ApplicationServerHost` source gate.
pub fn q3_host_supported(runtime: &SourceRuntime) -> Result<(), String> {
    match runtime.kind {
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Ok(()),
        _ => Err("Q3 network requires a Q3 game provider".to_string()),
    }
}

/// `createQ1ApplicationServerHost` source gate.
pub fn q1_host_supported(runtime: &SourceRuntime) -> Result<(), String> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Ok(()),
        _ => Err("Q1 network requires a Q1 game provider".to_string()),
    }
}

/// Restore requires a saved QVM source.
pub fn restore_requires_qvm(runtime: &SourceRuntime, mode: &str) -> Result<(), String> {
    if mode == "restore" && runtime.kind != SourceRuntimeKind::Q3Qvm {
        return Err("Restored Q3 client authority requires a saved QVM source".to_string());
    }
    Ok(())
}

/// Saved server id retention on restore.
pub fn server_id_valid(mode: &str, server_id: i64, saved: i64) -> Result<(), String> {
    if mode == "restore" && server_id != saved {
        return Err("Restored Q3 client authority must retain the saved server id".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Authoritative unified frame codec (unified-frame-codec.ts).
// Checkpoint-value envelope + DEFLATE raw (stored blocks for encoding,
// full inflate for decoding) with the TS limits: 4 MiB channel,
// 32 MiB checkpoint / inflated, schema `qts-unified-frame` version 2..10.

pub const UNIFIED_FRAME_SCHEMA: &str = "qts-unified-frame";
pub const UNIFIED_FRAME_VERSION: i64 = 10;
pub const UNIFIED_FRAME_MAX_CHANNEL: usize = 4 * 1024 * 1024;
pub const UNIFIED_FRAME_MAX_VALUE: usize = 32 * 1024 * 1024;

/// Callback for client `component-command` controls (`UnifiedApplicationServerHost.componentCommand`
/// in `network-unified.ts`). Returns `Ok(true)` when the source/recipient
/// is admitted and the command is accepted.
pub type ComponentCommandReceiver = std::sync::Arc<
    dyn Fn(&UnifiedApplicationPlayer, &str, u64, &[String]) -> Result<bool, String> + Send + Sync,
>;

struct FrameBitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> FrameBitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }
    fn read(&mut self, count: usize) -> Option<u32> {
        let mut value = 0u32;
        for i in 0..count {
            let byte = *self.data.get(self.bit >> 3)?;
            value |= (((byte >> (self.bit & 7)) & 1) as u32) << i;
            self.bit += 1;
        }
        Some(value)
    }
    fn align_byte(&mut self) {
        if !self.bit.is_multiple_of(8) {
            self.bit += 8 - (self.bit % 8);
        }
    }
    fn skip_bits(&mut self, count: usize) {
        self.bit += count;
    }
}

struct FrameHuffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl FrameHuffman {
    fn new(lengths: &[u8]) -> Self {
        let mut counts = [0u16; 16];
        for &length in lengths {
            if (length as usize) < counts.len() {
                counts[length as usize] += 1;
            }
        }
        counts[0] = 0;
        let mut offsets = [0u16; 16];
        for index in 1..16 {
            offsets[index] = offsets[index - 1] + counts[index - 1];
        }
        let mut symbols = vec![
            0u16;
            lengths
                .iter()
                .filter(|&&length| length != 0 && (length as usize) < counts.len())
                .count()
        ];
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 && (length as usize) < counts.len() {
                let slot = offsets[length as usize] as usize;
                if slot < symbols.len() {
                    symbols[slot] = symbol as u16;
                }
                offsets[length as usize] += 1;
            }
        }
        Self { counts, symbols }
    }
    fn decode(&self, reader: &mut FrameBitReader) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for length in 1..16 {
            code |= reader.read(1)? as i32;
            let count = self.counts[length] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

const FRAME_LENGTH_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const FRAME_LENGTH_EXTRA: [usize; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const FRAME_DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const FRAME_DIST_EXTRA: [usize; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn frame_inflate_block(
    reader: &mut FrameBitReader,
    output: &mut Vec<u8>,
    literals: &FrameHuffman,
    distances: &FrameHuffman,
) -> Result<(), String> {
    loop {
        let symbol = literals
            .decode(reader)
            .ok_or_else(|| "invalid literal/length code".to_string())?;
        if symbol < 256 {
            output.push(symbol as u8);
        } else if symbol == 256 {
            return Ok(());
        } else {
            let index = (symbol - 257) as usize;
            if index >= FRAME_LENGTH_BASE.len() {
                return Err("invalid length symbol".to_string());
            }
            let length = FRAME_LENGTH_BASE[index]
                + reader
                    .read(FRAME_LENGTH_EXTRA[index])
                    .ok_or_else(|| "truncated length".to_string())? as usize;
            let distance_symbol = distances
                .decode(reader)
                .ok_or_else(|| "invalid distance code".to_string())?
                as usize;
            if distance_symbol >= FRAME_DIST_BASE.len() {
                return Err("invalid distance symbol".to_string());
            }
            let distance = FRAME_DIST_BASE[distance_symbol]
                + reader
                    .read(FRAME_DIST_EXTRA[distance_symbol])
                    .ok_or_else(|| "truncated distance".to_string())? as usize;
            if distance > output.len() {
                return Err("distance too far back".to_string());
            }
            let start = output.len() - distance;
            for i in 0..length {
                let byte = output[start + i];
                output.push(byte);
            }
        }
    }
}

fn frame_inflate_stored(reader: &mut FrameBitReader, output: &mut Vec<u8>) -> Result<(), String> {
    reader.align_byte();
    let header = reader
        .read(32)
        .ok_or_else(|| "truncated stored block".to_string())?;
    let length = (header & 0xffff) as usize;
    let complement = ((header >> 16) & 0xffff) as usize;
    if complement != (!length & 0xffff) {
        return Err("stored block complement mismatch".to_string());
    }
    let offset = reader.bit >> 3;
    if offset + length > reader.data.len() {
        return Err("truncated stored block".to_string());
    }
    output.extend_from_slice(&reader.data[offset..offset + length]);
    reader.skip_bits(length * 8);
    Ok(())
}

fn frame_inflate_fixed(reader: &mut FrameBitReader, output: &mut Vec<u8>) -> Result<(), String> {
    let mut literal_lengths = [0u8; 288];
    for (index, length) in literal_lengths.iter_mut().enumerate() {
        *length = match index {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let literals = FrameHuffman::new(&literal_lengths);
    let distances = FrameHuffman::new(&[5u8; 30]);
    frame_inflate_block(reader, output, &literals, &distances)
}

fn frame_inflate_dynamic(reader: &mut FrameBitReader, output: &mut Vec<u8>) -> Result<(), String> {
    let count = reader
        .read(5)
        .ok_or_else(|| "truncated dynamic header".to_string())? as usize
        + 257;
    let distances_count = reader
        .read(5)
        .ok_or_else(|| "truncated dynamic header".to_string())? as usize
        + 1;
    let code_lengths = reader
        .read(4)
        .ok_or_else(|| "truncated dynamic header".to_string())? as usize
        + 4;
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut lengths = vec![0u8; count + distances_count];
    for index in 0..code_lengths {
        lengths[ORDER[index]] = reader
            .read(3)
            .ok_or_else(|| "truncated code lengths".to_string())?
            as u8;
    }
    let huffman = FrameHuffman::new(&lengths[..19.min(lengths.len())]);
    let mut total = 0usize;
    while total < lengths.len() {
        let symbol = huffman
            .decode(reader)
            .ok_or_else(|| "invalid code-length code".to_string())?;
        match symbol {
            0..=15 => {
                lengths[total] = symbol as u8;
                total += 1;
            }
            16 => {
                let repeat = 3 + reader
                    .read(2)
                    .ok_or_else(|| "truncated repeat".to_string())?
                    as usize;
                let previous = lengths[total - 1];
                for _ in 0..repeat {
                    if total >= lengths.len() {
                        return Err("code-length repeat overflow".to_string());
                    }
                    lengths[total] = previous;
                    total += 1;
                }
            }
            17 => {
                let repeat = 3 + reader
                    .read(3)
                    .ok_or_else(|| "truncated repeat".to_string())?
                    as usize;
                for _ in 0..repeat {
                    if total >= lengths.len() {
                        return Err("code-length repeat overflow".to_string());
                    }
                    lengths[total] = 0;
                    total += 1;
                }
            }
            18 => {
                let repeat = 11
                    + reader
                        .read(7)
                        .ok_or_else(|| "truncated repeat".to_string())?
                        as usize;
                for _ in 0..repeat {
                    if total >= lengths.len() {
                        return Err("code-length repeat overflow".to_string());
                    }
                    lengths[total] = 0;
                    total += 1;
                }
            }
            _ => return Err("invalid code-length symbol".to_string()),
        }
    }
    let literals = FrameHuffman::new(&lengths[..count]);
    let distances_huffman = FrameHuffman::new(&lengths[count..]);
    frame_inflate_block(reader, output, &literals, &distances_huffman)
}

/// DEFLATE raw inflate with the TS `inflateRawSync(..., { maxOutputLength })` bound.
pub fn inflate_unified_frame(bytes: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    let mut reader = FrameBitReader::new(bytes);
    let mut output = Vec::new();
    let mut done = false;
    while !done {
        let header = reader
            .read(3)
            .ok_or_else(|| "truncated deflate stream".to_string())?;
        let final_block = header & 1 != 0;
        match (header >> 1) & 0b11 {
            0 => frame_inflate_stored(&mut reader, &mut output)?,
            1 => frame_inflate_fixed(&mut reader, &mut output)?,
            2 => frame_inflate_dynamic(&mut reader, &mut output)?,
            _ => return Err("reserved deflate block type".to_string()),
        }
        if output.len() > max_output {
            return Err("Unified frame decompression exceeds byte limit".to_string());
        }
        done = final_block;
    }
    Ok(output)
}

/// DEFLATE raw with stored blocks only (`deflateRawSync(..., { level: 1 })`
/// validates as valid DEFLATE; stored blocks are accepted by `inflateRawSync`).
pub fn deflate_unified_frame(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 5 * (data.len() / 65535 + 1) + 5);
    let mut offset = 0usize;
    if data.is_empty() {
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(!0u16).to_le_bytes());
        return out;
    }
    while offset < data.len() {
        let remaining = data.len() - offset;
        let len = remaining.min(65535);
        let is_last = offset + len >= data.len();
        out.push(if is_last { 1 } else { 0 });
        out.extend_from_slice(&(len as u16).to_le_bytes());
        out.extend_from_slice(&(!(len as u16)).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + len]);
        offset += len;
        if is_last {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Userinfo helpers (`q2Userinfo` + `ip` injection, `network-unified.ts`).

/// Parse a unified userinfo string and inject the connection address
/// (`info` in `network-unified.ts`): loopback reads `localhost`, IP and
/// IPX destinations read the address key.
pub fn parse_userinfo_with_ip(userinfo: &str, address: &NetworkAddress) -> Vec<(String, String)> {
    let mut values = q2_userinfo(userinfo);
    let ip = match address {
        NetworkAddress::Loopback { .. } => "localhost".to_string(),
        other => address_key(other, false),
    };
    if let Some((_, value)) = values.iter_mut().find(|(key, _)| key == "ip") {
        *value = ip;
    } else {
        values.push(("ip".to_string(), ip));
    }
    values
}

/// Serialize a userinfo table (`text` in `network-unified.ts`).
pub fn userinfo_text(values: &[(String, String)]) -> String {
    values
        .iter()
        .map(|(key, value)| format!("\\{key}\\{value}"))
        .collect()
}

/// Look up a key in a parsed userinfo table.
pub fn userinfo_get<'a>(values: &'a [(String, String)], key: &str) -> Option<&'a str> {
    values
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

// ---------------------------------------------------------------------------
// Unified application server host.

/// `UnifiedApplicationPlayer` (`network-unified.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedApplicationPlayer {
    pub client: ClientId,
    pub actor: ActorId,
    pub source_entity: u32,
}

/// `admit` result (`network-unified.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum UnifiedAdmission {
    Accepted { player: UnifiedApplicationPlayer },
    Rejected { reason: String },
}

/// A validated host command awaiting the authoritative simulation.
/// The TS `command` path ends in `simulation.playerCommand` (and
/// per-source `userinfo`/`colors` dispatch); until
/// `SharedSimulation` grows that seam the host validates, applies
/// userinfo-local commands (`name`/`color`) and outboxes the rest.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingCommand {
    pub player: UnifiedApplicationPlayer,
    pub name: String,
    pub args: Vec<String>,
}

fn valid_command_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' || first == '+' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-')
}

fn valid_command_args(args: &[String]) -> bool {
    args.len() <= 128
        && args
            .iter()
            .all(|arg| arg.len() <= 8192 && !arg.contains('\0'))
}

/// `createUnifiedApplicationServerHost` (`network-unified.ts`): the
/// simulation-independent host: player table, admission, userinfo,
/// command dispatch, input validation and frame projection.
pub struct UnifiedApplicationServerHost {
    max_clients: usize,
    mode: String,
    epoch: u32,
    owner: IdentityOwner,
    players: HashMap<u32, UnifiedApplicationPlayer>,
    userinfos: HashMap<u32, Vec<(String, String)>>,
    generations: HashMap<u32, u32>,
    pending: Vec<PendingCommand>,
    component_receiver: Option<ComponentCommandReceiver>,
}

impl UnifiedApplicationServerHost {
    /// Host construction: `max_clients` in 1..=256, `mode` one of
    /// `singleplayer`/`coop`/`deathmatch` (mirrors
    /// `UnifiedControl.offer` validation).
    pub fn new(
        owner: IdentityOwner,
        max_clients: usize,
        mode: impl Into<String>,
    ) -> Result<Self, String> {
        if !(1..=256).contains(&max_clients) {
            return Err("Invalid unified max clients".to_string());
        }
        let mode = mode.into();
        if !["singleplayer", "coop", "deathmatch"].contains(&mode.as_str()) {
            return Err("Invalid unified mode".to_string());
        }
        Ok(Self {
            max_clients,
            mode,
            epoch: 1,
            owner,
            players: HashMap::new(),
            userinfos: HashMap::new(),
            generations: HashMap::new(),
            pending: Vec::new(),
            component_receiver: None,
        })
    }

    pub fn max_clients(&self) -> usize {
        self.max_clients
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    pub fn set_epoch(&mut self, epoch: u32) {
        self.epoch = epoch;
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    pub fn players(&self) -> Vec<UnifiedApplicationPlayer> {
        self.players.values().cloned().collect()
    }

    pub fn userinfo_map(
        &self,
        player: &UnifiedApplicationPlayer,
    ) -> Option<&Vec<(String, String)>> {
        self.userinfos.get(&player.client.slot())
    }

    /// Register the component command sink
    /// (`UnifiedApplicationServerHost.componentCommand` in `network-unified.ts`).
    /// Replaces the unconditional reject with a routed call.
    pub fn register_component_receiver(&mut self, receiver: ComponentCommandReceiver) {
        self.component_receiver = Some(receiver);
    }

    /// Convenience registration for a closure.
    pub fn register_component_receiver_fn<F>(&mut self, receiver: F)
    where
        F: Fn(&UnifiedApplicationPlayer, &str, u64, &[String]) -> Result<bool, String>
            + Send
            + Sync
            + 'static,
    {
        self.component_receiver = Some(std::sync::Arc::new(receiver));
    }

    /// `componentCommand` (`network-unified.ts`): dispatch to the
    /// registered receiver. Missing receiver errors as in TS.
    pub fn component_command(
        &self,
        player: &UnifiedApplicationPlayer,
        owner: &str,
        generation: u64,
        args: &[String],
    ) -> Result<bool, String> {
        self.require_player(player)?;
        let Some(receiver) = &self.component_receiver else {
            return Err("No component command receiver".to_string());
        };
        receiver(player, owner, generation, args)
    }

    /// `requirePlayer` (`network-unified.ts`).
    pub fn require_player(&self, player: &UnifiedApplicationPlayer) -> Result<(), String> {
        let current = self
            .players
            .get(&player.client.slot())
            .ok_or_else(|| "Unified client belongs to a retired source player".to_string())?;
        if current.client != player.client || !current.actor.equals(&player.actor) {
            return Err("Unified client belongs to a retired source player".to_string());
        }
        Ok(())
    }

    /// `admit` (`network-unified.ts`): allocate the first free slot,
    /// mint client/actor identities, install the player. Q3 private
    /// client reservation (`sv_privateClients`/`sv_privatePassword`)
    /// and Q2 `players.connect` policy need their source seams; the
    /// slot/full policy here matches the TS loop for the remaining
    /// families.
    pub fn admit(&mut self, address: &NetworkAddress, userinfo: &str) -> UnifiedAdmission {
        let values = parse_userinfo_with_ip(userinfo, address);
        let mut slot = 0usize;
        while slot < self.max_clients && self.players.contains_key(&(slot as u32)) {
            slot += 1;
        }
        if slot >= self.max_clients {
            return UnifiedAdmission::Rejected {
                reason: "Server is full".to_string(),
            };
        }
        let slot_u32 = slot as u32;
        let generation = self.generations.get(&slot_u32).copied().unwrap_or(0) + 1;
        self.generations.insert(slot_u32, generation);
        let client = self.owner.client(slot_u32, generation);
        let actor = self.owner.actor(slot_u32, generation);
        let player = UnifiedApplicationPlayer {
            client,
            actor,
            source_entity: slot_u32 + 1,
        };
        self.players.insert(slot_u32, player.clone());
        self.userinfos.insert(slot_u32, values);
        UnifiedAdmission::Accepted { player }
    }

    /// `carriedPlayer` (`network-unified.ts`): re-resolve a carried
    /// client after a world change. Without the simulation actor
    /// table the host resolves against its own player table.
    pub fn carried_player(
        &mut self,
        client: &ClientId,
    ) -> Result<UnifiedApplicationPlayer, String> {
        let player = self
            .players
            .get(&client.slot())
            .ok_or_else(|| "Unified carried client has no source player".to_string())?;
        if player.client != *client {
            return Err("Unified carried client has no source player".to_string());
        }
        Ok(player.clone())
    }

    /// `disconnect` (`network-unified.ts`): retire the source player
    /// and the session client. The simulation/session cleanup seam is
    /// absent in Rust; the host table is the cleanup it owns.
    pub fn disconnect(&mut self, player: &UnifiedApplicationPlayer) -> Result<(), String> {
        self.require_player(player)?;
        self.players.remove(&player.client.slot());
        self.userinfos.remove(&player.client.slot());
        Ok(())
    }

    /// `userinfo` (`network-unified.ts`): replace the stored table,
    /// retaining the admitted `ip` (peer address).
    pub fn userinfo(
        &mut self,
        player: &UnifiedApplicationPlayer,
        value: &str,
    ) -> Result<(), String> {
        self.require_player(player)?;
        let ip = self
            .userinfos
            .get(&player.client.slot())
            .and_then(|values| userinfo_get(values, "ip"))
            .unwrap_or("")
            .to_string();
        let mut values = q2_userinfo(value);
        if !values.iter().any(|(key, _)| key == "ip") {
            values.push(("ip".to_string(), ip));
        }
        self.userinfos.insert(player.client.slot(), values);
        Ok(())
    }

    /// `command` (`network-unified.ts`): `name`/`color` update the
    /// stored userinfo locally; everything else is validated and
    /// outboxed for the simulation seam.
    pub fn command(
        &mut self,
        player: &UnifiedApplicationPlayer,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        self.require_player(player)?;
        if name.is_empty() || !valid_command_name(name) || !valid_command_args(args) {
            return Err("invalid unified command".to_string());
        }
        if name == "name" {
            let mut values = self
                .userinfos
                .get(&player.client.slot())
                .cloned()
                .unwrap_or_default();
            let next = args
                .first()
                .map(|value| value.as_str())
                .unwrap_or("unconnected");
            let truncated: String = next.chars().take(15).collect();
            if let Some((_, value)) = values.iter_mut().find(|(key, _)| key == "name") {
                *value = truncated;
            } else {
                values.push(("name".to_string(), truncated));
            }
            self.userinfos.insert(player.client.slot(), values);
            return Ok(());
        }
        if name == "color" {
            let first = args.first().map(|value| value.as_str()).unwrap_or("0");
            let second = args.get(1).map(|value| value.as_str()).unwrap_or(first);
            let mut values = self
                .userinfos
                .get(&player.client.slot())
                .cloned()
                .unwrap_or_default();
            for (key, value) in [("color_top", first), ("color_bottom", second)] {
                if let Some((_, slot)) = values.iter_mut().find(|(k, _)| k == key) {
                    *slot = value.to_string();
                } else {
                    values.push((key.to_string(), value.to_string()));
                }
            }
            self.userinfos.insert(player.client.slot(), values);
            return Ok(());
        }
        self.pending.push(PendingCommand {
            player: player.clone(),
            name: name.to_string(),
            args: args.to_vec(),
        });
        Ok(())
    }

    /// Drain commands awaiting the simulation seam.
    pub fn take_pending_commands(&mut self) -> Vec<PendingCommand> {
        std::mem::take(&mut self.pending)
    }

    /// `input` (`network-unified.ts`): validate the sequence and the
    /// movement bounds, then stamp a remote-client actor command.
    pub fn input(
        &self,
        player: &UnifiedApplicationPlayer,
        sequence: f64,
        command: UserCommand,
        arsenal: Option<ArsenalIntent>,
    ) -> Result<ActorCommand, String> {
        self.require_player(player)?;
        if !crate::network_unified::input_sequence_valid(sequence) {
            return Err("Invalid unified input sequence".to_string());
        }
        if !crate::network_unified::command_in_bounds(&command) {
            return Err("Unified command movement outside provider bounds".to_string());
        }
        Ok(ActorCommand {
            actor: player.actor.clone(),
            source: CommandSource::RemoteClient {
                client: player.client.clone(),
            },
            sequence,
            angle_space: Some(ActorCommandAngleSpace::Absolute),
            command,
            arsenal,
        })
    }

    /// Whether a `UserCommand` family matches the simulation runtime
    /// family (`movementPlayer` kind parity with
    /// `network-unified.ts` `input`).
    fn command_matches_runtime(simulation: &SharedSimulation, command: &UserCommand) -> bool {
        match command.kind() {
            "q1-netquake" | "q1-quakeworld" => {
                matches!(
                    simulation.runtime.kind,
                    SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec
                )
            }
            "q2-classic" => matches!(
                simulation.runtime.kind,
                SourceRuntimeKind::Q2
                    | SourceRuntimeKind::Q2NativeClassic
                    | SourceRuntimeKind::Q2NativeRerelease
            ),
            "q2-rerelease" => {
                matches!(
                    simulation.runtime.kind,
                    SourceRuntimeKind::Q2NativeRerelease
                ) || (simulation.runtime.kind == SourceRuntimeKind::Q2
                    && simulation.runtime.edition == "rerelease")
            }
            "q3" => matches!(
                simulation.runtime.kind,
                SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
            ),
            _ => false,
        }
    }

    /// `admit` bound to the authoritative simulation
    /// (`network-unified.ts` `admit` via `simulation.admitPlayer`): the
    /// first slot free in both the host table and the simulation
    /// record table wins, the client is minted by the host owner, and
    /// the actor comes from the simulation admission. Simulation
    /// refusal is reported as a rejection; no slot is consumed.
    pub fn admit_with_simulation(
        &mut self,
        simulation: &mut SharedSimulation,
        address: &NetworkAddress,
        userinfo: &str,
    ) -> UnifiedAdmission {
        let values = parse_userinfo_with_ip(userinfo, address);
        let mut slot = 0usize;
        while slot < self.max_clients
            && (self.players.contains_key(&(slot as u32))
                || simulation.client_record(slot as u32).is_some())
        {
            slot += 1;
        }
        if slot >= self.max_clients {
            return UnifiedAdmission::Rejected {
                reason: "Server is full".to_string(),
            };
        }
        let slot_u32 = slot as u32;
        let generation = self.generations.get(&slot_u32).copied().unwrap_or(0) + 1;
        self.generations.insert(slot_u32, generation);
        let client = self.owner.client(slot_u32, generation);
        let text = userinfo_text(&values);
        match simulation.admit_player(&client, Some(&text)) {
            Ok(admission) => {
                let player = UnifiedApplicationPlayer {
                    client,
                    actor: admission.actor,
                    source_entity: slot_u32 + 1,
                };
                self.players.insert(slot_u32, player.clone());
                self.userinfos.insert(slot_u32, values);
                UnifiedAdmission::Accepted { player }
            }
            Err(reason) => UnifiedAdmission::Rejected { reason },
        }
    }

    /// `disconnect` bound to the authoritative simulation
    /// (`network-unified.ts` `disconnect` via
    /// `simulation.disconnectPlayer`): the simulation retires the
    /// actor and records; the host tables follow even when the
    /// simulation reports an error.
    pub fn disconnect_with_simulation(
        &mut self,
        simulation: &mut SharedSimulation,
        player: &UnifiedApplicationPlayer,
    ) -> Result<(), String> {
        self.require_player(player)?;
        let result = simulation.disconnect_player(&player.actor);
        self.players.remove(&player.client.slot());
        self.userinfos.remove(&player.client.slot());
        result
    }

    /// `userinfo` bound to the authoritative simulation (`update` in
    /// `network-unified.ts`): the host table keeps the admitted `ip`,
    /// and the serialized table lands in the simulation record through
    /// `playerCommand("userinfo")`.
    pub fn userinfo_with_simulation(
        &mut self,
        simulation: &mut SharedSimulation,
        player: &UnifiedApplicationPlayer,
        value: &str,
    ) -> Result<(), String> {
        self.userinfo(player, value)?;
        let values = self
            .userinfos
            .get(&player.client.slot())
            .cloned()
            .unwrap_or_default();
        let text = userinfo_text(&values);
        simulation.player_command(&player.actor, "userinfo", &[text])
    }

    /// `command` bound to the authoritative simulation
    /// (`network-unified.ts` `command` via `simulation.playerCommand`):
    /// `name`/`color` update both the host table and the simulation
    /// record; everything else dispatches directly without the
    /// `pending` outbox.
    pub fn command_with_simulation(
        &mut self,
        simulation: &mut SharedSimulation,
        player: &UnifiedApplicationPlayer,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        self.require_player(player)?;
        if name.is_empty() || !valid_command_name(name) || !valid_command_args(args) {
            return Err("invalid unified command".to_string());
        }
        if name == "name" || name == "color" {
            // Host-table legs update the mirror; the simulation record
            // is the authoritative copy.
            let table_result = self.command(player, name, args);
            // `command` for these names never outboxes, so the drain
            // stays empty; force the record side regardless of the
            // mirror result path.
            let _ = self.take_pending_commands();
            table_result.as_ref()?;
        }
        simulation.player_command(&player.actor, name, args)
    }

    /// `input` bound to the authoritative simulation: the admitted
    /// player must hold a live simulation record whose movement family
    /// matches the submitted command (`Unified command does not match
    /// selected movement`).
    pub fn input_with_simulation(
        &self,
        simulation: &SharedSimulation,
        player: &UnifiedApplicationPlayer,
        sequence: f64,
        command: UserCommand,
        arsenal: Option<ArsenalIntent>,
    ) -> Result<ActorCommand, String> {
        self.require_player(player)?;
        if !Self::command_matches_runtime(simulation, &command) {
            return Err("Unified command does not match selected movement".to_string());
        }
        match simulation.client_record(player.client.slot()) {
            Some(record) if record.actor.equals(&player.actor) => {}
            _ => return Err("Unified command does not match selected movement".to_string()),
        }
        self.input(player, sequence, command, arsenal)
    }

    /// `resources` (`network-unified.ts`): resolve permitted sound
    /// events through the declared-content lookup and dedupe by
    /// resource id.
    pub fn resources(
        &self,
        player: &UnifiedApplicationPlayer,
        events: &[SimulationEvent],
        resolve: &dyn Fn(&str) -> Option<UnifiedResourceKey>,
    ) -> Result<Vec<UnifiedResourceKey>, String> {
        self.require_player(player)?;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for event in events {
            if !event_permitted(&player.client, event) {
                continue;
            }
            let SimulationEventPayload::Sound { resource, .. } = &event.payload else {
                continue;
            };
            let key = resolve(resource)
                .ok_or_else(|| "Unified sound has no declared content resource".to_string())?;
            let id = resource_id(&key)?;
            if seen.insert(id) {
                out.push(key);
            }
        }
        Ok(out)
    }

    /// `presentationEvents` (`network-unified.ts`).
    pub fn presentation_events(
        &self,
        player: &UnifiedApplicationPlayer,
        events: &[SimulationPresentation],
    ) -> Vec<SimulationPresentation> {
        redact_presentation_events(&player.actor, &player.client, events)
    }

    /// `initialPresentation` (`network-unified.ts`): the persistent
    /// presentation events for a freshly admitted player.
    pub fn initial_presentation(
        &self,
        player: &UnifiedApplicationPlayer,
        persistent: &[SimulationPresentation],
    ) -> Vec<SimulationPresentation> {
        self.presentation_events(player, persistent)
    }

    /// `frame` (`network-unified.ts`): the per-player frame with
    /// audience-filtered events and redacted presentations.
    pub fn frame(
        &self,
        player: &UnifiedApplicationPlayer,
        acknowledged_input: f64,
        frame: u64,
        output_events: &[SimulationEvent],
        presentations: &[SimulationPresentation],
    ) -> Result<UnifiedPresentationFrame, String> {
        self.require_player(player)?;
        Ok(assemble_frame(
            &player.actor,
            &player.client,
            self.epoch,
            acknowledged_input,
            frame,
            output_events,
            presentations,
        ))
    }

    /// `frame` models leg (`network-unified.ts`): per-viewer
    /// foreign view-weapon projection.
    /// `UnifiedPresentationFrame.models` in TS comes from
    /// `unifiedModelPresentations(player.actor,
    /// simulation.presentations())`; the model rows are
    /// caller-supplied here (the wire types live in
    /// `quake-persistence`), and the host projects them through
    /// [`unified_model_presentations`].
    pub fn frame_models(
        &self,
        player: &UnifiedApplicationPlayer,
        models: &[UnifiedModelPresentation],
    ) -> Result<Vec<UnifiedModelPresentation>, String> {
        self.require_player(player)?;
        Ok(unified_model_presentations(&player.actor, models))
    }

    /// `changeWorld` host replacement: carry every admitted player
    /// into the new host table. Returns the peers to re-offer; the
    /// caller (server network) re-offers them.
    pub fn carry_into(
        &mut self,
        previous: &UnifiedApplicationServerHost,
    ) -> Vec<UnifiedApplicationPlayer> {
        let mut carried = Vec::new();
        for player in previous.players.values() {
            let next = UnifiedApplicationPlayer {
                client: player.client.clone(),
                actor: player.actor.clone(),
                source_entity: player.source_entity,
            };
            self.players.insert(player.client.slot(), next.clone());
            if let Some(values) = previous.userinfos.get(&player.client.slot()) {
                self.userinfos.insert(player.client.slot(), values.clone());
            }
            carried.push(next);
        }
        carried
    }
}

/// `unifiedModelPresentations` (`network-unified.ts`): foreign view
/// records carry held-model identity without exposing or loading a
/// first-person model. A record that is not a view weapon, or that
/// belongs to the viewer, passes through unchanged; a foreign view
/// weapon collapses to a hidden zero-transform row that keeps the
/// held-model identity (`render_owner`, `weapon_item`,
/// `held_weapon`) and the firing skeleton (`weapon`, firing clock)
/// with pose/animation zeroed. Every other optional wire field is
/// dropped, matching the TS object literal exactly.
///
/// The wire actor is compared by saved slot/generation: the
/// session `ActorId` token is host-bound and has no wire shape.
pub fn unified_model_presentations(
    viewer: &ActorId,
    models: &[UnifiedModelPresentation],
) -> Vec<UnifiedModelPresentation> {
    models
        .iter()
        .map(|source| {
            if !source.view_weapon
                || (source.actor.slot == viewer.slot() as i64
                    && source.actor.generation == viewer.generation() as i64)
            {
                return source.clone();
            }
            let q3_weapon = source
                .q3_weapon
                .as_ref()
                .map(|weapon| UnifiedModelQ3Weapon {
                    time_milliseconds: weapon.time_milliseconds,
                    torso_animation: 0,
                    last_fire_milliseconds: weapon.last_fire_milliseconds,
                    firing: weapon.firing,
                    horizontal_speed: 0.0,
                    bob_cycle: 0.0,
                    weapon: weapon.weapon,
                });
            UnifiedModelPresentation {
                actor: source.actor.clone(),
                content: source.content.clone(),
                family: source.family.clone(),
                path: source.path.clone(),
                frame: 0,
                old_frame: 0,
                skin: 0,
                effects: 0,
                render_flags: 0,
                origin: (0.0, 0.0, 0.0),
                angles: (0.0, 0.0, 0.0),
                scale: 1.0,
                visible: false,
                view_weapon: true,
                replaces_body: false,
                render_owner: source.render_owner,
                held_weapon: source.held_weapon.clone(),
                native_held_weapon: false,
                weapon_item: source.weapon_item.clone(),
                flare: None,
                back_lerp: None,
                skin_path: None,
                indexed_skin: None,
                player_colors: None,
                previous_origin: None,
                model_beam: None,
                shader_beam: None,
                model_attachments: None,
                model_anchor: None,
                q3_grapple_cable: None,
                alpha: None,
                q3_weapon,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Wire codecs. Ports of `unified-control.ts` encode/decode pairs.
// Control/input/handshake use the TS checkpoint-value envelope
// (`qts-control`/`qts-input`/`qts-connect`, version 1, via
// `encode_checkpoint_value`/`SaveReader`, same as the frame leg above).

/// Wire schema for unified inputs (`encodeUnifiedInputs`).
pub const UNIFIED_INPUT_SCHEMA: &str = "qts-input";
/// Wire version for unified inputs.
pub const UNIFIED_INPUT_VERSION: i64 = 1;
/// Inputs byte limit (`reader(..., 65536)`).
pub const UNIFIED_INPUT_MAX_BYTES: usize = 65536;

/// Wire schema for unified handshakes (`encodeUnifiedHandshake`).
pub const UNIFIED_CONNECT_SCHEMA: &str = "qts-connect";
/// Wire version for unified handshakes.
pub const UNIFIED_CONNECT_VERSION: i64 = 1;
/// Handshake byte limit (`reader(..., 512)`).
pub const UNIFIED_CONNECT_MAX_BYTES: usize = 512;

/// `Number.MAX_SAFE_INTEGER` (`unified-control.ts`): the `SaveReader::integer(0)`
/// bound for actor `generation` and `sourceEntity`, and the
/// `bounded(..., 0, Number.MAX_SAFE_INTEGER)` bound for the component-command
/// `generation`. Values above it fail on read; within it, values are
/// preserved exactly as `u64`.
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

fn bounded_string(value: &Value, maximum: usize) -> Result<String, String> {
    let text = value.as_str().ok_or("invalid protocol string")?;
    if text.len() > maximum || text.contains('\0') {
        return Err("invalid protocol string".to_string());
    }
    Ok(text.to_string())
}

fn bounded_u32(value: &Value, minimum: u64, maximum: u64) -> Result<u32, String> {
    let number = value.as_u64().ok_or("invalid protocol number")?;
    if !(minimum..=maximum).contains(&number) {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(number as u32)
}

fn bounded_u64(value: &Value, minimum: u64, maximum: u64) -> Result<u64, String> {
    let number = value.as_u64().ok_or("invalid protocol number")?;
    if !(minimum..=maximum).contains(&number) {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(number)
}

fn finite_f64(value: &Value) -> Result<f64, String> {
    let number = value.as_f64().ok_or("invalid protocol number")?;
    if !number.is_finite() {
        return Err("invalid protocol number".to_string());
    }
    Ok(number)
}

fn bounded_int(value: &Value, minimum: i64, maximum: i64) -> Result<i64, String> {
    let number = finite_f64(value)?;
    if number.fract() != 0.0 || number < minimum as f64 || number > maximum as f64 {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(number as i64)
}

fn string_list(value: &Value, maximum: usize) -> Result<Vec<String>, String> {
    let items = value.as_array().ok_or("invalid protocol list")?;
    if items.len() > maximum {
        return Err("invalid protocol list".to_string());
    }
    items
        .iter()
        .map(|item| bounded_string(item, 8192))
        .collect()
}

fn valid_token(value: &str) -> Result<String, String> {
    unified_token(value).map_err(|_| "invalid connection token".to_string())
}

fn valid_digest(value: &str) -> Result<String, String> {
    if quake_contracts::content::is_content_digest(value) {
        Ok(value.to_string())
    } else {
        Err("invalid content digest".to_string())
    }
}

/// `CanonicalValue` conversion for the offer digest re-derivation
/// (`compositionIdentity` in `src/network/common/session.ts`): JSON
/// numbers read as doubles, records sort by key in `canonical`.
fn canonical_value(value: &Value) -> Result<quake_network::session::CanonicalValue, String> {
    use quake_network::session::CanonicalValue;
    Ok(match value {
        Value::Null => CanonicalValue::Null,
        Value::Bool(flag) => CanonicalValue::Bool(*flag),
        Value::Number(number) => CanonicalValue::Number(
            number
                .as_f64()
                .ok_or_else(|| "Composition identity contains a non-finite number".to_string())?,
        ),
        Value::String(text) => CanonicalValue::Text(text.clone()),
        Value::Array(items) => CanonicalValue::Array(
            items
                .iter()
                .map(canonical_value)
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(fields) => {
            let mut map = std::collections::BTreeMap::new();
            for (key, field) in fields {
                map.insert(key.clone(), canonical_value(field)?);
            }
            CanonicalValue::Record(map)
        }
    })
}

/// Re-derived offer digest (`compositionIdentity` in
/// `src/network/common/session.ts`): SHA-256 over the canonical text
/// of the wire composition, wrapped as a content digest.
fn offer_composition_digest(value: &Value) -> Result<String, String> {
    let canonical = quake_network::session::canonical(&canonical_value(value)?)
        .map_err(|error| error.to_string())?;
    Ok(quake_contracts::content::create_content_digest(
        &quake_foundation::sha256_hex(canonical.as_bytes()),
    ))
}

/// Validate the `sidecars` leg of an offered composition
/// (`readSidecars` in `unified-content.ts`): content ids, normalized
/// forward-slash paths, optional resource keys, no repeated
/// `content/path` rows. Returns `Err` on any malformed row.
fn validate_offer_sidecars(sidecars: &SaveReader<'_>) -> Result<(), String> {
    let entries = sidecars
        .raw()
        .and_then(|value| value.as_array())
        .ok_or_else(|| "invalid unified sidecars".to_string())?;
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let entry = SaveReader::new(entry);
        let content = entry
            .field("content")
            .map_err(|error: SaveFormatError| error.message.clone())?
            .string()
            .map_err(|error: SaveFormatError| error.message.clone())?;
        if !quake_contracts::content::is_content_id(&content) {
            return Err("invalid unified sidecar".to_string());
        }
        let path = entry
            .field("path")
            .map_err(|error: SaveFormatError| error.message.clone())?
            .string()
            .map_err(|error: SaveFormatError| error.message.clone())?;
        if quake_content::paths::normalize_resource_path(&path)
            .map_err(|error| error.to_string())?
            != path
        {
            return Err("invalid unified sidecar".to_string());
        }
        let resource = entry
            .field("resource")
            .map_err(|error: SaveFormatError| error.message.clone())?;
        match resource.raw() {
            None | Some(Value::Null) => {}
            Some(item) => {
                resource_from_json(item)?;
            }
        }
        if !seen.insert(format!("{content}/{path}")) {
            return Err("Repeated unified map sidecar".to_string());
        }
    }
    Ok(())
}

/// Offer `composition` field (`UnifiedControl.offer` in
/// `unified-control.ts`, decoded through `readUnifiedComposition` in
/// `unified-content.ts`): Rust encodes the digest string under the
/// `composition` key, which decodes as-is (Rust-to-Rust wire). A
/// TS-produced full `CompositionIdentity` object decodes through the
/// typed recipe codec: literal `schemaVersion`/`snapshotSchema`,
/// empty `actorConfigurations`, the recipe leg via
/// `read_executable_recipe`, the `sidecars` leg validated, and the
/// stored digest required to match the re-derived composition digest.
/// The Rust control type carries only the digest; see the doc on
/// [`encode_control`].
fn offer_composition(value: &Value) -> Result<String, String> {
    match value {
        Value::Object(_) => offer_composition_identity(value),
        other => valid_digest(&bounded_string(other, 128)?),
    }
}

/// Full `CompositionIdentity` validation for the offer leg
/// (`readUnifiedComposition` in `unified-content.ts`): the inner
/// composition is checked field by field and the stored digest must
/// equal the digest derived from the wire composition itself.
fn offer_composition_identity(value: &Value) -> Result<String, String> {
    let reader = SaveReader::with_path(value, "unified.composition");
    let digest = valid_digest(
        &reader
            .field("digest")
            .map_err(|error: SaveFormatError| error.message.clone())?
            .string()
            .map_err(|error: SaveFormatError| error.message.clone())?,
    )?;
    let composition = reader
        .field("composition")
        .map_err(|error: SaveFormatError| error.message.clone())?;
    composition
        .field("schemaVersion")
        .map_err(|error: SaveFormatError| error.message.clone())?
        .literal_i64(1)
        .map_err(|error: SaveFormatError| error.message.clone())?;
    composition
        .field("snapshotSchema")
        .map_err(|error: SaveFormatError| error.message.clone())?
        .literal_string("qts:snapshot-v10")
        .map_err(|error: SaveFormatError| error.message.clone())?;
    let configurations = composition
        .field("actorConfigurations")
        .map_err(|error: SaveFormatError| error.message.clone())?;
    let entries = configurations
        .raw()
        .and_then(|value| value.as_array())
        .ok_or_else(|| "invalid unified actor configurations".to_string())?;
    if !entries.is_empty() {
        return Err("actor configurations are negotiated by frame".to_string());
    }
    let recipe = composition
        .field("recipe")
        .map_err(|error: SaveFormatError| error.message.clone())?;
    quake_persistence::recipe::read_executable_recipe(&recipe)
        .map_err(|error: SaveFormatError| error.message.clone())?;
    let sidecars = composition
        .field("sidecars")
        .map_err(|error: SaveFormatError| error.message.clone())?;
    validate_offer_sidecars(&sidecars)?;
    let wire = composition
        .raw()
        .ok_or_else(|| "expected a unified composition".to_string())?;
    if offer_composition_digest(wire)? != digest {
        return Err("noncanonical or mismatched unified composition".to_string());
    }
    Ok(digest)
}

fn kind_of(map: &serde_json::Map<String, Value>) -> Result<String, String> {
    bounded_string(map.get("kind").ok_or("missing control kind")?, 32)
}

/// `UnifiedControl` (`unified-control.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum UnifiedControl {
    Offer {
        epoch: u32,
        digest: String,
        mode: String,
        max_clients: u32,
    },
    Ready {
        epoch: u32,
        composition: String,
        userinfo: String,
    },
    Admitted {
        epoch: u32,
        client_slot: u32,
        client_generation: u64,
        actor_slot: u32,
        actor_generation: u64,
        source_entity: u64,
    },
    Resources {
        epoch: u32,
        resources: Vec<UnifiedResourceKey>,
    },
    ComponentCommand {
        epoch: u32,
        owner: String,
        generation: u64,
        args: Vec<String>,
    },
    Command {
        epoch: u32,
        name: String,
        args: Vec<String>,
    },
    Userinfo {
        epoch: u32,
        value: String,
    },
    Disconnect {
        reason: String,
    },
}

fn resource_json(key: &UnifiedResourceKey) -> Value {
    json!({
        "content": key.content,
        "path": key.path,
        "digest": key.digest,
        "byteLength": key.byte_length,
    })
}

fn resource_from_json(value: &Value) -> Result<UnifiedResourceKey, String> {
    let map = value.as_object().ok_or("invalid resource member")?;
    let content = bounded_string(map.get("content").ok_or("invalid resource member")?, 8192)?;
    let path = bounded_string(map.get("path").ok_or("invalid resource member")?, 1024)?;
    let digest = bounded_string(map.get("digest").ok_or("invalid resource member")?, 128)?;
    let byte_length = bounded_int(
        map.get("byteLength").ok_or("invalid resource member")?,
        0,
        2_147_483_647,
    )?;
    crate::network_unified::resource_key(content, path, digest, byte_length)
        .map_err(|_| "invalid resource member".to_string())
}

/// `encodeUnifiedControl` (`unified-control.ts`): the `qts-control`
/// checkpoint envelope (schema `qts-control`, version 1) around the
/// control value, with the offer digest under the `composition` key.
/// The hosts `UnifiedControl::Offer` carries only the digest, so the
/// full `CompositionIdentity` cannot be emitted from this codec; the
/// full-composition wire form is accepted on decode
/// ([`offer_composition`]) and is produced by `sim_host_unified`'s
/// composition codec. Carrying the composition here requires the
/// offer variant to hold the `CompositionIdentity`, which
/// `remote_application`'s digest binding and the hosts tests fix.
pub fn encode_control(control: &UnifiedControl) -> Vec<u8> {
    let inner = match control {
        UnifiedControl::Offer {
            epoch,
            digest,
            mode,
            max_clients,
        } => json!({
            "kind": "offer", "epoch": epoch, "composition": digest, "mode": mode, "maxClients": max_clients,
        }),
        UnifiedControl::Ready {
            epoch,
            composition,
            userinfo,
        } => json!({
            "kind": "ready", "epoch": epoch, "composition": composition, "userinfo": userinfo,
        }),
        UnifiedControl::Admitted {
            epoch,
            client_slot,
            client_generation,
            actor_slot,
            actor_generation,
            source_entity,
        } => json!({
            "kind": "admitted", "epoch": epoch,
            "client": { "slot": client_slot, "generation": client_generation },
            "actor": { "slot": actor_slot, "generation": actor_generation },
            "sourceEntity": source_entity,
        }),
        UnifiedControl::Resources { epoch, resources } => json!({
            "kind": "resources", "epoch": epoch,
            "resources": resources.iter().map(resource_json).collect::<Vec<_>>(),
        }),
        UnifiedControl::ComponentCommand {
            epoch,
            owner,
            generation,
            args,
        } => json!({
            "kind": "component-command", "epoch": epoch, "owner": owner, "generation": generation, "args": args,
        }),
        UnifiedControl::Command { epoch, name, args } => json!({
            "kind": "command", "epoch": epoch, "name": name, "args": args,
        }),
        UnifiedControl::Userinfo { epoch, value } => json!({
            "kind": "userinfo", "epoch": epoch, "value": value,
        }),
        UnifiedControl::Disconnect { reason } => json!({
            "kind": "disconnect", "reason": reason,
        }),
    };
    let envelope = json!({
        "schema": UNIFIED_CONTROL_SCHEMA,
        "version": UNIFIED_CONTROL_VERSION,
        "value": inner,
    });
    encode_checkpoint_value(&envelope).unwrap_or_default()
}

/// `decodeUnifiedControl` (`unified-control.ts`): the TS
/// `qts-control` checkpoint envelope is validated first, then the
/// inner value is decoded with the same field bounds (strings,
/// epoch, command names, resource members) as the TS reader. The
/// `offer` leg accepts the Rust digest form and the TS full
/// `CompositionIdentity` object, validating the latter through
/// `readUnifiedComposition` ([`offer_composition`]).
pub fn decode_control(bytes: &[u8]) -> Result<UnifiedControl, String> {
    if bytes.len() > UNIFIED_CONTROL_MAX_BYTES {
        return Err("control exceeds protocol limit".to_string());
    }
    let envelope = decode_checkpoint_value(bytes).map_err(|error| error.message.clone())?;
    let reader = SaveReader::with_path(&envelope, "qts-control");
    reader
        .field("schema")
        .map_err(|error| error.message.clone())?
        .literal_string(UNIFIED_CONTROL_SCHEMA)
        .map_err(|error| error.message.clone())?;
    reader
        .field("version")
        .map_err(|error| error.message.clone())?
        .literal_i64(UNIFIED_CONTROL_VERSION)
        .map_err(|error| error.message.clone())?;
    let inner = reader
        .field("value")
        .map_err(|error| error.message.clone())?;
    let map = inner
        .raw()
        .and_then(|value| value.as_object().cloned())
        .ok_or_else(|| "invalid control payload".to_string())?;
    let kind = kind_of(&map)?;
    if kind == "disconnect" {
        return Ok(UnifiedControl::Disconnect {
            reason: bounded_string(map.get("reason").ok_or("invalid protocol string")?, 1024)?,
        });
    }
    let epoch = bounded_u32(
        map.get("epoch").ok_or("invalid protocol number")?,
        1,
        u32::MAX as u64,
    )?;
    match kind.as_str() {
        "offer" => Ok(UnifiedControl::Offer {
            epoch,
            digest: offer_composition(map.get("composition").ok_or("invalid content digest")?)?,
            mode: bounded_string(map.get("mode").ok_or("invalid protocol string")?, 32)?,
            max_clients: bounded_u32(
                map.get("maxClients").ok_or("invalid protocol number")?,
                1,
                256,
            )?,
        }),
        "ready" => Ok(UnifiedControl::Ready {
            epoch,
            composition: valid_digest(&bounded_string(
                map.get("composition").ok_or("invalid content digest")?,
                128,
            )?)?,
            userinfo: bounded_string(map.get("userinfo").ok_or("invalid protocol string")?, 8192)?,
        }),
        "admitted" => {
            let client = map
                .get("client")
                .and_then(|v| v.as_object())
                .ok_or("invalid actor reference")?;
            let actor = map
                .get("actor")
                .and_then(|v| v.as_object())
                .ok_or("invalid actor reference")?;
            Ok(UnifiedControl::Admitted {
                epoch,
                client_slot: bounded_u32(
                    client.get("slot").ok_or("invalid actor reference")?,
                    0,
                    1_048_575,
                )?,
                client_generation: bounded_u64(
                    client.get("generation").ok_or("invalid actor reference")?,
                    0,
                    MAX_SAFE_INTEGER,
                )?,
                actor_slot: bounded_u32(
                    actor.get("slot").ok_or("invalid actor reference")?,
                    0,
                    1_048_575,
                )?,
                actor_generation: bounded_u64(
                    actor.get("generation").ok_or("invalid actor reference")?,
                    0,
                    MAX_SAFE_INTEGER,
                )?,
                source_entity: bounded_u64(
                    map.get("sourceEntity").ok_or("invalid protocol number")?,
                    0,
                    MAX_SAFE_INTEGER,
                )?,
            })
        }
        "resources" => {
            let items = map
                .get("resources")
                .and_then(|v| v.as_array())
                .ok_or("invalid resource list")?;
            if items.len() > 32768 {
                return Err("too many resource declarations".to_string());
            }
            Ok(UnifiedControl::Resources {
                epoch,
                resources: items
                    .iter()
                    .map(resource_from_json)
                    .collect::<Result<_, _>>()?,
            })
        }
        "component-command" => {
            let args = string_list(map.get("args").ok_or("invalid component command")?, 128)?;
            if args.is_empty() {
                return Err("invalid component command".to_string());
            }
            Ok(UnifiedControl::ComponentCommand {
                epoch,
                owner: bounded_string(map.get("owner").ok_or("invalid component owner")?, 8192)?,
                generation: bounded_u64(
                    map.get("generation").ok_or("invalid protocol number")?,
                    0,
                    MAX_SAFE_INTEGER,
                )?,
                args,
            })
        }
        "command" => {
            let name = bounded_string(map.get("name").ok_or("invalid command")?, 128)?;
            let args = string_list(map.get("args").ok_or("invalid command")?, 128)?;
            if !valid_command_name(&name) {
                return Err("invalid command".to_string());
            }
            Ok(UnifiedControl::Command { epoch, name, args })
        }
        "userinfo" => Ok(UnifiedControl::Userinfo {
            epoch,
            value: bounded_string(map.get("value").ok_or("invalid protocol string")?, 8192)?,
        }),
        _ => Err("unknown unified control".to_string()),
    }
}

/// `UnifiedHandshake` (`unified-control.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedHandshake {
    Hello { nonce: String },
    Challenge { nonce: String, token: String },
    Connect { nonce: String, token: String },
}

/// `encodeUnifiedHandshake` (`unified-control.ts`): the `qts-connect`
/// checkpoint envelope (schema `qts-connect`, version 1) around the
/// handshake value.
pub fn encode_handshake(handshake: &UnifiedHandshake) -> Vec<u8> {
    let value = match handshake {
        UnifiedHandshake::Hello { nonce } => json!({"kind": "hello", "nonce": nonce}),
        UnifiedHandshake::Challenge { nonce, token } => {
            json!({"kind": "challenge", "nonce": nonce, "token": token})
        }
        UnifiedHandshake::Connect { nonce, token } => {
            json!({"kind": "connect", "nonce": nonce, "token": token})
        }
    };
    let envelope = json!({
        "schema": UNIFIED_CONNECT_SCHEMA,
        "version": UNIFIED_CONNECT_VERSION,
        "value": value,
    });
    encode_checkpoint_value(&envelope).unwrap_or_default()
}

/// `decodeUnifiedHandshake` (`unified-control.ts`): the TS
/// `qts-connect` checkpoint envelope is validated first, then the
/// inner value is decoded; malformed or foreign datagrams return
/// `None` (they never acquire storage).
pub fn decode_handshake(bytes: &[u8]) -> Option<UnifiedHandshake> {
    if bytes.len() > UNIFIED_CONNECT_MAX_BYTES {
        return None;
    }
    let envelope = decode_checkpoint_value(bytes).ok()?;
    let reader = SaveReader::with_path(&envelope, "qts-connect");
    reader
        .field("schema")
        .ok()?
        .literal_string(UNIFIED_CONNECT_SCHEMA)
        .ok()?;
    reader
        .field("version")
        .ok()?
        .literal_i64(UNIFIED_CONNECT_VERSION)
        .ok()?;
    let inner = reader.field("value").ok()?;
    let map = inner.raw()?.as_object().cloned()?;
    let kind = kind_of(&map).ok()?;
    let nonce = valid_token(&bounded_string(map.get("nonce")?, 32).ok()?).ok()?;
    match kind.as_str() {
        "hello" => Some(UnifiedHandshake::Hello { nonce }),
        "challenge" => Some(UnifiedHandshake::Challenge {
            nonce,
            token: valid_token(&bounded_string(map.get("token")?, 32).ok()?).ok()?,
        }),
        "connect" => Some(UnifiedHandshake::Connect {
            nonce,
            token: valid_token(&bounded_string(map.get("token")?, 32).ok()?).ok()?,
        }),
        _ => None,
    }
}

fn vec3_json(value: &quake_contracts::math::Vec3) -> Value {
    json!({"x": value.x, "y": value.y, "z": value.z})
}

fn vec3_from_json(value: &Value) -> Result<quake_contracts::math::Vec3, String> {
    let map = value.as_object().ok_or("invalid vector")?;
    Ok(quake_contracts::math::Vec3 {
        x: finite_f64(map.get("x").ok_or("invalid vector")?)? as f32,
        y: finite_f64(map.get("y").ok_or("invalid vector")?)? as f32,
        z: finite_f64(map.get("z").ok_or("invalid vector")?)? as f32,
    })
}

fn triple_json(value: &[i32; 3]) -> Value {
    json!([value[0], value[1], value[2]])
}

fn triple_from_json(value: &Value) -> Result<[i32; 3], String> {
    let items = value.as_array().ok_or("expected three command angles")?;
    if items.len() != 3 {
        return Err("expected three command angles".to_string());
    }
    let mut out = [0i32; 3];
    for (index, item) in items.iter().enumerate() {
        out[index] = bounded_int(item, i32::MIN as i64, i32::MAX as i64)? as i32;
    }
    Ok(out)
}

/// `UserCommand` wire shape (`unified-control.ts` `readCommand`).
pub fn encode_user_command(command: &UserCommand) -> Value {
    match command {
        UserCommand::Q3(value) => json!({
            "kind": "q3", "buttons": value.buttons, "serverTimeMilliseconds": value.server_time_milliseconds,
            "angleWords": triple_json(&value.angle_words), "weapon": value.weapon,
            "forwardMove": value.forward_move, "rightMove": value.right_move, "upMove": value.up_move,
        }),
        UserCommand::Q2Rerelease(value) => json!({
            "kind": "q2-rerelease", "buttons": value.buttons, "milliseconds": value.milliseconds,
            "angles": vec3_json(&value.angles), "forwardMove": value.forward_move,
            "sideMove": value.side_move, "serverFrame": value.server_frame,
        }),
        UserCommand::Q1Netquake(value) => json!({
            "kind": "q1-netquake", "buttons": value.buttons, "forwardMove": value.forward_move,
            "sideMove": value.side_move, "upMove": value.up_move, "impulse": value.impulse,
            "acknowledgedServerTimeSeconds": value.acknowledged_server_time_seconds,
            "viewAngles": vec3_json(&value.view_angles),
        }),
        UserCommand::Q1Quakeworld(value) => json!({
            "kind": "q1-quakeworld", "buttons": value.buttons, "forwardMove": value.forward_move,
            "sideMove": value.side_move, "upMove": value.up_move, "impulse": value.impulse,
            "milliseconds": value.milliseconds, "angles": vec3_json(&value.angles),
        }),
        UserCommand::Q2Classic(value) => json!({
            "kind": "q2-classic", "buttons": value.buttons, "forwardMove": value.forward_move,
            "sideMove": value.side_move, "upMove": value.up_move, "impulse": value.impulse,
            "milliseconds": value.milliseconds, "angleShorts": triple_json(&value.angle_shorts),
            "lightLevel": value.light_level,
        }),
    }
}

/// `readCommand` (`unified-control.ts`): decode with the provider
/// bounds; the result satisfies `unifiedCommandInBounds` by
/// construction.
pub fn decode_user_command(value: &Value) -> Result<UserCommand, String> {
    let map = value.as_object().ok_or("invalid user command")?;
    let field = |name: &str| {
        map.get(name)
            .ok_or_else(|| format!("missing command field {name}"))
    };
    let kind = bounded_string(field("kind")?, 16)?;
    let buttons = bounded_int(field("buttons")?, 0, u32::MAX as i64)? as f64;
    match kind.as_str() {
        "q3" => Ok(UserCommand::Q3(Q3UserCommand {
            buttons,
            server_time_milliseconds: bounded_int(
                field("serverTimeMilliseconds")?,
                0,
                2_147_483_647,
            )? as f64,
            angle_words: triple_from_json(field("angleWords")?)?,
            weapon: bounded_int(field("weapon")?, 0, 255)? as f64,
            forward_move: bounded_int(field("forwardMove")?, -128, 127)? as f64,
            right_move: bounded_int(field("rightMove")?, -128, 127)? as f64,
            up_move: bounded_int(field("upMove")?, -128, 127)? as f64,
        })),
        "q2-rerelease" => Ok(UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            buttons,
            milliseconds: bounded_int(field("milliseconds")?, 0, 255)? as f64,
            angles: vec3_from_json(field("angles")?)?,
            forward_move: finite_f64(field("forwardMove")?)?,
            side_move: finite_f64(field("sideMove")?)?,
            server_frame: bounded_int(field("serverFrame")?, -1, 2_147_483_647)? as f64,
        })),
        "q1-netquake" => Ok(UserCommand::Q1Netquake(Q1UserCommand {
            buttons,
            forward_move: bounded_int(field("forwardMove")?, -32768, 32767)? as f64,
            side_move: bounded_int(field("sideMove")?, -32768, 32767)? as f64,
            up_move: bounded_int(field("upMove")?, -32768, 32767)? as f64,
            impulse: bounded_int(field("impulse")?, 0, 255)? as f64,
            acknowledged_server_time_seconds: finite_f64(field("acknowledgedServerTimeSeconds")?)?,
            view_angles: vec3_from_json(field("viewAngles")?)?,
        })),
        "q1-quakeworld" => Ok(UserCommand::Q1Quakeworld(QwUserCommand {
            buttons,
            forward_move: bounded_int(field("forwardMove")?, -32768, 32767)? as f64,
            side_move: bounded_int(field("sideMove")?, -32768, 32767)? as f64,
            up_move: bounded_int(field("upMove")?, -32768, 32767)? as f64,
            impulse: bounded_int(field("impulse")?, 0, 255)? as f64,
            milliseconds: bounded_int(field("milliseconds")?, 0, 255)? as f64,
            angles: vec3_from_json(field("angles")?)?,
        })),
        "q2-classic" => Ok(UserCommand::Q2Classic(Q2UserCommand {
            buttons,
            forward_move: bounded_int(field("forwardMove")?, -32768, 32767)? as f64,
            side_move: bounded_int(field("sideMove")?, -32768, 32767)? as f64,
            up_move: bounded_int(field("upMove")?, -32768, 32767)? as f64,
            impulse: bounded_int(field("impulse")?, 0, 255)? as f64,
            milliseconds: bounded_int(field("milliseconds")?, 0, 255)? as f64,
            angle_shorts: triple_from_json(field("angleShorts")?)?,
            light_level: bounded_int(field("lightLevel")?, 0, 255)? as f64,
        })),
        _ => Err("unknown command kind".to_string()),
    }
}

fn arsenal_json(value: &ArsenalIntent) -> Value {
    match &value.impulse {
        Some(impulse) => json!({
            "provider": value.provider, "weapon": value.weapon, "useHoldable": value.use_holdable, "impulse": impulse,
        }),
        None => json!({
            "provider": value.provider, "weapon": value.weapon, "useHoldable": value.use_holdable,
        }),
    }
}

fn arsenal_from_json(value: &Value) -> Result<ArsenalIntent, String> {
    let map = value.as_object().ok_or("invalid arsenal intent")?;
    let provider = bounded_string(map.get("provider").ok_or("invalid arsenal intent")?, 8192)?;
    let weapon = match map.get("weapon") {
        None | Some(Value::Null) => None,
        Some(item) => Some(bounded_string(item, 8192)?),
    };
    let use_holdable = map
        .get("useHoldable")
        .and_then(|v| v.as_bool())
        .ok_or("invalid arsenal intent")?;
    let impulse = match map.get("impulse") {
        None => None,
        Some(item) => Some(bounded_int(item, 0, 255)? as f64),
    };
    Ok(ArsenalIntent {
        provider,
        weapon,
        use_holdable,
        impulse,
    })
}

/// `UnifiedInput` (`unified-control.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedInput {
    pub sequence: f64,
    pub command: UserCommand,
    pub arsenal: Option<ArsenalIntent>,
}

/// `UnifiedInputBatch` (`unified-control.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedInputBatch {
    pub epoch: u32,
    pub commands: Vec<UnifiedInput>,
}

/// `encodeUnifiedInputs` (`unified-control.ts`): the `qts-input`
/// checkpoint envelope (schema `qts-input`, version 1) around the
/// batch value.
pub fn encode_inputs(batch: &UnifiedInputBatch) -> Vec<u8> {
    let commands = batch
        .commands
        .iter()
        .map(|input| {
            let mut item = json!({
                "sequence": input.sequence,
                "command": encode_user_command(&input.command),
            });
            if let Some(arsenal) = &input.arsenal {
                item.as_object_mut()
                    .unwrap()
                    .insert("arsenal".to_string(), arsenal_json(arsenal));
            }
            item
        })
        .collect::<Vec<_>>();
    let envelope = json!({
        "schema": UNIFIED_INPUT_SCHEMA,
        "version": UNIFIED_INPUT_VERSION,
        "value": {"epoch": batch.epoch, "commands": commands},
    });
    encode_checkpoint_value(&envelope).unwrap_or_default()
}

/// `decodeUnifiedInputs` (`unified-control.ts`): the TS `qts-input`
/// checkpoint envelope is validated first, then the inner value is
/// decoded with the same field bounds as the TS reader.
pub fn decode_inputs(bytes: &[u8]) -> Result<UnifiedInputBatch, String> {
    if bytes.len() > UNIFIED_INPUT_MAX_BYTES {
        return Err("inputs exceed protocol limit".to_string());
    }
    let envelope = decode_checkpoint_value(bytes).map_err(|error| error.message.clone())?;
    let reader = SaveReader::with_path(&envelope, "qts-input");
    reader
        .field("schema")
        .map_err(|error| error.message.clone())?
        .literal_string(UNIFIED_INPUT_SCHEMA)
        .map_err(|error| error.message.clone())?;
    reader
        .field("version")
        .map_err(|error| error.message.clone())?
        .literal_i64(UNIFIED_INPUT_VERSION)
        .map_err(|error| error.message.clone())?;
    let inner = reader
        .field("value")
        .map_err(|error| error.message.clone())?;
    let map = inner
        .raw()
        .and_then(|value| value.as_object().cloned())
        .ok_or_else(|| "invalid input payload".to_string())?;
    let epoch = bounded_u32(
        map.get("epoch").ok_or("invalid protocol number")?,
        1,
        u32::MAX as u64,
    )?;
    let items = map
        .get("commands")
        .and_then(|v| v.as_array())
        .ok_or("too many input commands")?;
    if items.len() > 64 {
        return Err("too many input commands".to_string());
    }
    let mut commands = Vec::with_capacity(items.len());
    for item in items {
        let record = item.as_object().ok_or("invalid input command")?;
        let sequence = finite_f64(record.get("sequence").ok_or("invalid input sequence")?)?;
        if sequence < 0.0 || sequence.fract() != 0.0 {
            return Err("invalid input sequence".to_string());
        }
        let command = decode_user_command(record.get("command").ok_or("invalid user command")?)?;
        let arsenal = match record.get("arsenal") {
            None | Some(Value::Null) => None,
            Some(arsenal) => Some(arsenal_from_json(arsenal)?),
        };
        commands.push(UnifiedInput {
            sequence,
            command,
            arsenal,
        });
    }
    Ok(UnifiedInputBatch { epoch, commands })
}

/// Frame envelope carried on the unreliable lane: epoch, acknowledgement
/// and the admitted player binding. Authoritative `unified-frame-codec`
/// bytes: `encodeCheckpointValue` + DEFLATE raw (schema
/// `qts-unified-frame`, version 10) with TS limits.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedFramePayload {
    pub epoch: u32,
    pub acknowledged_input: f64,
    pub frame: u64,
    pub client_slot: u32,
    pub client_generation: u32,
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub source_entity: u32,
    pub event_count: usize,
    pub presentation_count: usize,
}

/// `frame_payload` from a host frame.
pub fn frame_payload(
    frame: &UnifiedPresentationFrame,
    player: &UnifiedApplicationPlayer,
) -> UnifiedFramePayload {
    UnifiedFramePayload {
        epoch: frame.epoch,
        acknowledged_input: frame.acknowledged_input,
        frame: frame.frame,
        client_slot: player.client.slot(),
        client_generation: player.client.generation(),
        actor_slot: player.actor.slot(),
        actor_generation: player.actor.generation(),
        source_entity: player.source_entity,
        event_count: frame.events.len(),
        presentation_count: frame.presentations.len(),
    }
}

/// `encodeUnifiedFrame` (`unified-frame-codec.ts`): checkpoint value with
/// the TS schema/version, 32 MiB guard and DEFLATE raw wire bytes.
pub fn encode_frame(payload: &UnifiedFramePayload) -> Vec<u8> {
    let value = json!({
        "schema": UNIFIED_FRAME_SCHEMA,
        "version": UNIFIED_FRAME_VERSION,
        "epoch": payload.epoch,
        "acknowledgedInput": payload.acknowledged_input,
        "frame": payload.frame,
        "client": { "slot": payload.client_slot, "generation": payload.client_generation },
        "actor": { "slot": payload.actor_slot, "generation": payload.actor_generation },
        "sourceEntity": payload.source_entity,
        "eventCount": payload.event_count,
        "presentationCount": payload.presentation_count,
    });
    let bytes = encode_checkpoint_value(&value).unwrap_or_default();
    if bytes.len() > UNIFIED_FRAME_MAX_VALUE {
        return Vec::new();
    }
    deflate_unified_frame(&bytes)
}

/// Parse once so an old epoch can be discarded before resolving any
/// resources (`readUnifiedFrame` in `unified-frame-codec.ts`).
pub fn read_unified_frame_epoch(bytes: &[u8]) -> Result<u32, String> {
    if bytes.len() > UNIFIED_FRAME_MAX_CHANNEL {
        return Err("Unified frame exceeds channel byte limit".to_string());
    }
    let inflated = inflate_unified_frame(bytes, UNIFIED_FRAME_MAX_VALUE)?;
    let value = decode_checkpoint_value(&inflated).map_err(|error| error.to_string())?;
    let reader = SaveReader::with_path(&value, "unified-frame");
    reader
        .field("schema")
        .and_then(|r| r.literal_string(UNIFIED_FRAME_SCHEMA))
        .map_err(|error| error.to_string())?;
    reader
        .field("version")
        .and_then(|r| r.choice_i64(&[2, 3, 4, 5, 6, 7, 8, 9, 10]))
        .map_err(|error| error.to_string())?;
    let epoch = reader
        .field("epoch")
        .and_then(|r| r.integer(1))
        .map_err(|error| error.to_string())?;
    if epoch > u32::MAX as i64 {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(epoch as u32)
}

/// `decodeUnifiedFrame` (`unified-frame-codec.ts`): channel limit,
/// inflate with 32 MiB bound, checkpoint decode, schema/version/epoch
/// validation and bounded binding fields.
pub fn decode_frame(bytes: &[u8]) -> Result<UnifiedFramePayload, String> {
    if bytes.len() > UNIFIED_FRAME_MAX_CHANNEL {
        return Err("Unified frame exceeds channel byte limit".to_string());
    }
    let inflated = inflate_unified_frame(bytes, UNIFIED_FRAME_MAX_VALUE)?;
    let value = decode_checkpoint_value(&inflated).map_err(|error| error.to_string())?;
    let reader = SaveReader::with_path(&value, "unified-frame");
    reader
        .field("schema")
        .and_then(|r| r.literal_string(UNIFIED_FRAME_SCHEMA))
        .map_err(|error| error.to_string())?;
    reader
        .field("version")
        .and_then(|r| r.choice_i64(&[2, 3, 4, 5, 6, 7, 8, 9, 10]))
        .map_err(|error| error.to_string())?;
    let epoch = reader
        .field("epoch")
        .and_then(|r| r.integer(1))
        .map_err(|error| error.to_string())?;
    if epoch > u32::MAX as i64 {
        return Err("number exceeds protocol limit".to_string());
    }
    let acknowledged_input = reader
        .field("acknowledgedInput")
        .and_then(|r| r.finite())
        .map_err(|error| error.to_string())?;
    let frame = reader
        .field("frame")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let client_reader = reader.field("client").map_err(|error| error.to_string())?;
    let client_slot = client_reader
        .field("slot")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let client_generation = client_reader
        .field("generation")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let actor_reader = reader.field("actor").map_err(|error| error.to_string())?;
    let actor_slot = actor_reader
        .field("slot")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let actor_generation = actor_reader
        .field("generation")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let source_entity = reader
        .field("sourceEntity")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let event_count = reader
        .field("eventCount")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    let presentation_count = reader
        .field("presentationCount")
        .and_then(|r| r.integer(0))
        .map_err(|error| error.to_string())?;
    if client_slot > 1_048_575
        || actor_slot > 1_048_575
        || client_generation > u32::MAX as i64
        || actor_generation > u32::MAX as i64
        || source_entity > u32::MAX as i64
        || event_count > 1_000_000
        || presentation_count > 1_000_000
        || frame < 0
    {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(UnifiedFramePayload {
        epoch: epoch as u32,
        acknowledged_input,
        frame: frame as u64,
        client_slot: client_slot as u32,
        client_generation: client_generation as u32,
        actor_slot: actor_slot as u32,
        actor_generation: actor_generation as u32,
        source_entity: source_entity as u32,
        event_count: event_count as usize,
        presentation_count: presentation_count as usize,
    })
}

// ---------------------------------------------------------------------------
// Server network. Port of `UnifiedServerNetwork` (`unified-server.ts`):
// challenge cookies, per-peer `UnifiedChannel`s, control/input dispatch
// into the host, NetQuake input collapse, timeouts and publish.

const COOKIE_WINDOW_MILLISECONDS: u64 = 10000;
const MAX_PEERS_PER_ADDRESS: usize = 8;
const MAX_INBOUND_MESSAGE_BYTES: usize = 256 * 1024;
const UNREADY_TIMEOUT_MILLISECONDS: u64 = 60000;
const CONNECTION_TIMEOUT_MILLISECONDS: u64 = 30000;

/// One authenticated peer (`Peer` in `unified-server.ts`).
pub struct UnifiedServerPeer {
    address: NetworkAddress,
    #[allow(dead_code)]
    token: String,
    nonce: String,
    channel: UnifiedChannel,
    player: Option<UnifiedApplicationPlayer>,
    ready: bool,
    last_received: u64,
    created: u64,
    budget: MovementBudget,
    last_queued_input: f64,
    last_submitted_input: f64,
    required_reliable: u32,
    closing: bool,
    /// Declarations already queued for this peer (`Peer.resources`
    /// in `unified-server.ts`): resources are announced once.
    resources: HashSet<String>,
}

/// `poll` outcome: authoritative commands for the simulation step plus
/// outgoing datagrams for the transport.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnifiedPollOutcome {
    pub commands: Vec<ActorCommand>,
    pub outgoing: Vec<(NetworkAddress, Vec<u8>)>,
}

/// Print sink (`UnifiedServerOptions.print` in `unified-server.ts`):
/// disconnect and transport-fault lines. Lines are recorded in the
/// server log mirror alongside the sink call.
pub type UnifiedServerPrint = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// `UnifiedServerOptions` (`unified-server.ts`): live-host
/// construction bundle. The transport is consumed by the live
/// session loop ([`UnifiedServerSessionLoop`]); the network holds
/// the host and composition and drives the peers.
pub struct UnifiedServerOptions<T: crate::net_transports::DatagramTransport> {
    pub transport: T,
    pub host: UnifiedApplicationServerHost,
    pub composition: CompositionIdentity,
    pub print: UnifiedServerPrint,
}

/// `UnifiedServerNetwork` (`unified-server.ts`) over in-process
/// datagrams: `poll`/`publish` take and return datagrams so the same
/// code drives UDP sockets and loopback tests.
pub struct UnifiedServerNetwork {
    host: UnifiedApplicationServerHost,
    composition: CompositionIdentity,
    epoch: u32,
    #[allow(dead_code)]
    now: u64,
    secret: Vec<u8>,
    peers: HashMap<String, UnifiedServerPeer>,
    commands: Vec<ActorCommand>,
    logs: Vec<String>,
    print: Option<UnifiedServerPrint>,
    closed: bool,
}

fn server_secret() -> Vec<u8> {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let hex = quake_foundation::sha256_hex(format!("{count}:{nanos}:{pid}").as_bytes());
    hex.as_bytes().to_vec()
}

impl UnifiedServerNetwork {
    pub fn new(host: UnifiedApplicationServerHost, composition: CompositionIdentity) -> Self {
        let epoch = host.epoch();
        Self {
            host,
            composition,
            epoch,
            now: 0,
            secret: server_secret(),
            peers: HashMap::new(),
            commands: Vec::new(),
            logs: Vec::new(),
            print: None,
            closed: false,
        }
    }

    /// `UnifiedServerNetwork` construction from
    /// [`UnifiedServerOptions`]: returns the network plus the
    /// transport for the live session loop
    /// ([`UnifiedServerSessionLoop::new`]).
    pub fn from_options<T: crate::net_transports::DatagramTransport>(
        options: UnifiedServerOptions<T>,
    ) -> (Self, T) {
        let mut network = Self::new(options.host, options.composition);
        network.print = Some(options.print);
        (network, options.transport)
    }

    /// `phase` (`unified-server.ts`): `active` until `close`.
    pub fn phase(&self) -> &'static str {
        if self.closed {
            "closed"
        } else {
            "active"
        }
    }

    /// `clients` (`unified-server.ts`): admitted players, one per
    /// ready peer.
    pub fn clients(&self) -> Vec<UnifiedApplicationPlayer> {
        self.peers
            .values()
            .filter_map(|peer| peer.player.clone())
            .collect()
    }

    /// `submit` (`unified-server.ts`): server input belongs to the
    /// authoritative simulation.
    pub fn submit(&self, _commands: &[ActorCommand], _now: u64) -> Result<(), String> {
        Err("Server input belongs to its authoritative simulation".to_string())
    }

    /// `registerPrint`: install the `UnifiedServerOptions.print`
    /// sink (mirrors `register_component_receiver`).
    pub fn register_print(&mut self, print: UnifiedServerPrint) {
        self.print = Some(print);
    }

    /// Closure form of `register_print`.
    pub fn register_print_fn<F>(&mut self, print: F)
    where
        F: Fn(&str) + Send + Sync + 'static,
    {
        self.print = Some(std::sync::Arc::new(print));
    }

    /// Emit one `print` line (TS `options.print`).
    pub fn print_line(&self, text: &str) {
        if let Some(print) = &self.print {
            print(text);
        }
    }

    pub fn host(&self) -> &UnifiedApplicationServerHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut UnifiedApplicationServerHost {
        &mut self.host
    }

    /// `registerComponentReceiver`: install the component command sink.
    /// The TS `host.componentCommand` hook is optional; when absent the
    /// server rejects (`No component command receiver`), when present
    /// the receiver decides admission.
    pub fn register_component_receiver(&mut self, receiver: ComponentCommandReceiver) {
        self.host.register_component_receiver(receiver);
    }

    /// Closure form of `register_component_receiver`.
    pub fn register_component_receiver_fn<F>(&mut self, receiver: F)
    where
        F: Fn(&UnifiedApplicationPlayer, &str, u64, &[String]) -> Result<bool, String>
            + Send
            + Sync
            + 'static,
    {
        self.host.register_component_receiver_fn(receiver);
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    pub fn logs(&self) -> &[String] {
        &self.logs
    }

    fn cookie(&self, address: &NetworkAddress, nonce: &str, now: u64, windows_back: u64) -> String {
        let window = now / COOKIE_WINDOW_MILLISECONDS - windows_back;
        let mut material = Vec::new();
        material.extend_from_slice(&self.secret);
        material.extend_from_slice(address_key(address, true).as_bytes());
        material.extend_from_slice(b"|");
        material.extend_from_slice(nonce.as_bytes());
        material.extend_from_slice(b"|");
        material.extend_from_slice(window.to_string().as_bytes());
        let digest = quake_foundation::sha256_hex(&material);
        digest.chars().take(32).collect()
    }

    fn queue_control(
        peer: &mut UnifiedServerPeer,
        control: &UnifiedControl,
    ) -> Result<u32, String> {
        let sequence = peer.channel.queue_reliable(&encode_control(control))?;
        peer.required_reliable = sequence;
        Ok(sequence)
    }

    fn offer_peer(
        peer: &mut UnifiedServerPeer,
        epoch: u32,
        digest: &str,
        mode: &str,
        max_clients: usize,
    ) -> Result<(), String> {
        peer.ready = false;
        peer.resources.clear();
        peer.last_queued_input = -1.0;
        peer.last_submitted_input = -1.0;
        let control = UnifiedControl::Offer {
            epoch,
            digest: digest.to_string(),
            mode: mode.to_string(),
            max_clients: max_clients as u32,
        };
        let sequence = peer.channel.queue_reliable(&encode_control(&control))?;
        peer.required_reliable = sequence;
        Ok(())
    }

    fn flush_peer(peer: &mut UnifiedServerPeer, now: u64) -> Result<Vec<Vec<u8>>, String> {
        peer.channel.flush(now)
    }

    fn drop_peer(&mut self, token: &str, reason: &str, now: u64) -> Vec<(NetworkAddress, Vec<u8>)> {
        let Some(mut peer) = self.peers.remove(token) else {
            return Vec::new();
        };
        if peer.closing {
            // Already closing: restore so the timeout sweep retires it.
            self.peers.insert(token.to_string(), peer);
            return Vec::new();
        }
        peer.closing = true;
        peer.ready = false;
        let address = peer.address.clone();
        if let Some(player) = peer.player.take() {
            let actor = player.actor.clone();
            self.commands
                .retain(|command| !command.actor.equals(&actor));
            if let Err(error) = self.host.disconnect(&player) {
                self.logs
                    .push(format!("Unified disconnect cleanup failed: {error}"));
            }
        }
        let line = format!(
            "Unified peer {} disconnected: {}",
            address_key(&address, true),
            quake_network::common_kernels::printable_peer_text(reason, 1024)
        );
        self.logs.push(line.clone());
        self.print_line(&format!("{line}\n"));
        let disconnect = UnifiedControl::Disconnect {
            reason: reason.chars().take(1024).collect(),
        };
        Self::queue_control(&mut peer, &disconnect).ok();
        let flushed = Self::flush_peer(&mut peer, now).unwrap_or_default();
        self.peers.insert(token.to_string(), peer);
        flushed
            .into_iter()
            .map(|payload| (address.clone(), payload))
            .collect()
    }

    fn accept_control(&mut self, token: &str, bytes: &[u8], now: u64) -> Result<(), String> {
        let control = decode_control(bytes)?;
        if let UnifiedControl::Disconnect { reason } = &control {
            self.drop_peer(token, reason, now);
            return Ok(());
        }
        let epoch = match &control {
            UnifiedControl::Offer { epoch, .. }
            | UnifiedControl::Ready { epoch, .. }
            | UnifiedControl::Admitted { epoch, .. }
            | UnifiedControl::Resources { epoch, .. }
            | UnifiedControl::ComponentCommand { epoch, .. }
            | UnifiedControl::Command { epoch, .. }
            | UnifiedControl::Userinfo { epoch, .. } => *epoch,
            UnifiedControl::Disconnect { .. } => unreachable!("disconnect handled above"),
        };
        if epoch != self.epoch {
            return Ok(());
        }
        match control {
            UnifiedControl::Ready {
                composition,
                userinfo,
                ..
            } => {
                if composition != self.composition.digest {
                    return Err("Client content composition differs from the server".to_string());
                }
                let peer_ready = self
                    .peers
                    .get(token)
                    .map(|peer| peer.ready)
                    .unwrap_or(false);
                if peer_ready {
                    return Ok(());
                }
                let already = self.peers.get(token).and_then(|peer| peer.player.clone());
                let player = match already {
                    None => {
                        let address = self
                            .peers
                            .get(token)
                            .map(|peer| peer.address.clone())
                            .ok_or("unknown peer")?;
                        match self.host.admit(&address, &userinfo) {
                            UnifiedAdmission::Accepted { player } => player,
                            UnifiedAdmission::Rejected { reason } => return Err(reason),
                        }
                    }
                    Some(player) => {
                        self.host.userinfo(&player, &userinfo)?;
                        player
                    }
                };
                let admitted = UnifiedControl::Admitted {
                    epoch: self.epoch,
                    client_slot: player.client.slot(),
                    client_generation: player.client.generation() as u64,
                    actor_slot: player.actor.slot(),
                    actor_generation: player.actor.generation() as u64,
                    source_entity: player.source_entity as u64,
                };
                let peer = self.peers.get_mut(token).ok_or("unknown peer")?;
                peer.player = Some(player);
                Self::queue_control(peer, &admitted)?;
                let peer = self.peers.get_mut(token).ok_or("unknown peer")?;
                peer.ready = true;
                Ok(())
            }
            UnifiedControl::Command { name, args, .. } => {
                let player = self.require_ready_player(token)?;
                self.host.command(&player, &name, &args)
            }
            UnifiedControl::Userinfo { value, .. } => {
                let player = self.require_ready_player(token)?;
                self.host.userinfo(&player, &value)
            }
            UnifiedControl::ComponentCommand {
                owner,
                generation,
                args,
                ..
            } => {
                let player = self.require_ready_player(token)?;
                match self
                    .host
                    .component_command(&player, &owner, generation, &args)
                {
                    Ok(true) => Ok(()),
                    Ok(false) => {
                        Err("Component command source or recipient is not admitted".to_string())
                    }
                    Err(error) => Err(error),
                }
            }
            _ => Err("Client sent a server-only control message".to_string()),
        }
    }

    fn require_ready_player(&self, token: &str) -> Result<UnifiedApplicationPlayer, String> {
        let peer = self.peers.get(token).ok_or("unknown peer")?;
        if peer.player.is_none() || !peer.ready {
            return Err("Client command arrived before world admission".to_string());
        }
        Ok(peer.player.clone().unwrap())
    }

    fn accept_inputs(&mut self, token: &str, bytes: &[u8], now: u64) -> Result<(), String> {
        let ready = self
            .peers
            .get(token)
            .map(|peer| peer.player.is_some() && peer.ready)
            .unwrap_or(false);
        if !ready {
            return Ok(());
        }
        let batch = decode_inputs(bytes)?;
        if batch.epoch != self.epoch {
            return Ok(());
        }
        for input in batch.commands {
            let sequence = input.sequence;
            let milliseconds = match &input.command {
                UserCommand::Q1Quakeworld(value) => value.milliseconds,
                UserCommand::Q2Classic(value) => value.milliseconds,
                UserCommand::Q2Rerelease(value) => value.milliseconds,
                UserCommand::Q3(_) | UserCommand::Q1Netquake(_) => 0.0,
            };
            let chain = {
                let peer = self.peers.get(token).ok_or("unknown peer")?;
                if sequence <= peer.last_queued_input {
                    false
                } else {
                    let mut probe = MovementBudget {
                        cap: peer.budget.cap,
                        refill: peer.budget.refill,
                        balance: peer.budget.balance,
                        last: peer.budget.last,
                    };
                    probe.admit(milliseconds, now as i64)
                }
            };
            if !chain {
                if let Some(peer) = self.peers.get_mut(token) {
                    // Budget overruns keep the queue cursor but admit nothing
                    // (`acceptInputs` in `unified-server.ts`).
                    peer.last_queued_input = sequence;
                }
                continue;
            }
            let player = self.require_ready_player(token)?;
            let command = self
                .host
                .input(&player, input.sequence, input.command, input.arsenal)?;
            if let Some(peer) = self.peers.get_mut(token) {
                peer.budget.admit(milliseconds, now as i64);
                peer.last_queued_input = sequence;
            }
            self.commands.push(command);
        }
        Ok(())
    }

    fn handle_datagram(
        &mut self,
        from: &NetworkAddress,
        payload: &[u8],
        now: u64,
        outgoing: &mut Vec<(NetworkAddress, Vec<u8>)>,
    ) {
        if decode_unified_packet(payload).is_some() {
            let Some(packet) = decode_unified_packet(payload) else {
                return;
            };
            let token = match &packet {
                quake_network::unified_packet::UnifiedPacket::Ack { token, .. }
                | quake_network::unified_packet::UnifiedPacket::Data { token, .. } => token.clone(),
            };
            let address_matches = self
                .peers
                .get(&token)
                .map(|peer| same_address(&peer.address, from, true))
                .unwrap_or(false);
            if !address_matches {
                return;
            }
            if let Some(peer) = self.peers.get_mut(&token) {
                peer.last_received = now;
            }
            let deliveries = match self
                .peers
                .get_mut(&token)
                .map(|peer| peer.channel.receive(payload, now))
            {
                Some(Ok(deliveries)) => deliveries,
                _ => {
                    let flushed =
                        self.drop_peer(&token, "Unified reliable assembly timed out", now);
                    outgoing.extend(flushed);
                    return;
                }
            };
            for delivery in deliveries {
                if self
                    .peers
                    .get(&token)
                    .map(|peer| peer.closing)
                    .unwrap_or(false)
                {
                    break;
                }
                match delivery {
                    UnifiedDelivery::Reliable {
                        payload: message, ..
                    } => {
                        if let Err(error) = self.accept_control(&token, &message, now) {
                            let flushed = self.drop_peer(&token, &error, now);
                            outgoing.extend(flushed);
                            break;
                        }
                    }
                    UnifiedDelivery::Frame {
                        payload: message, ..
                    } => {
                        if let Err(error) = self.accept_inputs(&token, &message, now) {
                            let flushed = self.drop_peer(&token, &error, now);
                            outgoing.extend(flushed);
                            break;
                        }
                    }
                }
            }
            return;
        }
        let Some(handshake) = decode_handshake(payload) else {
            return;
        };
        match handshake {
            UnifiedHandshake::Hello { nonce } => {
                let token = self.cookie(from, &nonce, now, 0);
                outgoing.push((
                    from.clone(),
                    encode_handshake(&UnifiedHandshake::Challenge {
                        nonce: nonce.clone(),
                        token,
                    }),
                ));
            }
            UnifiedHandshake::Challenge { .. } => {}
            UnifiedHandshake::Connect { nonce, token } => {
                if let Some(existing) = self.peers.get(&token) {
                    if existing.nonce == nonce && same_address(&existing.address, from, true) {
                        if let Some(peer) = self.peers.get_mut(&token) {
                            if let Ok(flush) = Self::flush_peer(peer, now) {
                                for datagram in flush {
                                    outgoing.push((from.clone(), datagram));
                                }
                            }
                        }
                        return;
                    }
                }
                if self.peers.len() >= self.host.max_clients() + 8 {
                    return;
                }
                let per_address = self
                    .peers
                    .values()
                    .filter(|peer| same_address(&peer.address, from, false))
                    .count();
                if per_address >= MAX_PEERS_PER_ADDRESS {
                    return;
                }
                if token != self.cookie(from, &nonce, now, 0)
                    && token != self.cookie(from, &nonce, now, 1)
                {
                    return;
                }
                // Per-peer channel over the TS construction
                // (`unified-server.ts`): 1200-byte datagrams and the
                // 256 KiB inbound assembly bound (the default
                // datagram size already matches the transport cap).
                let limits = quake_network::unified_packet::UnifiedChannelLimits {
                    inbound_message_bytes: MAX_INBOUND_MESSAGE_BYTES,
                    ..Default::default()
                };
                let Ok(channel) = UnifiedChannel::with_limits(&token, limits) else {
                    return;
                };
                let mut peer = UnifiedServerPeer {
                    address: from.clone(),
                    token: token.clone(),
                    nonce: nonce.clone(),
                    channel,
                    player: None,
                    ready: false,
                    last_received: now,
                    created: now,
                    budget: MovementBudget::new(),
                    last_queued_input: -1.0,
                    last_submitted_input: -1.0,
                    required_reliable: 0,
                    closing: false,
                    resources: HashSet::new(),
                };
                let epoch = self.epoch;
                let digest = self.composition.digest.clone();
                let mode = self.host.mode().to_string();
                let max_clients = self.host.max_clients();
                if let Err(error) = Self::offer_peer(&mut peer, epoch, &digest, &mode, max_clients)
                {
                    self.logs.push(format!("Unified offer failed: {error}"));
                    return;
                }
                self.peers.insert(token.clone(), peer);
                if let Some(peer) = self.peers.get_mut(&token) {
                    if let Ok(flush) = Self::flush_peer(peer, now) {
                        for datagram in flush {
                            outgoing.push((from.clone(), datagram));
                        }
                    }
                }
            }
        }
    }

    /// `poll` (`unified-server.ts`): consume datagrams, dispatch
    /// control/inputs into the host, sweep timeouts, flush peers and
    /// return authoritative commands (NetQuake bursts collapsed to
    /// the latest per actor).
    pub fn poll(&mut self, incoming: &[(NetworkAddress, Vec<u8>)], now: u64) -> UnifiedPollOutcome {
        if self.closed {
            return UnifiedPollOutcome::default();
        }
        self.now = now;
        let mut outgoing = Vec::new();
        for (from, payload) in incoming {
            self.handle_datagram(from, payload, now, &mut outgoing);
        }
        // Timeout sweep (`unified-server.ts` `poll`): closing peers
        // retire once their disconnect is acknowledged (or after 1s),
        // unready peers drop on the signon timeout, idle peers drop on
        // the connection timeout.
        let peers_snapshot: Vec<(String, bool, bool, u64, u64, bool, u32)> = self
            .peers
            .iter()
            .map(|(token, peer)| {
                (
                    token.clone(),
                    peer.closing,
                    peer.ready,
                    peer.last_received,
                    peer.created,
                    peer.channel.acknowledged_reliable_sequence() >= peer.required_reliable
                        && peer.required_reliable > 0,
                    peer.required_reliable,
                )
            })
            .collect();
        for (token, closing, ready, last_received, created, acked, _) in peers_snapshot {
            if closing && (now.saturating_sub(last_received) > 1000 || acked) {
                self.peers.remove(&token);
                continue;
            }
            if closing {
                continue;
            }
            if !ready && now.saturating_sub(created) > UNREADY_TIMEOUT_MILLISECONDS {
                let flushed = self.drop_peer(&token, "Signon timed out", now);
                outgoing.extend(flushed);
            } else if now.saturating_sub(last_received) > CONNECTION_TIMEOUT_MILLISECONDS {
                let flushed = self.drop_peer(&token, "Connection timed out", now);
                outgoing.extend(flushed);
            }
        }
        for peer in self.peers.values_mut() {
            match Self::flush_peer(peer, now) {
                Ok(datagrams) => {
                    let address = peer.address.clone();
                    outgoing.extend(
                        datagrams
                            .into_iter()
                            .map(|payload| (address.clone(), payload)),
                    );
                }
                Err(error) => {
                    self.logs.push(format!("Unified flush failed: {error}"));
                }
            }
        }
        let pending = std::mem::take(&mut self.commands);
        let commands = collapse_commands(pending);
        for peer in self.peers.values_mut() {
            if let Some(player) = &peer.player {
                if let Some(command) = commands.iter().find(|command| {
                    command.actor.slot() == player.actor.slot()
                        && command.actor.equals(&player.actor)
                }) {
                    peer.last_submitted_input = peer.last_submitted_input.max(command.sequence);
                }
            }
        }
        UnifiedPollOutcome { commands, outgoing }
    }

    /// `publish` (`unified-server.ts`): build the per-player frame and
    /// queue it on the unreliable lane behind the reliable prefix.
    pub fn publish(
        &mut self,
        frame: u64,
        output_events: &[SimulationEvent],
        presentations: &[SimulationPresentation],
        now: u64,
    ) -> Result<Vec<(NetworkAddress, Vec<u8>)>, String> {
        if self.closed {
            return Ok(Vec::new());
        }
        self.now = now;
        let mut outgoing = Vec::new();
        let tokens: Vec<String> = self.peers.keys().cloned().collect();
        for token in tokens {
            let (player, acknowledged) = match self.peers.get(&token) {
                Some(peer) if peer.ready && !peer.closing => match &peer.player {
                    Some(player) => (player.clone(), peer.last_submitted_input),
                    None => continue,
                },
                _ => continue,
            };
            let host_frame =
                match self
                    .host
                    .frame(&player, acknowledged, frame, output_events, presentations)
                {
                    Ok(host_frame) => host_frame,
                    Err(_) => continue,
                };
            let payload = frame_payload(&host_frame, &player);
            let encoded = encode_frame(&payload);
            let Some(peer) = self.peers.get_mut(&token) else {
                continue;
            };
            if peer
                .channel
                .queue_frame(&encoded, peer.required_reliable)
                .is_err()
            {
                peer.closing = true;
                continue;
            }
            let address = peer.address.clone();
            match Self::flush_peer(peer, now) {
                Ok(flushed) => {
                    outgoing.extend(
                        flushed
                            .into_iter()
                            .map(|datagram| (address.clone(), datagram)),
                    );
                }
                Err(_) => {
                    peer.closing = true;
                }
            }
        }
        Ok(outgoing)
    }

    /// `publish` with the resources leg (`unified-server.ts`):
    /// resolves permitted sound events through the declared-content
    /// lookup, queues `resources` controls for keys this peer has
    /// not seen, then runs the frame leg behind the reliable prefix.
    pub fn publish_with_resources(
        &mut self,
        frame: u64,
        output_events: &[SimulationEvent],
        presentations: &[SimulationPresentation],
        now: u64,
        resolve: &dyn Fn(&str) -> Option<UnifiedResourceKey>,
    ) -> Result<Vec<(NetworkAddress, Vec<u8>)>, String> {
        if self.closed {
            return Ok(Vec::new());
        }
        self.now = now;
        let mut outgoing = Vec::new();
        let tokens: Vec<String> = self.peers.keys().cloned().collect();
        for token in tokens {
            let (player, acknowledged) = match self.peers.get(&token) {
                Some(peer) if peer.ready && !peer.closing => match &peer.player {
                    Some(player) => (player.clone(), peer.last_submitted_input),
                    None => continue,
                },
                _ => continue,
            };
            let fresh = self.host.resources(&player, output_events, resolve)?;
            let mut fresh_ids = Vec::new();
            let mut fresh_keys = Vec::new();
            for key in fresh {
                let id = resource_id(&key)?;
                let seen = self
                    .peers
                    .get(&token)
                    .map(|peer| peer.resources.contains(&id))
                    .unwrap_or(true);
                if !seen {
                    fresh_ids.push(id);
                    fresh_keys.push(key);
                }
            }
            if !fresh_keys.is_empty() {
                if let Some(peer) = self.peers.get_mut(&token) {
                    for id in &fresh_ids {
                        peer.resources.insert(id.clone());
                    }
                }
                let control = UnifiedControl::Resources {
                    epoch: self.epoch,
                    resources: fresh_keys,
                };
                let peer = self.peers.get_mut(&token).ok_or("unknown peer")?;
                Self::queue_control(peer, &control)?;
            }
            let host_frame =
                match self
                    .host
                    .frame(&player, acknowledged, frame, output_events, presentations)
                {
                    Ok(host_frame) => host_frame,
                    Err(_) => continue,
                };
            let payload = frame_payload(&host_frame, &player);
            let encoded = encode_frame(&payload);
            let Some(peer) = self.peers.get_mut(&token) else {
                continue;
            };
            if peer
                .channel
                .queue_frame(&encoded, peer.required_reliable)
                .is_err()
            {
                peer.closing = true;
                continue;
            }
            let address = peer.address.clone();
            match Self::flush_peer(peer, now) {
                Ok(flushed) => {
                    outgoing.extend(
                        flushed
                            .into_iter()
                            .map(|datagram| (address.clone(), datagram)),
                    );
                }
                Err(_) => {
                    peer.closing = true;
                }
            }
        }
        Ok(outgoing)
    }

    /// `disconnectClient` (`unified-server.ts`).
    pub fn disconnect_client(
        &mut self,
        client: &ClientId,
        reason: &str,
        now: u64,
    ) -> Vec<(NetworkAddress, Vec<u8>)> {
        let token = self.peers.iter().find_map(|(token, peer)| {
            peer.player
                .as_ref()
                .and_then(|player| (player.client == *client).then_some(token.clone()))
        });
        match token {
            Some(token) => self.drop_peer(&token, reason, now),
            None => Vec::new(),
        }
    }

    /// `changeWorld` (`unified-server.ts`): replace the host, bump the
    /// epoch and re-offer every peer with its carried player.
    pub fn change_world(
        &mut self,
        host: UnifiedApplicationServerHost,
        composition: CompositionIdentity,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Unified server is closed".to_string());
        }
        if self.epoch == u32::MAX {
            return Err("Unified world sequence exhausted".to_string());
        }
        let mut next = host;
        next.carry_into(&self.host);
        if next.component_receiver.is_none() && self.host.component_receiver.is_some() {
            next.component_receiver = self.host.component_receiver.clone();
        }
        self.host = next;
        self.composition = composition;
        self.epoch += 1;
        self.host.set_epoch(self.epoch);
        self.commands.clear();
        let tokens: Vec<String> = self.peers.keys().cloned().collect();
        for token in tokens {
            let carried = self.peers.get(&token).and_then(|peer| {
                peer.player
                    .as_ref()
                    .and_then(|player| self.host.carried_player(&player.client).ok())
            });
            let epoch = self.epoch;
            let digest = self.composition.digest.clone();
            let mode = self.host.mode().to_string();
            let max_clients = self.host.max_clients();
            if let Some(peer) = self.peers.get_mut(&token) {
                if peer.closing {
                    continue;
                }
                if let Some(carried) = carried {
                    peer.player = Some(carried);
                }
                if let Err(error) = Self::offer_peer(peer, epoch, &digest, &mode, max_clients) {
                    self.logs.push(format!("Unified re-offer failed: {error}"));
                }
            }
        }
        Ok(())
    }

    /// `close` (`unified-server.ts`): retire every peer and mark
    /// the network closed (`phase` flips, later poll/publish are
    /// inert, `changeWorld` refuses).
    pub fn close(&mut self) -> Result<(), String> {
        self.closed = true;
        let tokens: Vec<String> = self.peers.keys().cloned().collect();
        let mut failures = Vec::new();
        for token in tokens {
            if let Some(mut peer) = self.peers.remove(&token) {
                if let Some(player) = peer.player.take() {
                    if let Err(error) = self.host.disconnect(&player) {
                        failures.push(error);
                    }
                }
                peer.channel.close();
            }
        }
        self.commands.clear();
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Unified server shutdown failed: {}",
                failures.join("; ")
            ))
        }
    }
}

/// NetQuake burst collapse (`UnifiedServerNetwork.poll`): one command
/// per server frame; a burst replays the frame's elapsed time, so only
/// the latest survives (impulse/arsenal merged from the burst).
/// Session composition over a live datagram transport: the host
/// mirror of `remote_application::TransportSessionLoop`.
/// `step` drains the transport into `poll` and sends every outgoing
/// datagram back; `publish` runs the host frame legs over the same
/// transport. The in-process `poll`/`publish` methods stay the wire
/// seam for tests; this loop is the live-socket composition.
/// SOCKS/DNS live legs come from
/// [`crate::net_transports::LiveUdpTransport`] (which implements
/// the same `DatagramTransport` seam).
pub struct UnifiedServerSessionLoop<T: crate::net_transports::DatagramTransport> {
    server: UnifiedServerNetwork,
    transport: T,
}

impl<T: crate::net_transports::DatagramTransport> UnifiedServerSessionLoop<T> {
    /// Wrap a server network in a transport loop.
    pub fn new(server: UnifiedServerNetwork, transport: T) -> Self {
        Self { server, transport }
    }

    /// Borrow the server network.
    pub fn server(&self) -> &UnifiedServerNetwork {
        &self.server
    }

    /// Mutable server network (admit/peer inspection).
    pub fn server_mut(&mut self) -> &mut UnifiedServerNetwork {
        &mut self.server
    }

    /// Mutable transport (SOCKS setup, heartbeat sends).
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// One session tick: drain the transport, drive the server,
    /// deliver every outgoing datagram. Transport errors are logged
    /// like `Unified transport: ...` in `unified-server.ts`;
    /// oversize drops are never surfaced to the host.
    pub fn step(&mut self, now: u64) -> UnifiedPollOutcome {
        use quake_network::packet_queue::ReceiveEvent;
        let mut incoming = Vec::new();
        while let Some(event) = self.transport.poll() {
            match event {
                ReceiveEvent::Packet { from, payload, .. } => incoming.push((from, payload)),
                ReceiveEvent::Error { message } => {
                    self.server
                        .logs
                        .push(format!("Unified transport: {message}"));
                    self.server
                        .print_line(&format!("Unified transport: {message}\n"));
                }
                ReceiveEvent::Dropped { .. } => {}
            }
        }
        let outcome = self.server.poll(&incoming, now);
        for (address, datagram) in &outcome.outgoing {
            if let Err(error) = self.transport.send(address, datagram) {
                self.server
                    .logs
                    .push(format!("Unified transport send failed: {error}"));
            }
        }
        outcome
    }

    /// Publish leg over the transport (`unified-server.ts`
    /// `publish`): build per-player frames and send them.
    pub fn publish(
        &mut self,
        frame: u64,
        output_events: &[SimulationEvent],
        presentations: &[SimulationPresentation],
        now: u64,
    ) -> Result<(), String> {
        let outgoing = self
            .server
            .publish(frame, output_events, presentations, now)?;
        for (address, datagram) in &outgoing {
            if let Err(error) = self.transport.send(address, datagram) {
                self.server
                    .logs
                    .push(format!("Unified transport publish send failed: {error}"));
            }
        }
        Ok(())
    }

    /// `disconnectClient` over the transport: queue the disconnect
    /// and send it immediately.
    pub fn disconnect_client(
        &mut self,
        client: &ClientId,
        reason: &str,
        now: u64,
    ) -> Result<(), String> {
        let outgoing = self.server.disconnect_client(client, reason, now);
        for (address, datagram) in &outgoing {
            if let Err(error) = self.transport.send(address, datagram) {
                self.server
                    .logs
                    .push(format!("Unified transport publish send failed: {error}"));
            }
        }
        Ok(())
    }

    /// `close`: retire every peer, then close the transport.
    pub fn close(&mut self) -> Result<(), String> {
        let result = self.server.close();
        self.transport.close();
        result
    }
}

fn collapse_commands(pending: Vec<ActorCommand>) -> Vec<ActorCommand> {
    let mut selected: Vec<ActorCommand> = Vec::new();
    let mut latest: HashMap<u32, usize> = HashMap::new();
    for command in pending {
        let slot = command.actor.slot();
        let is_netquake = matches!(command.command, UserCommand::Q1Netquake(_));
        if !is_netquake {
            latest.insert(slot, selected.len());
            selected.push(command);
            continue;
        }
        if let Some(&index) = latest.get(&slot) {
            if matches!(selected[index].command, UserCommand::Q1Netquake(_)) {
                let previous = selected[index].clone();
                let mut merged = command;
                let UserCommand::Q1Netquake(current) = &mut merged.command else {
                    unreachable!("netquake checked above");
                };
                let UserCommand::Q1Netquake(prev) = &previous.command else {
                    unreachable!("netquake checked above");
                };
                if current.impulse == 0.0 {
                    current.impulse = prev.impulse;
                }
                if let Some(prev_arsenal) = &previous.arsenal {
                    let same_provider = match &merged.arsenal {
                        None => true,
                        Some(current) => current.provider == prev_arsenal.provider,
                    };
                    if same_provider {
                        let current_arsenal = merged
                            .arsenal
                            .take()
                            .unwrap_or_else(|| prev_arsenal.clone());
                        merged.arsenal = Some(ArsenalIntent {
                            provider: current_arsenal.provider.clone(),
                            weapon: current_arsenal
                                .weapon
                                .or_else(|| prev_arsenal.weapon.clone()),
                            use_holdable: current_arsenal.use_holdable || prev_arsenal.use_holdable,
                            impulse: current_arsenal.impulse.or(prev_arsenal.impulse),
                        });
                    }
                }
                selected[index] = merged;
                continue;
            }
        }
        latest.insert(slot, selected.len());
        selected.push(command);
    }
    selected
}
