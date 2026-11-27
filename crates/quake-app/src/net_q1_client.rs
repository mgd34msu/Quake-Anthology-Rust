// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_q1_client; in crates/quake-app/src/lib.rs
//! Q1 native NetQuake application client.
//! Port of `src/app/bootstrap/network/q1-client.ts` (`Q1ClientNetwork`,
//! `Q1ApplicationClientHost`, `Q1ClientNetworkOptions`) and the
//! types of `src/app/bootstrap/network/q1-types.ts`
//! (`Q1ApplicationMessage`, `Q1ApplicationGameState`,
//! `Q1ApplicationServerHost`, `Q1ServerNetworkOptions`;
//! `Q1ApplicationPlayer` is reused from `network_family_hosts`).
//!
//! The wire leg is the wave-7 `q1_host::NetQuakeHost` channel
//! (`NetQuakeChannel` reliable/unreliable datagrams), the Q1
//! connectionless handshake (`NetQuakeConnectClient`) and the signon
//! progression (`NetQuakeSignon`), all over the `DatagramTransport`
//! seam (loopback by value, no sockets). The simulation side
//! (message receipt, `Q1UserCommand` encoding, disconnect
//! notification) stays behind `Q1ApplicationClientHost`.
//!
//! Divergences: the TS `poll`/`submit` are `async`; the Rust loop is
//! synchronous, returns outbound datagrams for the caller to `flush`,
//! and the reliable queue is a plain `VecDeque` with a 4096-entry
//! admit cap (no `EventRing` in Rust). Recording
//! (`DemoRecordingSink` / `NetQuakeRecordingState`) is host-side;
//! the client only exposes the tracked view angles.

use std::collections::{BTreeMap, VecDeque};

use quake_contracts::identity::ClientId;
use quake_contracts::protocol::{Q1ProtocolIdentity, Q1UserCommand as ProtocolCommand};
use quake_contracts::session::{ActorCommand, SimulationOutput, SimulationPresentationEvent};
use quake_network::coord::SizeBuf;
use quake_network::endpoint::{same_address, NetworkAddress};
use quake_network::handshake::{NetQuakeConnectClient, NetQuakeConnectState};
use quake_network::q1_clientdata_reader::ClientData;
use quake_network::q1_decoder::{
    NetQuakeDecoder, NetQuakeMessage, NetQuakeServerInfo, RereleaseMessages,
};
use quake_network::q1_discovery::Q1Protocol;
use quake_network::q1_host::NetQuakeHost;
use quake_network::q1_move::{write_net_quake_move, Q1UserCommand as MoveCommand};
use quake_network::q1_signon::{write_client_string_command, NetQuakeSignon, SeatIdentity};
use quake_network::q1_temp_entities::TemporaryEntity;
use quake_network::q1_wire::{Q1ExtendedEntityState, WireVector};
use quake_network::session::WireAdmission;

pub use crate::network_family_hosts::Q1ApplicationPlayer;

/// `ApplicationNetworkPhase` subset used by the Q1 client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ClientPhase {
    Connecting,
    Loading,
    Active,
    Closed,
    Rejected,
}

/// `Q1ApplicationMessage`: `NetQuakeMessage` minus the `entity`
/// variant (`Exclude<NetQuakeMessage, { kind: "entity" }>` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ApplicationMessage {
    Nop,
    Disconnect,
    KilledMonster,
    FoundSecret,
    Intermission,
    SellScreen,
    BonusFlash,
    LevelCompleted,
    BackToLobby,
    Print {
        text: String,
    },
    CenterPrint {
        text: String,
    },
    StuffText {
        text: String,
    },
    Finale {
        text: String,
    },
    Cutscene {
        text: String,
    },
    Skybox {
        text: String,
    },
    Achievement {
        text: String,
    },
    BotChat {
        text: String,
    },
    RawPrint {
        text: String,
    },
    Chat {
        text: String,
    },
    ServerVars {
        text: String,
    },
    Time {
        seconds: f64,
    },
    Version {
        version: i64,
    },
    Stat {
        index: i64,
        value: i64,
    },
    SetView {
        entity: i64,
    },
    SetAngle {
        angles: WireVector,
    },
    ServerInfo {
        info: NetQuakeServerInfo,
    },
    LightStyle {
        index: i64,
        value: String,
    },
    Name {
        slot: i64,
        value: String,
    },
    Frag {
        slot: i64,
        value: i64,
    },
    ClientData {
        data: ClientData,
        weapon_alpha: i32,
    },
    Baseline {
        state: Q1ExtendedEntityState,
    },
    Static {
        state: Q1ExtendedEntityState,
    },
    Sound {
        entity: i64,
        channel: i64,
        index: i64,
        volume: i64,
        attenuation: f64,
        origin: WireVector,
    },
    StaticSound {
        entity: i64,
        channel: i64,
        index: i64,
        volume: i64,
        attenuation: f64,
        origin: WireVector,
    },
    StopSound {
        entity: i64,
        channel: i64,
    },
    LocalSound {
        index: i64,
    },
    Damage {
        armor: i64,
        blood: i64,
        source: WireVector,
    },
    Particle {
        origin: WireVector,
        direction: WireVector,
        count: i64,
        color: i64,
    },
    TemporaryEntity {
        effect: TemporaryEntity,
    },
    Pause {
        paused: bool,
    },
    Signon {
        stage: i64,
    },
    CdTrack {
        track: i64,
        loop_track: i64,
    },
    Fog {
        density: f64,
        color: WireVector,
        transition_seconds: f64,
    },
    SpawnedMonster {
        value: i64,
    },
    SetViews {
        value: i32,
    },
    Ping {
        slot: i64,
        value: i64,
    },
    Social {
        slot: i64,
        value: String,
    },
    PlayerInfo {
        slot: i64,
        value: String,
    },
    Sequence {
        value: i32,
    },
    PromptBegin {
        text: String,
        choices: i64,
    },
    PromptChoice {
        text: String,
        impulse: i64,
    },
    PromptClear,
}

impl From<Q1ApplicationMessage> for NetQuakeMessage {
    fn from(message: Q1ApplicationMessage) -> Self {
        match message {
            Q1ApplicationMessage::Nop => NetQuakeMessage::Nop,
            Q1ApplicationMessage::Disconnect => NetQuakeMessage::Disconnect,
            Q1ApplicationMessage::KilledMonster => NetQuakeMessage::KilledMonster,
            Q1ApplicationMessage::FoundSecret => NetQuakeMessage::FoundSecret,
            Q1ApplicationMessage::Intermission => NetQuakeMessage::Intermission,
            Q1ApplicationMessage::SellScreen => NetQuakeMessage::SellScreen,
            Q1ApplicationMessage::BonusFlash => NetQuakeMessage::BonusFlash,
            Q1ApplicationMessage::LevelCompleted => NetQuakeMessage::LevelCompleted,
            Q1ApplicationMessage::BackToLobby => NetQuakeMessage::BackToLobby,
            Q1ApplicationMessage::Print { text } => NetQuakeMessage::Print { text },
            Q1ApplicationMessage::CenterPrint { text } => NetQuakeMessage::CenterPrint { text },
            Q1ApplicationMessage::StuffText { text } => NetQuakeMessage::StuffText { text },
            Q1ApplicationMessage::Finale { text } => NetQuakeMessage::Finale { text },
            Q1ApplicationMessage::Cutscene { text } => NetQuakeMessage::Cutscene { text },
            Q1ApplicationMessage::Skybox { text } => NetQuakeMessage::Skybox { text },
            Q1ApplicationMessage::Achievement { text } => NetQuakeMessage::Achievement { text },
            Q1ApplicationMessage::BotChat { text } => NetQuakeMessage::BotChat { text },
            Q1ApplicationMessage::RawPrint { text } => NetQuakeMessage::RawPrint { text },
            Q1ApplicationMessage::Chat { text } => NetQuakeMessage::Chat { text },
            Q1ApplicationMessage::ServerVars { text } => NetQuakeMessage::ServerVars { text },
            Q1ApplicationMessage::Time { seconds } => NetQuakeMessage::Time { seconds },
            Q1ApplicationMessage::Version { version } => NetQuakeMessage::Version { version },
            Q1ApplicationMessage::Stat { index, value } => NetQuakeMessage::Stat { index, value },
            Q1ApplicationMessage::SetView { entity } => NetQuakeMessage::SetView { entity },
            Q1ApplicationMessage::SetAngle { angles } => NetQuakeMessage::SetAngle { angles },
            Q1ApplicationMessage::ServerInfo { info } => NetQuakeMessage::ServerInfo { info },
            Q1ApplicationMessage::LightStyle { index, value } => {
                NetQuakeMessage::LightStyle { index, value }
            }
            Q1ApplicationMessage::Name { slot, value } => NetQuakeMessage::Name { slot, value },
            Q1ApplicationMessage::Frag { slot, value } => NetQuakeMessage::Frag { slot, value },
            Q1ApplicationMessage::ClientData { data, weapon_alpha } => {
                NetQuakeMessage::ClientData { data, weapon_alpha }
            }
            Q1ApplicationMessage::Baseline { state } => NetQuakeMessage::Baseline { state },
            Q1ApplicationMessage::Static { state } => NetQuakeMessage::Static { state },
            Q1ApplicationMessage::Sound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            } => NetQuakeMessage::Sound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            },
            Q1ApplicationMessage::StaticSound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            } => NetQuakeMessage::StaticSound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            },
            Q1ApplicationMessage::StopSound { entity, channel } => {
                NetQuakeMessage::StopSound { entity, channel }
            }
            Q1ApplicationMessage::LocalSound { index } => NetQuakeMessage::LocalSound { index },
            Q1ApplicationMessage::Damage {
                armor,
                blood,
                source,
            } => NetQuakeMessage::Damage {
                armor,
                blood,
                source,
            },
            Q1ApplicationMessage::Particle {
                origin,
                direction,
                count,
                color,
            } => NetQuakeMessage::Particle {
                origin,
                direction,
                count,
                color,
            },
            Q1ApplicationMessage::TemporaryEntity { effect } => {
                NetQuakeMessage::TemporaryEntity { effect }
            }
            Q1ApplicationMessage::Pause { paused } => NetQuakeMessage::Pause { paused },
            Q1ApplicationMessage::Signon { stage } => NetQuakeMessage::Signon { stage },
            Q1ApplicationMessage::CdTrack { track, loop_track } => {
                NetQuakeMessage::CdTrack { track, loop_track }
            }
            Q1ApplicationMessage::Fog {
                density,
                color,
                transition_seconds,
            } => NetQuakeMessage::Fog {
                density,
                color,
                transition_seconds,
            },
            Q1ApplicationMessage::SpawnedMonster { value } => {
                NetQuakeMessage::SpawnedMonster { value }
            }
            Q1ApplicationMessage::SetViews { value } => NetQuakeMessage::SetViews { value },
            Q1ApplicationMessage::Ping { slot, value } => NetQuakeMessage::Ping { slot, value },
            Q1ApplicationMessage::Social { slot, value } => NetQuakeMessage::Social { slot, value },
            Q1ApplicationMessage::PlayerInfo { slot, value } => {
                NetQuakeMessage::PlayerInfo { slot, value }
            }
            Q1ApplicationMessage::Sequence { value } => NetQuakeMessage::Sequence { value },
            Q1ApplicationMessage::PromptBegin { text, choices } => {
                NetQuakeMessage::PromptBegin { text, choices }
            }
            Q1ApplicationMessage::PromptChoice { text, impulse } => {
                NetQuakeMessage::PromptChoice { text, impulse }
            }
            Q1ApplicationMessage::PromptClear => NetQuakeMessage::PromptClear,
        }
    }
}

impl TryFrom<NetQuakeMessage> for Q1ApplicationMessage {
    type Error = String;

    fn try_from(message: NetQuakeMessage) -> Result<Self, Self::Error> {
        match message {
            NetQuakeMessage::Nop => Ok(Q1ApplicationMessage::Nop),
            NetQuakeMessage::Disconnect => Ok(Q1ApplicationMessage::Disconnect),
            NetQuakeMessage::KilledMonster => Ok(Q1ApplicationMessage::KilledMonster),
            NetQuakeMessage::FoundSecret => Ok(Q1ApplicationMessage::FoundSecret),
            NetQuakeMessage::Intermission => Ok(Q1ApplicationMessage::Intermission),
            NetQuakeMessage::SellScreen => Ok(Q1ApplicationMessage::SellScreen),
            NetQuakeMessage::BonusFlash => Ok(Q1ApplicationMessage::BonusFlash),
            NetQuakeMessage::LevelCompleted => Ok(Q1ApplicationMessage::LevelCompleted),
            NetQuakeMessage::BackToLobby => Ok(Q1ApplicationMessage::BackToLobby),
            NetQuakeMessage::Print { text } => Ok(Q1ApplicationMessage::Print { text }),
            NetQuakeMessage::CenterPrint { text } => Ok(Q1ApplicationMessage::CenterPrint { text }),
            NetQuakeMessage::StuffText { text } => Ok(Q1ApplicationMessage::StuffText { text }),
            NetQuakeMessage::Finale { text } => Ok(Q1ApplicationMessage::Finale { text }),
            NetQuakeMessage::Cutscene { text } => Ok(Q1ApplicationMessage::Cutscene { text }),
            NetQuakeMessage::Skybox { text } => Ok(Q1ApplicationMessage::Skybox { text }),
            NetQuakeMessage::Achievement { text } => Ok(Q1ApplicationMessage::Achievement { text }),
            NetQuakeMessage::BotChat { text } => Ok(Q1ApplicationMessage::BotChat { text }),
            NetQuakeMessage::RawPrint { text } => Ok(Q1ApplicationMessage::RawPrint { text }),
            NetQuakeMessage::Chat { text } => Ok(Q1ApplicationMessage::Chat { text }),
            NetQuakeMessage::ServerVars { text } => Ok(Q1ApplicationMessage::ServerVars { text }),
            NetQuakeMessage::Time { seconds } => Ok(Q1ApplicationMessage::Time { seconds }),
            NetQuakeMessage::Version { version } => Ok(Q1ApplicationMessage::Version { version }),
            NetQuakeMessage::Stat { index, value } => {
                Ok(Q1ApplicationMessage::Stat { index, value })
            }
            NetQuakeMessage::SetView { entity } => Ok(Q1ApplicationMessage::SetView { entity }),
            NetQuakeMessage::SetAngle { angles } => Ok(Q1ApplicationMessage::SetAngle { angles }),
            NetQuakeMessage::ServerInfo { info } => Ok(Q1ApplicationMessage::ServerInfo { info }),
            NetQuakeMessage::LightStyle { index, value } => {
                Ok(Q1ApplicationMessage::LightStyle { index, value })
            }
            NetQuakeMessage::Name { slot, value } => Ok(Q1ApplicationMessage::Name { slot, value }),
            NetQuakeMessage::Frag { slot, value } => Ok(Q1ApplicationMessage::Frag { slot, value }),
            NetQuakeMessage::UpdateColors { .. } => Ok(Q1ApplicationMessage::Nop),
            NetQuakeMessage::ClientData { data, weapon_alpha } => {
                Ok(Q1ApplicationMessage::ClientData { data, weapon_alpha })
            }
            NetQuakeMessage::Entity { .. } => {
                Err("Q1ApplicationMessage excludes entity updates".to_string())
            }
            NetQuakeMessage::Baseline { state } => Ok(Q1ApplicationMessage::Baseline { state }),
            NetQuakeMessage::Static { state } => Ok(Q1ApplicationMessage::Static { state }),
            NetQuakeMessage::Sound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            } => Ok(Q1ApplicationMessage::Sound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            }),
            NetQuakeMessage::StaticSound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            } => Ok(Q1ApplicationMessage::StaticSound {
                entity,
                channel,
                index,
                volume,
                attenuation,
                origin,
            }),
            NetQuakeMessage::StopSound { entity, channel } => {
                Ok(Q1ApplicationMessage::StopSound { entity, channel })
            }
            NetQuakeMessage::LocalSound { index } => Ok(Q1ApplicationMessage::LocalSound { index }),
            NetQuakeMessage::Damage {
                armor,
                blood,
                source,
            } => Ok(Q1ApplicationMessage::Damage {
                armor,
                blood,
                source,
            }),
            NetQuakeMessage::Particle {
                origin,
                direction,
                count,
                color,
            } => Ok(Q1ApplicationMessage::Particle {
                origin,
                direction,
                count,
                color,
            }),
            NetQuakeMessage::TemporaryEntity { effect } => {
                Ok(Q1ApplicationMessage::TemporaryEntity { effect })
            }
            NetQuakeMessage::Pause { paused } => Ok(Q1ApplicationMessage::Pause { paused }),
            NetQuakeMessage::Signon { stage } => Ok(Q1ApplicationMessage::Signon { stage }),
            NetQuakeMessage::CdTrack { track, loop_track } => {
                Ok(Q1ApplicationMessage::CdTrack { track, loop_track })
            }
            NetQuakeMessage::Fog {
                density,
                color,
                transition_seconds,
            } => Ok(Q1ApplicationMessage::Fog {
                density,
                color,
                transition_seconds,
            }),
            NetQuakeMessage::SpawnedMonster { value } => {
                Ok(Q1ApplicationMessage::SpawnedMonster { value })
            }
            NetQuakeMessage::SetViews { value } => Ok(Q1ApplicationMessage::SetViews { value }),
            NetQuakeMessage::Ping { slot, value } => Ok(Q1ApplicationMessage::Ping { slot, value }),
            NetQuakeMessage::Social { slot, value } => {
                Ok(Q1ApplicationMessage::Social { slot, value })
            }
            NetQuakeMessage::PlayerInfo { slot, value } => {
                Ok(Q1ApplicationMessage::PlayerInfo { slot, value })
            }
            NetQuakeMessage::Sequence { value } => Ok(Q1ApplicationMessage::Sequence { value }),
            NetQuakeMessage::PromptBegin { text, choices } => {
                Ok(Q1ApplicationMessage::PromptBegin { text, choices })
            }
            NetQuakeMessage::PromptChoice { text, impulse } => {
                Ok(Q1ApplicationMessage::PromptChoice { text, impulse })
            }
            NetQuakeMessage::PromptClear => Ok(Q1ApplicationMessage::PromptClear),
        }
    }
}

/// `Q1ApplicationGameState`: server info plus retained baselines and
/// the signon message journal (entities excluded).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ApplicationGameState {
    pub info: NetQuakeServerInfo,
    pub baselines: BTreeMap<i32, Q1ExtendedEntityState>,
    pub signon: Vec<Q1ApplicationMessage>,
}

/// Admission outcome (`Q1ApplicationServerHost::admit`).
pub enum Q1ApplicationAdmission {
    Accepted(Q1ApplicationPlayer),
    Rejected(String),
}

/// `Q1ApplicationServerHost::frame` result.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ApplicationFrame {
    pub seconds: f64,
    pub messages: Vec<Q1ApplicationMessage>,
    pub reliable: Vec<Q1ApplicationMessage>,
    pub datagram: Vec<Q1ApplicationMessage>,
    pub entities: Vec<Q1ExtendedEntityState>,
}

/// `Q1ApplicationServerHost` in `q1-types.ts`.
pub trait Q1ApplicationServerHost {
    fn rejects(&self, address: &NetworkAddress) -> bool {
        let _ = address;
        false
    }
    fn protocol(&self) -> Q1ProtocolIdentity;
    fn max_clients(&self) -> u32;
    fn map_name(&self) -> String;
    fn supports_source_wire(&self) -> WireAdmission;
    fn admit(&mut self, from: &NetworkAddress) -> Q1ApplicationAdmission;
    fn carried_player(&self, client: &ClientId) -> Q1ApplicationPlayer;
    fn disconnect(&mut self, player: &Q1ApplicationPlayer, reason: &str);
    fn game_state(&self, player: &Q1ApplicationPlayer) -> Q1ApplicationGameState;
    fn spawn(&mut self, player: &Q1ApplicationPlayer) -> Vec<Q1ApplicationMessage>;
    fn frame(
        &mut self,
        player: &Q1ApplicationPlayer,
        output: &SimulationOutput,
    ) -> Q1ApplicationFrame;
    fn input(
        &mut self,
        player: &Q1ApplicationPlayer,
        command: &ProtocolCommand,
        sequence: u32,
    ) -> ActorCommand;
    fn command(&mut self, player: &Q1ApplicationPlayer, name: &str, args: &[String]);
    fn observe(&mut self, output: &SimulationOutput, events: &[SimulationPresentationEvent]);
    fn print(&mut self, text: &str);
}

/// `Q1ServerNetworkOptions` in `q1-types.ts`.
/// The TS `TAddress extends NetworkAddress` collapses to the
/// `NetworkAddress` already carried by [`Q1DatagramTransport`].
pub struct Q1ServerNetworkOptions<T: Q1DatagramTransport, H: Q1ApplicationServerHost> {
    pub transport: T,
    pub host: H,
    pub timeout_milliseconds: Option<f64>,
    pub trusted_networks_only: Option<bool>,
}

/// Datagram seam (`DatagramTransport<IpAddress | IpxAddress>`).
pub trait Q1DatagramTransport {
    fn send(&mut self, to: &NetworkAddress, bytes: &[u8]);
    fn poll(&mut self) -> Option<(NetworkAddress, Vec<u8>)>;
    fn is_closed(&self) -> bool {
        false
    }
    fn close(&mut self) {}
}

/// Client host seam (`Q1ApplicationClientHost`).
pub trait Q1ApplicationClientHost {
    /// Deliver decoded messages (drives the remote presentation).
    fn receive(&mut self, messages: &[NetQuakeMessage], now_ms: u64) -> Result<(), String>;
    /// Encode the submitted input into the wire move.
    fn encode_command(&mut self, command: &ProtocolCommand) -> MoveCommand;
    fn disconnected(&mut self, reason: &str);
}

/// `Q1ClientNetworkOptions`.
pub struct Q1ClientNetworkOptions<T: Q1DatagramTransport, H: Q1ApplicationClientHost> {
    pub transport: T,
    pub remote: NetworkAddress,
    pub host: H,
    pub seat: SeatIdentity,
    pub protocol: Q1Protocol,
    pub rerelease_messages: RereleaseMessages,
    pub timeout_ms: Option<u64>,
}

/// One outbound datagram (`poll`/`submit` return them; `flush` sends).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TransportSend {
    pub to: NetworkAddress,
    pub bytes: Vec<u8>,
}

fn protocol_version(protocol: Q1Protocol) -> i32 {
    match protocol {
        Q1Protocol::NetQuake => 15,
        Q1Protocol::FitzQuake => 666,
        Q1Protocol::Rmq { .. } => 999,
    }
}

fn protocol_flags(protocol: Q1Protocol) -> i32 {
    match protocol {
        Q1Protocol::Rmq { flags } => flags,
        _ => 0,
    }
}

fn with_port(address: &NetworkAddress, port: u32) -> NetworkAddress {
    let port = port as u16;
    match address {
        NetworkAddress::Ipv4 { host, .. } => NetworkAddress::Ipv4 { host: *host, port },
        NetworkAddress::Ipv6 { host, .. } => NetworkAddress::Ipv6 {
            host: host.clone(),
            port,
        },
        NetworkAddress::Loopback { id } => NetworkAddress::Loopback { id: id.clone() },
        NetworkAddress::Ipx { network, node, .. } => NetworkAddress::Ipx {
            network: *network,
            node: *node,
            port,
        },
    }
}

const RELIABLE_CAPACITY: usize = 4096;
const RELIABLE_RETRY_MS: u64 = 1000;
const MAX_MESSAGE_BYTES: usize = 8000;
const DISCONNECT_BYTES: [u8; 1] = [2];

/// Native NetQuake client (`Q1ClientNetwork`).
pub struct Q1ClientNetwork<T: Q1DatagramTransport, H: Q1ApplicationClientHost> {
    transport: T,
    remote: NetworkAddress,
    host: H,
    handshake: NetQuakeConnectClient,
    channel: NetQuakeHost,
    decoder: NetQuakeDecoder,
    signon: NetQuakeSignon,
    seat: SeatIdentity,
    protocol: Q1Protocol,
    phase: Q1ClientPhase,
    peer: Option<NetworkAddress>,
    last_received: u64,
    movement_messages: u32,
    reliable: VecDeque<Vec<u8>>,
    view_angles: [f64; 3],
    timeout_ms: u64,
    journal: Vec<NetQuakeMessage>,
    baselines: BTreeMap<i32, Q1ExtendedEntityState>,
}

impl<T: Q1DatagramTransport, H: Q1ApplicationClientHost> Q1ClientNetwork<T, H> {
    pub fn new(options: Q1ClientNetworkOptions<T, H>) -> Result<Self, String> {
        if options.seat.extension_flags.is_some() {
            return Err("Native NetQuake does not negotiate private extensions".to_string());
        }
        let protocol = options.protocol;
        Ok(Self {
            transport: options.transport,
            remote: options.remote,
            host: options.host,
            handshake: NetQuakeConnectClient::new(),
            channel: NetQuakeHost::new(MAX_MESSAGE_BYTES, 1024),
            decoder: NetQuakeDecoder::new(protocol, options.rerelease_messages, true),
            signon: NetQuakeSignon::new(options.seat.clone()),
            seat: options.seat,
            protocol,
            phase: Q1ClientPhase::Connecting,
            peer: None,
            last_received: 0,
            movement_messages: 0,
            reliable: VecDeque::new(),
            view_angles: [0.0; 3],
            timeout_ms: options.timeout_ms.unwrap_or(120_000),
            journal: Vec::new(),
            baselines: BTreeMap::new(),
        })
    }

    pub fn phase(&self) -> Q1ClientPhase {
        self.phase
    }

    pub fn peer(&self) -> Option<&NetworkAddress> {
        self.peer.as_ref()
    }

    pub fn view_angles(&self) -> [f64; 3] {
        self.view_angles
    }

    /// Retained game state (`Q1ApplicationGameState` projection).
    pub fn game_state(&self) -> Option<Q1ApplicationGameState> {
        let info = self
            .journal
            .iter()
            .rev()
            .find_map(|message| match message {
                NetQuakeMessage::ServerInfo { info } => Some(info.clone()),
                _ => None,
            })?;
        Some(Q1ApplicationGameState {
            info,
            baselines: self.baselines.clone(),
            signon: self
                .journal
                .iter()
                .filter(|m| !matches!(m, NetQuakeMessage::Entity { .. }))
                .filter_map(|m| Q1ApplicationMessage::try_from(m.clone()).ok())
                .collect(),
        })
    }

    fn admit_reliable(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        if self.reliable.len() >= RELIABLE_CAPACITY {
            return Err("NetQuake reliable queue is full".to_string());
        }
        self.reliable.push_back(bytes);
        Ok(())
    }

    /// String command (`command(text)`).
    pub fn command(&mut self, text: &str) -> Result<(), String> {
        if self.peer.is_none() {
            return Err("NetQuake client is not connected".to_string());
        }
        let mut buf = SizeBuf::new(MAX_MESSAGE_BYTES);
        write_client_string_command(&mut buf, text);
        self.admit_reliable(buf.data[..buf.offset].to_vec())
    }

    fn reject(&mut self, reason: &str) {
        self.phase = Q1ClientPhase::Rejected;
        self.host.disconnected(reason);
    }

    /// `poll`: handshake retries, datagram decode, signon feed, and
    /// reliable/unreliable transmission. Returns outbound datagrams.
    pub fn poll(&mut self, now: u64) -> Result<Vec<Q1TransportSend>, String> {
        let mut sends = Vec::new();
        if matches!(self.phase, Q1ClientPhase::Closed | Q1ClientPhase::Rejected) {
            return Ok(sends);
        }
        if self.peer.is_none() {
            if let Some(request) = self.handshake.next(now as i64) {
                sends.push(Q1TransportSend {
                    to: self.remote.clone(),
                    bytes: request,
                });
            }
            if let NetQuakeConnectState::Rejected { reason } = &self.handshake.state {
                let reason = reason.clone();
                self.reject(&reason);
                return Ok(sends);
            }
        }
        while let Some((from, payload)) = self.transport.poll() {
            let want = self.peer.as_ref().unwrap_or(&self.remote);
            if !same_address(&from, want, true) {
                continue;
            }
            if self.peer.is_none() {
                self.handshake.receive(&payload)?;
                match &self.handshake.state {
                    NetQuakeConnectState::Rejected { reason } => {
                        let reason = reason.clone();
                        self.reject(&reason);
                        break;
                    }
                    NetQuakeConnectState::Connected { port } => {
                        let port = *port;
                        let remote = self.remote.clone();
                        self.peer = Some(with_port(&remote, port));
                        self.phase = Q1ClientPhase::Loading;
                        self.last_received = now;
                    }
                    NetQuakeConnectState::Waiting { .. } => {}
                }
                continue;
            }
            let received = match self.channel.receive(&payload, now, RELIABLE_RETRY_MS) {
                Ok(received) => {
                    self.last_received = now;
                    received
                }
                Err(error) => {
                    self.reject(&error);
                    return Ok(sends);
                }
            };
            let peer = self.peer.clone().expect("peer connected");
            for reply in received.replies {
                sends.push(Q1TransportSend {
                    to: peer.clone(),
                    bytes: reply,
                });
            }
            let Some((_, delivered, _, _)) = received.delivery else {
                continue;
            };
            let messages = match self.decoder.decode(&delivered) {
                Ok(messages) => messages,
                Err(error) => {
                    self.reject(&error);
                    return Ok(sends);
                }
            };
            for message in &messages {
                if let NetQuakeMessage::ServerInfo { info } = message {
                    if info.max_clients < 1 || info.max_clients > 16 {
                        self.reject("Native NetQuake requires 1-16 scoreboard slots");
                        return Ok(sends);
                    }
                    self.signon = NetQuakeSignon::new(self.seat.clone());
                    self.movement_messages = 0;
                    self.phase = Q1ClientPhase::Loading;
                    self.journal.clear();
                    self.baselines.clear();
                }
                if let NetQuakeMessage::Baseline { state } = message {
                    self.baselines.insert(state.number, state.clone());
                }
            }
            self.journal.extend(messages.iter().cloned());
            self.host.receive(&messages, now)?;
            for message in &messages {
                if let NetQuakeMessage::SetAngle { angles } = message {
                    self.view_angles = [angles.0[0] as f64, angles.0[1] as f64, angles.0[2] as f64];
                }
            }
            for message in &messages {
                match message {
                    NetQuakeMessage::Signon { stage } => {
                        let response = self.signon.receive(*stage as i32)?;
                        if !response.is_empty() {
                            self.admit_reliable(response)?;
                        }
                    }
                    NetQuakeMessage::Entity { .. } => self.signon.first_entity(),
                    NetQuakeMessage::Disconnect => {
                        self.phase = Q1ClientPhase::Closed;
                        self.host.disconnected("Server disconnected");
                        return Ok(sends);
                    }
                    _ => {}
                }
            }
            if self.signon.active() {
                self.phase = Q1ClientPhase::Active;
            }
        }
        if self.peer.is_some() {
            if now.wrapping_sub(self.last_received) > self.timeout_ms {
                self.reject("Connection timed out");
                return Ok(sends);
            }
            if self.channel.can_send_reliable() {
                if let Some(bytes) = self.reliable.pop_front() {
                    self.channel.queue_reliable(&bytes);
                }
            }
            if let Some(packet) = self.channel.next(now)? {
                let peer = self.peer.clone().expect("peer connected");
                sends.push(Q1TransportSend {
                    to: peer,
                    bytes: packet,
                });
            }
        }
        Ok(sends)
    }

    /// Push outbound datagrams through the transport.
    pub fn flush(&mut self, sends: Vec<Q1TransportSend>) {
        for send in sends {
            self.transport.send(&send.to, &send.bytes);
        }
    }

    /// `submit`: one player move per call, suppressed for the first
    /// two move messages (signon window).
    pub fn submit(&mut self, commands: &[ProtocolCommand]) -> Result<Vec<Q1TransportSend>, String> {
        let mut sends = Vec::new();
        if self.phase != Q1ClientPhase::Active || self.peer.is_none() {
            return Ok(sends);
        }
        if commands.len() > 1 {
            return Err("A native NetQuake connection carries one player".to_string());
        }
        let peer = self.peer.clone().expect("peer connected");
        for command in commands {
            let move_command = self.host.encode_command(command);
            self.view_angles = move_command.view_angles;
            self.movement_messages += 1;
            if self.movement_messages <= 2 {
                continue;
            }
            let mut buf = SizeBuf::new(128);
            let wire = MoveCommand {
                acknowledged_server_time_seconds: self.decoder.time_seconds,
                ..move_command
            };
            write_net_quake_move(
                &mut buf,
                &wire,
                protocol_version(self.protocol),
                protocol_flags(self.protocol),
            );
            let packet = self.channel.unreliable(&buf.data[..buf.offset])?;
            sends.push(Q1TransportSend {
                to: peer.clone(),
                bytes: packet,
            });
        }
        Ok(sends)
    }

    /// Remote clients never publish authoritative state.
    pub fn publish() -> Result<(), String> {
        Err("Remote client cannot publish authoritative state".to_string())
    }

    /// `close`: flush a disconnect datagram, then retire.
    pub fn close(&mut self) -> Vec<Q1TransportSend> {
        let mut sends = Vec::new();
        if let Some(peer) = self.peer.take() {
            if self.phase != Q1ClientPhase::Closed {
                if let Ok(packet) = self.channel.unreliable(&DISCONNECT_BYTES) {
                    sends.push(Q1TransportSend {
                        to: peer,
                        bytes: packet,
                    });
                }
            }
        }
        self.phase = Q1ClientPhase::Closed;
        self.transport.close();
        sends
    }
}
