// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_transports; in crates/quake-app/src/lib.rs
//! Live server/client network transports.
//! Ports of `app/bootstrap/network/q1.ts` (`Q1ServerNetwork`),
//! `q2.ts` (`Q2ServerNetwork`/`Q2ClientNetwork`) and
//! `q3.ts` (`Q3ServerNetwork`): the datagram poll/publish/close
//! loops, connectionless control, per-peer channels, timeouts and
//! heartbeats. Wire kernels live in `quake-network`; the
//! simulation/game boundary is a host trait seam (the TS
//! `*ApplicationServerHost` interfaces). Transport-level cuts
//! (MVD recording, server demos, downloads, KEX LAN, master
//! advertisement, authorization, pure checks, chat floods) are
//! not re-implemented here; where TS gates on them the behavior
//! is noted at the call site.

use std::collections::{HashMap, VecDeque};
use std::net::UdpSocket;
use std::time::{SystemTime, UNIX_EPOCH};

use quake_network::endpoint::{address_key, is_private_network_address, same_address, NetworkAddress};
use quake_network::handshake::{ConnectResult, NetQuakeControl};
use quake_network::nq_channel::NetQuakeChannel;
use quake_network::packet_queue::ReceiveEvent;
use quake_network::q1_move::{decode_net_quake_client, NetQuakeClientMessage};
use quake_network::q2_channel::{ChannelKind, ChannelSide, Q2Channel, Q2ChannelOptions, Q2ChannelProtocol, Q2ChannelReceive};
use quake_network::q2_connect::{read_q2_challenge, read_q2_connect, write_q2_connect, ConnectProtocol, Q2ConnectRequest};
use quake_network::q2_host::{connect_protocol_version, Q2ChallengeTable, Q2ClientHandshake, Q2HandshakeState};
use quake_network::q2_message::{msg_read_byte, msg_read_delta_usercmd, msg_read_long, msg_read_string, Q2SzBuf, Q2Usercmd};
use quake_network::q2_q3::{q2_out_of_band, read_q2_out_of_band};
use quake_network::q2_server_messages::{encode_q2_server_event, Q2ServerEvent};
use quake_network::q3_admission::{
    q3_is_lan_address, route_q3_sequenced_packet, Q3AcceptedConnect, Q3Address, Q3AdmissionSlot,
    Q3ServerAdmission, Q3ServerAdmissionBindings, Q3SlotPhase, Q3Challenge,
};
use quake_network::q3_client_message::{decode_client_message, DecodedClientMessage};
use quake_network::q3_connectionless::{decode_connectionless, encode_connectionless_text, Receiver as ClReceiver};
use quake_network::q3_message::MessageWriter;
use quake_network::q3_netchan::{ChannelResult, CollectDelivery};
use quake_network::q3_server::{Q3Phase, Q3ServerConnection};
use quake_network::services_admin::{q3_rcon_command, ConnectionlessGate, RconService};
use quake_network::transport::network_to_socket;

fn now_millis() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// One input command produced for the simulation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputCommand {
    pub player: u32,
    pub sequence: u32,
    /// Opaque codec bytes handed to the host's `input()`.
    pub bytes: Vec<u8>,
}

// ---------------------------------------------------------------- transport

/// Datagram transport seam (`network/common/transport.ts`).
pub trait DatagramTransport {
    fn local_address(&self) -> NetworkAddress;
    fn max_datagram_bytes(&self) -> usize;
    fn send(&self, to: &NetworkAddress, payload: &[u8]) -> Result<(), String>;
    fn poll(&self) -> Option<ReceiveEvent>;
    fn close(&self);
}

/// `UdpTransport` over a std `UdpSocket` (non-blocking drain).
pub struct UdpDatagramTransport {
    socket: UdpSocket,
    local: NetworkAddress,
    max_bytes: usize,
}

impl UdpDatagramTransport {
    pub fn bind(bind: &str, max_bytes: usize) -> Result<Self, String> {
        let socket = UdpSocket::bind(bind).map_err(|e| e.to_string())?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        let local = socket.local_addr().map_err(|e| e.to_string())?;
        let (host, port) = match local {
            std::net::SocketAddr::V4(a) => (format!("{}", a.ip()), a.port()),
            std::net::SocketAddr::V6(a) => (format!("{}", a.ip()), a.port()),
        };
        let parsed: NetworkAddress = if host.contains(':') {
            match host.parse::<std::net::IpAddr>() {
                Ok(_) => NetworkAddress::Ipv6 { host, port },
                Err(_) => return Err("Invalid IPv6 bind address".to_string()),
            }
        } else {
            let octets: Vec<u8> = host.split('.').filter_map(|o| o.parse::<u8>().ok()).collect();
            if octets.len() != 4 {
                return Err("Invalid IPv4 bind address".to_string());
            }
            NetworkAddress::Ipv4 { host: [octets[0], octets[1], octets[2], octets[3]], port }
        };
        Ok(Self { socket, local: parsed, max_bytes })
    }

    pub fn local_addr(&self) -> NetworkAddress {
        self.local.clone()
    }
}

impl DatagramTransport for UdpDatagramTransport {
    fn local_address(&self) -> NetworkAddress {
        self.local.clone()
    }
    fn max_datagram_bytes(&self) -> usize {
        self.max_bytes
    }
    fn send(&self, to: &NetworkAddress, payload: &[u8]) -> Result<(), String> {
        if payload.len() > self.max_bytes {
            return Err("Datagram exceeds transport limit".to_string());
        }
        let dest = network_to_socket(to).ok_or_else(|| "Invalid network port".to_string())?;
        self.socket.send_to(payload, dest).map(|_| ()).map_err(|e| e.to_string())
    }
    fn poll(&self) -> Option<ReceiveEvent> {
        let mut buf = vec![0u8; self.max_bytes + 1];
        match self.socket.recv_from(&mut buf) {
            Ok((count, from)) => {
                if from.port() == 0 {
                    return self.poll();
                }
                if count > self.max_bytes {
                    let from_addr = match from {
                        std::net::SocketAddr::V4(a) => NetworkAddress::Ipv4 { host: a.ip().octets(), port: a.port() },
                        std::net::SocketAddr::V6(a) => NetworkAddress::Ipv6 { host: a.ip().to_string(), port: a.port() },
                    };
                    return Some(ReceiveEvent::Dropped {
                        reason: quake_network::packet_queue::DropReason::Oversize,
                        from: from_addr,
                    });
                }
                let from_addr = match from {
                    std::net::SocketAddr::V4(a) => NetworkAddress::Ipv4 { host: a.ip().octets(), port: a.port() },
                    std::net::SocketAddr::V6(a) => NetworkAddress::Ipv6 { host: a.ip().to_string(), port: a.port() },
                };
                Some(ReceiveEvent::Packet { from: from_addr, payload: buf[..count].to_vec(), received_at: now_millis() as u64 })
            }
            Err(_) => None,
        }
    }
    fn close(&self) {
    }
}

// ---------------------------------------------------------------- shared

/// Parsed Q1 text command (`quakeWorldCommandArguments` = handshake).
fn q1_words(text: &str) -> Vec<String> {
    quake_network::handshake::quake_world_command_arguments(text)
}

// ---------------------------------------------------------------- Q1 server

/// Game boundary for `Q1ServerNetwork` (TS `Q1ApplicationServerHost`).
pub trait Q1Host {
    fn rejects(&self, address: &NetworkAddress) -> bool;
    fn admit(&mut self, address: &NetworkAddress) -> Result<u32, String>;
    fn disconnect(&mut self, player: u32, reason: &str);
    fn print(&mut self, text: &str);
    fn command(&mut self, player: u32, name: &str, args: &[String]);
    fn input(&mut self, player: u32, payload: &[u8], sequence: u32) -> Option<InputCommand>;
    /// Bytes for info+setview+signon(1) on connect and world change.
    fn bootstrap_reliable(&mut self, player: u32) -> Vec<u8>;
    /// Stage 1..3 signon bytes served on `prespawn`/`spawn`.
    fn signon_reliable(&mut self, player: u32, stage: u8) -> Vec<u8>;
    fn frame_reliable(&mut self, player: u32) -> Vec<u8>;
    fn frame_unreliable(&mut self, player: u32, seconds: f64) -> Vec<u8>;
    fn map_name(&self) -> String;
    fn max_clients(&self) -> u32;
    fn version(&self) -> i32;
}

struct Q1Peer {
    remote: NetworkAddress,
    player: u32,
    channel: NetQuakeChannel,
    stage: u8,
    reliable: VecDeque<Vec<u8>>,
    last_received: i64,
    heard: bool,
    sequence: u32,
}

/// `Q1ServerNetwork`.
pub struct Q1ServerNetwork<T: DatagramTransport> {
    transport: T,
    host: Box<dyn Q1Host>,
    gate: ConnectionlessGate,
    peers: HashMap<String, Q1Peer>,
    pending: Vec<InputCommand>,
    timeout_ms: i64,
    trusted_only: bool,
    closed: bool,
}

const Q1_MAX_PEERS_PER_ADDRESS: usize = 4;
const Q1_UNANSWERED_TIMEOUT_MS: i64 = 10_000;
const Q1_DEFAULT_TIMEOUT_MS: i64 = 65_000;

impl<T: DatagramTransport> Q1ServerNetwork<T> {
    pub fn new(transport: T, host: Box<dyn Q1Host>, timeout_ms: Option<i64>, trusted_only: bool) -> Self {
        Self {
            transport,
            host,
            gate: ConnectionlessGate::default(),
            peers: HashMap::new(),
            pending: Vec::new(),
            timeout_ms: timeout_ms.unwrap_or(Q1_DEFAULT_TIMEOUT_MS),
            trusted_only,
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn client_count(&self) -> usize {
        self.peers.len()
    }

    fn disconnect_peer(&mut self, key: String, reason: &str) {
        if let Some(mut peer) = self.peers.remove(&key) {
            let mut buf = quake_network::coord::SizeBuf::new(1024);
            quake_network::q1_message::write_net_quake_message(
                &mut buf,
                quake_network::q1_discovery::Q1Protocol::NetQuake,
                &quake_network::q1_decoder::NetQuakeMessage::Disconnect,
                quake_network::q1_decoder::RereleaseMessages::KnownRetail,
                true,
            )
            .ok();
            let wire = peer.channel.unreliable(&buf.bytes()).unwrap_or_default();
            let _ = self.transport.send(&peer.remote, &wire);
            self.pending.retain(|c| c.player != peer.player);
            self.host.disconnect(peer.player, reason);
        }
    }

    pub fn disconnect_client(&mut self, player: u32, reason: &str) -> bool {
        let key = self.peers.iter().find(|(_, p)| p.player == player).map(|(k, _)| k.clone());
        match key {
            Some(key) => {
                self.disconnect_peer(key, reason);
                true
            }
            None => false,
        }
    }

    pub fn poll(&mut self, now: i64) -> Vec<InputCommand> {
        if self.closed {
            return Vec::new();
        }
        loop {
            let Some(event) = self.transport.poll() else { break };
            let ReceiveEvent::Packet { from, payload, .. } = event else {
                if matches!(event, ReceiveEvent::Error { .. }) {
                    // print sink: error text is host-facing; keep parity minimal.
                }
                continue;
            };
            if self.trusted_only && !is_private_network_address(&from) {
                continue;
            }
            if self.host.rejects(&from) {
                continue;
            }
            // Connectionless NetQuake control: high word 0x8000.
            if payload.len() >= 4 && u32::from_le_bytes(payload[0..4].try_into().unwrap()) >> 16 == 0x8000 {
                if !self.gate.allow(&from, now as f64) {
                    continue;
                }
                let local = self.transport.local_address();
                let local_port = match &local {
                    NetworkAddress::Ipv4 { port, .. } | NetworkAddress::Ipv6 { port, .. } | NetworkAddress::Ipx { port, .. } => *port as u32,
                    NetworkAddress::Loopback { .. } => 0,
                };
                let map = self.host.map_name();
                let max = self.host.max_clients();
                let players = self.peers.len() as u8;
                let self_addr = address_key(&local, true);
                // Server-info / player-info / rule-info requests answer from
                // the pure dispatch; connect admits inline below.
                if let Ok(NetQuakeControl::ServerInfoRequest { game, .. }) =
                    quake_network::handshake::decode_control(&payload)
                {
                    if game == "QUAKE" {
                        let bytes = quake_network::handshake::encode_control(&NetQuakeControl::ServerInfo {
                            address: self_addr.clone(),
                            name: "Quake".to_string(),
                            map: map.clone(),
                            players,
                            max_players: max as u8,
                            version: 3,
                        });
                        let _ = self.transport.send(&from, &bytes);
                    }
                    continue;
                }
                let Ok(NetQuakeControl::ConnectRequest { game, version }) =
                    quake_network::handshake::decode_control(&payload)
                else {
                    continue;
                };
                if game != "QUAKE" || version != 3 {
                    continue;
                }
                // Admit-on-connect state machine mirrors q1.ts `connect()`.
                let key = address_key(&from, true);
                let existing = self.peers.contains_key(&key);
                let per_addr = self.peers.values().filter(|p| same_address(&p.remote, &from, false)).count();
                let mut admit_error: Option<String> = None;
                let mut admitted: Option<u32> = None;
                // Inline connect decision (host adapter above is for info only).
                let verdict = if existing {
                    ConnectResult::Accepted { port: local_port }
                } else if per_addr >= Q1_MAX_PEERS_PER_ADDRESS {
                    ConnectResult::Rejected { reason: "Too many connections from this address".to_string() }
                } else {
                    match self.host.admit(&from) {
                        Ok(player) => {
                            let bootstrap = self.host.bootstrap_reliable(player);
                            let channel = NetQuakeChannel::new(8000, 1024);
                            let mut peer = Q1Peer {
                                remote: from.clone(),
                                player,
                                channel,
                                stage: 1,
                                reliable: VecDeque::new(),
                                last_received: now,
                                heard: false,
                                sequence: 0,
                            };
                            peer.reliable.push_back(bootstrap);
                            self.peers.insert(key.clone(), peer);
                            admitted = Some(player);
                            ConnectResult::Accepted { port: local_port }
                        }
                        Err(reason) => {
                            admit_error = Some(reason.clone());
                            ConnectResult::Rejected { reason }
                        }
                    }
                };
                // Emit the answer packet for the decided verdict.
                let encoded = match &verdict {
                    ConnectResult::Accepted { port } => Some(quake_network::handshake::encode_control(&NetQuakeControl::Accept { port: *port })),
                    ConnectResult::Rejected { reason } => Some(quake_network::handshake::encode_control(&NetQuakeControl::Reject { reason: reason.clone() })),
                    ConnectResult::Retry => None,
                };
                if let Some(bytes) = encoded {
                    let _ = self.transport.send(&from, &bytes);
                }
                if let Some(err) = admit_error {
                    let _ = err;
                    continue;
                }
                let _ = admitted;
                continue;
            }
            let key = address_key(&from, true);
            let Some(peer) = self.peers.get_mut(&key) else { continue };
            let result = match peer.channel.receive(&payload, now as u64, 0) {
                Ok(r) => r,
                Err(err) => {
                    let player = peer.player;
                    let _ = player;
                    self.host.print(&err);
                    continue;
                }
            };
            {
                let peer = self.peers.get_mut(&key).unwrap();
                peer.last_received = now;
                peer.heard = true;
            }
            for reply in &result.replies {
                let remote = self.peers[&key].remote.clone();
                let _ = self.transport.send(&remote, reply);
            }
            let Some(delivery) = result.delivery else { continue };
            let (_kind, data, _seq, _dropped) = delivery;
            let version = self.host.version();
            let Ok(messages) = decode_net_quake_client(&data, version, 0) else {
                let player = self.peers[&key].player;
                let reason = "Truncated message";
                self.disconnect_peer(key.clone(), reason);
                let _ = player;
                continue;
            };
            for message in messages {
                if !self.peers.contains_key(&key) {
                    break;
                }
                match message {
                    NetQuakeClientMessage::StringCommand(text) => {
                        self.q1_command(&key, &text);
                    }
                    NetQuakeClientMessage::Disconnect => {
                        self.disconnect_peer(key.clone(), "Client disconnected");
                    }
                    NetQuakeClientMessage::Move(command) => {
                        let stage = self.peers[&key].stage;
                        if stage != 4 {
                            continue;
                        }
                        let ping = (self.source_seconds() - command.acknowledged_server_time_seconds).max(0.0) * 1000.0;
                        let seq = {
                            let peer = self.peers.get_mut(&key).unwrap();
                            let s = peer.sequence;
                            peer.sequence += 1;
                            s
                        };
                        let player = self.peers[&key].player;
                        let _ = ping;
                        let mut buf = quake_network::coord::SizeBuf::new(1024);
                        quake_network::q1_move::write_net_quake_move(&mut buf, &command, version, 0);
                        if let Some(cmd) = self.host.input(player, buf.bytes(), seq) {
                            self.pending.push(cmd);
                        }
                    }
                    NetQuakeClientMessage::Nop => {}
                }
            }
        }
        // Timeouts and reliable flush (q1.ts tail of poll).
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            let (heard, last) = {
                let peer = &self.peers[&key];
                (peer.heard, peer.last_received)
            };
            if !heard && now - last > Q1_UNANSWERED_TIMEOUT_MS {
                self.disconnect_peer(key.clone(), "Connection was not answered");
                continue;
            }
            if now - last > self.timeout_ms {
                self.disconnect_peer(key.clone(), "Connection timed out");
                continue;
            }
            if self.peers[&key].channel.can_send_reliable() {
                let next = self.peers.get_mut(&key).unwrap().reliable.pop_front();
                if let Some(bytes) = next {
                    self.peers.get_mut(&key).unwrap().channel.queue_reliable(&bytes);
                }
            }
            let out = self.peers.get_mut(&key).unwrap().channel.next(now as u64).ok().flatten();
            if let Some(bytes) = out {
                let remote = self.peers[&key].remote.clone();
                let _ = self.transport.send(&remote, &bytes);
            }
        }
        std::mem::take(&mut self.pending)
    }

    fn source_seconds(&self) -> f64 {
        0.0
    }

    fn q1_command(&mut self, key: &str, text: &str) {
        let words = q1_words(text);
        let name: String = words.first().cloned().unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let args: Vec<String> = words.iter().skip(1).cloned().collect();
        match name.as_str() {
            "ping" | "status" => {
                let map = self.host.map_name();
                let count = self.peers.len();
                let max = self.host.max_clients();
                let body = if name == "ping" {
                    format!("Client ping times:\n{} client(s) connected\n", count)
                } else {
                    format!("map: {}\nplayers: {} active ({} max)\n", map, count, max)
                };
                let mut buf = quake_network::coord::SizeBuf::new(1024);
                quake_network::q1_message::write_net_quake_message(
                    &mut buf,
                    quake_network::q1_discovery::Q1Protocol::NetQuake,
                    &quake_network::q1_decoder::NetQuakeMessage::Print { text: body },
                    quake_network::q1_decoder::RereleaseMessages::KnownRetail,
                    true,
                )
                .ok();
                if let Some(peer) = self.peers.get_mut(key) {
                    peer.reliable.push_back(buf.bytes().to_vec());
                }
            }
            "disconnect" => {
                self.disconnect_peer(key.to_string(), "Client disconnected");
            }
            "prespawn" => {
                let stage = self.peers[key].stage;
                if stage == 1 {
                    let player = self.peers[key].player;
                    let bytes = self.host.signon_reliable(player, 1);
                    self.peers.get_mut(key).unwrap().reliable.push_back(bytes);
                    self.peers.get_mut(key).unwrap().stage = 2;
                }
            }
            "spawn" => {
                let stage = self.peers[key].stage;
                if stage == 2 {
                    let player = self.peers[key].player;
                    let bytes = self.host.signon_reliable(player, 2);
                    self.peers.get_mut(key).unwrap().reliable.push_back(bytes);
                    self.peers.get_mut(key).unwrap().stage = 3;
                }
            }
            "begin" => {
                if self.peers[key].stage == 3 {
                    self.peers.get_mut(key).unwrap().stage = 4;
                }
            }
            "" => {}
            _ => {
                let player = self.peers[key].player;
                self.host.command(player, &name, &args);
            }
        }
    }

    /// `publish` (q1.ts): reliable flush + unreliable frame datagrams.
    pub fn publish(&mut self, now: i64, seconds: f64) {
        if self.closed {
            return;
        }
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            let player = self.peers[&key].player;
            let reliable = self.host.frame_reliable(player);
            if !reliable.is_empty() {
                self.peers.get_mut(&key).unwrap().reliable.push_back(reliable);
            }
            if self.peers[&key].channel.can_send_reliable() {
                let next = self.peers.get_mut(&key).unwrap().reliable.pop_front();
                if let Some(bytes) = next {
                    self.peers.get_mut(&key).unwrap().channel.queue_reliable(&bytes);
                }
            }
            let out = self.peers.get_mut(&key).unwrap().channel.next(now as u64).ok().flatten();
            if let Some(bytes) = out {
                let remote = self.peers[&key].remote.clone();
                let _ = self.transport.send(&remote, &bytes);
            }
            if self.peers[&key].stage != 4 {
                continue;
            }
            let unreliable = self.host.frame_unreliable(player, seconds);
            let wire = self.peers.get_mut(&key).unwrap().channel.unreliable(&unreliable).unwrap_or_default();
            let remote = self.peers[&key].remote.clone();
            let _ = self.transport.send(&remote, &wire);
        }
    }

    /// `submit` on a server throws (Server input must enter the batch).
    pub fn submit(&self, _commands: &[InputCommand], _now: i64) -> Result<(), String> {
        Err("Server input must enter the application input batch".to_string())
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            self.disconnect_peer(key, "Server shutdown");
        }
        self.closed = true;
        self.transport.close();
    }
}

// ---------------------------------------------------------------- Q2 server

/// Game boundary for `Q2ServerNetwork` (TS `Q2ApplicationServerHost`).
pub trait Q2Host {
    fn rejects(&self, address: &NetworkAddress) -> bool;
    fn admit(&mut self, address: &NetworkAddress, request: &Q2ConnectRequest) -> Result<u32, String>;
    fn disconnect(&mut self, player: u32, reason: &str);
    fn print(&mut self, text: &str);
    fn userinfo(&mut self, player: u32, text: &str);
    fn command(&mut self, player: u32, name: &str, args: &[String]);
    fn command_text(&mut self, player: u32, text: &str);
    fn input(&mut self, player: u32, payload: &[u8], sequence: u32) -> Option<InputCommand>;
    /// Reliable bytes for `new` (server-data + config paging handled by host).
    fn signon_reliable(&mut self, player: u32) -> Vec<u8>;
    fn frame_datagram(&mut self, player: u32) -> Vec<u8>;
    fn max_clients(&self) -> usize;
    fn protocol_version(&self) -> i64;
    fn protocol(&self) -> ConnectProtocol;
    fn status_text(&self) -> String;
    fn info_text(&self) -> String;
    fn master_addresses(&self) -> Vec<NetworkAddress>;
    fn rcon_password(&self) -> String;
    fn rcon_execute(&mut self, command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String>;
}

struct Q2Peer {
    remote: NetworkAddress,
    player: u32,
    qport: u16,
    channel: Q2Channel,
    protocol: Q2ChannelProtocol,
    active: bool,
    sequence: u32,
    last_received: i64,
    datagram: Vec<u8>,
    previous: Q2Usercmd,
    rate_sizes: [u32; 10],
    suppressed: u8,
    frame_history: HashMap<i32, Vec<u8>>,
}

impl Q2Peer {
    fn rate_total(&self) -> u32 {
        self.rate_sizes.iter().sum()
    }
}

/// One decoded Q2 client record.
#[allow(dead_code)]
enum Q2ClientRecord {
    Nop,
    Move { last_frame: i32, commands: [Q2Usercmd; 3] },
    Command(String),
    Userinfo(String),
}

/// Vanilla-arm `readQ2ClientMessages` (opcodes 1/2/3/4).
fn read_q2_client_records(bytes: &[u8]) -> Result<Vec<Q2ClientRecord>, String> {
    let mut buf = Q2SzBuf {
        allowoverflow: false,
        overflowed: false,
        data: bytes.to_vec(),
        maxsize: bytes.len(),
        cursize: bytes.len(),
        readcount: 0,
    };
    let mut out = Vec::new();
    let mut moved = false;
    let mut string_commands = 0usize;
    while buf.readcount < buf.cursize {
        let op = msg_read_byte(&mut buf);
        match op {
            1 => out.push(Q2ClientRecord::Nop),
            3 => out.push(Q2ClientRecord::Userinfo(msg_read_string(&mut buf))),
            4 => {
                let text = msg_read_string(&mut buf);
                string_commands += 1;
                if string_commands >= 8 {
                    continue;
                }
                out.push(Q2ClientRecord::Command(text));
            }
            2 => {
                if moved {
                    return Err("Multiple Q2 move commands in one packet".to_string());
                }
                moved = true;
                let last_frame = msg_read_long(&mut buf);
                let mut commands = [Q2Usercmd::default(), Q2Usercmd::default(), Q2Usercmd::default()];
                let mut from = Q2Usercmd::default();
                for slot in commands.iter_mut() {
                    let next = msg_read_delta_usercmd(&mut buf, &from);
                    *slot = next.clone();
                    from = next;
                }
                out.push(Q2ClientRecord::Move { last_frame, commands });
            }
            _ => return Err(format!("Unknown Q2 client opcode {op}")),
        }
        if buf.overflowed {
            return Err("Truncated Q2 client message".to_string());
        }
    }
    Ok(out)
}

fn q2_protocol_for(p: &ConnectProtocol) -> Q2ChannelProtocol {
    match p {
        ConnectProtocol::Classic => Q2ChannelProtocol::classic(),
        ConnectProtocol::Q2Pro(_) => Q2ChannelProtocol::q2pro(),
        ConnectProtocol::Kex => Q2ChannelProtocol::kex(),
        ConnectProtocol::R1Q2(_) => Q2ChannelProtocol { kind: quake_network::q2_channel::Q2ChannelProtocolKind::R1q2, version: 35 },
        ConnectProtocol::Rerelease => Q2ChannelProtocol { kind: quake_network::q2_channel::Q2ChannelProtocolKind::Rerelease, version: 1038 },
        ConnectProtocol::PrivateClassic => Q2ChannelProtocol { kind: quake_network::q2_channel::Q2ChannelProtocolKind::PrivateClassic, version: 4038 },
    }
}

/// `Q2ServerNetwork`.
pub struct Q2ServerNetwork<T: DatagramTransport> {
    transport: T,
    host: Box<dyn Q2Host>,
    gate: ConnectionlessGate,
    challenges: Q2ChallengeTable,
    peers: HashMap<String, Q2Peer>,
    pending: Vec<InputCommand>,
    timeout_ms: i64,
    last_heartbeat: i64,
    closed: bool,
}

const Q2_MAX_PEERS_PER_ADDRESS: usize = 8;
const Q2_RATE_MESSAGES: usize = 10;
const Q2_DEFAULT_TIMEOUT_MS: i64 = 125_000;

impl<T: DatagramTransport> Q2ServerNetwork<T> {
    pub fn new(transport: T, host: Box<dyn Q2Host>, timeout_ms: Option<i64>, random: Box<dyn FnMut() -> u32 + Send + 'static>) -> Self {
        Self {
            transport,
            host,
            gate: ConnectionlessGate::default(),
            challenges: Q2ChallengeTable::new(random),
            peers: HashMap::new(),
            pending: Vec::new(),
            timeout_ms: timeout_ms.unwrap_or(Q2_DEFAULT_TIMEOUT_MS),
            last_heartbeat: 0,
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn client_count(&self) -> usize {
        self.peers.len()
    }

    fn reply(&self, remote: &NetworkAddress, text: &str) {
        let _ = self.transport.send(remote, &q2_out_of_band(text));
    }

    fn drop_peer(&mut self, key: String, reason: &str) {
        if let Some(peer) = self.peers.remove(&key) {
            self.host.disconnect(peer.player, reason);
        }
    }

    fn send_via_channel(&mut self, key: &str, datagram: &[u8], now: i64) {
        let peer = self.peers.get_mut(key).unwrap();
        let remote = peer.remote.clone();
        let now_u32 = now as u32;
        let mut emit = |to: &NetworkAddress, bytes: &[u8]| -> bool {
            self.transport.send(to, bytes).is_ok()
        };
        let _ = peer.channel.send(&remote, datagram, now_u32, &mut emit);
    }

    /// Master heartbeat (TS `heartbeat`/`MasterHeartbeat`).
    pub fn heartbeat(&mut self, now: i64) {
        if self.closed || now - self.last_heartbeat < 5000 {
            return;
        }
        self.last_heartbeat = now;
        for master in self.host.master_addresses() {
            let _ = self.transport.send(&master, &q2_out_of_band("heartbeat\n"));
        }
    }

    fn q2_command(&mut self, key: &str, text: &str) {
        // Tokenize like TS `tokenizeCommand(text, "q2-classic")`.
        let words: Vec<String> = text.split_whitespace().map(|w| w.trim_matches('"').to_string()).collect();
        let Some(name) = words.first().cloned() else { return };
        let player = self.peers[key].player;
        match name.as_str() {
            "disconnect" => {
                self.drop_peer(key.to_string(), "Client disconnected");
                return;
            }
            "new" => {
                let bytes = self.host.signon_reliable(player);
                if let Some(peer) = self.peers.get_mut(key) {
                    let _ = peer.channel.queue_reliable(&bytes);
                    peer.active = false;
                }
                return;
            }
            "begin" => {
                if let Some(peer) = self.peers.get_mut(key) {
                    peer.active = true;
                }
                self.host.command(player, "begin", &[]);
                return;
            }
            _ => {}
        }
        let args: Vec<String> = words.iter().skip(1).cloned().collect();
        self.host.command(player, &name, &args);
    }

    fn process_message(&mut self, key: &str, bytes: &[u8], dropped: u32) {
        // Replay dropped moves like Q2CommandReplay pins full frames.
        let records = match read_q2_client_records(bytes) {
            Ok(r) => r,
            Err(err) => {
                self.host.print(&format!("{err}\n"));
                return;
            }
        };
        for record in records {
            if !self.peers.contains_key(key) {
                return;
            }
            match record {
                Q2ClientRecord::Nop => {}
                Q2ClientRecord::Command(text) => {
                    self.q2_command(key, &text);
                }
                Q2ClientRecord::Userinfo(text) => {
                    let player = self.peers[key].player;
                    self.host.userinfo(player, &text);
                }
                Q2ClientRecord::Move { last_frame: _, commands } => {
                    if !self.peers[key].active {
                        continue;
                    }
                    let player = self.peers[key].player;
                    let seq = {
                        let peer = self.peers.get_mut(key).unwrap();
                        let s = peer.sequence;
                        peer.sequence += 1;
                        s
                    };
                    // Replay: dropped<20 replays previous command.
                    let replay_prev = dropped > 0 && dropped < 20;
                    if replay_prev {
                        let prev_bytes = quake_network::move_cmd::encode_q2_move(&quake_network::move_cmd::MoveCommand {
                            angles: quake_contracts::math::Vec3 {
                                x: (self.peers[key].previous.angles[0] as f32) / 65536.0 * 360.0,
                                y: (self.peers[key].previous.angles[1] as f32) / 65536.0 * 360.0,
                                z: (self.peers[key].previous.angles[2] as f32) / 65536.0 * 360.0,
                            },
                            forward: self.peers[key].previous.forwardmove as i16,
                            side: self.peers[key].previous.sidemove as i16,
                            up: self.peers[key].previous.upmove as i16,
                            buttons: self.peers[key].previous.buttons as u16,
                            impulse: self.peers[key].previous.impulse as u8,
                        });
                        if let Some(cmd) = self.host.input(player, &prev_bytes, seq) {
                            self.pending.push(cmd);
                        }
                    }
                    let current = &commands[2];
                    let move_bytes = quake_network::move_cmd::encode_q2_move(&quake_network::move_cmd::MoveCommand {
                        angles: quake_contracts::math::Vec3 {
                            x: (current.angles[0] as f32) / 65536.0 * 360.0,
                            y: (current.angles[1] as f32) / 65536.0 * 360.0,
                            z: (current.angles[2] as f32) / 65536.0 * 360.0,
                        },
                        forward: current.forwardmove as i16,
                        side: current.sidemove as i16,
                        up: current.upmove as i16,
                        buttons: current.buttons as u16,
                        impulse: current.impulse as u8,
                    });
                    let _ = &commands;
                    if let Some(cmd) = self.host.input(player, &move_bytes, seq) {
                        self.pending.push(cmd);
                    }
                    self.peers.get_mut(key).unwrap().previous = commands[2].clone();
                }
            }
        }
    }

    fn connectionless(&mut self, from: &NetworkAddress, payload: &[u8], now: i64) -> bool {
        let Some(message) = read_q2_out_of_band(payload) else { return false };
        if !self.gate.allow(from, now as f64) {
            return true;
        }
        match message.command.as_str() {
            "status" => {
                let body = self.host.status_text();
                self.reply(from, &format!("print\n{body}"));
            }
            "info" => {
                let body = self.host.info_text();
                self.reply(from, &body);
            }
            "getchallenge" => {
                let protocols = vec![self.host.protocol()];
                let packet = self.challenges.reply(from, now, &protocols);
                let _ = self.transport.send(from, &packet);
            }
            "ping" => self.reply(from, "ack"),
            "connect" => {
                let request = match read_q2_connect(&message) {
                    Ok(r) => r,
                    Err(_) => return true,
                };
                if request.protocol != self.host.protocol() && connect_protocol_version(&request.protocol) != self.host.protocol_version() as i32 {
                    self.reply(from, "print\nUnsupported protocol.\n");
                    return true;
                }
                if !self.challenges.validate(from, request.challenge, now) {
                    self.reply(from, "print\nBad challenge.\n");
                    return true;
                }
                let key = address_key(from, true);
                if self.peers.contains_key(&key) {
                    self.reply(from, "client_connect\n");
                    return true;
                }
                let per_addr = self.peers.values().filter(|p| same_address(&p.remote, from, false)).count();
                if per_addr >= Q2_MAX_PEERS_PER_ADDRESS {
                    self.reply(from, "print\nToo many connections from this address.\n");
                    return true;
                }
                if self.peers.len() + 1 > self.host.max_clients() {
                    self.reply(from, "print\nServer is full.\n");
                    return true;
                }
                let player = match self.host.admit(from, &request) {
                    Ok(p) => p,
                    Err(reason) => {
                        self.reply(from, &format!("print\n{reason}\n"));
                        return true;
                    }
                };
                let protocol = q2_protocol_for(&request.protocol);
                let kind = if request.channel_new { ChannelKind::New } else { ChannelKind::Old };
                let mut options = Q2ChannelOptions::new(ChannelSide::Server, protocol, kind, request.qport as u16);
                options.payload_bytes = Some(request.payload_bytes as usize);
                options.max_datagram_bytes = Some(self.transport.max_datagram_bytes());
                options.compress = request.compression;
                let channel = match Q2Channel::new(options) {
                    Ok(c) => c,
                    Err(err) => {
                        self.reply(from, &format!("print\n{err}\n"));
                        return true;
                    }
                };
                self.peers.insert(
                    key,
                    Q2Peer {
                        remote: from.clone(),
                        player,
                        qport: request.qport as u16,
                        channel,
                        protocol,
                        active: false,
                        sequence: 0,
                        last_received: now,
                        datagram: Vec::new(),
                        previous: Q2Usercmd::default(),
                        rate_sizes: [0; Q2_RATE_MESSAGES],
                        suppressed: 0,
                        frame_history: HashMap::new(),
                    },
                );
                self.reply(from, "client_connect\n");
            }
            "rcon" => {
                // handleQ2Rcon parity: password is argument 0.
                let supplied = message.arguments.first().cloned().unwrap_or_default();
                let ok = {
                    let expected = self.host.rcon_password();
                    !expected.is_empty() && quake_network::rcon_guard::password_matches(&expected, &supplied)
                };
                if ok {
                    let command = message.arguments.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                    let mut out = String::new();
                    let mut sink = |part: &str| out.push_str(part);
                    let _ = self.host.rcon_execute(&command, &mut sink);
                    self.reply(from, &format!("print\n{out}"));
                } else {
                    self.reply(from, "print\nBad rconpassword.\n");
                }
            }
            _ => {}
        }
        true
    }

    pub fn poll(&mut self, now: i64) -> Vec<InputCommand> {
        if self.closed {
            return Vec::new();
        }
        self.heartbeat(now);
        loop {
            let Some(event) = self.transport.poll() else { break };
            let ReceiveEvent::Packet { from, payload, .. } = event else { continue };
            if self.host.rejects(&from) {
                continue;
            }
            let key = address_key(&from, true);
            // Sequenced leg requires an admitted peer; probe by key first.
            if self.connectionless(&from, &payload, now) {
                continue;
            }
            // Q2 port-based fallback (q2.ts): same host, qport match.
            let mut found = if self.peers.contains_key(&key) {
                Some(key.clone())
            } else {
                self.peers
                    .iter()
                    .find(|(_, p)| {
                        same_address(&p.remote, &from, false)
                            && payload.len() >= 10
                            && ((p.protocol.version == 34
                                && u16::from_le_bytes([payload[8], payload[9]]) == p.qport)
                                || (p.protocol.version != 34 && payload[8] == (p.qport & 0xff) as u8))
                    })
                    .map(|(k, _)| k.clone())
            };
            // qport fallback needs the stored qport; reuse incoming-seq probe above only.
            let Some(key) = found.take() else { continue };
            let result = self.peers.get_mut(&key).unwrap().channel.receive(&payload, now as u32);
            match result {
                Q2ChannelReceive::Message { bytes, dropped, .. } => {
                    self.peers.get_mut(&key).unwrap().last_received = now;
                    // Address migration (q2.ts): rekey on changed source.
                    if !same_address(&self.peers[&key].remote, &from, true) {
                        let new_key = address_key(&from, true);
                        let mut peer = self.peers.remove(&key).unwrap();
                        peer.remote = from.clone();
                        self.peers.insert(new_key.clone(), peer);
                        self.process_message(&new_key, &bytes, dropped);
                    } else {
                        self.process_message(&key, &bytes, dropped);
                    }
                }
                Q2ChannelReceive::Fragment { .. } | Q2ChannelReceive::Rejected { .. } => {}
            }
        }
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            let last = self.peers[&key].last_received;
            if now - last > self.timeout_ms {
                let reason = "Connection timed out";
                self.drop_peer(key.clone(), reason);
                continue;
            }
            if !self.peers[&key].active && self.peers[&key].channel.should_update(now as u32) {
                self.send_via_channel(&key, &[], now);
            }
        }
        std::mem::take(&mut self.pending)
    }

    /// `publish` (q2.ts `publishPeer` essentials, without MVD/demo legs).
    pub fn publish(&mut self, now: i64) {
        if self.closed {
            return;
        }
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            if !self.peers.contains_key(&key) {
                continue;
            }
            let player = self.peers[&key].player;
            if !self.peers[&key].active {
                continue;
            }
            // Reliable bytes from the host (events, server data).
            let reliable = self.host.frame_datagram(player);
            // `frame_datagram` returns the already-encoded unreliable
            // payload; reliable legs (events/signon) are queued via
            // `queue_reliable` by the host's signon/event seam.
            // Rate window (SV_RateDrop).
            let is_loopback = matches!(self.peers[&key].remote, NetworkAddress::Loopback { .. });
            if !is_loopback {
                let frame_no = self.peers[&key].channel.outgoing_sequence();
                let slot = (frame_no as usize) % Q2_RATE_MESSAGES;
                if self.peers[&key].rate_total() > 5000 {
                    // Suppress like TS: clear slot, reset datagram.
                    self.peers.get_mut(&key).unwrap().rate_sizes[slot] = 0;
                    self.peers.get_mut(&key).unwrap().suppressed =
                        self.peers[&key].suppressed.saturating_add(1);
                    self.peers.get_mut(&key).unwrap().datagram.clear();
                    self.send_via_channel(&key, &[], now);
                    continue;
                }
                self.peers.get_mut(&key).unwrap().rate_sizes[slot] = reliable.len() as u32;
            }
            self.send_via_channel(&key, &reliable, now);
            // Retain frame for delta history.
            let seq = self.peers[&key].channel.outgoing_sequence();
            self.peers.get_mut(&key).unwrap().frame_history.insert(seq as i32, reliable.clone());
            while self.peers[&key].frame_history.len() > 16 {
                let oldest = *self.peers[&key].frame_history.keys().min().unwrap();
                self.peers.get_mut(&key).unwrap().frame_history.remove(&oldest);
            }
        }
    }

    /// Queue one encoded server event on the peer's reliable stream.
    pub fn queue_reliable(&mut self, player: u32, event: &Q2ServerEvent) -> Result<(), String> {
        let key = self.peers.iter().find(|(_, p)| p.player == player).map(|(k, _)| k.clone());
        let Some(key) = key else { return Err("Unknown player".to_string()) };
        let protocol = self.peers[&key].protocol;
        let bytes = encode_q2_server_event(protocol, event)?;
        self.peers.get_mut(&key).unwrap().channel.queue_reliable(&bytes)
    }

    pub fn disconnect_client(&mut self, player: u32, reason: &str) -> bool {
        let key = self.peers.iter().find(|(_, p)| p.player == player).map(|(k, _)| k.clone());
        let Some(key) = key else { return false };
        // svc_disconnect + svc_print then drop (q2.ts).
        let _ = self.queue_reliable(player, &Q2ServerEvent::Print { level: 2, text: format!("{reason}\n") });
        let _ = self.queue_reliable(player, &Q2ServerEvent::Disconnect);
        self.send_via_channel(&key, &[], now_millis());
        self.drop_peer(key, reason);
        true
    }

    pub fn submit(&self, _commands: &[InputCommand], _now: i64) -> Result<(), String> {
        Err("Q2 server commands must enter the authoritative application input batch".to_string())
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            let _ = self.queue_reliable(self.peers[&key].player, &Q2ServerEvent::Disconnect);
            self.send_via_channel(&key, &[], now_millis());
            let player = self.peers[&key].player;
            self.host.disconnect(player, "Server shutdown");
        }
        self.peers.clear();
        self.pending.clear();
        self.transport.close();
    }
}

// ---------------------------------------------------------------- Q2 client

/// Client boundary for `Q2ClientNetwork`.
pub trait Q2ClientHost {
    fn print(&mut self, text: &str);
    fn disconnected(&mut self, reason: &str);
    fn command(&mut self, command: &InputCommand) -> Option<InputCommand>;
    fn receive_bytes(&mut self, bytes: &[u8], now: i64) -> Result<(), String>;
    fn prepare_game_state(&mut self) -> Result<(), String>;
    /// Phase gate: `active` means moves may be submitted.
    fn is_active(&self) -> bool;
    fn userinfo(&self) -> String;
    fn social_id(&self) -> String;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ClientPhase {
    Challenging,
    Connecting,
    Loading,
    Active,
    Rejected,
    Closed,
}

/// `Q2ClientNetwork`.
pub struct Q2ClientNetwork<T: DatagramTransport> {
    transport: T,
    host: Box<dyn Q2ClientHost>,
    remote: NetworkAddress,
    handshake: Q2ClientHandshake,
    channel: Option<Q2Channel>,
    phase: Q2ClientPhase,
    last_received: Option<i64>,
    pending_moves: Vec<InputCommand>,
    timeout_ms: i64,
    closed: bool,
}

impl<T: DatagramTransport> Q2ClientNetwork<T> {
    pub fn new(
        transport: T,
        host: Box<dyn Q2ClientHost>,
        remote: NetworkAddress,
        preferences: Vec<ConnectProtocol>,
        qport: i64,
        timeout_ms: Option<i64>,
    ) -> Result<Self, String> {
        let userinfo = host.userinfo();
        let social = host.social_id();
        let max_payload = (transport.max_datagram_bytes().saturating_sub(12)).min(4086) as i64;
        let handshake = Q2ClientHandshake::new(remote.clone(), preferences, qport, move || userinfo.clone(), max_payload, 3000, move || social.clone())?;
        Ok(Self {
            transport,
            host,
            remote,
            handshake,
            channel: None,
            phase: Q2ClientPhase::Challenging,
            last_received: None,
            pending_moves: Vec::new(),
            timeout_ms: timeout_ms.unwrap_or(120_000),
            closed: false,
        })
    }

    pub fn phase(&self) -> Q2ClientPhase {
        if self.closed {
            Q2ClientPhase::Closed
        } else {
            self.phase
        }
    }

    /// `command("disconnect")` + flush (q2.ts `close` preamble).
    fn send_disconnect(&mut self) {
        if let Some(channel) = self.channel.as_mut() {
            let remote = self.remote.clone();
            let mut emit = |to: &NetworkAddress, bytes: &[u8]| -> bool { self.transport.send(to, bytes).is_ok() };
            let _ = channel.queue_reliable(&quake_network::q2_client_control::encode_q2_client_control(
                &quake_network::q2_client_control::Q2ClientControl::Command("disconnect".to_string()),
                false,
            ));
            let now = now_millis() as u32;
            let _ = channel.send(&remote, &[], now, &mut emit);
        }
    }

    pub fn poll(&mut self, now: i64) -> Vec<InputCommand> {
        if self.closed || matches!(self.phase, Q2ClientPhase::Closed | Q2ClientPhase::Rejected) {
            return Vec::new();
        }
        if self.channel.is_none() {
            if let Some(packet) = self.handshake.poll(now) {
                let remote = self.remote.clone();
                let _ = self.transport.send(&remote, &packet);
            }
        }
        loop {
            let Some(event) = self.transport.poll() else { break };
            let ReceiveEvent::Packet { from, payload, .. } = event else { continue };
            if !same_address(&from, &self.remote, true) {
                continue;
            }
            self.last_received = Some(now);
            if let Some(message) = read_q2_out_of_band(&payload) {
                if message.command == "print" {
                    self.host.print(&message.body);
                }
                let from_clone = from.clone();
                self.handshake.receive(&from_clone, &message);
                match &self.handshake.state {
                    Q2HandshakeState::Connecting { .. } => self.phase = Q2ClientPhase::Connecting,
                    Q2HandshakeState::Rejected { reason } => {
                        let reason = reason.clone();
                        self.phase = Q2ClientPhase::Rejected;
                        self.host.disconnected(&reason);
                    }
                    Q2HandshakeState::Connected { request, .. } => {
                        if self.channel.is_none() {
                            let protocol = q2_protocol_for(&request.protocol);
                            let kind = if request.channel_new { ChannelKind::New } else { ChannelKind::Old };
                            let mut options = Q2ChannelOptions::new(ChannelSide::Client, protocol, kind, request.qport as u16);
                            options.payload_bytes = Some(request.payload_bytes as usize);
                            options.max_datagram_bytes = Some(self.transport.max_datagram_bytes());
                            if let Ok(channel) = Q2Channel::new(options) {
                                self.channel = Some(channel);
                                self.phase = Q2ClientPhase::Loading;
                                // `new` command opens the signon.
                                if let Some(channel) = self.channel.as_mut() {
                                    let _ = channel.queue_reliable(&quake_network::q2_client_control::encode_q2_client_control(
                                        &quake_network::q2_client_control::Q2ClientControl::Command("new".to_string()),
                                        request.protocol == ConnectProtocol::Kex,
                                    ));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            } else if let Some(channel) = self.channel.as_mut() {
                let result = channel.receive(&payload, now as u32);
                match result {
                    Q2ChannelReceive::Message { bytes, .. } =>
                    {
                        match self.host.receive_bytes(&bytes, now) {
                        Ok(()) => {}
                        Err(err) => {
                            // Q2ServerDropError leg: tell the server, leave, report.
                            self.send_disconnect();
                            self.phase = Q2ClientPhase::Rejected;
                            self.host.disconnected(&err);
                            return Vec::new();
                        }
                        }
                        if self.host.is_active() {
                            self.phase = Q2ClientPhase::Active;
                        }
                    },
                    Q2ChannelReceive::Fragment { .. } | Q2ChannelReceive::Rejected { .. } => {}
                }
            }
        }
        if let Some(last) = self.last_received {
            if now - last > self.timeout_ms {
                self.phase = Q2ClientPhase::Rejected;
                self.host.disconnected("Connection timed out");
                return Vec::new();
            }
        }
        // Move flush (q2.ts sendPending): frames flow once sequenced
        // messages arrive; the host's `is_active` gates submission only.
        if let Some(channel) = self.channel.as_mut() {
            let remote = self.remote.clone();
            let now_u32 = now as u32;
            let moves = std::mem::take(&mut self.pending_moves);
            for command in moves {
                let mut emit = |to: &NetworkAddress, bytes: &[u8]| -> bool { self.transport.send(to, bytes).is_ok() };
                let _ = channel.send(&remote, &command.bytes, now_u32, &mut emit);
            }
            if channel.should_update(now_u32) {
                let mut emit = |to: &NetworkAddress, bytes: &[u8]| -> bool { self.transport.send(to, bytes).is_ok() };
                let _ = channel.send(&remote, &[], now_u32, &mut emit);
            }
        }
        Vec::new()
    }

    pub fn submit(&mut self, commands: &[InputCommand], _now: i64) -> Result<(), String> {
        if self.phase != Q2ClientPhase::Active {
            return Ok(());
        }
        if commands.len() > 1 {
            return Err("A native Q2 connection carries one player; use independent connections for local seats".to_string());
        }
        self.pending_moves.extend(commands.iter().cloned());
        Ok(())
    }

    pub fn publish(&self, _now: i64) -> Result<(), String> {
        Err("Remote Q2 client cannot publish authoritative server state".to_string())
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.phase = Q2ClientPhase::Closed;
        self.send_disconnect();
        self.pending_moves.clear();
        self.transport.close();
    }
}

// ---------------------------------------------------------------- Q3 server

/// Game boundary for `Q3ServerNetwork` (TS `Q3ApplicationServerHost`).
/// Single-threaded seam: admission and per-peer connection bindings
/// share one `Rc<RefCell<...>>` owner because the kernel traits take
/// `&self`/`&mut self` outside the network borrow.
pub trait Q3Host {
    fn rejects(&self, address: &NetworkAddress) -> bool;
    fn admit(&mut self, request: &Q3AcceptedConnect) -> Result<u32, String>;
    fn disconnect(&mut self, player: u32, reason: &str);
    fn print(&mut self, text: &str);
    fn command(&mut self, player: u32, name: &str, args: &[String]);
    fn userinfo(&mut self, player: u32, text: &str);
    fn input(&mut self, player: u32, payload: &[u8], sequence: u32) -> Option<InputCommand>;
    fn gamestate(&mut self, player: u32) -> Vec<u8>;
    fn snapshot(&mut self, player: u32) -> Vec<u8>;
    fn status(&self, challenge: &str, status: bool) -> String;
    fn max_clients(&self) -> usize;
    fn server_id(&self) -> i32;
    fn restarted_server_id(&self) -> i32;
    fn checksum_feed(&self) -> i64;
    fn time_ms(&self) -> i64;
    fn masters(&self) -> Vec<NetworkAddress>;
    fn rcon_password(&self) -> String;
    fn rcon_execute(&mut self, command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String>;
    fn flood_protect(&self) -> bool;
    fn pure(&self) -> bool;
}

fn net_to_q3(address: &NetworkAddress) -> Option<Q3Address> {
    match address {
        NetworkAddress::Ipv4 { host, port } => Some(Q3Address::Ipv4 { host: *host, port: *port as u32 }),
        NetworkAddress::Ipx { network, node, port } => Some(Q3Address::Ipx { network: *network, node: *node, port: *port as u32 }),
        NetworkAddress::Loopback { .. } => Some(Q3Address::Loopback),
        NetworkAddress::Ipv6 { .. } => None,
    }
}

fn q3_to_net(address: &Q3Address) -> Option<NetworkAddress> {
    match address {
        Q3Address::Loopback => Some(NetworkAddress::Loopback { id: "local".to_string() }),
        Q3Address::Ipv4 { host, port } => Some(NetworkAddress::Ipv4 { host: *host, port: *port as u16 }),
        Q3Address::Ipx { network, node, port } => Some(NetworkAddress::Ipx { network: *network, node: *node, port: *port as u16 }),
    }
}

struct Q3Peer {
    slot: usize,
    remote: Q3Address,
    player: u32,
    qport: u16,
    connection: Q3ServerConnection,
    last_received: i64,
    connected_at: i64,
    sequence: u32,
    /// Retained for world-carry (`changeWorld` re-admits with it).
    #[allow(dead_code)]
    userinfo: String,
}

struct Q3State<T: DatagramTransport> {
    transport: T,
    host: Box<dyn Q3Host>,
    gate: ConnectionlessGate,
    /// Persistent `Q3ServerAdmission` challenge table (q3.ts holds one
    /// admission instance; rebuilding it per packet would lose every
    /// outstanding challenge).
    challenge_table: Vec<quake_network::q3_admission::Q3Challenge>,
    /// `RconService` owner (rate slot parity; replies are inline).
    #[allow(dead_code)]
    rcon: RconService,
    peers: HashMap<usize, Q3Peer>,
    pending: Vec<InputCommand>,
    timeout_ms: i64,
    now: i64,
    last_heartbeat: i64,
    closed: bool,
    overflowed: Vec<usize>,
}

/// `Q3ServerNetwork`.
pub struct Q3ServerNetwork<T: DatagramTransport> {
    state: Q3State<T>,
}

impl<T: DatagramTransport> Q3ServerNetwork<T> {
    pub fn new(transport: T, host: Box<dyn Q3Host>, timeout_ms: Option<i64>) -> Result<Self, String> {
        let rcon = RconService::new(quake_network::services_admin::RconProfile::Q3, 1024)?;
        Ok(Self {
            state: Q3State {
                transport,
                host,
                gate: ConnectionlessGate::default(),
                challenge_table: Vec::new(),
                rcon,
                peers: HashMap::new(),
                pending: Vec::new(),
                timeout_ms: timeout_ms.unwrap_or(30_000),
                now: 0,
                last_heartbeat: 0,
                closed: false,
                overflowed: Vec::new(),
            },
        })
    }

    pub fn is_closed(&self) -> bool {
        self.state.closed
    }

    pub fn client_count(&self) -> usize {
        self.state.peers.len()
    }

    fn slots(&self) -> Vec<Q3AdmissionSlot> {
        let max = self.state.host.max_clients();
        (0..max)
            .map(|slot| match self.state.peers.get(&slot) {
                Some(peer) => Q3AdmissionSlot {
                    slot,
                    phase: match peer.connection.phase {
                        Q3Phase::Connected => Q3SlotPhase::Connected,
                        Q3Phase::Primed => Q3SlotPhase::Primed,
                        Q3Phase::Active => Q3SlotPhase::Active,
                        Q3Phase::Zombie => Q3SlotPhase::Zombie,
                    },
                    address: Some(peer.remote.clone()),
                    bot: false,
                    qport: peer.qport,
                    last_connect_time: peer.connected_at,
                },
                None => Q3AdmissionSlot { slot, phase: Q3SlotPhase::Free, address: None, bot: false, qport: 0, last_connect_time: 0 },
            })
            .collect()
    }

    fn send_q3(&self, to: &Q3Address, bytes: &[u8]) {
        if let Some(addr) = q3_to_net(to) {
            let _ = self.state.transport.send(&addr, bytes);
        }
    }

    fn disconnect_slot(&mut self, slot: usize, reason: &str) {
        if let Some(peer) = self.state.peers.remove(&slot) {
            self.state.pending.retain(|c| c.player != peer.player);
            // Queue disconnect reliable command (q3.ts queueDisconnect).
            let mut connection = peer.connection;
            let mut delivery = CollectDelivery::default();
            let _ = connection.reliable.add(&format!("disconnect \"{}\"", reason.replace(['"', '\n', '\r'], "")));
            // Flush queued reliable through the channel.
            while connection.channel.has_unsent_fragments() {
                let _ = connection.channel.transmit_next_fragment(&mut delivery);
            }
            for packet in &delivery.packets {
                self.send_q3(&peer.remote, packet);
            }
            self.state.host.disconnect(peer.player, reason);
        }
    }

    /// Admit hook shared by the admission bindings (sync form of q3.ts `admit`).
    fn admit_accepted(&mut self, request: Q3AcceptedConnect) -> Result<Option<String>, String> {
        if let Some(previous) = self.state.peers.get(&request.slot).map(|p| p.player) {
            let slot = request.slot;
            self.disconnect_slot(slot, "reconnected");
            let _ = previous;
        }
        let per_addr = self
            .state
            .peers
            .values()
            .filter(|p| p.slot != request.slot && quake_network::q3_admission::same_q3_address(&p.remote, &request.address, false))
            .count();
        if per_addr >= 8 {
            return Ok(Some("Too many connections from this address".to_string()));
        }
        let player = match self.state.host.admit(&request) {
            Ok(p) => p,
            Err(reason) => return Ok(Some(reason)),
        };
        // q3_peer_userinfo ip fold (admission.ts).
        let userinfo = quake_network::q3_admission::q3_peer_userinfo(&request.userinfo, &request.address)
            .unwrap_or_else(|_| request.userinfo.clone());
        let connection = Q3ServerConnection::new(request.challenge, request.qport)?;
        let now = self.state.now;
        self.state.peers.insert(
            request.slot,
            Q3Peer {
                slot: request.slot,
                remote: request.address.clone(),
                player,
                qport: request.qport,
                connection,
                last_received: now,
                connected_at: now,
                sequence: 0,
                userinfo,
            },
        );
        Ok(None)
    }

    /// `heartbeat` (TS `heartbeat` + `publishEvents` master leg).
    pub fn heartbeat(&mut self, now: i64) {
        if self.state.closed || now - self.state.last_heartbeat < 5000 {
            return;
        }
        self.state.last_heartbeat = now;
        for master in self.state.host.masters() {
            let _ = self.state.transport.send(&master, &q2_out_of_band("heartbeat\n"));
        }
    }

    pub fn poll(&mut self, now: i64) -> Vec<InputCommand> {
        if self.state.closed {
            return Vec::new();
        }
        self.state.now = now;
        self.heartbeat(now);
        // Deferred reliable-overflow disconnects (q3.ts).
        let overflowed = std::mem::take(&mut self.state.overflowed);
        for slot in overflowed {
            self.disconnect_slot(slot, "Server command overflow");
        }
        // Changed-world gamestate resend flag (q3.ts changedWorld).
        // Connectionless + sequenced drain.
        loop {
            let Some(event) = self.state.transport.poll() else { break };
            let ReceiveEvent::Packet { from, payload, .. } = event else { continue };
            let Some(q3_from) = net_to_q3(&from) else { continue };
            if self.state.host.rejects(&from) {
                continue;
            }
            if payload.len() >= 4 && payload[0..4] == [255, 255, 255, 255] {
                if !self.state.gate.allow(&from, now as f64) {
                    continue;
                }
                let packet = match decode_connectionless(&payload, ClReceiver::Server, "<connectionless>") {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                if packet.command == "rcon" {
                    let supplied = packet.arguments.first().cloned().unwrap_or_default();
                    let command = q3_rcon_command(&packet.line).to_string();
                    let expected = self.state.host.rcon_password();
                    if expected.is_empty() {
                        let bytes = encode_connectionless_text("print\nNo rconpassword set on the server.\n").unwrap_or_default();
                        let _ = self.state.transport.send(&from, &bytes);
                        continue;
                    }
                    if !quake_network::rcon_guard::password_matches(&expected, &supplied) {
                        let bytes = encode_connectionless_text("print\nBad rconpassword.\n").unwrap_or_default();
                        let _ = self.state.transport.send(&from, &bytes);
                        continue;
                    }
                    let mut out = String::new();
                    {
                        let mut sink = |part: &str| out.push_str(part);
                        let _ = self.state.host.rcon_execute(&command, &mut sink);
                    }
                    if !out.is_empty() {
                        let bytes = encode_connectionless_text(&format!("print\n{out}")).unwrap_or_default();
                        let _ = self.state.transport.send(&from, &bytes);
                    }
                    continue;
                }
                // Admission leg (getchallenge / connect / authorize / query).
                // Slots are snapshotted before the &mut borrow below; the
                // admit path reads peers live via `admit_accepted`.
                // The challenge table persists across packets (q3.ts `admission`
                // is one instance).
                let slots_snapshot = self.slots();
                let mut table = std::mem::take(&mut self.state.challenge_table);
                if table.is_empty() {
                    table = (0..1024).map(|_| Q3Challenge::default()).collect();
                }
                let bindings = Q3AdmissionBindings {
                    network: self,
                    slots: slots_snapshot,
                };
                let mut admission = Q3ServerAdmission { challenges: table, bindings };
                let outcome = admission.receive(&q3_from, &payload, now);
                let table = std::mem::take(&mut admission.challenges);
                drop(admission);
                self.state.challenge_table = table;
                let _ = outcome;
                // Admission `send` went through bindings (see impl).
                // `admit`/`admit_accepted` ran synchronously via bindings.
                continue;
            }
            // Sequenced leg.
            let slots = self.slots();
            let Some(index) = route_q3_sequenced_packet(&q3_from, &payload, &slots) else { continue };
            let slot = slots[index].slot;
            // Channel leg in a tight scope so host calls below do not hold
            // the peers borrow.
            let (player, reliable_seq, last_client, decoded) = {
                let Some(peer) = self.state.peers.get_mut(&slot) else { continue };
                match peer.connection.receive_datagram(&payload) {
                    ChannelResult::Accepted { payload: decoded, .. } => {
                        (peer.player, peer.connection.reliable.sequence(), peer.connection.last_client_command, decoded)
                    }
                    _ => continue,
                }
            };
            let feed = self.state.host.checksum_feed() as i32;
            match decode_client_message(&decoded, feed, "", reliable_seq, last_client, 0) {
                Ok(DecodedClientMessage::Accepted { commands, movement, header, .. }) => {
                    // Acknowledgements + command sequence advance.
                    {
                        let peer = self.state.peers.get_mut(&slot).unwrap();
                        peer.connection.last_client_command =
                            commands.iter().map(|c| c.sequence).max().unwrap_or(last_client);
                        let _ = peer.connection.reliable.acknowledge_through(header.reliable_acknowledge);
                    }
                    for command in &commands {
                        self.state.host.command(player, &command.text, &[]);
                    }
                    if let Some(movement) = movement {
                        for command in &movement.executable_commands {
                            let bytes = command_bytes(command);
                            let seq = self.state.peers.get_mut(&slot).map(|p| {
                                let s = p.sequence;
                                p.sequence += 1;
                                s
                            }).unwrap_or(0);
                            if let Some(cmd) = self.state.host.input(player, &bytes, seq) {
                                self.state.pending.push(cmd);
                            }
                        }
                    }
                    // Gamestate resend while `connected` (q3.ts).
                    if self.state.peers[&slot].connection.phase == Q3Phase::Connected {
                        let bytes = self.state.host.gamestate(player);
                        let mut delivery = CollectDelivery::default();
                        let peer = self.state.peers.get_mut(&slot).unwrap();
                        let _ = peer.connection.channel.begin_transmit(&bytes, &mut delivery);
                        while peer.connection.channel.has_unsent_fragments() {
                            let _ = peer.connection.channel.transmit_next_fragment(&mut delivery);
                        }
                        let remote = peer.remote.clone();
                        let _ = &mut *peer;
                        for packet in &delivery.packets {
                            self.send_q3(&remote, packet);
                        }
                    }
                    let peer = self.state.peers.get_mut(&slot).unwrap();
                    peer.last_received = now;
                    peer.remote = q3_from;
                }
                Ok(DecodedClientMessage::Rejected { reason, .. }) => {
                    self.state.host.print(&format!("{reason}\n"));
                }
                Err(err) => {
                    self.state.host.print(&format!("{err}\n"));
                    self.disconnect_slot(slot, "Server game error");
                }
            }
        }
        std::mem::take(&mut self.state.pending)
    }

    /// `submit` on a server is a no-op in TS (`submit(_,_): void {}`).
    pub fn submit(&self, _commands: &[InputCommand], _now: i64) {}

    /// `publishEvents` (q3.ts): timeout sweep + snapshot pacing.
    pub fn publish(&mut self, now: i64) {
        if self.state.closed {
            return;
        }
        self.state.now = now;
        let overflowed = std::mem::take(&mut self.state.overflowed);
        for slot in overflowed {
            self.disconnect_slot(slot, "Server command overflow");
        }
        let slots: Vec<usize> = self.state.peers.keys().cloned().collect();
        for slot in slots {
            let last = self.state.peers[&slot].last_received;
            if now - last > self.state.timeout_ms {
                self.disconnect_slot(slot, "timed out");
            }
        }
        let slots: Vec<usize> = self.state.peers.keys().cloned().collect();
        for slot in slots {
            if !self.state.peers.contains_key(&slot) {
                continue;
            }
            let player = self.state.peers[&slot].player;
            let next = self.state.peers[&slot].connection.next_snapshot_time;
            if self.state.peers[&slot].connection.phase != Q3Phase::Active || (self.state.host.time_ms() as i32) >= next {
                let snapshot = self.state.host.snapshot(player);
                let mut delivery = CollectDelivery::default();
                let peer = self.state.peers.get_mut(&slot).unwrap();
                if !peer.connection.channel.has_unsent_fragments() {
                    let _ = peer.connection.channel.begin_transmit(&snapshot, &mut delivery);
                }
                while peer.connection.channel.has_unsent_fragments() {
                    let _ = peer.connection.channel.transmit_next_fragment(&mut delivery);
                }
                let remote = peer.remote.clone();
                for packet in &delivery.packets {
                    self.send_q3(&remote, packet);
                }
            }
        }
    }

    pub fn disconnect_client(&mut self, player: u32, reason: &str) -> bool {
        let slot = self.state.peers.iter().find(|(_, p)| p.player == player).map(|(k, _)| *k);
        match slot {
            Some(slot) => {
                self.disconnect_slot(slot, reason);
                true
            }
            None => false,
        }
    }

    /// Reliable server command (q3.ts `queue`).
    pub fn queue_command(&mut self, player: u32, text: &str) -> Result<(), String> {
        let slot = self.state.peers.iter().find(|(_, p)| p.player == player).map(|(k, _)| *k);
        let Some(slot) = slot else { return Err("Unknown player".to_string()) };
        match self.state.peers.get_mut(&slot).unwrap().connection.reliable.add(text) {
            Ok(_) => Ok(()),
            Err(_) => {
                self.state.overflowed.push(slot);
                Ok(())
            }
        }
    }

    pub fn change_world(&mut self, _now: i64) {
        // replaceWorld: gamestate resend for every connected peer.
        self.state.now = _now;
        let slots: Vec<usize> = self.state.peers.keys().cloned().collect();
        for slot in slots {
            let player = self.state.peers[&slot].player;
            let bytes = self.state.host.gamestate(player);
            let mut delivery = CollectDelivery::default();
            let peer = self.state.peers.get_mut(&slot).unwrap();
            let _ = peer.connection.channel.begin_transmit(&bytes, &mut delivery);
            while peer.connection.channel.has_unsent_fragments() {
                let _ = peer.connection.channel.transmit_next_fragment(&mut delivery);
            }
            let remote = peer.remote.clone();
            for packet in &delivery.packets {
                self.send_q3(&remote, packet);
            }
            self.state.peers.get_mut(&slot).unwrap().connection.phase = Q3Phase::Connected;
        }
    }

    pub fn close(&mut self) {
        if self.state.closed {
            return;
        }
        self.state.closed = true;
        let slots: Vec<usize> = self.state.peers.keys().cloned().collect();
        for slot in slots {
            self.disconnect_slot(slot, "Server shutdown");
        }
        self.state.transport.close();
    }
}

fn command_bytes(command: &quake_network::q3_message::WireUserCommand) -> Vec<u8> {
    let mut writer = MessageWriter::new(10_000);
    let _ = writer.write_long(command.server_time);
    let _ = writer.write_long(command.buttons);
    writer.to_bytes()
}

// Helper struct wrapping the network so admission bindings can call
// back into `admit_accepted` while `receive` runs.
struct Q3AdmissionBindings<'a, T: DatagramTransport> {
    network: &'a mut Q3ServerNetwork<T>,
    slots: Vec<Q3AdmissionSlot>,
}

impl<T: DatagramTransport> Q3ServerAdmissionBindings for Q3AdmissionBindings<'_, T> {
    fn enabled(&self) -> bool {
        !self.network.state.closed
    }
    fn slots(&self) -> Vec<Q3AdmissionSlot> {
        self.slots.clone()
    }
    fn private_clients(&self) -> usize {
        0
    }
    fn private_password(&self) -> &str {
        ""
    }
    fn reconnect_limit_seconds(&self) -> i64 {
        3
    }
    fn minimum_ping(&self) -> f32 {
        0.0
    }
    fn maximum_ping(&self) -> f32 {
        0.0
    }
    fn authorize_address(&self) -> Option<Q3Address> {
        None
    }
    fn demo_restricted(&self) -> bool {
        false
    }
    fn is_lan(&self, address: &Q3Address) -> bool {
        q3_is_lan_address(address)
    }
    fn random(&mut self) -> u32 {
        (now_millis() as u32) ^ (self.slots.len() as u32)
    }
    fn authorize(&mut self, _challenge: &Q3Challenge) {
    }
    fn send(&mut self, address: &Q3Address, packet: &[u8]) {
        self.network.send_q3(address, packet);
    }
    fn admit(&mut self, connection: Q3AcceptedConnect) -> Result<Option<String>, String> {
        self.network.admit_accepted(connection)
    }
    fn drop_bot(&mut self, _slot: usize) -> Result<(), String> {
        Err("Native Q3 admission cannot evict an application bot".to_string())
    }
    fn print(&mut self, text: &str) {
        self.network.state.host.print(text);
    }
    fn query(&mut self, from: &Q3Address, packet: &quake_network::q3_connectionless::ConnectionlessPacket) {
        if packet.command == "getinfo" || packet.command == "getstatus" {
            let response =
                self.network.state.host.status(packet.arguments.first().map(String::as_str).unwrap_or(""), packet.command == "getstatus");
            if let Ok(bytes) = encode_connectionless_text(&response) {
                self.network.send_q3(from, &bytes);
            }
        }
    }
}

#[cfg(test)]
mod net_transports_tests {
    use super::*;
    use quake_network::endpoint::NetworkAddress;
    use std::thread::sleep;
    use std::time::Duration;

    struct TestQ1Host {
        next_player: u32,
        printed: Vec<String>,
        disconnected: Vec<(u32, String)>,
    }
    impl TestQ1Host {
        fn new() -> Self {
            Self { next_player: 1, printed: Vec::new(), disconnected: Vec::new() }
        }
    }
    impl Q1Host for TestQ1Host {
        fn rejects(&self, _address: &NetworkAddress) -> bool {
            false
        }
        fn admit(&mut self, _address: &NetworkAddress) -> Result<u32, String> {
            let player = self.next_player;
            self.next_player += 1;
            Ok(player)
        }
        fn disconnect(&mut self, player: u32, reason: &str) {
            self.disconnected.push((player, reason.to_string()));
        }
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
        fn command(&mut self, _player: u32, _name: &str, _args: &[String]) {}
        fn input(&mut self, player: u32, payload: &[u8], sequence: u32) -> Option<InputCommand> {
            Some(InputCommand { player, sequence, bytes: payload.to_vec() })
        }
        fn bootstrap_reliable(&mut self, _player: u32) -> Vec<u8> {
            vec![11]
        }
        fn signon_reliable(&mut self, _player: u32, _stage: u8) -> Vec<u8> {
            vec![22]
        }
        fn frame_reliable(&mut self, _player: u32) -> Vec<u8> {
            Vec::new()
        }
        fn frame_unreliable(&mut self, _player: u32, _seconds: f64) -> Vec<u8> {
            vec![3, 0, 0, 0]
        }
        fn map_name(&self) -> String {
            "q1dm1".to_string()
        }
        fn max_clients(&self) -> u32 {
            16
        }
        fn version(&self) -> i32 {
            15
        }
    }

    struct TestQ2Host {
        next_player: u32,
        printed: Vec<String>,
        commands: Vec<(u32, String)>,
    }
    impl Q2Host for TestQ2Host {
        fn rejects(&self, _address: &NetworkAddress) -> bool {
            false
        }
        fn admit(&mut self, _address: &NetworkAddress, _request: &Q2ConnectRequest) -> Result<u32, String> {
            let player = self.next_player;
            self.next_player += 1;
            Ok(player)
        }
        fn disconnect(&mut self, _player: u32, _reason: &str) {}
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
        fn userinfo(&mut self, _player: u32, _text: &str) {}
        fn command(&mut self, player: u32, name: &str, _args: &[String]) {
            self.commands.push((player, name.to_string()));
        }
        fn command_text(&mut self, _player: u32, _text: &str) {}
        fn input(&mut self, player: u32, payload: &[u8], sequence: u32) -> Option<InputCommand> {
            Some(InputCommand { player, sequence, bytes: payload.to_vec() })
        }
        fn signon_reliable(&mut self, _player: u32) -> Vec<u8> {
            vec![20]
        }
        fn frame_datagram(&mut self, _player: u32) -> Vec<u8> {
            vec![99]
        }
        fn max_clients(&self) -> usize {
            16
        }
        fn protocol_version(&self) -> i64 {
            34
        }
        fn protocol(&self) -> ConnectProtocol {
            ConnectProtocol::Classic
        }
        fn status_text(&self) -> String {
            "\\hostname\\test\\mapname\\q2dm1\n".to_string()
        }
        fn info_text(&self) -> String {
            "\\hostname\\test".to_string()
        }
        fn master_addresses(&self) -> Vec<NetworkAddress> {
            Vec::new()
        }
        fn rcon_password(&self) -> String {
            "secret".to_string()
        }
        fn rcon_execute(&mut self, _command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String> {
            output("ok\n");
            Ok(())
        }
    }

    struct TestQ3Host {
        next_player: u32,
        printed: Vec<String>,
    }
    impl Q3Host for TestQ3Host {
        fn rejects(&self, _address: &NetworkAddress) -> bool {
            false
        }
        fn admit(&mut self, _request: &Q3AcceptedConnect) -> Result<u32, String> {
            let player = self.next_player;
            self.next_player += 1;
            Ok(player)
        }
        fn disconnect(&mut self, _player: u32, _reason: &str) {}
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
        fn command(&mut self, _player: u32, _name: &str, _args: &[String]) {}
        fn userinfo(&mut self, _player: u32, _text: &str) {}
        fn input(&mut self, player: u32, payload: &[u8], sequence: u32) -> Option<InputCommand> {
            Some(InputCommand { player, sequence, bytes: payload.to_vec() })
        }
        fn gamestate(&mut self, _player: u32) -> Vec<u8> {
            vec![1, 2, 3]
        }
        fn snapshot(&mut self, _player: u32) -> Vec<u8> {
            vec![4, 5, 6]
        }
        fn status(&self, _challenge: &str, _status: bool) -> String {
            "info response".to_string()
        }
        fn max_clients(&self) -> usize {
            16
        }
        fn server_id(&self) -> i32 {
            1
        }
        fn restarted_server_id(&self) -> i32 {
            1
        }
        fn checksum_feed(&self) -> i64 {
            12345
        }
        fn time_ms(&self) -> i64 {
            1000
        }
        fn masters(&self) -> Vec<NetworkAddress> {
            Vec::new()
        }
        fn rcon_password(&self) -> String {
            "secret".to_string()
        }
        fn rcon_execute(&mut self, _command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String> {
            output("ok\n");
            Ok(())
        }
        fn flood_protect(&self) -> bool {
            true
        }
        fn pure(&self) -> bool {
            false
        }
    }

    fn bind_pair(max_bytes: usize) -> (UdpDatagramTransport, UdpDatagramTransport) {
        let server = UdpDatagramTransport::bind("127.0.0.1:0", max_bytes).unwrap();
        let client = UdpDatagramTransport::bind("127.0.0.1:0", max_bytes).unwrap();
        (server, client)
    }

    fn wait(ms: u64) {
        sleep(Duration::from_millis(ms));
    }

    /// Q1: NetQuake control connect admits over real UDP, sequenced
    /// string-command reaches the host, timeout drops idle peers.
    #[test]
    fn q1_connect_and_timeout_over_udp() {
        let (server_t, client_t) = bind_pair(65507);
        let server_addr = server_t.local_address();
        let client_addr = client_t.local_address();
        let mut net = Q1ServerNetwork::new(server_t, Box::new(TestQ1Host::new()), Some(500), false);
        // Client sends ConnectRequest (kernel encoding).
        let packet = quake_network::handshake::encode_control(&NetQuakeControl::ConnectRequest {
            game: "QUAKE".to_string(),
            version: 3,
        });
        client_t.send(&server_addr, &packet).unwrap();
        wait(30);
        net.poll(1000);
        assert_eq!(net.client_count(), 1);
        let answer = client_t.poll();
        assert!(matches!(answer, Some(ReceiveEvent::Packet { .. })), "accept packet expected");
        if let Some(ReceiveEvent::Packet { payload, .. }) = answer {
            assert!(matches!(
                quake_network::handshake::decode_control(&payload),
                Ok(NetQuakeControl::Accept { .. })
            ));
        }
        // Client sequenced unreliable payload: string command `status`.
        let mut client_channel = NetQuakeChannel::new(8000, 1024);
        let mut buf = quake_network::coord::SizeBuf::new(256);
        buf.write_byte(4);
        buf.write_string(Some("status"));
        let wire = client_channel.unreliable(buf.bytes()).unwrap();
        client_t.send(&server_addr, &wire).unwrap();
        wait(30);
        // Stage 1: `status` answers with print; no input yet.
        net.poll(1100);
        assert_eq!(net.client_count(), 1);
        // Timeout: peer never answers further; drop after 500ms.
        net.poll(2000);
        assert_eq!(net.client_count(), 0);
        let _ = client_addr;
    }

    /// Q1 server rejects wrong game/version control without admitting.
    #[test]
    fn q1_rejects_bad_game() {
        let (server_t, client_t) = bind_pair(65507);
        let server_addr = server_t.local_address();
        let mut net = Q1ServerNetwork::new(server_t, Box::new(TestQ1Host::new()), None, false);
        for (game, version) in [("DOOM", 3), ("QUAKE", 2)] {
            let packet = quake_network::handshake::encode_control(&NetQuakeControl::ConnectRequest {
                game: game.to_string(),
                version,
            });
            client_t.send(&server_addr, &packet).unwrap();
        }
        wait(30);
        net.poll(1000);
        assert_eq!(net.client_count(), 0);
    }

    /// Q2: getchallenge -> connect -> client_connect over real UDP,
    /// sequenced nop reaches the server, timeout drops idle peers.
    #[test]
    fn q2_handshake_and_timeout_over_udp() {
        let (server_t, client_t) = bind_pair(65507);
        let server_addr = server_t.local_address();
        let mut net = Q2ServerNetwork::new(server_t, Box::new(TestQ2Host { next_player: 1, printed: Vec::new(), commands: Vec::new() }), Some(500), Box::new(|| 4242));
        // getchallenge
        client_t.send(&server_addr, &q2_out_of_band("getchallenge\n")).unwrap();
        wait(30);
        net.poll(1000);
        let challenge_packet = loop {
            match client_t.poll() {
                Some(ReceiveEvent::Packet { payload, .. }) => break payload,
                Some(_) => continue,
                None => panic!("challenge packet expected"),
            }
        };
        let challenge = read_q2_out_of_band(&challenge_packet).unwrap();
        assert_eq!(challenge.command, "challenge");
        let (number, versions) = read_q2_challenge(&challenge).unwrap();
        assert_eq!(versions, vec![34]);
        // connect
        let request = Q2ConnectRequest {
            protocol: ConnectProtocol::Classic,
            qport: 27960,
            challenge: number,
            userinfo: "\\name\\Al".to_string(),
            payload_bytes: 1390,
            channel_new: false,
            compression: false,
            social_ids: Vec::new(),
        };
        let connect = write_q2_connect(&request).unwrap();
        client_t.send(&server_addr, &connect).unwrap();
        wait(30);
        net.poll(1100);
        assert_eq!(net.client_count(), 1);
        let ack = client_t.poll();
        assert!(matches!(ack, Some(ReceiveEvent::Packet { .. })), "client_connect expected");
        // Sequenced nop via client channel.
        let mut client_channel = Q2Channel::new(
            Q2ChannelOptions::new(ChannelSide::Client, Q2ChannelProtocol::classic(), ChannelKind::Old, 27960),
        )
        .unwrap();
        let packet = client_channel.transmit(&[1], 1200).unwrap();
        client_t.send(&server_addr, &packet).unwrap();
        wait(30);
        net.poll(1200);
        assert_eq!(net.client_count(), 1);
        // Timeout drops the peer.
        net.poll(2000);
        assert_eq!(net.client_count(), 0);
    }

    /// Q2 rejects a connect with a bad challenge.
    #[test]
    fn q2_rejects_bad_challenge() {
        let (server_t, client_t) = bind_pair(65507);
        let server_addr = server_t.local_address();
        let mut net = Q2ServerNetwork::new(server_t, Box::new(TestQ2Host { next_player: 1, printed: Vec::new(), commands: Vec::new() }), None, Box::new(|| 7));
        // No getchallenge first.
        let request = Q2ConnectRequest {
            protocol: ConnectProtocol::Classic,
            qport: 27960,
            challenge: 99999,
            userinfo: "\\name\\Al".to_string(),
            payload_bytes: 1390,
            channel_new: false,
            compression: false,
            social_ids: Vec::new(),
        };
        client_t.send(&server_addr, &write_q2_connect(&request).unwrap()).unwrap();
        wait(30);
        net.poll(1000);
        assert_eq!(net.client_count(), 0);
        let reply = client_t.poll();
        assert!(matches!(reply, Some(ReceiveEvent::Packet { .. })), "bad-challenge print expected");
    }

    /// Q2 client handshake drives getchallenge/connect state machine.
    #[test]
    fn q2_client_handshake_states() {
        struct ClientHost {
            printed: Vec<String>,
            disconnected: Vec<String>,
            received: Vec<Vec<u8>>,
        }
        impl Q2ClientHost for ClientHost {
            fn print(&mut self, text: &str) {
                self.printed.push(text.to_string());
            }
            fn disconnected(&mut self, reason: &str) {
                self.disconnected.push(reason.to_string());
            }
            fn command(&mut self, command: &InputCommand) -> Option<InputCommand> {
                Some(command.clone())
            }
            fn receive_bytes(&mut self, bytes: &[u8], _now: i64) -> Result<(), String> {
                self.received.push(bytes.to_vec());
                Ok(())
            }
            fn prepare_game_state(&mut self) -> Result<(), String> {
                Ok(())
            }
            fn is_active(&self) -> bool {
                true
            }
            fn userinfo(&self) -> String {
                "\\name\\Al".to_string()
            }
            fn social_id(&self) -> String {
                String::new()
            }
        }
        let (server_t, client_t) = bind_pair(65507);
        let server_addr = server_t.local_address();
        let client_addr = client_t.local_address();
        let mut client = Q2ClientNetwork::new(client_t, Box::new(ClientHost { printed: Vec::new(), disconnected: Vec::new(), received: Vec::new() }), server_addr.clone(), vec![ConnectProtocol::Classic], 27960, None).unwrap();
        client.poll(1000);
        // First poll emits getchallenge.
        let out = server_t.poll();
        assert!(matches!(out, Some(ReceiveEvent::Packet { .. })), "getchallenge expected");
        // Server answers challenge 4242 p=34.
        server_t.send(&client_addr, &q2_out_of_band("challenge 4242 p=34\n")).unwrap();
        wait(30);
        client.poll(1100);
        assert_eq!(client.phase(), Q2ClientPhase::Connecting);
        // Next poll emits the connect packet (handshake retry window).
        client.poll(1110);
        let out = server_t.poll();
        assert!(matches!(out, Some(ReceiveEvent::Packet { .. })), "connect expected");
        // client_connect admits.
        server_t.send(&client_addr, &q2_out_of_band("client_connect\n")).unwrap();
        wait(30);
        client.poll(1200);
        assert_eq!(client.phase(), Q2ClientPhase::Loading);
        // Timeout with no further packets drops with reason.
        client.poll(200_000);
        assert_eq!(client.phase(), Q2ClientPhase::Rejected);
    }

    /// Q3 admission over real UDP: getchallenge yields a challenge,
    /// connect admits and slots report one client.
    #[test]
    fn q3_admission_and_timeout_over_udp() {
        let (server_t, client_t) = bind_pair(16383);
        let server_addr = server_t.local_address();
        let mut net = Q3ServerNetwork::new(server_t, Box::new(TestQ3Host { next_player: 1, printed: Vec::new() }), Some(500)).unwrap();
        client_t.send(&server_addr, &encode_connectionless_text("getchallenge").unwrap()).unwrap();
        wait(30);
        net.poll(1000);
        let challenge = loop {
            match client_t.poll() {
                Some(ReceiveEvent::Packet { payload, .. }) => break payload,
                Some(_) => continue,
                None => panic!("challengeResponse expected"),
            }
        };
        let packet = decode_connectionless(&challenge, ClReceiver::Client, "test").unwrap();
        assert_eq!(packet.command, "challengeResponse");
        let challenge_number: i64 = packet.arguments.first().and_then(|a| a.parse().ok()).unwrap();
        let userinfo = format!("\\protocol\\68\\qport\\27960\\challenge\\{challenge_number}\\name\\Al");
        client_t.send(&server_addr, &quake_network::q3_connectionless::encode_connect(&userinfo).unwrap()).unwrap();
        wait(30);
        net.poll(1100);
        assert_eq!(net.client_count(), 1);
        let response = loop {
            match client_t.poll() {
                Some(ReceiveEvent::Packet { payload, .. }) => break payload,
                Some(_) => continue,
                None => panic!("connectResponse expected"),
            }
        };
        let response = decode_connectionless(&response, ClReceiver::Client, "test").unwrap();
        assert!(response.command == "connectResponse" || response.command == "print");
        // Timeout drops the idle peer.
        net.publish(2000);
        assert_eq!(net.client_count(), 0);
    }

    /// Server `submit` is rejected on Q1/Q2 and accepted as no-op on Q3.
    #[test]
    fn submit_contracts_per_family() {
        let (server_t, _client_t) = bind_pair(65507);
        let q1 = Q1ServerNetwork::new(server_t, Box::new(TestQ1Host::new()), None, false);
        assert!(q1.submit(&[], 0).is_err());
        let (server_t, _client_t) = bind_pair(65507);
        let q2 = Q2ServerNetwork::new(server_t, Box::new(TestQ2Host { next_player: 1, printed: Vec::new(), commands: Vec::new() }), None, Box::new(|| 1));
        assert!(q2.submit(&[], 0).is_err());
        let (server_t, _client_t) = bind_pair(16383);
        let mut q3 = Q3ServerNetwork::new(server_t, Box::new(TestQ3Host { next_player: 1, printed: Vec::new() }), None).unwrap();
        q3.submit(&[], 0);
        q3.publish(0);
    }
}


