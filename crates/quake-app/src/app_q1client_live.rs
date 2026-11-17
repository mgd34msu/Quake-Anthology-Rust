// NEEDS-LIB-REGISTRATION: pub mod app_q1client_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 application-client live (live) layer.
//! Port of the live client half of `Q1ClientNetwork`
//! (`src/app/bootstrap/network/q1-client.ts`): the `ApplicationNetwork`
//! client role over the existing `crate::net_q1_client::Q1ClientNetwork`
//! channel/handshake/signon seam. The wire leg (datagram send/poll,
//! reliable queue, decoding) stays in `net_q1_client`; this module owns
//! the app facts around it: seat admission, spawn/signon progression,
//! string-command queueing, single-player move submission, tracked view,
//! and frame orchestration (`poll` / `submit` / `publish` / `close`).
//!
//! Divergences: the TS `poll`/`submit` are `async` and return
//! `ActorCommand`s; the Rust `Q1ClientNetwork` is synchronous and
//! returns outbound datagrams for the caller to `flush`. This layer
//! keeps that shape (no sockets, no async) and exposes the live
//! verbs (`admit` / `spawn` / `commands` / `view` / `frame`) over it.

use quake_contracts::protocol::Q1UserCommand;
use quake_network::coord::SizeBuf;
use quake_network::endpoint::NetworkAddress;
use quake_network::q1_decoder::{NetQuakeMessage, RereleaseMessages};
use quake_network::q1_discovery::Q1Protocol;
use quake_network::q1_message::write_net_quake_message;
use quake_network::q1_signon::SeatIdentity;

use crate::net_q1_client::{
    Q1ApplicationClientHost, Q1ApplicationGameState, Q1ClientNetwork, Q1ClientNetworkOptions,
    Q1ClientPhase, Q1DatagramTransport, Q1TransportSend,
};

/// Re-export of the net client phase (`ApplicationNetworkPhase` subset).
pub type Q1LivePhase = Q1ClientPhase;

/// Re-export of the retained game state (`Q1ApplicationGameState`).
pub type Q1LiveGameState = Q1ApplicationGameState;

/// Re-export of one outbound datagram (`poll`/`submit` return them).
pub type Q1LiveSend = Q1TransportSend;

/// Minimum scoreboard slots (`1–16` in `Q1ClientNetwork.poll`).
pub const Q1_MIN_MAX_CLIENTS: i32 = 1;

/// Maximum scoreboard slots (`1–16` in `Q1ClientNetwork.poll`).
pub const Q1_MAX_MAX_CLIENTS: i32 = 16;

/// Client timeout (`120000` ms in `Q1ClientNetwork.poll`).
pub const Q1_TIMEOUT_MS: u64 = 120_000;

/// Single-player move gate message (`submit` in `Q1ClientNetwork`).
pub const Q1_SINGLE_PLAYER_MESSAGE: &str = "A native NetQuake connection carries one player";

/// Publish gate message (remote clients never publish).
pub const Q1_PUBLISH_MESSAGE: &str = "Remote client cannot publish authoritative state";

/// Connected gate message (`command` in `Q1ClientNetwork`).
pub const Q1_NOT_CONNECTED_MESSAGE: &str = "NetQuake client is not connected";

/// Signon-window move suppression (first two move messages).
pub const Q1_SIGNON_MOVE_SUPPRESS: u32 = 2;

/// Application role (`readonly role = "client"`).
pub const Q1_CLIENT_ROLE: &str = "client";

/// Wire selection kind (`get wire()` returns `{kind: "source", ...}`).
pub const Q1_WIRE_KIND: &str = "source";

/// Recording seed gate message (`recording.seed`).
pub const Q1_RECORDING_SEED_MESSAGE: &str = "Recording requires an active NetQuake connection";

/// Recording attach gate message (`recording.attach`).
pub const Q1_RECORDING_ATTACH_MESSAGE: &str = "NetQuake recording cannot attach";

/// Recording seed without server info (`NetQuakeRecordingState.seed`).
pub const Q1_RECORDING_NO_INFO_MESSAGE: &str = "NetQuake recording has no server info";

/// Static retention cap message (`NetQuakeRecordingState.observe`).
pub const Q1_RECORDING_STATICS_MESSAGE: &str = "Too many static entities";

/// Static retention cap (`4096` in `NetQuakeRecordingState.observe`).
pub const Q1_RECORDING_MAX_STATICS: usize = 4096;

/// Seed serialization buffer (`new SizeBuf(65536)` per seed message).
pub const Q1_RECORDING_SEED_BYTES: usize = 65536;

/// Seed identity track (`track: -1` in `recording.seed`).
pub const Q1_RECORDING_TRACK: i32 = -1;

/// Wire protocol version (`decoder.protocol.version`: 15/666/999).
pub fn q1_protocol_version(protocol: Q1Protocol) -> i32 {
    match protocol {
        Q1Protocol::NetQuake => 15,
        Q1Protocol::FitzQuake => 666,
        Q1Protocol::Rmq { .. } => 999,
    }
}

/// Admit gate (`Q1ClientNetwork` constructor): native NetQuake does not
/// negotiate private seat extensions.
pub fn admit_q1_seat(seat: &SeatIdentity) -> Result<(), String> {
    if seat.extension_flags.is_some() {
        return Err("Native NetQuake does not negotiate private extensions".to_string());
    }
    Ok(())
}

/// Scoreboard slot gate (`server-info` arm in `Q1ClientNetwork.poll`).
pub fn valid_q1_max_clients(max_clients: i32) -> bool {
    (Q1_MIN_MAX_CLIENTS..=Q1_MAX_MAX_CLIENTS).contains(&max_clients)
}

/// Spawn gate: the seat must be admitted before the net client spawns.
pub fn spawn_gate(seat: &SeatIdentity) -> Result<(), String> {
    admit_q1_seat(seat)
}

/// Move-suppression gate (`movementMessages <= 2` in `submit`).
pub fn suppress_q1_move(movement_messages: u32) -> bool {
    movement_messages <= Q1_SIGNON_MOVE_SUPPRESS
}

/// Single-player gate (`commands.length > 1` in `submit`).
pub fn check_q1_single_player(count: usize) -> Result<(), String> {
    if count > 1 {
        return Err(Q1_SINGLE_PLAYER_MESSAGE.to_string());
    }
    Ok(())
}

/// Is the client in the active phase (moves may submit)?
pub fn q1_moves_allowed(phase: Q1LivePhase) -> bool {
    phase == Q1ClientPhase::Active
}

/// Is the client in a terminal phase (poll returns immediately)?
pub fn q1_terminal(phase: Q1LivePhase) -> bool {
    matches!(phase, Q1ClientPhase::Closed | Q1ClientPhase::Rejected)
}

/// Live client host seam (`Q1ApplicationClientHost` plus the app print
/// leg used by the broader remote application): message receipt drives
/// the remote presentation, the encoder builds the wire move, and
/// disconnection is observed here.
pub trait Q1ClientLiveHost: Q1ApplicationClientHost {
    fn print(&self, _text: &str) {}
}

/// One recorded demo packet (`DemoRecordingPacket` `q1` arm in
/// `demo-recording.ts`): raw message bytes plus the tracked view.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1RecordingPacket {
    pub message: Vec<u8>,
    pub view_angles: [f64; 3],
}

/// Recording identity (`DemoRecordingIdentity` `q1` arm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1RecordingIdentity {
    pub protocol: i32,
    pub track: i32,
}

/// Recording seed (`DemoRecordingSeed`): identity plus the complete
/// signon/gamestate packets the producer writes before live frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1RecordingSeed {
    pub identity: Q1RecordingIdentity,
    pub packets: Vec<Q1RecordingPacket>,
}

/// Ordered recording sink (`DemoRecordingSink`, `q1` packets only).
/// `append` is synchronous here; the TS promise chain is inline
/// order in this single-threaded port.
pub trait Q1RecordingSink {
    fn append(&mut self, packet: &Q1RecordingPacket) -> Result<(), String>;
}

/// Persistent field key (`NetQuakeRecordingState.observe` keying).
/// The Rust message enum has no `colors` variant, so that TS arm
/// has no counterpart here.
fn recording_field_key(message: &NetQuakeMessage) -> Option<String> {
    Some(match message {
        NetQuakeMessage::Baseline { state } => format!("baseline:{}", state.number),
        NetQuakeMessage::Name { slot, .. } => format!("name:{slot}"),
        NetQuakeMessage::Social { slot, .. } => format!("social:{slot}"),
        NetQuakeMessage::PlayerInfo { slot, .. } => format!("player-info:{slot}"),
        NetQuakeMessage::Frag { slot, .. } => format!("frags:{slot}"),
        NetQuakeMessage::Ping { slot, .. } => format!("ping:{slot}"),
        NetQuakeMessage::Stat { index, .. } => format!("stat:{index}"),
        NetQuakeMessage::LightStyle { index, .. } => format!("light-style:{index}"),
        NetQuakeMessage::SetView { .. } => "set-view".to_string(),
        NetQuakeMessage::SetAngle { .. } => "set-angle".to_string(),
        NetQuakeMessage::ClientData { .. } => "client-data".to_string(),
        NetQuakeMessage::CdTrack { .. } => "cd-track".to_string(),
        NetQuakeMessage::Time { .. } => "time".to_string(),
        NetQuakeMessage::Skybox { .. } => "skybox".to_string(),
        NetQuakeMessage::Finale { .. } => "finale".to_string(),
        NetQuakeMessage::Cutscene { .. } => "cutscene".to_string(),
        NetQuakeMessage::Intermission => "intermission".to_string(),
        _ => return None,
    })
}

/// Retained recording state (`NetQuakeRecordingState`): map signon
/// and current persistent client fields, never a packet history.
/// Fields keep first-insertion order, matching the TS `Map`.
#[derive(Clone, Debug, Default)]
pub struct Q1LiveRecordingState {
    info: Option<NetQuakeMessage>,
    statics: Vec<NetQuakeMessage>,
    fields: Vec<(String, NetQuakeMessage)>,
}

impl Q1LiveRecordingState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `observe(messages)`: retain one decoded batch.
    pub fn observe(&mut self, messages: &[NetQuakeMessage]) -> Result<(), String> {
        for message in messages {
            match message {
                NetQuakeMessage::ServerInfo { .. } => {
                    self.info = Some(message.clone());
                    self.statics.clear();
                    self.fields.clear();
                }
                NetQuakeMessage::Static { .. } | NetQuakeMessage::StaticSound { .. } => {
                    if self.statics.len() >= Q1_RECORDING_MAX_STATICS {
                        return Err(Q1_RECORDING_STATICS_MESSAGE.to_string());
                    }
                    self.statics.push(message.clone());
                }
                _ => {
                    if let Some(key) = recording_field_key(message) {
                        match self.fields.iter_mut().find(|(held, _)| *held == key) {
                            Some((_, held)) => *held = message.clone(),
                            None => self.fields.push((key, message.clone())),
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Has a `server-info` been retained (seed pre-condition)?
    pub fn has_info(&self) -> bool {
        self.info.is_some()
    }

    /// Seed messages in emission order (`seed` before serialization):
    /// info, signon 1, statics, fields, signon 2, signon 3.
    pub fn seed_messages(&self) -> Result<Vec<NetQuakeMessage>, String> {
        let info = self
            .info
            .clone()
            .ok_or_else(|| Q1_RECORDING_NO_INFO_MESSAGE.to_string())?;
        let mut messages = vec![info, NetQuakeMessage::Signon { stage: 1 }];
        messages.extend(self.statics.iter().cloned());
        messages.extend(self.fields.iter().map(|(_, message)| message.clone()));
        messages.push(NetQuakeMessage::Signon { stage: 2 });
        messages.push(NetQuakeMessage::Signon { stage: 3 });
        Ok(messages)
    }

    /// `seed(protocol)`: each seed message serialized on its own
    /// into a `q1` recording packet carrying `view_angles`.
    pub fn seed_packets(
        &self,
        protocol: Q1Protocol,
        rerelease_messages: RereleaseMessages,
        view_angles: [f64; 3],
    ) -> Result<Vec<Q1RecordingPacket>, String> {
        self.seed_messages()?
            .iter()
            .map(|message| {
                let mut buf = SizeBuf::new(Q1_RECORDING_SEED_BYTES);
                write_net_quake_message(&mut buf, protocol, message, rerelease_messages, true)?;
                Ok(Q1RecordingPacket {
                    message: buf.bytes().to_vec(),
                    view_angles,
                })
            })
            .collect()
    }
}

/// `Q1ClientLiveOptions`: spawn inputs for the live client.
pub struct Q1ClientLiveOptions<T: Q1DatagramTransport, H: Q1ClientLiveHost> {
    pub transport: T,
    pub remote: NetworkAddress,
    pub host: H,
    pub seat: SeatIdentity,
    pub protocol: Q1Protocol,
    pub rerelease_messages: quake_network::q1_decoder::RereleaseMessages,
    pub timeout_ms: Option<u64>,
}

/// Q1 live client: `Q1ClientNetwork` plus app-level admit/spawn,
/// commands, view, and frame orchestration.
pub struct Q1ClientLive<T: Q1DatagramTransport, H: Q1ClientLiveHost> {
    inner: Q1ClientNetwork<T, H>,
    /// `lastReceived` mirror for the live timeout gate.
    last_received: u64,
    /// Wire protocol (`decoder.protocol`) for `wire` / recording seed.
    protocol: Q1Protocol,
    rerelease_messages: RereleaseMessages,
    /// `recordingState` retention (fed by `observe_recording`).
    recording_state: Q1LiveRecordingState,
    /// `recordingSink` plus its detach token (`recording.attach`).
    recording_sink: Option<(u64, Box<dyn Q1RecordingSink>)>,
    next_recording_token: u64,
}

impl<T: Q1DatagramTransport, H: Q1ClientLiveHost> Q1ClientLive<T, H> {
    /// Spawn: validate the seat, then construct the net client in the
    /// connecting phase (handshake retries start on the first `poll`).
    pub fn spawn(options: Q1ClientLiveOptions<T, H>) -> Result<Self, String> {
        admit_q1_seat(&options.seat)?;
        let timeout_ms = options.timeout_ms;
        let protocol = options.protocol;
        let rerelease_messages = options.rerelease_messages;
        let inner = Q1ClientNetwork::new(Q1ClientNetworkOptions {
            transport: options.transport,
            remote: options.remote,
            host: options.host,
            seat: options.seat,
            protocol: options.protocol,
            rerelease_messages: options.rerelease_messages,
            timeout_ms,
        })?;
        Ok(Self {
            inner,
            last_received: 0,
            protocol,
            rerelease_messages,
            recording_state: Q1LiveRecordingState::new(),
            recording_sink: None,
            next_recording_token: 0,
        })
    }

    /// Current application phase.
    pub fn phase(&self) -> Q1LivePhase {
        self.inner.phase()
    }

    /// Application role (`"client"`).
    pub fn role(&self) -> &'static str {
        Q1_CLIENT_ROLE
    }

    /// Wire selection kind (`"source"`; protocol via `protocol()`).
    pub fn wire_kind(&self) -> &'static str {
        Q1_WIRE_KIND
    }

    /// Wire protocol (`decoder.protocol` in `get wire()`).
    pub fn protocol(&self) -> Q1Protocol {
        self.protocol
    }

    /// Feed one decoded batch to the recording retention
    /// (`recordingState.observe(messages)` in `poll`, before the
    /// signon feed). Call for every batch the host receives.
    pub fn observe_recording(&mut self, messages: &[NetQuakeMessage]) -> Result<(), String> {
        self.recording_state.observe(messages)
    }

    /// Forward one delivered payload to the attached sink
    /// (`recordingSink?.append({kind: "q1", message: delivered,
    /// viewAngles})` in `poll`, after the set-angle fold, so call
    /// after the host has received the batch). No-op unattached.
    pub fn append_recording(&mut self, delivered: &[u8]) -> Result<(), String> {
        let Some((_, sink)) = &mut self.recording_sink else {
            return Ok(());
        };
        sink.append(&Q1RecordingPacket {
            message: delivered.to_vec(),
            view_angles: self.inner.view_angles(),
        })
    }

    /// Is a recording sink attached?
    pub fn recording_attached(&self) -> bool {
        self.recording_sink.is_some()
    }

    /// `recording.seed()`: retained signon as demo seed packets.
    /// Requires the active phase.
    pub fn recording_seed(&self) -> Result<Q1RecordingSeed, String> {
        if self.inner.phase() != Q1ClientPhase::Active {
            return Err(Q1_RECORDING_SEED_MESSAGE.to_string());
        }
        Ok(Q1RecordingSeed {
            identity: Q1RecordingIdentity {
                protocol: q1_protocol_version(self.protocol),
                track: Q1_RECORDING_TRACK,
            },
            packets: self.recording_state.seed_packets(
                self.protocol,
                self.rerelease_messages,
                self.inner.view_angles(),
            )?,
        })
    }

    /// `recording.attach(sink)`: install the sink and return its
    /// detach token (the TS detach closure). Requires the active
    /// phase and no sink already attached.
    pub fn recording_attach(&mut self, sink: Box<dyn Q1RecordingSink>) -> Result<u64, String> {
        if self.recording_sink.is_some() || self.inner.phase() != Q1ClientPhase::Active {
            return Err(Q1_RECORDING_ATTACH_MESSAGE.to_string());
        }
        self.next_recording_token += 1;
        let token = self.next_recording_token;
        self.recording_sink = Some((token, sink));
        Ok(token)
    }

    /// Detach closure: clears the sink only if `token` is current.
    pub fn recording_detach(&mut self, token: u64) -> bool {
        if matches!(&self.recording_sink, Some((held, _)) if *held == token) {
            self.recording_sink = None;
            true
        } else {
            false
        }
    }

    /// Connected peer address (handshake port applied), if admitted.
    pub fn peer(&self) -> Option<&NetworkAddress> {
        self.inner.peer()
    }

    /// Tracked view angles (set-angle messages + submitted moves).
    pub fn view_angles(&self) -> [f64; 3] {
        self.inner.view_angles()
    }

    /// Retained game state (`server-info` plus baselines/journal).
    pub fn game_state(&self) -> Option<Q1LiveGameState> {
        self.inner.game_state()
    }

    /// Record a datagram receipt timestamp for the timeout gate.
    pub fn note_received(&mut self, now_ms: u64) {
        self.last_received = now_ms;
    }

    /// Last receipt timestamp (frame orchestration).
    pub fn last_received(&self) -> u64 {
        self.last_received
    }

    /// String command (`command(text)`): queues a reliable command
    /// once connected.
    pub fn command(&mut self, text: &str) -> Result<(), String> {
        self.inner.command(text)
    }

    /// Frame step (`poll`): handshake retries, datagram decode, signon
    /// feed, and reliable/unreliable transmission. Returns outbound
    /// datagrams for the caller to `flush`.
    pub fn frame(&mut self, now_ms: u64) -> Result<Vec<Q1LiveSend>, String> {
        self.inner.poll(now_ms)
    }

    /// Push outbound datagrams through the transport.
    pub fn flush(&mut self, sends: Vec<Q1LiveSend>) {
        self.inner.flush(sends);
    }

    /// Move submission (`submit`): one player move per call, suppressed
    /// for the first two move messages (signon window). Inert until
    /// active with a peer, matching the TS early return before the
    /// single-player gate.
    pub fn submit(
        &mut self,
        commands: &[Q1UserCommand],
    ) -> Result<Vec<Q1LiveSend>, String> {
        if !q1_moves_allowed(self.inner.phase()) || self.inner.peer().is_none() {
            return Ok(Vec::new());
        }
        check_q1_single_player(commands.len())?;
        self.inner.submit(commands)
    }

    /// Remote clients never publish authoritative state.
    pub fn publish() -> Result<(), String> {
        Q1ClientNetwork::<T, H>::publish()
    }

    /// `close`: flush a disconnect datagram, then retire.
    pub fn close(&mut self) -> Vec<Q1LiveSend> {
        self.inner.close()
    }
}

/// Live receive hook: decode-then-present lives in the net client; this
/// helper folds one decoded batch into the view (set-angle tracking)
/// without touching the network leg.
pub fn note_q1_messages(live_phase: Q1LivePhase, messages: &[NetQuakeMessage]) -> Option<[f64; 3]> {
    if q1_terminal(live_phase) {
        return None;
    }
    let mut angles: Option<[f64; 3]> = None;
    for message in messages {
        if let NetQuakeMessage::SetAngle { angles: raw } = message {
            angles = Some([raw.0[0] as f64, raw.0[1] as f64, raw.0[2] as f64]);
        }
    }
    angles
}
