// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q3_host; in crates/quake-network/src/lib.rs
//! Q3 client/server connection hosts.
//! Port of `src/network/q3/client.ts` (`Q3ClientConnection`,
//! `Q3CommandHistory` orchestration, `readyToSend`,
//! `transmit`, `disconnectPackets`) and the orchestration half
//! of `src/network/q3/server.ts` (`Q3ServerConnection`
//! databagrams, gamestate/snapshot transmission, fragment
//! queue). Rings, codecs and phase kernels live in
//! `q3_client`, `q3_server`, `q3_netchan`, `q3_reliable`,
//! `q3_client_message`, `q3_server_message` and
//! `q3_snapshot_history`; this file owns both ends of a
//! session over them with in-memory datagram queues.
//!
//! Divergences: `SourceParseEntities` decoder ring stays
//! host-side (snapshots decode through regular records in
//! `q3_server_message`); `SourceMessageState` size accounting
//! is not ported, so client messages omit it; server move
//! checksum keys resolve against unacknowledged reliable
//! commands (the kernel exposes no masked lookup for
//! acknowledged slots).

use std::collections::{HashMap, VecDeque};

use crate::q3_client::{
    parse_system_info_server_id, ready_to_send, BigConfigString, ClientGameStateStorage,
    Q3CommandHistory, Q3SendReadiness,
};
use crate::q3_client_message::{
    begin_client_message, finish_client_message, write_client_movement, ClientHeader,
    ClientMessagePart, ClientMessageReader, ClientMovement, MovementKind, MAX_PACKET_USER_COMMANDS,
};
use crate::q3_demo::{DemoReader, DemoStep};
use crate::q3_message::{MessageWriter, WireUserCommand};
use crate::q3_netchan::{
    xor_client_message, xor_server_message, ChannelDelivery, ChannelResult, ChannelRole, Netchannel,
};
use crate::q3_pure::{Q3PureResult, Q3PureServer};
use crate::q3_reliable::{ClientReliableCommands, ReliableCommand};
use crate::q3_server::{
    q3_rate_milliseconds, Q3Phase, Q3ServerBindings, Q3ServerConnection, Q3ServerDownload,
    Q3ServerDownloadBindings, Q3ServerRate,
};
use crate::q3_server_message::{
    encode_server_message, Gamestate, GamestateEntry, ServerMessageContext, ServerMessageCursor,
    ServerMessageStep, ServerOperation, SnapshotHistoryEntry, SERVER_OPCODE_COMMAND,
};
use crate::q3_snapshot::{Q3ServerSnapshotHistory, Snapshot};
use crate::q3_snapshot_history::{EntryStatus, SnapshotHistory, SNAPSHOT_BACKUP};
use crate::q3_state::{EntityState, Product};

/// One sent-packet record for ping matching.
#[derive(Clone, Copy, Debug, Default)]
struct SentPacket {
    command_number: i32,
    server_time: i32,
    real_time: i32,
}

/// Client host sink (`Q3ClientBindings`).
pub trait Q3ClientSink {
    fn assert_current(&self) -> Result<(), String>;
    fn print(&self, text: &str);
    fn clear_active(&self) -> Result<(), String>;
    fn system_info(&self, info: &str) -> Result<(), String>;
    fn gamestate(&self, state: &Gamestate, generation: i32) -> Result<(), String>;
    fn snapshot(&self, snapshot: &Snapshot, ping: i32);
    fn download_size(&self, size: i32) -> i32;
    fn download(&self, block: &crate::q3_server_message::Download) -> Result<(), String>;
}

/// `Q3ClientSendOptions`.
#[derive(Clone, Copy, Debug)]
pub struct Q3ClientSendOptions {
    pub real_time: i32,
    pub packet_dup: i32,
    pub no_delta: bool,
}

/// Outcome of one client message.
pub struct Q3ClientReceiveResult {
    pub reliable_acknowledge: i32,
    pub server_command_sequence: i32,
    pub operations: Vec<ServerOperation>,
}

/// `Q3ClientPacketResult` (accepted leg).
pub struct Q3ClientDatagram {
    pub sequence: u32,
    pub dropped: u32,
    pub message: Q3ClientReceiveResult,
}

/// `Q3ClientMode`: network or demo connection mode.
pub enum Q3ClientMode<'a> {
    Network { challenge: i32, qport: u16 },
    Demo { reader: DemoReader<'a> },
}

impl<'a> Q3ClientMode<'a> {
    pub fn network(challenge: i32, qport: u16) -> Self {
        Self::Network { challenge, qport }
    }

    pub fn demo(reader: DemoReader<'a>) -> Self {
        Self::Demo { reader }
    }

    pub fn is_network(&self) -> bool {
        matches!(self, Self::Network { .. })
    }

    pub fn is_demo(&self) -> bool {
        matches!(self, Self::Demo { .. })
    }

    pub fn challenge(&self) -> Option<i32> {
        match self {
            Self::Network { challenge, .. } => Some(*challenge),
            Self::Demo { .. } => None,
        }
    }

    pub fn qport(&self) -> Option<u16> {
        match self {
            Self::Network { qport, .. } => Some(*qport),
            Self::Demo { .. } => None,
        }
    }

    pub fn server_message_skip(&self) -> usize {
        if self.is_network() {
            4
        } else {
            0
        }
    }

    pub fn must_advance_sequence(&self) -> bool {
        self.is_network()
    }

    pub fn demo_reader(&mut self) -> Option<&mut DemoReader<'a>> {
        match self {
            Self::Demo { reader } => Some(reader),
            Self::Network { .. } => None,
        }
    }

    pub fn next_demo(
        &mut self,
        on_sequence: &mut dyn FnMut(i32),
    ) -> Result<crate::q3_demo::DemoStep, String> {
        match self {
            Self::Demo { reader } => reader.next(on_sequence),
            Self::Network { .. } => Err("Network connection cannot read demo messages".to_string()),
        }
    }
}

/// Stored `Q3ClientMode` (lifetime-free mirror).
///
/// `Q3ClientMode` holds a borrowed `DemoReader`; the host stays
/// lifetime-free so the existing network constructor keeps working
/// for other crates, so demo playback passes its reader to
/// `read_demo` instead of storing it here. The flag, challenge and
/// qport are what the guards and decoders consult.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ClientModeKind {
    Network { challenge: i32, qport: u16 },
    Demo,
}

impl Q3ClientModeKind {
    pub fn network(challenge: i32, qport: u16) -> Self {
        Self::Network { challenge, qport }
    }

    pub fn demo() -> Self {
        Self::Demo
    }

    pub fn is_network(&self) -> bool {
        matches!(self, Self::Network { .. })
    }

    pub fn is_demo(&self) -> bool {
        matches!(self, Self::Demo)
    }

    pub fn challenge(&self) -> Option<i32> {
        match self {
            Self::Network { challenge, .. } => Some(*challenge),
            Self::Demo => None,
        }
    }

    pub fn qport(&self) -> Option<u16> {
        match self {
            Self::Network { qport, .. } => Some(*qport),
            Self::Demo => None,
        }
    }

    pub fn server_message_skip(&self) -> usize {
        if self.is_network() {
            4
        } else {
            0
        }
    }

    pub fn must_advance_sequence(&self) -> bool {
        self.is_network()
    }
}

/// `Q3ClientConnection`.
pub struct Q3ClientHost {
    pub mode: Q3ClientModeKind,
    product: Product,
    pub channel: Option<Netchannel>,
    pub reliable: ClientReliableCommands,
    pub commands: Q3CommandHistory,
    pub history: SnapshotHistory,
    pub game_state: ClientGameStateStorage,
    baselines: Vec<EntityState>,
    server_commands: Vec<String>,
    out_packets: Vec<SentPacket>,
    snapshot_pings: HashMap<i32, i32>,
    big: BigConfigString,
    server_message_sequence: i32,
    server_command_sequence: i32,
    last_executed_server_command: i32,
    server_id: i32,
    checksum_feed: i32,
    client_number: i32,
    generation: i32,
    demo_waiting: bool,
    last_packet_sent_time: i32,
}

impl Q3ClientHost {
    pub fn new(challenge: i32, qport: u16, product: Product) -> Result<Self, String> {
        Ok(Self {
            mode: Q3ClientModeKind::network(challenge, qport),
            product,
            channel: Some(Netchannel::new(ChannelRole::Client, qport)?),
            reliable: ClientReliableCommands::new(),
            commands: Q3CommandHistory::new(),
            history: SnapshotHistory::new(),
            game_state: ClientGameStateStorage::new(),
            baselines: (0..1024).map(EntityState::zero).collect(),
            server_commands: vec![String::new(); 64],
            out_packets: vec![SentPacket::default(); 32],
            snapshot_pings: HashMap::new(),
            big: BigConfigString::new(),
            server_message_sequence: 0,
            server_command_sequence: 0,
            last_executed_server_command: 0,
            server_id: 0,
            checksum_feed: 0,
            client_number: 0,
            generation: 0,
            demo_waiting: true,
            last_packet_sent_time: 0,
        })
    }

    /// Demo connection (`mode` is demo, `channel` is `None`).
    pub fn new_demo(product: Product) -> Result<Self, String> {
        Ok(Self {
            mode: Q3ClientModeKind::demo(),
            product,
            channel: None,
            reliable: ClientReliableCommands::new(),
            commands: Q3CommandHistory::new(),
            history: SnapshotHistory::new(),
            game_state: ClientGameStateStorage::new(),
            baselines: (0..1024).map(EntityState::zero).collect(),
            server_commands: vec![String::new(); 64],
            out_packets: vec![SentPacket::default(); 32],
            snapshot_pings: HashMap::new(),
            big: BigConfigString::new(),
            server_message_sequence: 0,
            server_command_sequence: 0,
            last_executed_server_command: 0,
            server_id: 0,
            checksum_feed: 0,
            client_number: 0,
            generation: 0,
            demo_waiting: true,
            last_packet_sent_time: 0,
        })
    }

    pub fn is_network(&self) -> bool {
        self.mode.is_network()
    }

    pub fn is_demo(&self) -> bool {
        self.mode.is_demo()
    }

    pub fn challenge(&self) -> Option<i32> {
        self.mode.challenge()
    }

    pub fn qport(&self) -> Option<u16> {
        self.mode.qport()
    }

    pub fn server_command_sequence(&self) -> i32 {
        self.server_command_sequence
    }

    pub fn server_message_sequence(&self) -> i32 {
        self.server_message_sequence
    }

    pub fn generation(&self) -> i32 {
        self.generation
    }

    pub fn client_number(&self) -> i32 {
        self.client_number
    }

    fn server_command_text(&self, sequence: i32) -> String {
        self.server_commands[(sequence as usize) & 63].clone()
    }

    fn clear_active(&mut self, sink: &dyn Q3ClientSink) -> Result<(), String> {
        sink.clear_active()?;
        sink.assert_current()?;
        self.history.clear();
        self.snapshot_pings.clear();
        self.game_state.clear();
        self.commands.clear();
        self.server_id = 0;
        for baseline in self.baselines.iter_mut() {
            *baseline = EntityState::zero(0);
        }
        self.out_packets.fill(SentPacket::default());
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    pub fn snapshot_ping(&self, number: i32) -> Option<i32> {
        match self.history.read_slot(number) {
            Ok(Some(slot))
                if slot.status == EntryStatus::Valid && slot.snapshot.message_number == number =>
            {
                self.snapshot_pings.get(&number).copied()
            }
            _ => None,
        }
    }

    fn ping(&self, snapshot: &Snapshot, real_time: i32) -> i32 {
        let outgoing = self
            .channel
            .as_ref()
            .map(|channel| channel.outgoing_sequence() as i32)
            .unwrap_or(1);
        for index in 0..32i32 {
            let slot = ((outgoing.wrapping_sub(1).wrapping_sub(index)) as usize) & 31;
            let packet = &self.out_packets[slot];
            if snapshot.player_state.command_time >= packet.server_time {
                return real_time.wrapping_sub(packet.real_time);
            }
        }
        999
    }

    /// `receiveMessage`: decodes one plaintext server message
    /// and publishes gamestate/snapshots/downloads to `sink`.
    pub fn receive_message(
        &mut self,
        sequence: i32,
        bytes: &[u8],
        real_time: i32,
        sink: &dyn Q3ClientSink,
    ) -> Result<Q3ClientReceiveResult, String> {
        sink.assert_current()?;
        if self.mode.must_advance_sequence()
            && (sequence <= self.server_message_sequence || sequence < 1)
        {
            return Err("Server message sequence must advance".to_string());
        }
        self.server_message_sequence = sequence;
        let mut cursor = ServerMessageCursor::new(
            bytes,
            None,
            self.mode.server_message_skip(),
            Some(Box::new(|size| sink.download_size(size))),
        );
        let mut acknowledge = 0;
        let mut command_sequence = 0;
        let mut entries: Vec<GamestateEntry> = Vec::new();
        let mut operations: Vec<ServerOperation> = Vec::new();
        loop {
            sink.assert_current()?;
            let step = {
                let baseline = |number: i32| {
                    if (0..1024).contains(&number) {
                        Some(self.baselines[number as usize].clone())
                    } else {
                        None
                    }
                };
                let history = |number: i32| match self.history.read_slot(number) {
                    Ok(Some(slot)) => Some(SnapshotHistoryEntry {
                        valid: slot.status == EntryStatus::Valid,
                        snapshot: slot.snapshot,
                    }),
                    _ => None,
                };
                let context = ServerMessageContext {
                    product: self.product,
                    message_number: self.server_message_sequence,
                    reliable_sequence: self.reliable.sequence(),
                    server_command_sequence: self.server_command_sequence,
                    parse_entities_number: 0,
                    baseline: &baseline,
                    history: &history,
                };
                cursor.next(&context)?
            };
            match step {
                ServerMessageStep::Acknowledge { sequence: ack } => {
                    acknowledge = ack;
                    self.reliable.acknowledge_through(ack)?;
                }
                ServerMessageStep::GamestateStart => {
                    self.clear_active(sink)?;
                    entries.clear();
                }
                ServerMessageStep::GamestateSequence { sequence: seq } => {
                    command_sequence = seq;
                    self.server_command_sequence = seq;
                    self.game_state.begin_entries();
                }
                ServerMessageStep::GamestateEntry { entry } => match entry {
                    GamestateEntry::Configstring { index, value } => {
                        self.game_state.append(index, &value)?;
                        entries.push(GamestateEntry::Configstring { index, value });
                    }
                    GamestateEntry::Baseline { number, entity } => {
                        if !(0..1024).contains(&number) {
                            return Err("Invalid source baseline number".to_string());
                        }
                        self.baselines[number as usize] = entity.clone();
                        entries.push(GamestateEntry::Baseline { number, entity });
                    }
                },
                ServerMessageStep::GamestateClient { number } => {
                    self.client_number = number;
                }
                ServerMessageStep::GamestateChecksum { checksum } => {
                    self.checksum_feed = checksum;
                }
                ServerMessageStep::GamestateEnd => {
                    let state = Gamestate {
                        command_sequence,
                        entries: entries.clone(),
                        client_number: self.client_number,
                        checksum_feed: self.checksum_feed,
                    };
                    self.apply_system_info(sink)?;
                    sink.assert_current()?;
                    sink.gamestate(&state, self.generation)?;
                    operations.push(ServerOperation::Gamestate(state));
                }
                ServerMessageStep::SnapshotHeader { delta_number } => {
                    if delta_number <= 0 {
                        self.demo_waiting = false;
                    }
                }
                ServerMessageStep::Operation(operation) => {
                    match &operation {
                        ServerOperation::Nop => {}
                        ServerOperation::Command {
                            sequence: seq,
                            text,
                        } => {
                            self.server_command_sequence = *seq;
                            self.server_commands[(*seq as usize) & 63] =
                                text.chars().take(1023).collect();
                        }
                        ServerOperation::Snapshot { validity, snapshot } => {
                            if self.history.publish(
                                matches!(
                                    validity,
                                    crate::q3_server_message::SnapshotValidity::Valid
                                ),
                                snapshot,
                            )? {
                                let ping = self.ping(snapshot, real_time);
                                self.snapshot_pings.retain(|number, _| {
                                    snapshot.message_number.wrapping_sub(*number)
                                        < SNAPSHOT_BACKUP as i32
                                });
                                self.snapshot_pings.insert(snapshot.message_number, ping);
                                sink.snapshot(snapshot, ping);
                            }
                        }
                        ServerOperation::Download(block) => {
                            sink.download(block)?;
                        }
                        ServerOperation::Gamestate(_) => {}
                    }
                    operations.push(operation);
                }
                ServerMessageStep::End(_) => {
                    return Ok(Q3ClientReceiveResult {
                        reliable_acknowledge: acknowledge,
                        server_command_sequence: self.server_command_sequence,
                        operations,
                    });
                }
            }
        }
    }

    fn apply_system_info(&mut self, sink: &dyn Q3ClientSink) -> Result<(), String> {
        let info = self.game_state.get(1)?.unwrap_or_default();
        self.server_id = parse_system_info_server_id(&info);
        sink.system_info(&info)
    }

    /// `copyGamestate`.
    pub fn copy_gamestate(&self) -> Gamestate {
        let mut entries = Vec::new();
        for index in 0..1024i32 {
            if let Ok(Some(value)) = self.game_state.get(index) {
                entries.push(GamestateEntry::Configstring { index, value });
            }
        }
        for (number, entity) in self.baselines.iter().enumerate() {
            if entity.number != 0 {
                entries.push(GamestateEntry::Baseline {
                    number: number as i32,
                    entity: entity.clone(),
                });
            }
        }
        Gamestate {
            command_sequence: self.server_command_sequence,
            entries,
            client_number: self.client_number,
            checksum_feed: self.checksum_feed,
        }
    }

    /// `receiveDatagram`: channel receive → XOR decode →
    /// message. Returns `Ok(None)` for rejected packets.
    pub fn receive_datagram(
        &mut self,
        packet: &[u8],
        real_time: i32,
        sink: &dyn Q3ClientSink,
    ) -> Result<Option<Q3ClientDatagram>, String> {
        sink.assert_current()?;
        if !self.mode.is_network() || self.channel.is_none() {
            return Err("Demo connection cannot receive datagrams".to_string());
        }
        let challenge = self.mode.challenge().unwrap_or_default();
        let result = self
            .channel
            .as_mut()
            .expect("network channel present")
            .receive(packet, None);
        match result {
            ChannelResult::Accepted {
                sequence,
                dropped,
                payload,
                qport: _,
            } => {
                if payload.is_empty() {
                    return Err("Server message acknowledgement is truncated".to_string());
                }
                let acknowledge = crate::q3_netchan::read_server_reliable_acknowledge(&payload)?;
                let masked = self.reliable.lookup(acknowledge).unwrap_or_default();
                let plaintext = xor_server_message(&payload, challenge as u32, sequence, &masked);
                let message = self.receive_message(sequence as i32, &plaintext, real_time, sink)?;
                Ok(Some(Q3ClientDatagram {
                    sequence,
                    dropped,
                    message,
                }))
            }
            ChannelResult::Fragment { .. } | ChannelResult::Rejected { .. } => Ok(None),
        }
    }

    /// `readDemo`: next demo record decoded as a message.
    /// Returns `Ok(None)` at end of stream. The reader is
    /// caller-supplied so the host stays lifetime-free; demo
    /// connections only.
    pub fn read_demo(
        &mut self,
        reader: &mut DemoReader<'_>,
        real_time: i32,
        sink: &dyn Q3ClientSink,
    ) -> Result<Option<Q3ClientReceiveResult>, String> {
        if !self.mode.is_demo() {
            return Err("Network connection cannot read demo messages".to_string());
        }
        let step = reader.next(&mut |sequence| {
            self.server_message_sequence = sequence;
        })?;
        match step {
            DemoStep::Message(record) => Ok(Some(self.receive_message(
                record.sequence,
                &record.payload,
                real_time,
                sink,
            )?)),
            DemoStep::End(_, _) => Ok(None),
        }
    }

    /// `getServerCommand`: returns the assembled executable
    /// command, or `None` while big-configstring fragments pend.
    pub fn get_server_command(
        &mut self,
        sequence: i32,
        sink: &dyn Q3ClientSink,
    ) -> Result<Option<String>, String> {
        sink.assert_current()?;
        if sequence <= self.server_command_sequence.wrapping_sub(64) {
            if self.mode.is_demo() {
                return Ok(None);
            }
            return Err("CL_GetServerCommand: a reliable command was cycled out".to_string());
        }
        if sequence > self.server_command_sequence {
            return Err("CL_GetServerCommand: requested a command not received".to_string());
        }
        self.last_executed_server_command = sequence;
        let text = self.server_command_text(sequence);
        let argv: Vec<String> = tokenize_server_command(&text);
        self.big.feed(&text, &argv)
    }

    fn server_command_for_key(&self) -> String {
        self.server_command_text(self.server_command_sequence)
    }

    /// `transmit`: builds and sends one client packet.
    pub fn transmit(
        &mut self,
        options: &Q3ClientSendOptions,
        delivery: &mut impl ChannelDelivery,
        sink: &dyn Q3ClientSink,
    ) -> Result<(), String> {
        sink.assert_current()?;
        if !self.mode.is_network() || self.channel.is_none() {
            return Err("Demo connection cannot send packets".to_string());
        }
        let dup = options.packet_dup.clamp(0, 5);
        let outgoing = self
            .channel
            .as_ref()
            .map(|channel| channel.outgoing_sequence() as i32)
            .unwrap_or(1);
        let old = self.out_packets[((outgoing - 1 - dup) as usize) & 31];
        let count = 32i32.min(
            self.commands
                .current_number()
                .wrapping_sub(old.command_number),
        );
        let mut collected: Vec<WireUserCommand> = Vec::new();
        for index in 0..count {
            let number = self.commands.current_number() - count + index + 1;
            match self.commands.read(number)? {
                Some(command) => collected.push(command),
                None => return Err("Outgoing user command was overwritten".to_string()),
            }
        }
        let header = ClientHeader::new(
            self.server_id,
            self.server_message_sequence,
            self.server_command_sequence,
        )?;
        let mut writer = begin_client_message(&header, &self.reliable.pending())?;
        if !collected.is_empty() {
            let latest = self.history.latest();
            let kind = if options.no_delta
                || latest.is_none()
                || self.demo_waiting
                || latest
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.message_number != self.server_message_sequence)
            {
                MovementKind::MoveNoDelta
            } else {
                MovementKind::Move
            };
            let movement = ClientMovement::new(kind, collected.clone())?;
            write_client_movement(
                &mut writer,
                &movement,
                &header,
                self.checksum_feed,
                &self.server_command_for_key(),
            )?;
        }
        let server_time = collected
            .last()
            .map(|command| command.server_time)
            .unwrap_or(0);
        self.out_packets[(outgoing as usize) & 31] = SentPacket {
            command_number: self.commands.current_number(),
            server_time,
            real_time: options.real_time,
        };
        self.last_packet_sent_time = options.real_time;
        let plaintext = finish_client_message(writer)?;
        let encoded = xor_client_message(
            &plaintext,
            self.mode.challenge().unwrap_or_default() as u32,
            &|sequence| self.server_command_text(sequence),
        );
        let channel = self.channel.as_mut().expect("network channel present");
        channel.begin_transmit(&encoded, delivery)?;
        while channel.has_unsent_fragments() {
            channel.transmit_next_fragment(delivery)?;
        }
        Ok(())
    }

    /// `readyToSend`.
    pub fn ready_to_send(
        &self,
        real_time: i32,
        active: bool,
        primed: bool,
        cinematic: bool,
        downloading: bool,
        local: bool,
        lan: bool,
        maximum_packets: i32,
    ) -> bool {
        if !self.mode.is_network() || self.channel.is_none() {
            return false;
        }
        let outgoing = self
            .channel
            .as_ref()
            .map(|channel| channel.outgoing_sequence() as i32)
            .unwrap_or(1);
        let previous = self.out_packets[((outgoing - 1) as usize) & 31].real_time;
        ready_to_send(
            &Q3SendReadiness {
                real_time,
                active,
                primed,
                cinematic,
                downloading,
                local,
                lan,
                maximum_packets,
            },
            self.last_packet_sent_time,
            previous,
        )
    }

    /// `disconnectPackets`: reliable disconnect × 3 transmits.
    pub fn disconnect_packets(
        &mut self,
        real_time: i32,
        delivery: &mut impl ChannelDelivery,
        sink: &dyn Q3ClientSink,
    ) -> Result<(), String> {
        if !self.mode.is_network() {
            return Ok(());
        }
        self.reliable
            .add("disconnect")
            .map_err(|_| "Cannot queue client disconnect".to_string())?;
        for _ in 0..3 {
            self.transmit(
                &Q3ClientSendOptions {
                    real_time,
                    packet_dup: 0,
                    no_delta: false,
                },
                delivery,
                sink,
            )?;
        }
        Ok(())
    }
}

fn tokenize_server_command(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in text.chars() {
        if ch == '"' {
            if quoted && !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            quoted = !quoted;
        } else if !quoted && ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Server host bindings extended with snapshot/download
/// support.
pub struct Q3ServerHost {
    pub connection: Q3ServerConnection,
    pub snapshots: Q3ServerSnapshotHistory,
    pub download: Q3ServerDownload,
    queued: VecDeque<Vec<u8>>,
    product: Product,
}

impl Q3ServerHost {
    pub fn new(
        challenge: i32,
        qport: u16,
        snapshots: Q3ServerSnapshotHistory,
        product: Product,
    ) -> Result<Self, String> {
        Ok(Self {
            connection: Q3ServerConnection::new(challenge, qport)?,
            snapshots,
            download: Q3ServerDownload::new(),
            queued: VecDeque::new(),
            product,
        })
    }

    pub fn phase(&self) -> Q3Phase {
        self.connection.phase
    }

    fn checksum_command(&self, sequence: i32) -> String {
        self.connection.reliable.lookup_masked(sequence)
    }

    /// `receiveDatagram` + `executeMessage`: full server leg.
    pub fn receive_datagram(
        &mut self,
        packet: &[u8],
        bindings: &dyn Q3ServerBindings,
    ) -> Result<Option<ChannelResult>, String> {
        let result = self.connection.receive_datagram(packet);
        let ChannelResult::Accepted { payload, .. } = result.clone() else {
            return Ok(Some(result));
        };
        if self.connection.phase == Q3Phase::Zombie {
            return Ok(Some(result));
        }
        let plaintext =
            xor_client_message(&payload, self.connection.challenge() as u32, &|sequence| {
                self.checksum_command(sequence)
            });
        self.execute_message(&plaintext, bindings)?;
        Ok(Some(result))
    }

    /// `executeMessage` over decoded plaintext.
    pub fn execute_message(
        &mut self,
        plaintext: &[u8],
        bindings: &dyn Q3ServerBindings,
    ) -> Result<(), String> {
        let mut reader = ClientMessageReader::new(plaintext, "<client-message>")?;
        let header = reader.read_header()?;
        self.connection.check_header(
            bindings,
            header.server_id,
            header.message_acknowledge,
            header.reliable_acknowledge,
        )?;
        loop {
            match reader.next() {
                Err(error) if error.contains("Invalid client opcode") => {
                    bindings.print("WARNING: bad command byte for client\n");
                    return Ok(());
                }
                Err(error) => return Err(error),
                Ok(ClientMessagePart::Eof) => return Ok(()),
                Ok(ClientMessagePart::Command { sequence, text }) => {
                    let command = ReliableCommand { sequence, text };
                    if !self.connection.accept_command(bindings, &command)? {
                        return Ok(());
                    }
                }
                Ok(ClientMessagePart::Movement { .. }) => {
                    let server_command = self.checksum_command(self.connection.reliable.sequence());
                    let movement =
                        match reader.read_movement(bindings.checksum_feed(), &server_command) {
                            Ok(movement) => movement,
                            Err(error) => {
                                let count: Option<i64> = error
                                    .strip_prefix("Invalid user command count ")
                                    .and_then(|text| text.parse().ok());
                                match count {
                                    Some(count) if count >= 1 => {
                                        bindings.print("cmdCount > MAX_PACKET_USERCMDS\n");
                                    }
                                    _ => bindings.print("cmdCount < 1\n"),
                                }
                                return Ok(());
                            }
                        };
                    debug_assert!(movement.commands.len() <= MAX_PACKET_USER_COMMANDS);
                    self.connection.user_move(
                        bindings,
                        &movement.commands,
                        movement.delta_message,
                    )?;
                    reader.validate_terminal()?;
                    return Ok(());
                }
            }
        }
    }

    /// `sendGamestate`.
    pub fn send_gamestate(
        &mut self,
        state: Gamestate,
        rate: &Q3ServerRate,
        bindings: &dyn Q3ServerBindings,
        delivery: &mut impl ChannelDelivery,
    ) -> Result<(), String> {
        self.connection.phase = Q3Phase::Primed;
        self.connection.pure_authentic = false;
        self.connection.got_pure_command = false;
        self.connection.gamestate_message_number =
            self.connection.channel.outgoing_sequence() as i32;
        let mut writer = MessageWriter::new(16384);
        let mut operations: Vec<ServerOperation> = self
            .connection
            .reliable
            .pending()
            .iter()
            .map(|command| ServerOperation::Command {
                sequence: command.sequence,
                text: command.text.clone(),
            })
            .collect();
        operations.push(ServerOperation::Gamestate(Gamestate {
            command_sequence: self.connection.reliable.sequence(),
            checksum_feed: bindings.checksum_feed(),
            ..state
        }));
        let baseline = |_: i32| None;
        let history = |_: i32| None;
        let context = ServerMessageContext {
            product: self.product,
            message_number: self.connection.channel.outgoing_sequence() as i32,
            reliable_sequence: self.connection.last_client_command,
            server_command_sequence: self.connection.reliable.sequence(),
            parse_entities_number: 0,
            baseline: &baseline,
            history: &history,
        };
        crate::q3_server_message::write_server_message(
            &mut writer,
            self.connection.last_client_command,
            &operations,
            &context,
        )?;
        self.connection.reliable_sent = self.connection.reliable.sequence();
        self.transmit_writer(writer, rate, bindings, delivery)
    }

    /// `sendSnapshot` with download append.
    #[allow(clippy::too_many_arguments)]
    pub fn send_snapshot(
        &mut self,
        server_flags: i32,
        rate: &Q3ServerRate,
        bindings: &dyn Q3ServerBindings,
        download_bindings: &dyn Q3ServerDownloadBindings,
        delivery: &mut impl ChannelDelivery,
    ) -> Result<(), String> {
        if self.connection.channel.has_unsent_fragments() {
            let delay = q3_rate_milliseconds(
                self.connection.channel.remaining_unsent_bytes() as i32,
                rate.rate,
                rate.max_rate,
            );
            self.connection.next_snapshot_time = bindings.time().wrapping_add(delay);
            self.transmit_next_fragment(delivery)?;
            return Ok(());
        }
        let mut writer = MessageWriter::new(16384);
        writer.write_long(self.connection.last_client_command)?;
        for command in self.connection.reliable.pending() {
            writer.write_byte(SERVER_OPCODE_COMMAND)?;
            writer.write_long(command.sequence)?;
            writer.write_string(Some(&command.text))?;
        }
        self.connection.reliable_sent = self.connection.reliable.sequence();
        let requested = if self.connection.delta_message <= 0 {
            0
        } else {
            self.connection.delta_message as usize
        };
        let flags = server_flags
            | if self.connection.rate_delayed { 1 } else { 0 }
            | if self.connection.phase == Q3Phase::Active {
                0
            } else {
                2
            };
        self.snapshots.write(
            &mut writer,
            self.connection.channel.outgoing_sequence() as usize,
            requested,
            self.connection.phase == Q3Phase::Active,
            bindings.time(),
            flags,
        )?;
        self.download.write(
            download_bindings,
            &mut writer,
            bindings.time(),
            rate.rate,
            rate.max_rate,
            rate.snapshot_msec,
        )?;
        if writer.overflowed {
            bindings.print("WARNING: msg overflowed\n");
            writer.clear();
        }
        self.transmit_writer(writer, rate, bindings, delivery)
    }

    fn transmit_writer(
        &mut self,
        mut writer: MessageWriter,
        rate: &Q3ServerRate,
        bindings: &dyn Q3ServerBindings,
        delivery: &mut impl ChannelDelivery,
    ) -> Result<(), String> {
        let plaintext = self.connection.transmit(bindings, &mut writer, rate);
        if self.connection.channel.has_unsent_fragments() {
            self.queued.push_back(plaintext);
            self.connection.channel.transmit_next_fragment(delivery)?;
        } else {
            let sequence = self.connection.channel.outgoing_sequence();
            let encoded = xor_server_message(
                &plaintext,
                self.connection.challenge() as u32,
                sequence,
                &self.connection.last_client_command_string.clone(),
            );
            self.connection.channel.begin_transmit(&encoded, delivery)?;
        }
        Ok(())
    }

    /// `transmitNextFragment` with the plaintext queue.
    pub fn transmit_next_fragment(
        &mut self,
        delivery: &mut impl ChannelDelivery,
    ) -> Result<(), String> {
        if !self.connection.channel.has_unsent_fragments() {
            return Err("No pending server fragments".to_string());
        }
        self.connection.channel.transmit_next_fragment(delivery)?;
        if !self.connection.channel.has_unsent_fragments() {
            if let Some(next) = self.queued.pop_front() {
                let sequence = self.connection.channel.outgoing_sequence();
                let encoded = xor_server_message(
                    &next,
                    self.connection.challenge() as u32,
                    sequence,
                    &self.connection.last_client_command_string.clone(),
                );
                self.connection.channel.begin_transmit(&encoded, delivery)?;
            }
        }
        Ok(())
    }

    /// `verifyPure` wrapper with a rejected-snapshot send.
    pub fn verify_pure(
        &mut self,
        bindings: &dyn Q3ServerBindings,
        server: &Q3PureServer,
        argv: &[String],
        send_rejected: impl FnOnce(&mut Q3ServerConnection, &dyn Q3ServerBindings),
    ) -> Result<Q3PureResult, String> {
        self.connection
            .verify_pure(bindings, server, argv, send_rejected)
    }

    pub fn encode_gamestate_preview(
        &self,
        state: &Gamestate,
        reliable_acknowledge: i32,
    ) -> Result<Vec<u8>, String> {
        let operations = vec![ServerOperation::Gamestate(state.clone())];
        let baseline = |_: i32| None;
        let history = |_: i32| None;
        let context = ServerMessageContext {
            product: self.product,
            message_number: 1,
            reliable_sequence: reliable_acknowledge,
            server_command_sequence: 0,
            parse_entities_number: 0,
            baseline: &baseline,
            history: &history,
        };
        encode_server_message(reliable_acknowledge, &operations, &context)
    }
}

/// `Terminal` re-export for callers decoding demos.
pub use crate::q3_server_message::Terminal as Q3Terminal;
