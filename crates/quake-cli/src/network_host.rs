// SPDX-License-Identifier: GPL-2.0-or-later
//! Live non-blocking UDP network host for `--listen*` and `--connect*` modes:
//! - NetQuake 15 / 666 / 999 control packets (`CCREQ_*` / `CCREP_*`) and reliable
//!   datagram sequencing (`NETFLAG_DATA` / `NETFLAG_ACK` / `NETFLAG_EOM`).
//! - QuakeWorld 28 OOB challenge/connect handshake and `QuakeWorldChannel` framing.
//! - Quake II 34 / 35 / 36 / KEX (2023) OOB `status`/`info`/`getchallenge`/`connect`
//!   handshake and `Q2Channel` sequence + qport framing.
//! - Quake III 68 OOB `getstatus`/`getinfo`/`getchallenge`/`connect` handshake and
//!   `Netchannel` sequence + qport framing.
//! - Framed `QTUC` unified multiplayer handshake (`HELLO`/`WELCOME`), live player
//!   state synchronization (`STATE`), chat (`CHAT`), and event (`EVENT`) replication.

#[path = "demo_persistence.rs"]
#[allow(dead_code)]
pub mod demo_persistence;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use quake_network::handshake::{decode_control, encode_control, NetQuakeControl, NETFLAG_CTL};
use quake_network::nq_channel::{
    ChannelDeliveryKind, ChannelSide as QwChannelSide, NetQuakeChannel, QuakeWorldChannel,
    NETFLAG_ACK, NETFLAG_DATA, NETFLAG_UNRELIABLE,
};
use quake_network::q2_channel::{
    ChannelKind as Q2ChannelKind, ChannelSide as Q2ChannelSide, Q2Channel, Q2ChannelOptions,
    Q2ChannelProtocol, Q2ChannelProtocolKind, Q2ChannelReceive,
};
use quake_network::q3_connectionless::{
    decode_connectionless as decode_q3_oob, encode_connect as encode_q3_connect,
    Receiver as Q3OobReceiver,
};
use quake_network::q3_netchan::{ChannelResult as Q3ChannelResult, ChannelRole, Netchannel};

const QTUC_MAGIC: &[u8; 5] = b"QTUC\x01";
const OOB_PREFIX: &[u8; 4] = b"\xff\xff\xff\xff";
const MAX_PEERS: usize = 64;

/// High-level protocol family handled by `LiveUdpHost`.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolFamily {
    NetQuake,
    QuakeWorld,
    Quake2,
    Quake3,
    Unified,
}

/// Structured network event emitted during `LiveUdpHost::pump`.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkEvent {
    Chat {
        from: SocketAddr,
        sender: String,
        text: String,
    },
    GameEvent {
        from: SocketAddr,
        kind: String,
        payload: String,
    },
    ReliablePayload {
        from: SocketAddr,
        family: ProtocolFamily,
        payload: Vec<u8>,
    },
}

/// Snapshot of a connected remote multiplayer peer.
#[derive(Clone, Debug)]
pub struct RemotePeerState {
    #[allow(dead_code)]
    pub addr: SocketAddr,
    #[allow(dead_code)]
    pub name: String,
    pub origin: [f32; 3],
    pub yaw: f32,
    #[allow(dead_code)]
    pub pitch: f32,
    #[allow(dead_code)]
    pub weapon_slot: usize,
    pub last_seen: Instant,
}

enum NativeChannel {
    NetQuake(NetQuakeChannel),
    QuakeWorld {
        channel: QuakeWorldChannel,
        last_received: f64,
        frame_latency: f64,
        frame_rate: f64,
    },
    Quake2(Q2Channel),
    Quake3(Netchannel),
}

struct PeerSession {
    family: ProtocolFamily,
    #[allow(dead_code)]
    protocol_version: u32,
    channel: Option<NativeChannel>,
}

/// Live UDP socket for listening servers and remote client connections.
pub struct LiveUdpHost {
    socket: UdpSocket,
    pub local_addr: SocketAddr,
    pub remote_addr: Option<SocketAddr>,
    pub mode: String,
    pub packets_rx: u64,
    pub packets_tx: u64,
    pub connected: bool,
    pub peers: HashMap<SocketAddr, RemotePeerState>,
    pub protocol_version: u32,
    pub lan_only: bool,
    last_broadcast: Option<Instant>,
    recv_error_logged: bool,
    started_at: Instant,
    qport: u16,
    challenge_nonce: u32,
    challenges: HashMap<SocketAddr, (u32, Instant)>,
    peer_sessions: HashMap<SocketAddr, PeerSession>,
    client_channel: Option<NativeChannel>,
    events: Vec<NetworkEvent>,
}

impl LiveUdpHost {
    /// Bind a listening UDP socket on `host:port`.
    pub fn bind_server(kind: &str, host: &str, port: i64) -> Result<Self, String> {
        let addr = format!("{host}:{port}");
        let socket = UdpSocket::bind(&addr)
            .map_err(|err| format!("Failed to bind UDP server socket {addr}: {err}"))?;
        socket
            .set_nonblocking(true)
            .map_err(|err| format!("Failed to set nonblocking UDP socket: {err}"))?;
        let local_addr = socket
            .local_addr()
            .map_err(|err| format!("Failed to inspect bound address: {err}"))?;
        let protocol_version = default_protocol_for_kind(kind);
        Ok(Self {
            socket,
            local_addr,
            remote_addr: None,
            mode: kind.to_string(),
            packets_rx: 0,
            packets_tx: 0,
            connected: true,
            peers: HashMap::new(),
            protocol_version,
            lan_only: false,
            last_broadcast: None,
            recv_error_logged: false,
            started_at: Instant::now(),
            qport: local_addr.port(),
            challenge_nonce: 0x1337,
            challenges: HashMap::new(),
            peer_sessions: HashMap::new(),
            client_channel: None,
            events: Vec::new(),
        })
    }

    /// Open a client UDP socket targeting `remote` (default port by protocol family).
    pub fn open_client(kind: &str, remote: &str) -> Result<Self, String> {
        let default_port = match kind {
            "q1-client" => 26000,
            "qw-client" => 27500,
            "q2-client" => 27910,
            "q3-client" => 27960,
            _ => 27910,
        };
        let target = if remote.contains(':') {
            remote.to_string()
        } else {
            format!("{remote}:{default_port}")
        };
        let remote_addr: SocketAddr = target
            .parse()
            .map_err(|err| format!("Invalid remote endpoint {target}: {err}"))?;
        let bind_addr = if remote_addr.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let socket = UdpSocket::bind(bind_addr)
            .map_err(|err| format!("Failed to open client UDP socket: {err}"))?;
        socket
            .set_nonblocking(true)
            .map_err(|err| format!("Failed to set nonblocking UDP socket: {err}"))?;
        let local_addr = socket
            .local_addr()
            .map_err(|err| format!("Failed to inspect local address: {err}"))?;
        let protocol_version = default_protocol_for_kind(kind);
        let mut host = Self {
            socket,
            local_addr,
            remote_addr: Some(remote_addr),
            mode: kind.to_string(),
            packets_rx: 0,
            packets_tx: 0,
            connected: false,
            peers: HashMap::new(),
            protocol_version,
            lan_only: false,
            last_broadcast: None,
            recv_error_logged: false,
            started_at: Instant::now(),
            qport: local_addr.port().max(1),
            challenge_nonce: 0x1337,
            challenges: HashMap::new(),
            peer_sessions: HashMap::new(),
            client_channel: None,
            events: Vec::new(),
        };
        let probe = host.build_initial_client_probe();
        let _ = host.send_to(&probe, remote_addr);
        Ok(host)
    }

    /// Configure the native protocol version (e.g. 15/666/999 for NQ, 28 for QW,
    /// 34/35/36/2023 for Q2/KEX, 68 for Q3) and optional LAN-only peer filtering.
    #[allow(dead_code)]
    pub fn configure_protocol(&mut self, protocol: u32, lan_only: bool) {
        self.protocol_version = protocol;
        self.lan_only = lan_only;
        if lan_only {
            self.peers.retain(|addr, _| Self::is_private_addr(*addr));
            self.peer_sessions
                .retain(|addr, _| Self::is_private_addr(*addr));
            self.challenges
                .retain(|addr, _| Self::is_private_addr(*addr));
        }
    }

    /// Return the negotiated protocol family for a connected peer, if known.
    #[allow(dead_code)]
    pub fn peer_protocol(&self, peer: SocketAddr) -> Option<ProtocolFamily> {
        self.peer_sessions.get(&peer).map(|s| s.family)
    }

    /// Return the protocol family corresponding to this host's mode and protocol version.
    pub fn protocol_family(&self) -> ProtocolFamily {
        match self.mode.as_str() {
            "q1-client" | "q1-server" | "nq-server" => ProtocolFamily::NetQuake,
            "qw-client" | "qw-server" => ProtocolFamily::QuakeWorld,
            "q2-client" | "q2-server" => ProtocolFamily::Quake2,
            "q3-client" | "q3-server" => ProtocolFamily::Quake3,
            "unified-client" | "unified-server" => ProtocolFamily::Unified,
            _ => match self.protocol_version {
                15 | 666 | 999 => ProtocolFamily::NetQuake,
                28 => ProtocolFamily::QuakeWorld,
                34 | 35 | 36 | 2023 => ProtocolFamily::Quake2,
                68 => ProtocolFamily::Quake3,
                _ => ProtocolFamily::Unified,
            },
        }
    }

    /// Returns `true` if `addr` belongs to a loopback, RFC1918 private, or link-local LAN range.
    pub fn is_private_addr(addr: SocketAddr) -> bool {
        match addr.ip() {
            IpAddr::V4(ip) => is_private_ipv4(ip),
            IpAddr::V6(ip) => is_private_ipv6(ip),
        }
    }

    /// Send a datagram to `addr`.
    pub fn send_to(&mut self, payload: &[u8], addr: SocketAddr) -> Result<usize, String> {
        let n = self
            .socket
            .send_to(payload, addr)
            .map_err(|err| format!("UDP send_to {addr}: {err}"))?;
        self.packets_tx += 1;
        Ok(n)
    }

    /// Send a protocol-appropriate server info query from a client socket.
    #[allow(dead_code)]
    pub fn query_server_info(&mut self) -> Result<(), String> {
        let Some(remote) = self.remote_addr else {
            return Err("Server sockets do not send client info queries".to_string());
        };
        let packet = match self.protocol_family() {
            ProtocolFamily::NetQuake => encode_control(&NetQuakeControl::ServerInfoRequest {
                game: "QUAKE".to_string(),
                version: 3,
            }),
            ProtocolFamily::QuakeWorld | ProtocolFamily::Quake2 => {
                b"\xff\xff\xff\xffstatus\n".to_vec()
            }
            ProtocolFamily::Quake3 => b"\xff\xff\xff\xffgetstatus\n".to_vec(),
            ProtocolFamily::Unified => {
                let mut p = Vec::from(&QTUC_MAGIC[..]);
                p.extend_from_slice(b"HELLO Player");
                p
            }
        };
        let _ = self.send_to(&packet, remote)?;
        Ok(())
    }

    /// Send a chat message over `QTUC` (replicated by the server to all connected peers).
    #[allow(dead_code)]
    pub fn send_chat(&mut self, sender: &str, text: &str) {
        let clean_sender: String = sender
            .chars()
            .filter(|&c| c != '\0' && c != '\r' && c != '\n' && c != '|')
            .take(32)
            .collect();
        let clean_text: String = text
            .chars()
            .filter(|&c| c != '\0' && c != '\r' && c != '\n')
            .take(256)
            .collect();
        let sender_name = if clean_sender.is_empty() {
            "Player"
        } else {
            &clean_sender
        };
        let mut wire =
            Vec::with_capacity(QTUC_MAGIC.len() + 6 + sender_name.len() + clean_text.len());
        wire.extend_from_slice(QTUC_MAGIC);
        wire.extend_from_slice(format!("CHAT {sender_name}|{clean_text}").as_bytes());
        self.send_to_remote_or_peers(&wire, None);
    }

    /// Broadcast a gameplay replication event (`QTUC` `EVENT <kind> <payload>`).
    #[allow(dead_code)]
    pub fn broadcast_event(&mut self, kind: &str, payload: &str) {
        let clean_kind: String = kind
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        let clean_payload: String = payload
            .chars()
            .filter(|&c| c != '\0' && c != '\r' && c != '\n')
            .take(256)
            .collect();
        if clean_kind.is_empty() {
            return;
        }
        let mut wire =
            Vec::with_capacity(QTUC_MAGIC.len() + 7 + clean_kind.len() + clean_payload.len());
        wire.extend_from_slice(QTUC_MAGIC);
        wire.extend_from_slice(format!("EVENT {clean_kind} {clean_payload}").as_bytes());
        self.send_to_remote_or_peers(&wire, None);
    }

    /// Send a framed/reliable payload over the active native channel (NQ, QW, Q2, Q3) or `QTUC`.
    #[allow(dead_code)]
    pub fn send_reliable(
        &mut self,
        peer: Option<SocketAddr>,
        payload: &[u8],
    ) -> Result<(), String> {
        let now_ms = self.elapsed_ms();
        if let Some(remote) = self.remote_addr {
            let packets = match self.client_channel.as_mut() {
                Some(NativeChannel::NetQuake(nq)) => {
                    nq.queue_reliable(payload);
                    nq.next(now_ms as u64)?.into_iter().collect::<Vec<_>>()
                }
                Some(NativeChannel::QuakeWorld { channel, .. }) => {
                    channel.queue_reliable(payload, 8192);
                    vec![channel.transmit(&[], now_ms, false, 25000, 1200)]
                }
                Some(NativeChannel::Quake2(q2)) => {
                    q2.queue_reliable(payload)?;
                    vec![q2.transmit(&[], now_ms as u32)?]
                }
                Some(NativeChannel::Quake3(q3)) => q3.transmit(payload)?,
                None => {
                    let mut wire = Vec::with_capacity(QTUC_MAGIC.len() + 6 + payload.len());
                    wire.extend_from_slice(QTUC_MAGIC);
                    wire.extend_from_slice(b"EVENT RAW ");
                    wire.extend_from_slice(payload);
                    vec![wire]
                }
            };
            for pkt in packets {
                let _ = self.send_to(&pkt, remote)?;
            }
            return Ok(());
        }

        let target = peer
            .or_else(|| self.peers.keys().next().copied())
            .ok_or_else(|| "No connected peer for send_reliable".to_string())?;
        let packets = if let Some(session) = self.peer_sessions.get_mut(&target) {
            match session.channel.as_mut() {
                Some(NativeChannel::NetQuake(nq)) => {
                    nq.queue_reliable(payload);
                    nq.next(now_ms as u64)?.into_iter().collect::<Vec<_>>()
                }
                Some(NativeChannel::QuakeWorld { channel, .. }) => {
                    channel.queue_reliable(payload, 8192);
                    vec![channel.transmit(&[], now_ms, false, 25000, 1200)]
                }
                Some(NativeChannel::Quake2(q2)) => {
                    q2.queue_reliable(payload)?;
                    vec![q2.transmit(&[], now_ms as u32)?]
                }
                Some(NativeChannel::Quake3(q3)) => q3.transmit(payload)?,
                None => {
                    let mut wire = Vec::with_capacity(QTUC_MAGIC.len() + 6 + payload.len());
                    wire.extend_from_slice(QTUC_MAGIC);
                    wire.extend_from_slice(b"EVENT RAW ");
                    wire.extend_from_slice(payload);
                    vec![wire]
                }
            }
        } else {
            return Err(format!("Peer {target} has no active session"));
        };
        for pkt in packets {
            let _ = self.send_to(&pkt, target)?;
        }
        Ok(())
    }

    /// Drain structured events collected during `pump()`.
    #[allow(dead_code)]
    pub fn drain_events(&mut self) -> Vec<NetworkEvent> {
        std::mem::take(&mut self.events)
    }

    /// Broadcast the local player's position & orientation to the server (if client)
    /// or to all connected peers (if server), throttled to ~30 Hz.
    pub fn broadcast_player_state(
        &mut self,
        origin: [f32; 3],
        yaw: f32,
        pitch: f32,
        weapon_slot: usize,
    ) {
        if self
            .last_broadcast
            .is_some_and(|t| t.elapsed() < Duration::from_millis(33))
        {
            return;
        }
        self.last_broadcast = Some(Instant::now());
        let mut wire = Vec::with_capacity(64);
        wire.extend_from_slice(QTUC_MAGIC);
        let body = format!(
            "STATE {:.2} {:.2} {:.2} {:.2} {:.2} {}",
            origin[0], origin[1], origin[2], yaw, pitch, weapon_slot
        );
        wire.extend_from_slice(body.as_bytes());
        self.send_to_remote_or_peers(&wire, None);
    }

    /// Snapshot of currently active remote peers (pruned after 10s timeout).
    pub fn active_peers(&self) -> Vec<RemotePeerState> {
        self.peers.values().cloned().collect()
    }

    /// Drain pending incoming UDP packets without blocking; handles NetQuake 15/666/999,
    /// QuakeWorld 28, Quake II 34/35/36/KEX, Quake III 68, and `QTUC` unified packets.
    pub fn pump(&mut self, server_name: &str, map_name: &str, players: usize) -> Vec<String> {
        let mut messages = Vec::new();
        let mut buf = [0u8; 4096];
        let now = Instant::now();
        self.peers
            .retain(|_, p| now.duration_since(p.last_seen) < Duration::from_secs(10));
        self.peer_sessions
            .retain(|addr, _| self.peers.contains_key(addr));
        self.challenges
            .retain(|_, (_, issued)| now.duration_since(*issued) < Duration::from_secs(30));

        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((len, peer)) => {
                    if self.lan_only && !Self::is_private_addr(peer) {
                        continue;
                    }
                    self.packets_rx += 1;
                    let packet = &buf[..len];

                    if packet.starts_with(QTUC_MAGIC) {
                        self.handle_qtuc(packet, peer, server_name, map_name, now, &mut messages);
                    } else if packet.starts_with(OOB_PREFIX) {
                        if self.remote_addr.is_none() {
                            self.handle_server_oob(
                                packet,
                                peer,
                                server_name,
                                map_name,
                                players,
                                now,
                                &mut messages,
                            );
                        } else {
                            self.handle_client_oob(packet, peer, &mut messages);
                        }
                    } else if is_netquake_control(packet) {
                        if self.remote_addr.is_none() {
                            self.handle_server_nq_control(
                                packet,
                                peer,
                                server_name,
                                map_name,
                                players,
                                now,
                                &mut messages,
                            );
                        } else {
                            self.handle_client_nq_control(packet, peer, &mut messages);
                        }
                    } else {
                        self.handle_channel_packet(packet, peer, now, &mut messages);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(err) => {
                    if !self.recv_error_logged {
                        messages.push(format!("[net] UDP recv error: {err}"));
                        self.recv_error_logged = true;
                    }
                    break;
                }
            }
        }
        messages
    }

    fn elapsed_ms(&self) -> f64 {
        self.started_at.elapsed().as_secs_f64() * 1000.0
    }

    fn build_initial_client_probe(&self) -> Vec<u8> {
        match self.protocol_family() {
            ProtocolFamily::Unified => {
                let mut p = Vec::from(&QTUC_MAGIC[..]);
                p.extend_from_slice(b"HELLO Player");
                p
            }
            ProtocolFamily::NetQuake => encode_control(&NetQuakeControl::ConnectRequest {
                game: "QUAKE".to_string(),
                version: 3,
            }),
            ProtocolFamily::QuakeWorld | ProtocolFamily::Quake2 | ProtocolFamily::Quake3 => {
                b"\xff\xff\xff\xffgetchallenge\n".to_vec()
            }
        }
    }

    fn send_to_remote_or_peers(&mut self, wire: &[u8], exclude: Option<SocketAddr>) {
        if let Some(remote) = self.remote_addr {
            let _ = self.send_to(wire, remote);
        } else {
            let addrs: Vec<SocketAddr> = self
                .peers
                .keys()
                .copied()
                .filter(|addr| exclude != Some(*addr))
                .collect();
            for peer in addrs {
                let _ = self.send_to(wire, peer);
            }
        }
    }

    fn issue_challenge(&mut self, peer: SocketAddr, now: Instant) -> u32 {
        if let Some(&(existing, _)) = self.challenges.get(&peer) {
            return existing;
        }
        self.challenge_nonce = self
            .challenge_nonce
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223)
            ^ (peer.port() as u32);
        let token = (self.challenge_nonce & 0x7fff_ffff).max(1);
        self.challenges.insert(peer, (token, now));
        token
    }

    fn validate_challenge(&mut self, peer: SocketAddr, provided: u32) -> bool {
        match self.challenges.get(&peer) {
            Some(&(expected, _)) => expected == provided,
            None => false,
        }
    }

    fn register_peer(
        &mut self,
        peer: SocketAddr,
        name: String,
        family: ProtocolFamily,
        protocol_version: u32,
        channel: Option<NativeChannel>,
        now: Instant,
    ) -> bool {
        if !self.peers.contains_key(&peer) && self.peers.len() >= MAX_PEERS {
            return false;
        }
        let clean_name: String = if name.trim().is_empty() {
            format!("Peer-{}", peer.port())
        } else {
            name.trim().chars().take(32).collect()
        };
        let entry = self.peers.entry(peer).or_insert_with(|| RemotePeerState {
            addr: peer,
            name: clean_name.clone(),
            origin: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            weapon_slot: 1,
            last_seen: now,
        });
        entry.name = clean_name;
        entry.last_seen = now;
        self.peer_sessions.insert(
            peer,
            PeerSession {
                family,
                protocol_version,
                channel,
            },
        );
        true
    }

    fn handle_qtuc(
        &mut self,
        packet: &[u8],
        peer: SocketAddr,
        server_name: &str,
        map_name: &str,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let body = String::from_utf8_lossy(&packet[QTUC_MAGIC.len()..]);
        let trimmed = body.trim();
        if let Some(name) = trimmed.strip_prefix("HELLO") {
            let pname = name.trim();
            let pname = if pname.is_empty() { "Player" } else { pname };
            if !self.register_peer(
                peer,
                pname.to_string(),
                ProtocolFamily::Unified,
                self.protocol_version,
                None,
                now,
            ) {
                return;
            }
            let mut reply = Vec::from(&QTUC_MAGIC[..]);
            reply.extend_from_slice(format!("WELCOME {server_name} {map_name}").as_bytes());
            let _ = self.send_to(&reply, peer);
            messages.push(format!("[net] {pname} ({peer}) joined"));
        } else if let Some(rest) = trimmed.strip_prefix("WELCOME") {
            self.connected = true;
            messages.push(format!("[net] Connected to {peer}: {}", rest.trim()));
        } else if let Some(rest) = trimmed.strip_prefix("STATE") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 6 {
                if let (Ok(x), Ok(y), Ok(z), Ok(yaw), Ok(pitch), Ok(slot)) = (
                    parts[0].parse::<f32>(),
                    parts[1].parse::<f32>(),
                    parts[2].parse::<f32>(),
                    parts[3].parse::<f32>(),
                    parts[4].parse::<f32>(),
                    parts[5].parse::<usize>(),
                ) {
                    if ![x, y, z, yaw, pitch].iter().all(|v| v.is_finite()) {
                        return;
                    }
                    if !self.peers.contains_key(&peer) && self.peers.len() >= MAX_PEERS {
                        return;
                    }
                    let entry = self.peers.entry(peer).or_insert_with(|| RemotePeerState {
                        addr: peer,
                        name: format!("Peer-{}", peer.port()),
                        origin: [x, y, z],
                        yaw,
                        pitch,
                        weapon_slot: slot,
                        last_seen: now,
                    });
                    entry.origin = [x, y, z];
                    entry.yaw = yaw;
                    entry.pitch = pitch;
                    entry.weapon_slot = slot;
                    entry.last_seen = now;
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("CHAT") {
            let rest = rest.trim();
            let (sender, text) = match rest.split_once('|') {
                Some((s, t)) => (s.trim().to_string(), t.trim().to_string()),
                None => (
                    self.peers
                        .get(&peer)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| format!("Peer-{}", peer.port())),
                    rest.to_string(),
                ),
            };
            if let Some(p) = self.peers.get_mut(&peer) {
                p.last_seen = now;
            }
            messages.push(format!("[chat] {sender}: {text}"));
            self.events.push(NetworkEvent::Chat {
                from: peer,
                sender,
                text,
            });
            if self.remote_addr.is_none() {
                self.send_to_remote_or_peers(packet, Some(peer));
            }
        } else if let Some(rest) = trimmed.strip_prefix("EVENT") {
            let rest = rest.trim();
            let (kind, payload) = match rest.split_once(' ') {
                Some((k, p)) => (k.trim().to_string(), p.trim().to_string()),
                None => (rest.to_string(), String::new()),
            };
            if kind.is_empty() {
                return;
            }
            if let Some(p) = self.peers.get_mut(&peer) {
                p.last_seen = now;
            }
            messages.push(format!("[event] {kind}: {payload}"));
            self.events.push(NetworkEvent::GameEvent {
                from: peer,
                kind,
                payload,
            });
            if self.remote_addr.is_none() {
                self.send_to_remote_or_peers(packet, Some(peer));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_server_nq_control(
        &mut self,
        packet: &[u8],
        peer: SocketAddr,
        server_name: &str,
        map_name: &str,
        players: usize,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let Ok(ctl) = decode_control(packet) else {
            return;
        };
        let total_players = (players + self.peers.len()).min(MAX_PEERS) as u8;
        match ctl {
            NetQuakeControl::ServerInfoRequest { game, .. } => {
                if game != "QUAKE" {
                    return;
                }
                let reply = encode_control(&NetQuakeControl::ServerInfo {
                    address: self.local_addr.to_string(),
                    name: server_name.to_string(),
                    map: map_name.to_string(),
                    players: total_players,
                    max_players: MAX_PEERS as u8,
                    version: 3,
                });
                let _ = self.send_to(&reply, peer);
            }
            NetQuakeControl::ConnectRequest { game, version } => {
                if game != "QUAKE" {
                    return;
                }
                if version != 3 {
                    let reply = encode_control(&NetQuakeControl::Reject {
                        reason: "Incompatible version.\n".to_string(),
                    });
                    let _ = self.send_to(&reply, peer);
                    return;
                }
                let nq_proto = match self.protocol_version {
                    15 | 666 | 999 => self.protocol_version,
                    _ => 15,
                };
                let channel = NetQuakeChannel::new(32000, 1024);
                if !self.register_peer(
                    peer,
                    format!("NQ-{}", peer.port()),
                    ProtocolFamily::NetQuake,
                    nq_proto,
                    Some(NativeChannel::NetQuake(channel)),
                    now,
                ) {
                    let reply = encode_control(&NetQuakeControl::Reject {
                        reason: "Server is full.\n".to_string(),
                    });
                    let _ = self.send_to(&reply, peer);
                    return;
                }
                let reply = encode_control(&NetQuakeControl::Accept {
                    port: self.local_addr.port() as u32,
                });
                let _ = self.send_to(&reply, peer);
                messages.push(format!(
                    "[net] NetQuake ({nq_proto}) peer {peer} accepted on port {}",
                    self.local_addr.port()
                ));
            }
            NetQuakeControl::PlayerInfoRequest { player } => {
                let peers: Vec<&RemotePeerState> = self.peers.values().collect();
                if let Some(p) = peers.get(player as usize) {
                    let reply = encode_control(&NetQuakeControl::PlayerInfo {
                        player,
                        name: p.name.clone(),
                        colors: 0,
                        frags: 0,
                        seconds: 0,
                        address: p.addr.to_string(),
                    });
                    let _ = self.send_to(&reply, peer);
                }
            }
            NetQuakeControl::RuleInfoRequest { previous } => {
                let rule = if previous.is_empty() {
                    Some(("protocol".to_string(), self.protocol_version.to_string()))
                } else {
                    None
                };
                let reply = encode_control(&NetQuakeControl::RuleInfo { rule });
                let _ = self.send_to(&reply, peer);
            }
            _ => {}
        }
    }

    fn handle_client_nq_control(
        &mut self,
        packet: &[u8],
        peer: SocketAddr,
        messages: &mut Vec<String>,
    ) {
        let Ok(ctl) = decode_control(packet) else {
            return;
        };
        match ctl {
            NetQuakeControl::Accept { port } => {
                self.connected = true;
                // Switch target port to the server-assigned NetQuake data port (`WinQuake/net_dgrm.c`).
                let target_peer = if port > 0 && port <= 65535 {
                    let updated = SocketAddr::new(peer.ip(), port as u16);
                    self.remote_addr = Some(updated);
                    updated
                } else {
                    peer
                };
                let mut channel = NetQuakeChannel::new(32000, 1024);
                // Authentic NetQuake `clc_stringcmd` (`0x04`) `"prespawn\0"` instead of placeholder text.
                channel.queue_reliable(b"\x04prespawn\0");
                let first = channel.next(self.elapsed_ms() as u64).ok().flatten();
                self.client_channel = Some(NativeChannel::NetQuake(channel));
                if let Some(pkt) = first {
                    let _ = self.send_to(&pkt, target_peer);
                }
                messages.push(format!(
                    "[net] NetQuake ({}) connected to {target_peer} (port {port})",
                    self.protocol_version
                ));
            }
            NetQuakeControl::Reject { reason } => {
                self.connected = false;
                messages.push(format!(
                    "[net] NetQuake rejected by {peer}: {}",
                    reason.trim()
                ));
            }
            NetQuakeControl::ServerInfo {
                name,
                map,
                players,
                max_players,
                ..
            } => {
                messages.push(format!(
                    "[net {peer}] NetQuake server '{name}' map={map} ({players}/{max_players})"
                ));
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_server_oob(
        &mut self,
        packet: &[u8],
        peer: SocketAddr,
        server_name: &str,
        map_name: &str,
        players: usize,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let total_players = players + self.peers.len();
        let family = self.protocol_family();

        // Try Q3 connectionless decode first if this looks like a Huffman-compressed Q3 `connect`.
        if packet.len() > 12 && &packet[4..11] == b"connect" {
            let after_connect = &packet[12..];
            let looks_plain_numeric = after_connect
                .iter()
                .copied()
                .find(|b| !b.is_ascii_whitespace())
                .is_some_and(|b| b.is_ascii_digit());
            let looks_plain_quoted = after_connect
                .iter()
                .copied()
                .find(|b| !b.is_ascii_whitespace())
                == Some(b'"');
            if !looks_plain_numeric && !looks_plain_quoted {
                if let Ok(decoded) = decode_q3_oob(packet, Q3OobReceiver::Server, "udp") {
                    if decoded.command == "connect" {
                        let userinfo = decoded.arguments.first().map(|s| s.as_str()).unwrap_or("");
                        self.handle_server_q3_connect(peer, userinfo, now, messages);
                        return;
                    }
                }
            }
        }

        let body = String::from_utf8_lossy(&packet[4..]);
        let trimmed = body.trim();
        let mut tokens = trimmed.split_whitespace();
        let cmd = tokens.next().unwrap_or("");

        match cmd {
            "getstatus" => {
                let proto = if family == ProtocolFamily::Quake3 {
                    68
                } else {
                    self.protocol_version
                };
                let chal_kv = tokens
                    .next()
                    .map(|c| format!("\\challenge\\{c}"))
                    .unwrap_or_default();
                let reply = format!(
                    "statusResponse\n\\hostname\\{server_name}\\mapname\\{map_name}\\clients\\{total_players}\\sv_maxclients\\{MAX_PEERS}\\protocol\\{proto}\\version\\Quake Anthology{chal_kv}\n"
                );
                self.send_oob(&reply, peer);
            }
            "getinfo" => {
                let proto = if family == ProtocolFamily::Quake3 {
                    68
                } else {
                    self.protocol_version
                };
                let chal_kv = tokens
                    .next()
                    .map(|c| format!("\\challenge\\{c}"))
                    .unwrap_or_default();
                let reply = format!(
                    "infoResponse\n\\hostname\\{server_name}\\mapname\\{map_name}\\clients\\{total_players}\\sv_maxclients\\{MAX_PEERS}\\protocol\\{proto}{chal_kv}\n"
                );
                self.send_oob(&reply, peer);
            }
            "status" => {
                let reply = format!(
                    "print\n\\hostname\\{server_name}\\mapname\\{map_name}\\clients\\{total_players}\\maxclients\\{MAX_PEERS}\\protocol\\{}\\version\\Quake Anthology\n",
                    self.protocol_version
                );
                self.send_oob(&reply, peer);
            }
            "info" => {
                let reply = format!(
                    "info {}\n\\hostname\\{server_name}\\mapname\\{map_name}\\clients\\{total_players}\\maxclients\\{MAX_PEERS}\n",
                    self.protocol_version
                );
                self.send_oob(&reply, peer);
            }
            "getchallenge" => {
                let challenge = self.issue_challenge(peer, now);
                let reply = if family == ProtocolFamily::Quake3 || self.protocol_version == 68 {
                    format!("challengeResponse {challenge}\n")
                } else if family == ProtocolFamily::QuakeWorld || self.protocol_version == 28 {
                    // Authentic QuakeWorld `S2C_CHALLENGE` (`'c'` followed by decimal challenge).
                    format!("c{challenge}\n")
                } else {
                    format!("challenge {challenge}\n")
                };
                self.send_oob(&reply, peer);
            }
            "connect" => {
                let rest = trimmed.strip_prefix("connect").unwrap_or("").trim();
                if rest.starts_with('"') || rest.starts_with('\\') {
                    let userinfo = rest.trim_matches('"');
                    self.handle_server_q3_connect(peer, userinfo, now, messages);
                } else {
                    self.handle_server_qw_or_q2_connect(peer, rest, now, messages);
                }
            }
            _ => {}
        }
    }

    fn handle_server_qw_or_q2_connect(
        &mut self,
        peer: SocketAddr,
        rest: &str,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let Some((header_part, userinfo_part)) = split_connect_userinfo(rest) else {
            self.send_oob("print\nMalformed connect command.\n", peer);
            return;
        };
        let parts: Vec<&str> = header_part.split_whitespace().collect();
        if parts.len() < 3 {
            self.send_oob("print\nMalformed connect parameters.\n", peer);
            return;
        }
        let Ok(proto) = parts[0].parse::<u32>() else {
            self.send_oob("print\nInvalid protocol number.\n", peer);
            return;
        };
        let Ok(qport) = parts[1].parse::<u16>() else {
            self.send_oob("print\nInvalid qport.\n", peer);
            return;
        };
        let Ok(challenge) = parts[2].parse::<u32>() else {
            self.send_oob("print\nInvalid challenge.\n", peer);
            return;
        };
        if !self.validate_challenge(peer, challenge) {
            self.send_oob("print\nBad challenge.\n", peer);
            return;
        }
        let player_name = extract_userinfo_value(userinfo_part, "name")
            .unwrap_or_else(|| format!("Peer-{}", peer.port()));

        match proto {
            28 => {
                let Ok(channel) = QuakeWorldChannel::new(QwChannelSide::Server, qport, 8192, 25000)
                else {
                    return;
                };
                let native = NativeChannel::QuakeWorld {
                    channel,
                    last_received: self.elapsed_ms(),
                    frame_latency: 0.0,
                    frame_rate: 0.0,
                };
                if !self.register_peer(
                    peer,
                    player_name.clone(),
                    ProtocolFamily::QuakeWorld,
                    28,
                    Some(native),
                    now,
                ) {
                    self.send_oob("print\nServer is full.\n", peer);
                    return;
                }
                // Authentic QuakeWorld `S2C_CONNECTION` (`'j'`).
                self.send_oob("j\n", peer);
                messages.push(format!(
                    "[net] QuakeWorld (28) {player_name} ({peer}) connected"
                ));
            }
            34 | 35 | 36 | 2023 => {
                let q2_proto = q2_channel_protocol(proto);
                // Only Q2PRO (`36`) negotiates `NETCHAN_NEW`; classic `34` & R1Q2 `35` start on `Old`.
                let kind = if proto == 36 {
                    Q2ChannelKind::New
                } else {
                    Q2ChannelKind::Old
                };
                let opts = Q2ChannelOptions::new(Q2ChannelSide::Server, q2_proto, kind, qport);
                let Ok(channel) = Q2Channel::new(opts) else {
                    self.send_oob("print\nChannel initialization failed.\n", peer);
                    return;
                };
                if !self.register_peer(
                    peer,
                    player_name.clone(),
                    ProtocolFamily::Quake2,
                    proto,
                    Some(NativeChannel::Quake2(channel)),
                    now,
                ) {
                    self.send_oob("print\nServer is full.\n", peer);
                    return;
                }
                self.send_oob("client_connect\n", peer);
                messages.push(format!(
                    "[net] Quake II ({proto}) {player_name} ({peer}) connected"
                ));
            }
            other => {
                self.send_oob(&format!("print\nUnsupported protocol {other}.\n"), peer);
            }
        }
    }

    fn handle_server_q3_connect(
        &mut self,
        peer: SocketAddr,
        userinfo: &str,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let proto = extract_userinfo_value(userinfo, "protocol")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(68);
        if proto != 68 {
            self.send_oob(
                &format!("print\nServer uses protocol 68, not {proto}.\n"),
                peer,
            );
            return;
        }
        let challenge = extract_userinfo_value(userinfo, "challenge")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        if !self.validate_challenge(peer, challenge) {
            self.send_oob("print\nNo or bad challenge for address.\n", peer);
            return;
        }
        let qport = extract_userinfo_value(userinfo, "qport")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(peer.port());
        let player_name = extract_userinfo_value(userinfo, "name")
            .unwrap_or_else(|| format!("Peer-{}", peer.port()));
        let Ok(channel) = Netchannel::new(ChannelRole::Server, qport) else {
            return;
        };
        if !self.register_peer(
            peer,
            player_name.clone(),
            ProtocolFamily::Quake3,
            68,
            Some(NativeChannel::Quake3(channel)),
            now,
        ) {
            self.send_oob("print\nServer is full.\n", peer);
            return;
        }
        self.send_oob("connectResponse\n", peer);
        messages.push(format!(
            "[net] Quake III (68) {player_name} ({peer}) connected"
        ));
    }

    fn handle_client_oob(&mut self, packet: &[u8], peer: SocketAddr, messages: &mut Vec<String>) {
        let text = String::from_utf8_lossy(&packet[4..]).trim().to_string();
        if text.is_empty() {
            return;
        }
        let family = self.protocol_family();
        if let Some(rest) = text
            .strip_prefix("challengeResponse")
            .or_else(|| text.strip_prefix("challenge"))
            .or_else(|| {
                text.strip_prefix('c')
                    .filter(|r| r.chars().next().is_some_and(|c| c.is_ascii_digit()))
            })
        {
            let challenge_str = rest.split_whitespace().next().unwrap_or("");
            if let Ok(challenge) = challenge_str.parse::<u32>() {
                match family {
                    ProtocolFamily::QuakeWorld => {
                        let wire = format!(
                            "connect 28 {} {challenge} \"\\name\\Player\\rate\\25000\\topcolor\\0\\bottomcolor\\0\"\n",
                            self.qport
                        );
                        self.send_oob(&wire, peer);
                        return;
                    }
                    ProtocolFamily::Quake2 => {
                        let proto = match self.protocol_version {
                            34 | 35 | 36 | 2023 => self.protocol_version,
                            _ => 34,
                        };
                        let wire = format!(
                            "connect {proto} {} {challenge} \"\\name\\Player\\rate\\25000\\msg\\1\\fov\\90\\hand\\0\"\n",
                            self.qport
                        );
                        self.send_oob(&wire, peer);
                        return;
                    }
                    ProtocolFamily::Quake3 => {
                        let userinfo = format!(
                            "\\protocol\\68\\qport\\{}\\challenge\\{challenge}\\name\\Player\\rate\\25000\\snaps\\20",
                            self.qport
                        );
                        let encoded = encode_q3_connect(&userinfo).unwrap_or_else(|_| {
                            let mut p = OOB_PREFIX.to_vec();
                            p.extend_from_slice(format!("connect \"{userinfo}\"\n").as_bytes());
                            p
                        });
                        let _ = self.send_to(&encoded, peer);
                        return;
                    }
                    _ => {}
                }
            }
        } else if text.starts_with("client_connect") || text == "j" {
            self.connected = true;
            match family {
                ProtocolFamily::QuakeWorld => {
                    if let Ok(mut ch) =
                        QuakeWorldChannel::new(QwChannelSide::Client, self.qport, 8192, 25000)
                    {
                        ch.queue_reliable(b"\x04new\0", 8192);
                        let pkt = ch.transmit(&[], self.elapsed_ms(), false, 25000, 1200);
                        self.client_channel = Some(NativeChannel::QuakeWorld {
                            channel: ch,
                            last_received: self.elapsed_ms(),
                            frame_latency: 0.0,
                            frame_rate: 0.0,
                        });
                        let _ = self.send_to(&pkt, peer);
                    }
                    messages.push(format!("[net] QuakeWorld (28) connected to {peer}"));
                }
                ProtocolFamily::Quake2 => {
                    let proto = match self.protocol_version {
                        34 | 35 | 36 | 2023 => self.protocol_version,
                        _ => 34,
                    };
                    let q2_proto = q2_channel_protocol(proto);
                    let kind = if proto == 36 {
                        Q2ChannelKind::New
                    } else {
                        Q2ChannelKind::Old
                    };
                    let opts =
                        Q2ChannelOptions::new(Q2ChannelSide::Client, q2_proto, kind, self.qport);
                    if let Ok(mut ch) = Q2Channel::new(opts) {
                        let _ = ch.queue_reliable(b"\x04new\0");
                        if let Ok(pkt) = ch.transmit(&[], self.elapsed_ms() as u32) {
                            let _ = self.send_to(&pkt, peer);
                        }
                        self.client_channel = Some(NativeChannel::Quake2(ch));
                    }
                    messages.push(format!("[net] Quake II ({proto}) connected to {peer}"));
                }
                _ => {
                    messages.push(format!("[net] Connected to {peer}"));
                }
            }
            return;
        } else if text.starts_with("connectResponse") {
            self.connected = true;
            if let Ok(mut ch) = Netchannel::new(ChannelRole::Client, self.qport) {
                // Authentic Q3 initial client frame (`serverId=0, messageAck=0, reliableAck=0, clc_EOF`).
                let mut init_frame = vec![0u8; 13];
                init_frame[12] = 5; // clc_EOF
                if let Ok(packets) = ch.transmit(&init_frame) {
                    for pkt in packets {
                        let _ = self.send_to(&pkt, peer);
                    }
                }
                self.client_channel = Some(NativeChannel::Quake3(ch));
            }
            messages.push(format!("[net] Quake III (68) connected to {peer}"));
            return;
        }

        messages.push(format!("[net {peer}] {text}"));
    }

    fn handle_channel_packet(
        &mut self,
        packet: &[u8],
        peer: SocketAddr,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let now_ms = self.elapsed_ms();
        let mut outgoing_replies: Vec<Vec<u8>> = Vec::new();
        let mut delivered: Option<(ProtocolFamily, Vec<u8>)> = None;

        if self.remote_addr.is_some() {
            if let Some(ch) = self.client_channel.as_mut() {
                dispatch_channel_receive(ch, packet, now_ms, &mut outgoing_replies, &mut delivered);
            }
        } else if let Some(session) = self.peer_sessions.get_mut(&peer) {
            if let Some(p) = self.peers.get_mut(&peer) {
                p.last_seen = now;
            }
            if let Some(ch) = session.channel.as_mut() {
                dispatch_channel_receive(ch, packet, now_ms, &mut outgoing_replies, &mut delivered);
            }
        }

        for reply in outgoing_replies {
            let _ = self.send_to(&reply, peer);
        }
        if let Some((family, payload)) = delivered {
            if !payload.is_empty() {
                messages.push(format!(
                    "[net] {:?} payload from {peer} ({} bytes)",
                    family,
                    payload.len()
                ));
                self.events.push(NetworkEvent::ReliablePayload {
                    from: peer,
                    family,
                    payload,
                });
            }
        }
    }

    fn send_oob(&mut self, body: &str, peer: SocketAddr) {
        let mut wire = Vec::with_capacity(4 + body.len());
        wire.extend_from_slice(OOB_PREFIX);
        wire.extend_from_slice(body.as_bytes());
        let _ = self.send_to(&wire, peer);
    }
}

fn dispatch_channel_receive(
    channel: &mut NativeChannel,
    packet: &[u8],
    now_ms: f64,
    replies: &mut Vec<Vec<u8>>,
    delivered: &mut Option<(ProtocolFamily, Vec<u8>)>,
) {
    match channel {
        NativeChannel::NetQuake(nq) => {
            if !is_netquake_channel_packet(packet) {
                return;
            }
            if let Ok(recv) = nq.receive(packet, now_ms as u64, 500) {
                replies.extend(recv.replies);
                if let Some((kind, payload, _, _)) = recv.delivery {
                    if matches!(
                        kind,
                        ChannelDeliveryKind::Reliable | ChannelDeliveryKind::Unreliable
                    ) {
                        *delivered = Some((ProtocolFamily::NetQuake, payload));
                    }
                }
            }
        }
        NativeChannel::QuakeWorld {
            channel: qw,
            last_received,
            frame_latency,
            frame_rate,
        } => {
            if let Some(delivery) =
                qw.receive(packet, now_ms, last_received, frame_latency, frame_rate)
            {
                *delivered = Some((ProtocolFamily::QuakeWorld, delivery.payload));
            }
        }
        NativeChannel::Quake2(q2) => {
            if let Q2ChannelReceive::Message { bytes, .. } = q2.receive(packet, now_ms as u32) {
                *delivered = Some((ProtocolFamily::Quake2, bytes));
            }
        }
        NativeChannel::Quake3(q3) => {
            if let Q3ChannelResult::Accepted { payload, .. } = q3.receive(packet, None) {
                *delivered = Some((ProtocolFamily::Quake3, payload));
            }
        }
    }
}

fn default_protocol_for_kind(kind: &str) -> u32 {
    match kind {
        "q1-client" | "q1-server" | "nq-server" | "native-server" => 15,
        "qw-client" | "qw-server" => 28,
        "q2-client" | "q2-server" => 34,
        "q3-client" | "q3-server" => 68,
        _ => 1,
    }
}

fn q2_channel_protocol(version: u32) -> Q2ChannelProtocol {
    match version {
        35 => Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::R1q2,
            version: 35,
        },
        36 => Q2ChannelProtocol::q2pro(),
        2023 => Q2ChannelProtocol::kex(),
        _ => Q2ChannelProtocol::classic(),
    }
}

fn is_netquake_control(bytes: &[u8]) -> bool {
    if bytes.len() < 5 {
        return false;
    }
    let header = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    (header & 0xffff_0000) == NETFLAG_CTL && (header & 0xffff) == bytes.len() as u32
}

fn is_netquake_channel_packet(bytes: &[u8]) -> bool {
    if bytes.len() < 8 {
        return false;
    }
    let word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let flags = word & 0xffff_0000;
    (word & 0xffff) as usize == bytes.len()
        && (flags & (NETFLAG_DATA | NETFLAG_ACK | NETFLAG_UNRELIABLE)) != 0
}

fn split_connect_userinfo(rest: &str) -> Option<(&str, &str)> {
    if let Some(quote_idx) = rest.find('"') {
        let header = rest[..quote_idx].trim();
        let after = &rest[quote_idx + 1..];
        let userinfo = after.strip_suffix('"').unwrap_or(after);
        Some((header, userinfo))
    } else if let Some(slash_idx) = rest.find('\\') {
        Some((rest[..slash_idx].trim(), &rest[slash_idx..]))
    } else {
        Some((rest.trim(), ""))
    }
}

fn extract_userinfo_value(userinfo: &str, key: &str) -> Option<String> {
    let trimmed = userinfo.trim_start_matches('\\');
    let mut parts = trimmed.split('\\');
    while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
        if k.eq_ignore_ascii_case(key) {
            return Some(v.to_string());
        }
    }
    None
}

fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || (a == 100 && (64..=127).contains(&b))
}

fn is_private_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() {
        return true;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_ipv4(v4);
    }
    let seg0 = ip.segments()[0];
    (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn pump_pair(
        server: &mut LiveUdpHost,
        client: &mut LiveUdpHost,
        server_name: &str,
        map_name: &str,
        iterations: usize,
        stop: impl Fn(&LiveUdpHost, &LiveUdpHost) -> bool,
    ) {
        for _ in 0..iterations {
            let _ = server.pump(server_name, map_name, 1);
            let _ = client.pump("Client", map_name, 1);
            if stop(server, client) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn live_udp_host_answers_q2_and_q3_oob_queries() {
        // Q3 OOB getstatus / getinfo / getchallenge
        let mut q3 = LiveUdpHost::bind_server("q3-server", "127.0.0.1", 0).expect("bind q3");
        let q3_addr = q3.local_addr;
        let probe = UdpSocket::bind("127.0.0.1:0").expect("bind probe");
        probe
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");

        for (query, expected) in [
            (&b"\xff\xff\xff\xffgetstatus\n"[..], "statusResponse"),
            (&b"\xff\xff\xff\xffgetinfo\n"[..], "infoResponse"),
            (&b"\xff\xff\xff\xffgetchallenge\n"[..], "challengeResponse "),
        ] {
            probe.send_to(query, q3_addr).expect("send query");
            let mut reply = [0u8; 1024];
            let mut received = None;
            for _ in 0..20 {
                let _ = q3.pump("ArenaServer", "maps/q3dm1.bsp", 2);
                if let Ok((len, _)) = probe.recv_from(&mut reply) {
                    received = Some(String::from_utf8_lossy(&reply[4..len]).into_owned());
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let body = received.expect("expected Q3 OOB reply");
            assert!(body.contains(expected), "expected {expected:?} in {body:?}");
        }

        // Q2 OOB status / info / getchallenge
        let mut q2 = LiveUdpHost::bind_server("q2-server", "127.0.0.1", 0).expect("bind q2");
        let q2_addr = q2.local_addr;
        for (query, expected) in [
            (
                &b"\xff\xff\xff\xffstatus\n"[..],
                "print\n\\hostname\\Strogg",
            ),
            (&b"\xff\xff\xff\xffinfo\n"[..], "info 34\n"),
            (&b"\xff\xff\xff\xffgetchallenge\n"[..], "challenge "),
        ] {
            probe.send_to(query, q2_addr).expect("send q2 query");
            let mut reply = [0u8; 1024];
            let mut received = None;
            for _ in 0..20 {
                let _ = q2.pump("Strogg", "maps/base1.bsp", 1);
                if let Ok((len, _)) = probe.recv_from(&mut reply) {
                    received = Some(String::from_utf8_lossy(&reply[4..len]).into_owned());
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let body = received.expect("expected Q2 OOB reply");
            assert!(body.contains(expected), "expected {expected:?} in {body:?}");
        }
    }

    #[test]
    fn live_udp_host_netquake_15_handshake_and_reliable_datagrams() {
        let mut server =
            LiveUdpHost::bind_server("native-server", "127.0.0.1", 0).expect("bind nq");
        server.configure_protocol(15, true);
        let server_addr = server.local_addr.to_string();

        // First verify CCREQ_SERVER_INFO -> CCREP_SERVER_INFO
        let info_sock = UdpSocket::bind("127.0.0.1:0").expect("bind info sock");
        info_sock
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let req = encode_control(&NetQuakeControl::ServerInfoRequest {
            game: "QUAKE".to_string(),
            version: 3,
        });
        info_sock
            .send_to(&req, server.local_addr)
            .expect("send info req");
        let mut buf = [0u8; 512];
        let mut info_reply = None;
        for _ in 0..20 {
            let _ = server.pump("Slipgate", "e1m1", 1);
            if let Ok((len, _)) = info_sock.recv_from(&mut buf) {
                info_reply = Some(decode_control(&buf[..len]).expect("decode CCREP_SERVER_INFO"));
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(
            info_reply,
            Some(NetQuakeControl::ServerInfo { ref name, ref map, version: 3, .. })
            if name == "Slipgate" && map == "e1m1"
        ));

        // Now complete full NQ15 CCREQ_CONNECT -> CCREP_ACCEPT -> NETFLAG_DATA / NETFLAG_ACK
        let mut client = LiveUdpHost::open_client("q1-client", &server_addr).expect("open q1");
        client.configure_protocol(15, true);

        pump_pair(&mut server, &mut client, "Slipgate", "e1m1", 30, |s, c| {
            c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
        });
        assert!(client.connected, "q1-client should accept CCREP_ACCEPT");
        assert_eq!(server.active_peers().len(), 1);
        let events = server.drain_events();
        assert!(
            events.iter().any(|e| matches!(
                e,
                NetworkEvent::ReliablePayload {
                    family: ProtocolFamily::NetQuake,
                    payload,
                    ..
                } if payload == b"\x04prespawn\0"
            )),
            "server should receive NQ reliable signon payload: {events:?}"
        );

        // Server sends reliable NQ datagram back to client and client ACKs it.
        server
            .send_reliable(None, b"SVC_SERVERINFO_15")
            .expect("send server reliable");
        pump_pair(&mut server, &mut client, "Slipgate", "e1m1", 25, |_, c| {
            !c.events.is_empty()
        });
        let client_events = client.drain_events();
        assert!(client_events.iter().any(|e| matches!(
            e,
            NetworkEvent::ReliablePayload {
                family: ProtocolFamily::NetQuake,
                payload,
                ..
            } if payload == b"SVC_SERVERINFO_15"
        )));
    }

    #[test]
    fn live_udp_host_quakeworld_28_handshake_and_netchan_loopback() {
        let mut server =
            LiveUdpHost::bind_server("qw-server", "127.0.0.1", 0).expect("bind qw server");
        let server_addr = server.local_addr.to_string();
        let mut client =
            LiveUdpHost::open_client("qw-client", &server_addr).expect("open qw client");

        pump_pair(&mut server, &mut client, "QWServer", "dm4", 35, |s, c| {
            c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
        });
        assert!(client.connected, "qw-client should finish QW28 handshake");
        assert_eq!(server.active_peers().len(), 1);
        assert_eq!(server.active_peers()[0].name, "Player");
        let events = server.drain_events();
        assert!(
            events.iter().any(|e| matches!(
                e,
                NetworkEvent::ReliablePayload {
                    family: ProtocolFamily::QuakeWorld,
                    ..
                }
            )),
            "server should receive QW netchan framed packet: {events:?}"
        );
    }

    #[test]
    fn live_udp_host_quake2_34_handshake_and_netchan_loopback() {
        let mut server =
            LiveUdpHost::bind_server("q2-server", "127.0.0.1", 0).expect("bind q2 server");
        server.configure_protocol(34, false);
        let server_addr = server.local_addr.to_string();
        let mut client =
            LiveUdpHost::open_client("q2-client", &server_addr).expect("open q2 client");
        client.configure_protocol(34, false);

        pump_pair(&mut server, &mut client, "Q2DM", "q2dm1", 35, |s, c| {
            c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
        });
        assert!(client.connected, "q2-client should finish Q2-34 handshake");
        assert_eq!(server.active_peers().len(), 1);
        let events = server.drain_events();
        assert!(events.iter().any(|e| matches!(
            e,
            NetworkEvent::ReliablePayload {
                family: ProtocolFamily::Quake2,
                ..
            }
        )));
    }

    #[test]
    fn live_udp_host_quake3_68_handshake_and_netchan_loopback() {
        let mut server =
            LiveUdpHost::bind_server("q3-server", "127.0.0.1", 0).expect("bind q3 server");
        let server_addr = server.local_addr.to_string();
        let mut client =
            LiveUdpHost::open_client("q3-client", &server_addr).expect("open q3 client");

        pump_pair(&mut server, &mut client, "Q3Arena", "q3dm17", 35, |s, c| {
            c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
        });
        assert!(client.connected, "q3-client should finish Q3-68 handshake");
        assert_eq!(server.active_peers().len(), 1);
        let events = server.drain_events();
        assert!(events.iter().any(|e| matches!(
            e,
            NetworkEvent::ReliablePayload {
                family: ProtocolFamily::Quake3,
                payload,
                ..
            } if payload.len() == 13 && payload[12] == 5
        )));
    }

    #[test]
    fn live_udp_host_unified_handshake_state_chat_and_event_replication() {
        let mut server =
            LiveUdpHost::bind_server("unified-server", "127.0.0.1", 0).expect("bind server");
        let server_addr = server.local_addr.to_string();
        let mut client1 =
            LiveUdpHost::open_client("unified-client", &server_addr).expect("open client1");
        let mut client2 =
            LiveUdpHost::open_client("unified-client", &server_addr).expect("open client2");

        for _ in 0..30 {
            let _ = server.pump("Arena", "maps/q3dm1.bsp", 1);
            let _ = client1.pump("C1", "maps/q3dm1.bsp", 1);
            let _ = client2.pump("C2", "maps/q3dm1.bsp", 1);
            if client1.connected && client2.connected && server.active_peers().len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(client1.connected && client2.connected);
        assert_eq!(server.active_peers().len(), 2);

        // Live player state sync
        client1.broadcast_player_state([128.0, -64.0, 32.0], 90.0, -5.0, 3);
        // Chat and game event replication from client1 -> server -> client2
        client1.send_chat("Ranger", "Ready to frag!");
        client1.broadcast_event("FRAG", "Ranger>Grunt railgun");

        for _ in 0..25 {
            let _ = server.pump("Arena", "maps/q3dm1.bsp", 1);
            let _ = client2.pump("C2", "maps/q3dm1.bsp", 1);
            if client2.events.len() >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let peer1 = server
            .peers
            .values()
            .find(|p| p.addr.port() == client1.local_addr.port())
            .expect("client1 tracked on server");
        assert!((peer1.origin[0] - 128.0).abs() < 0.1);
        assert!((peer1.origin[1] + 64.0).abs() < 0.1);
        assert_eq!(peer1.weapon_slot, 3);

        let c2_events = client2.drain_events();
        assert!(c2_events.iter().any(|e| matches!(
            e,
            NetworkEvent::Chat { sender, text, .. }
            if sender == "Ranger" && text == "Ready to frag!"
        )));
        assert!(c2_events.iter().any(|e| matches!(
            e,
            NetworkEvent::GameEvent { kind, payload, .. }
            if kind == "FRAG" && payload == "Ranger>Grunt railgun"
        )));
    }

    #[test]
    fn live_udp_host_nq666_reject_and_q2_kex_handshake() {
        // Verify NQ 666 protocol version + CCREP_REJECT on incompatible control version.
        let mut nq_server =
            LiveUdpHost::bind_server("native-server", "127.0.0.1", 0).expect("bind nq666");
        nq_server.configure_protocol(666, true);
        let bad_sock = UdpSocket::bind("127.0.0.1:0").expect("bind bad sock");
        bad_sock
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let bad_req = encode_control(&NetQuakeControl::ConnectRequest {
            game: "QUAKE".to_string(),
            version: 2,
        });
        bad_sock
            .send_to(&bad_req, nq_server.local_addr)
            .expect("send bad connect");
        let mut buf = [0u8; 512];
        let mut rejected = None;
        for _ in 0..20 {
            let _ = nq_server.pump("FitzQuake", "e1m1", 0);
            if let Ok((len, _)) = bad_sock.recv_from(&mut buf) {
                rejected = Some(decode_control(&buf[..len]).expect("decode CCREP_REJECT"));
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(rejected, Some(NetQuakeControl::Reject { .. })));

        // Verify Quake II KEX (2023) handshake & netchan framing.
        let mut kex_server =
            LiveUdpHost::bind_server("q2-server", "127.0.0.1", 0).expect("bind kex server");
        kex_server.configure_protocol(2023, false);
        let kex_addr = kex_server.local_addr.to_string();
        let mut kex_client =
            LiveUdpHost::open_client("q2-client", &kex_addr).expect("open kex client");
        kex_client.configure_protocol(2023, false);

        pump_pair(
            &mut kex_server,
            &mut kex_client,
            "Q2KEX",
            "base1",
            35,
            |s, c| c.connected && !s.active_peers().is_empty() && !s.events.is_empty(),
        );
        assert!(
            kex_client.connected,
            "q2-client KEX should complete handshake"
        );
        let peer_addr = kex_server.active_peers()[0].addr;
        assert_eq!(
            kex_server.peer_protocol(peer_addr),
            Some(ProtocolFamily::Quake2)
        );
    }

    #[test]
    fn lan_only_private_address_classification() {
        assert!(LiveUdpHost::is_private_addr(
            "127.0.0.1:27910".parse().unwrap()
        ));
        assert!(LiveUdpHost::is_private_addr(
            "10.0.0.42:26000".parse().unwrap()
        ));
        assert!(LiveUdpHost::is_private_addr(
            "192.168.1.99:27960".parse().unwrap()
        ));
        assert!(LiveUdpHost::is_private_addr("[::1]:27960".parse().unwrap()));
        assert!(!LiveUdpHost::is_private_addr(
            "8.8.8.8:27910".parse().unwrap()
        ));
        assert!(!LiveUdpHost::is_private_addr(
            "1.1.1.1:26000".parse().unwrap()
        ));
    }
}
