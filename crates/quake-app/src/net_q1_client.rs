// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_q1_client; in crates/quake-app/src/lib.rs
//! Q1 native NetQuake application client.
//! Port of `src/app/bootstrap/network/q1-client.ts` (`Q1ClientNetwork`,
//! `Q1ApplicationClientHost`, `Q1ClientNetworkOptions`) and the
//! client-side types of `src/app/bootstrap/network/q1-types.ts`
//! (`Q1ApplicationGameState`; `Q1ApplicationPlayer` is reused from
//! `network_family_hosts`).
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

use quake_contracts::protocol::Q1UserCommand as ProtocolCommand;
use quake_network::coord::SizeBuf;
use quake_network::endpoint::{same_address, NetworkAddress};
use quake_network::handshake::{NetQuakeConnectClient, NetQuakeConnectState};
use quake_network::q1_decoder::{
    NetQuakeDecoder, NetQuakeMessage, NetQuakeServerInfo, RereleaseMessages,
};
use quake_network::q1_discovery::Q1Protocol;
use quake_network::q1_host::NetQuakeHost;
use quake_network::q1_move::{write_net_quake_move, Q1UserCommand as MoveCommand};
use quake_network::q1_signon::{write_client_string_command, NetQuakeSignon, SeatIdentity};
use quake_network::q1_wire::Q1ExtendedEntityState;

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

/// `Q1ApplicationGameState`: server info plus retained baselines and
/// the signon message journal (entities excluded).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ApplicationGameState {
    pub info: NetQuakeServerInfo,
    pub baselines: BTreeMap<i32, Q1ExtendedEntityState>,
    pub signon: Vec<NetQuakeMessage>,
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
                .cloned()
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
        loop {
            let Some((from, payload)) = self.transport.poll() else {
                break;
            };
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
            let packet = self.channel.unreliable(&buf.data[..buf.offset].to_vec())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Loopback {
        inbox: VecDeque<(NetworkAddress, Vec<u8>)>,
        outbox: Vec<(NetworkAddress, Vec<u8>)>,
        closed: bool,
    }

    impl Loopback {
        fn new() -> Self {
            Self {
                inbox: VecDeque::new(),
                outbox: Vec::new(),
                closed: false,
            }
        }

        fn deliver(&mut self, from: NetworkAddress, bytes: Vec<u8>) {
            self.inbox.push_back((from, bytes));
        }
    }

    impl Q1DatagramTransport for Loopback {
        fn send(&mut self, to: &NetworkAddress, bytes: &[u8]) {
            self.outbox.push((to.clone(), bytes.to_vec()));
        }

        fn poll(&mut self) -> Option<(NetworkAddress, Vec<u8>)> {
            self.inbox.pop_front()
        }

        fn is_closed(&self) -> bool {
            self.closed
        }

        fn close(&mut self) {
            self.closed = true;
        }
    }

    struct NullHost {
        received: Vec<NetQuakeMessage>,
        disconnected: Option<String>,
    }

    impl Q1ApplicationClientHost for NullHost {
        fn receive(&mut self, messages: &[NetQuakeMessage], now_ms: u64) -> Result<(), String> {
            let _ = now_ms;
            self.received.extend(messages.iter().cloned());
            Ok(())
        }

        fn encode_command(&mut self, command: &ProtocolCommand) -> MoveCommand {
            MoveCommand {
                acknowledged_server_time_seconds: command.acknowledged_server_time_seconds,
                view_angles: [
                    command.view_angles.x as f64,
                    command.view_angles.y as f64,
                    command.view_angles.z as f64,
                ],
                forward_move: command.forward_move as i32,
                side_move: command.side_move as i32,
                up_move: command.up_move as i32,
                buttons: command.buttons as i32,
                impulse: command.impulse as i32,
            }
        }

        fn disconnected(&mut self, reason: &str) {
            self.disconnected = Some(reason.to_string());
        }
    }

    fn client() -> Q1ClientNetwork<Loopback, NullHost> {
        Q1ClientNetwork::new(Q1ClientNetworkOptions {
            transport: Loopback::new(),
            remote: NetworkAddress::Ipv4 {
                host: [127, 0, 0, 1],
                port: 27500,
            },
            host: NullHost {
                received: Vec::new(),
                disconnected: None,
            },
            seat: SeatIdentity {
                name: "Al".to_string(),
                color: 0x7a,
                spawn_parameters: "0 0 0".to_string(),
                extension_flags: None,
            },
            protocol: Q1Protocol::NetQuake,
            rerelease_messages: RereleaseMessages::KnownRetail,
            timeout_ms: None,
        })
        .unwrap()
    }

    #[test]
    fn private_extensions_rejected() {
        let result = Q1ClientNetwork::new(Q1ClientNetworkOptions {
            transport: Loopback::new(),
            remote: NetworkAddress::Ipv4 {
                host: [127, 0, 0, 1],
                port: 27500,
            },
            host: NullHost {
                received: Vec::new(),
                disconnected: None,
            },
            seat: SeatIdentity {
                name: "Al".to_string(),
                color: 0,
                spawn_parameters: String::new(),
                extension_flags: Some(1),
            },
            protocol: Q1Protocol::NetQuake,
            rerelease_messages: RereleaseMessages::KnownRetail,
            timeout_ms: None,
        });
        assert!(result.is_err());
    }

    #[test]
    fn handshake_emits_connect() {
        let mut client = client();
        let sends = client.poll(0).unwrap();
        assert_eq!(sends.len(), 1);
        assert_eq!(client.phase(), Q1ClientPhase::Connecting);
        assert!(client.command("say hi").is_err());
    }

    #[test]
    fn publish_always_fails() {
        assert!(Q1ClientNetwork::<Loopback, NullHost>::publish().is_err());
    }

    #[test]
    fn with_port_preserves_family() {
        let ipv4 = NetworkAddress::Ipv4 {
            host: [10, 0, 0, 2],
            port: 1,
        };
        assert_eq!(
            with_port(&ipv4, 27500),
            NetworkAddress::Ipv4 {
                host: [10, 0, 0, 2],
                port: 27500
            }
        );
        let ipx = NetworkAddress::Ipx {
            network: 1,
            node: [1, 2, 3, 4, 5, 6],
            port: 1,
        };
        assert_eq!(
            with_port(&ipx, 9),
            NetworkAddress::Ipx {
                network: 1,
                node: [1, 2, 3, 4, 5, 6],
                port: 9
            }
        );
    }
}
