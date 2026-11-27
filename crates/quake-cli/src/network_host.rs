// SPDX-License-Identifier: GPL-2.0-or-later
//! Live non-blocking UDP network host for `--listen*` and `--connect*` modes:
//! - NetQuake 15 / 666 / 999 control packets (`CCREQ_*` / `CCREP_*`) and authentic
//!   binary datagrams (`q1_move`, `q1_nq15_writers`, `NetQuakeChannel`).
//! - QuakeWorld 28 OOB challenge/connect handshake and `QuakeWorldChannel` binary
//!   datagrams (`qw_delta`, `qw_writer`).
//! - Quake II 34 / 35 / 36 / 1038 / 4038 / 2023 (KEX) OOB handshake, `Q2Channel`,
//!   and `Q2CodecDispatch` (including per-protocol `zpacket_cmd` deflate/inflate
//!   and `q2_vanilla` binary frames).
//! - Quake III 68 OOB handshake, `Netchannel`, Huffman `q3_client_message` /
//!   `q3_server_message`, and `xor_client_message` / `xor_server_message` obfuscation.
//! - Explicit Unified (`--listen-unified` / `--connect-unified`) superset mixed-era
//!   binary datagrams framed over `quake_network::unified_snapshot_codec` (`QUNI`).

#[path = "demo_persistence.rs"]
pub mod demo_persistence;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use quake_contracts::math::Vec3;
use quake_network::coord::{MessageReader, SizeBuf};
use quake_network::handshake::{decode_control, encode_control, NetQuakeControl, NETFLAG_CTL};
use quake_network::move_cmd::{decode_q2_move, encode_q2_move, MoveCommand};
use quake_network::nq_channel::{
    ChannelDeliveryKind, ChannelSide as QwChannelSide, NetQuakeChannel, QuakeWorldChannel,
    NETFLAG_ACK, NETFLAG_DATA, NETFLAG_UNRELIABLE,
};
use quake_network::q1_constants::{SVC_PRINT, SVC_STUFFTEXT, SVC_TIME};
use quake_network::q1_move::{
    decode_net_quake_client, write_net_quake_move, NetQuakeClientMessage, Q1UserCommand,
};
use quake_network::q1_nq15_writers::write_nq15_entity_update;
use quake_network::q1_wire::EntityState as Q1EntityState;
use quake_network::q2_channel::{
    ChannelKind as Q2ChannelKind, ChannelSide as Q2ChannelSide, Q2Channel, Q2ChannelOptions,
    Q2ChannelProtocol, Q2ChannelProtocolKind, Q2ChannelReceive,
};
use quake_network::q2_codec_dispatch::Q2CodecDispatch;
use quake_network::q2_vanilla::{
    read_frame_header, read_frame_playerstate, write_frame, Q2FrameWriteParams, Q2PlayerState,
    Q2_SVC_FRAME,
};
use quake_network::q3_client_message::{
    decode_client_message, encode_client_message, ClientHeader, ClientMovement, MovementKind,
};
use quake_network::q3_connectionless::{
    decode_connectionless as decode_q3_oob, encode_connect as encode_q3_connect,
    Receiver as Q3OobReceiver,
};
use quake_network::q3_message::WireUserCommand;
use quake_network::q3_netchan::{
    xor_client_message, xor_server_message, xor_server_message_for_client,
    ChannelResult as Q3ChannelResult, ChannelRole, Netchannel,
};
use quake_network::q3_reliable::ReliableCommand;
use quake_network::q3_server_message::{
    decode_server_message, encode_server_message, ServerMessageContext, ServerOperation,
    SnapshotValidity,
};
use quake_network::q3_snapshot::Snapshot as Q3Snapshot;
use quake_network::q3_state::{PlayerState as Q3PlayerState, Product as Q3Product};
use quake_network::qw_delta::{read_delta_usercmd, write_delta_usercmd, QwUsercmd};
use quake_network::qw_writer::{
    write_print as write_qw_print, write_set_angle as write_qw_set_angle,
};
use quake_network::unified_snapshot_codec::{
    decode_delta_snapshot, decode_full_snapshot, encode_delta_snapshot, encode_full_snapshot,
    EntityEra, UnifiedEntity, UnifiedSnapshot, REPLAY_MAGIC as QUNI_MAGIC,
    REPLAY_VERSION as QUNI_VERSION,
};

const OOB_PREFIX: &[u8; 4] = b"\xff\xff\xff\xff";
const MAX_PEERS: usize = 64;

/// Unified (`QUNI`) UDP message kinds (used ONLY when `ProtocolFamily::Unified`).
const QUNI_MSG_FULL_SNAPSHOT: u8 = 1;
const QUNI_MSG_DELTA_SNAPSHOT: u8 = 2;
const QUNI_MSG_HELLO: u8 = 3;
const QUNI_MSG_WELCOME: u8 = 4;
const QUNI_MSG_CHAT: u8 = 5;
const QUNI_MSG_EVENT: u8 = 6;
const QUNI_MSG_RAW: u8 = 7;

/// High-level protocol family handled by `LiveUdpHost`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolFamily {
    NetQuake,
    QuakeWorld,
    Quake2,
    Quake3,
    Unified,
}

/// Structured network event emitted during `LiveUdpHost::pump`.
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
    pub addr: SocketAddr,
    pub name: String,
    pub origin: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub weapon_slot: usize,
    pub last_seen: Instant,
}

enum NativeChannel {
    NetQuake {
        channel: NetQuakeChannel,
        version: u32,
    },
    QuakeWorld {
        channel: QuakeWorldChannel,
        last_received: f64,
        frame_latency: f64,
        frame_rate: f64,
    },
    Quake2 {
        channel: Q2Channel,
        dispatch: Q2CodecDispatch,
        last_player_state: Box<Q2PlayerState>,
        frame_num: i32,
    },
    Quake3 {
        channel: Netchannel,
        challenge: u32,
        server_command_seq: i32,
        client_command_seq: i32,
        last_client_command: String,
        last_server_command: String,
        message_seq: i32,
    },
}

struct PeerSession {
    family: ProtocolFamily,
    protocol_version: u32,
    channel: Option<NativeChannel>,
    last_unified_snapshot: Option<UnifiedSnapshot>,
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
    client_challenge: u32,
    unified_sequence: u32,
    last_unified_sent: Option<UnifiedSnapshot>,
    last_unified_received: Option<UnifiedSnapshot>,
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
            client_challenge: 0,
            unified_sequence: 0,
            last_unified_sent: None,
            last_unified_received: None,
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
            client_challenge: 0,
            unified_sequence: 0,
            last_unified_sent: None,
            last_unified_received: None,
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
    /// 34/35/36/1038/4038/2023 for Q2/KEX, 68 for Q3) and optional LAN-only peer filtering.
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
    pub fn peer_protocol(&self, peer: SocketAddr) -> Option<ProtocolFamily> {
        self.peer_sessions.get(&peer).map(|s| s.family)
    }

    /// Return the negotiated protocol version for a connected peer, if known.
    pub fn peer_protocol_version(&self, peer: SocketAddr) -> Option<u32> {
        self.peer_sessions.get(&peer).map(|s| match &s.channel {
            Some(NativeChannel::NetQuake { version, .. }) => *version,
            _ => s.protocol_version,
        })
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
                34 | 35 | 36 | 1038 | 4038 | 2023 => ProtocolFamily::Quake2,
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
            ProtocolFamily::Unified => encode_quni_packet(QUNI_MSG_HELLO, b"Player"),
        };
        let _ = self.send_to(&packet, remote)?;
        Ok(())
    }

    /// Send a chat message using the active protocol's native binary/command encoding
    /// (or `QUNI` strictly when `ProtocolFamily::Unified`).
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

        if self.protocol_family() == ProtocolFamily::Unified {
            let mut body = Vec::with_capacity(4 + sender_name.len() + clean_text.len());
            body.extend_from_slice(&(sender_name.len() as u16).to_le_bytes());
            body.extend_from_slice(sender_name.as_bytes());
            body.extend_from_slice(&(clean_text.len() as u16).to_le_bytes());
            body.extend_from_slice(clean_text.as_bytes());
            let wire = encode_quni_packet(QUNI_MSG_CHAT, &body);
            self.send_to_remote_or_peers(&wire, None);
            return;
        }

        let is_client = self.remote_addr.is_some();
        match self.protocol_family() {
            ProtocolFamily::NetQuake => {
                let mut buf = SizeBuf::new(512);
                if is_client {
                    buf.write_byte(4); // clc_stringcmd
                    buf.write_string(Some(&format!("say {clean_text}")));
                } else {
                    buf.write_byte(SVC_PRINT as u8);
                    buf.write_string(Some(&format!("{sender_name}: {clean_text}\n")));
                }
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], true);
            }
            ProtocolFamily::QuakeWorld => {
                let mut buf = SizeBuf::new(512);
                if is_client {
                    buf.write_byte(4); // clc_stringcmd
                    buf.write_string(Some(&format!("say {clean_text}")));
                } else {
                    write_qw_print(&mut buf, 3, &format!("{sender_name}: {clean_text}\n"));
                }
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], true);
            }
            ProtocolFamily::Quake2 => {
                let mut buf = SizeBuf::new(512);
                if is_client {
                    buf.write_byte(4); // clc_stringcmd
                    buf.write_string(Some(&format!("say {clean_text}")));
                } else {
                    buf.write_byte(10); // svc_print
                    buf.write_byte(3); // PRINT_CHAT
                    buf.write_string(Some(&format!("{sender_name}: {clean_text}\n")));
                }
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], true);
            }
            ProtocolFamily::Quake3 => {
                let cmd = if is_client {
                    format!("say \"{clean_text}\"")
                } else {
                    format!("chat \"{sender_name}: {clean_text}\"")
                };
                self.send_q3_command_to_all(&cmd);
            }
            ProtocolFamily::Unified => {}
        }
    }

    /// Broadcast a gameplay replication event using native protocol commands
    /// (or `QUNI` strictly when `ProtocolFamily::Unified`).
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

        if self.protocol_family() == ProtocolFamily::Unified {
            let mut body = Vec::with_capacity(4 + clean_kind.len() + clean_payload.len());
            body.extend_from_slice(&(clean_kind.len() as u16).to_le_bytes());
            body.extend_from_slice(clean_kind.as_bytes());
            body.extend_from_slice(&(clean_payload.len() as u16).to_le_bytes());
            body.extend_from_slice(clean_payload.as_bytes());
            let wire = encode_quni_packet(QUNI_MSG_EVENT, &body);
            self.send_to_remote_or_peers(&wire, None);
            return;
        }

        let is_client = self.remote_addr.is_some();
        let line = format!("event {clean_kind} {clean_payload}");
        match self.protocol_family() {
            ProtocolFamily::NetQuake => {
                let mut buf = SizeBuf::new(512);
                buf.write_byte(if is_client { 4 } else { SVC_STUFFTEXT as u8 });
                buf.write_string(Some(&line));
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], true);
            }
            ProtocolFamily::QuakeWorld => {
                let mut buf = SizeBuf::new(512);
                buf.write_byte(if is_client { 4 } else { 9 }); // clc_stringcmd / svc_stufftext
                buf.write_string(Some(&line));
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], true);
            }
            ProtocolFamily::Quake2 => {
                let mut buf = SizeBuf::new(512);
                buf.write_byte(if is_client { 4 } else { 11 }); // clc_stringcmd / svc_stufftext
                buf.write_string(Some(&line));
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], true);
            }
            ProtocolFamily::Quake3 => {
                self.send_q3_command_to_all(&line);
            }
            ProtocolFamily::Unified => {}
        }
    }

    /// Send a framed/reliable payload over the active native channel (NQ, QW, Q2, Q3)
    /// or `QUNI` when `ProtocolFamily::Unified`. Never emits custom ASCII packets on native wires.
    pub fn send_reliable(
        &mut self,
        peer: Option<SocketAddr>,
        payload: &[u8],
    ) -> Result<(), String> {
        let now_ms = self.elapsed_ms();
        let family = self.protocol_family();
        if let Some(remote) = self.remote_addr {
            if family == ProtocolFamily::Unified {
                let wire = encode_quni_packet(QUNI_MSG_RAW, payload);
                let _ = self.send_to(&wire, remote)?;
                return Ok(());
            }
            let packets = match self.client_channel.as_mut() {
                Some(NativeChannel::NetQuake { channel, .. }) => {
                    channel.queue_reliable(payload);
                    channel.next(now_ms as u64)?.into_iter().collect::<Vec<_>>()
                }
                Some(NativeChannel::QuakeWorld { channel, .. }) => {
                    channel.queue_reliable(payload, 8192);
                    vec![channel.transmit(&[], now_ms, false, 25000, 1200)]
                }
                Some(NativeChannel::Quake2 {
                    channel, dispatch, ..
                }) => {
                    let wire_payload = dispatch
                        .wrap_zpacket(payload, 1300)
                        .unwrap_or_else(|| payload.to_vec());
                    channel.queue_reliable(&wire_payload)?;
                    vec![channel.transmit(&[], now_ms as u32)?]
                }
                Some(NativeChannel::Quake3 {
                    channel,
                    challenge,
                    last_server_command,
                    ..
                }) => {
                    let cmd = last_server_command.clone();
                    let encoded = xor_client_message(payload, *challenge, &|_| cmd.clone());
                    channel.transmit(&encoded)?
                }
                None => {
                    return Err("Native client channel not connected yet".to_string());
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
        if family == ProtocolFamily::Unified {
            let wire = encode_quni_packet(QUNI_MSG_RAW, payload);
            let _ = self.send_to(&wire, target)?;
            return Ok(());
        }
        let packets = if let Some(session) = self.peer_sessions.get_mut(&target) {
            match session.channel.as_mut() {
                Some(NativeChannel::NetQuake { channel, .. }) => {
                    channel.queue_reliable(payload);
                    channel.next(now_ms as u64)?.into_iter().collect::<Vec<_>>()
                }
                Some(NativeChannel::QuakeWorld { channel, .. }) => {
                    channel.queue_reliable(payload, 8192);
                    vec![channel.transmit(&[], now_ms, false, 25000, 1200)]
                }
                Some(NativeChannel::Quake2 {
                    channel, dispatch, ..
                }) => {
                    let wire_payload = dispatch
                        .wrap_zpacket(payload, 1300)
                        .unwrap_or_else(|| payload.to_vec());
                    channel.queue_reliable(&wire_payload)?;
                    vec![channel.transmit(&[], now_ms as u32)?]
                }
                Some(NativeChannel::Quake3 {
                    channel,
                    challenge,
                    last_client_command,
                    message_seq,
                    ..
                }) => {
                    *message_seq = message_seq.saturating_add(1);
                    let encoded = xor_server_message(
                        payload,
                        *challenge,
                        *message_seq as u32,
                        last_client_command,
                    );
                    channel.transmit(&encoded)?
                }
                None => {
                    return Err(format!("Peer {target} has no native channel"));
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
    pub fn drain_events(&mut self) -> Vec<NetworkEvent> {
        std::mem::take(&mut self.events)
    }

    /// Broadcast the local player's position & orientation to the server (if client)
    /// or to all connected peers (if server), throttled to ~30 Hz.
    ///
    /// Emits authentic native binary datagrams on NQ/QW/Q2/Q3, and `QUNI` binary
    /// snapshots (`unified_snapshot_codec`) strictly when `ProtocolFamily::Unified`.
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
        self.send_player_state_now(origin, yaw, pitch, weapon_slot);
    }

    /// Unthrottled player state transmit using the exact active protocol codec.
    pub fn send_player_state_now(
        &mut self,
        origin: [f32; 3],
        yaw: f32,
        pitch: f32,
        weapon_slot: usize,
    ) {
        let family = self.protocol_family();
        let now_ms = self.elapsed_ms();
        match family {
            ProtocolFamily::Unified => {
                self.unified_sequence = self.unified_sequence.saturating_add(1);
                let mut ent = UnifiedEntity::zero(1, EntityEra::Q3);
                ent.origin = origin;
                ent.angles = [pitch, yaw, 0.0];
                ent.model_index = weapon_slot as u32;
                let snapshot = UnifiedSnapshot {
                    sequence: self.unified_sequence,
                    timestamp_ms: now_ms.max(0.0) as u64,
                    entities: vec![ent],
                };
                let (kind, payload) = match self.last_unified_sent.as_ref() {
                    Some(base) => match encode_delta_snapshot(base, &snapshot) {
                        Ok(delta) => (QUNI_MSG_DELTA_SNAPSHOT, delta),
                        Err(_) => match encode_full_snapshot(&snapshot) {
                            Ok(full) => (QUNI_MSG_FULL_SNAPSHOT, full),
                            Err(_) => return,
                        },
                    },
                    None => match encode_full_snapshot(&snapshot) {
                        Ok(full) => (QUNI_MSG_FULL_SNAPSHOT, full),
                        Err(_) => return,
                    },
                };
                self.last_unified_sent = Some(snapshot);
                let wire = encode_quni_packet(kind, &payload);
                self.send_to_remote_or_peers(&wire, None);
            }
            ProtocolFamily::NetQuake => {
                let version = match self.protocol_version {
                    15 | 666 | 999 => self.protocol_version as i32,
                    _ => 15,
                };
                let mut buf = SizeBuf::new(256);
                if self.remote_addr.is_some() {
                    let cmd = Q1UserCommand {
                        acknowledged_server_time_seconds: now_ms / 1000.0,
                        view_angles: [pitch as f64, yaw as f64, 0.0],
                        forward_move: origin[0].clamp(-32767.0, 32767.0) as i32,
                        side_move: origin[1].clamp(-32767.0, 32767.0) as i32,
                        up_move: origin[2].clamp(-32767.0, 32767.0) as i32,
                        buttons: 0,
                        impulse: weapon_slot.min(255) as i32,
                    };
                    write_net_quake_move(&mut buf, &cmd, version, 0);
                } else {
                    buf.write_byte(SVC_TIME as u8);
                    buf.write_float((now_ms / 1000.0) as f32);
                    let baseline = Q1EntityState::default();
                    write_nq15_entity_update(
                        &mut buf,
                        1,
                        [origin[0] as f64, origin[1] as f64, origin[2] as f64],
                        [pitch as f64, yaw as f64, 0.0],
                        weapon_slot.min(255) as i32,
                        0,
                        0,
                        0,
                        0,
                        false,
                        &baseline,
                    );
                }
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], false);
            }
            ProtocolFamily::QuakeWorld => {
                let mut buf = SizeBuf::new(256);
                if self.remote_addr.is_some() {
                    buf.write_byte(3); // clc_move
                    let old = QwUsercmd::default();
                    let cur = QwUsercmd {
                        msec: 33,
                        angles: [pitch, yaw, 0.0],
                        forwardmove: origin[0].clamp(-32767.0, 32767.0) as i16,
                        sidemove: origin[1].clamp(-32767.0, 32767.0) as i16,
                        upmove: origin[2].clamp(-32767.0, 32767.0) as i16,
                        buttons: 0,
                        impulse: weapon_slot.min(255) as u8,
                    };
                    write_delta_usercmd(&mut buf, &old, &cur);
                } else {
                    write_qw_set_angle(&mut buf, [pitch as f64, yaw as f64, 0.0], 0);
                }
                let _ = self.send_native_broadcast(&buf.data[..buf.offset], false);
            }
            ProtocolFamily::Quake2 => {
                if self.remote_addr.is_some() {
                    let cmd = MoveCommand {
                        angles: Vec3 {
                            x: pitch,
                            y: yaw,
                            z: 0.0,
                        },
                        forward: origin[0].clamp(-32767.0, 32767.0) as i16,
                        side: origin[1].clamp(-32767.0, 32767.0) as i16,
                        up: origin[2].clamp(-32767.0, 32767.0) as i16,
                        buttons: 0,
                        impulse: weapon_slot.min(255) as u8,
                    };
                    let payload = encode_q2_move(&cmd);
                    let _ = self.send_native_broadcast(&payload, false);
                } else {
                    let addrs: Vec<SocketAddr> = self.peers.keys().copied().collect();
                    for peer in addrs {
                        let pkt = if let Some(session) = self.peer_sessions.get_mut(&peer) {
                            if let Some(NativeChannel::Quake2 {
                                channel,
                                dispatch,
                                last_player_state,
                                frame_num,
                            }) = session.channel.as_mut()
                            {
                                let prev_frame = *frame_num;
                                *frame_num = frame_num.saturating_add(1);
                                let mut next_ps = Q2PlayerState::default();
                                next_ps.pmove.origin = [
                                    (origin[0] * 8.0).round() as i32,
                                    (origin[1] * 8.0).round() as i32,
                                    (origin[2] * 8.0).round() as i32,
                                ];
                                next_ps.viewangles = [pitch, yaw, 0.0];
                                next_ps.gunindex = weapon_slot as i32;
                                let mut buf = SizeBuf::new(512);
                                let (lastframe, ps_from) = if prev_frame == 0 {
                                    (-1, None)
                                } else {
                                    (prev_frame, Some(last_player_state.as_ref()))
                                };
                                let params = Q2FrameWriteParams {
                                    framenum: *frame_num,
                                    lastframe,
                                    suppress_count: 0,
                                    areabits: &[],
                                    ps_from,
                                    ps_to: &next_ps,
                                };
                                let _ = write_frame(&params, &mut |_| {}, &mut buf);
                                **last_player_state = next_ps;
                                let raw = &buf.data[..buf.offset];
                                let body = dispatch
                                    .wrap_zpacket(raw, 1300)
                                    .unwrap_or_else(|| raw.to_vec());
                                channel.transmit(&body, now_ms as u32).ok()
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some(wire) = pkt {
                            let _ = self.send_to(&wire, peer);
                        }
                    }
                }
            }
            ProtocolFamily::Quake3 => {
                if let Some(remote) = self.remote_addr {
                    let packets = if let Some(NativeChannel::Quake3 {
                        channel,
                        challenge,
                        last_server_command,
                        message_seq,
                        ..
                    }) = self.client_channel.as_mut()
                    {
                        *message_seq = message_seq.saturating_add(1);
                        let header = ClientHeader {
                            server_id: 1,
                            message_acknowledge: *message_seq,
                            reliable_acknowledge: 0,
                        };
                        let mut cmd = WireUserCommand::zero();
                        cmd.server_time = now_ms as i32;
                        cmd.angles = [angle_to_q3_short(pitch), angle_to_q3_short(yaw), 0];
                        cmd.forwardmove = origin[0].clamp(-127.0, 127.0) as i32;
                        cmd.rightmove = origin[1].clamp(-127.0, 127.0) as i32;
                        cmd.upmove = origin[2].clamp(-127.0, 127.0) as i32;
                        cmd.weapon = weapon_slot as i32;
                        let movement = ClientMovement {
                            kind: MovementKind::MoveNoDelta,
                            commands: vec![cmd],
                        };
                        let server_cmd = last_server_command.clone();
                        encode_client_message(&header, &[], Some(&movement), 0, &server_cmd)
                            .ok()
                            .and_then(|plain| {
                                let xored =
                                    xor_client_message(&plain, *challenge, &|_| server_cmd.clone());
                                channel.transmit(&xored).ok()
                            })
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    for pkt in packets {
                        let _ = self.send_to(&pkt, remote);
                    }
                } else {
                    let addrs: Vec<SocketAddr> = self.peers.keys().copied().collect();
                    for peer in addrs {
                        let packets = if let Some(session) = self.peer_sessions.get_mut(&peer) {
                            if let Some(NativeChannel::Quake3 {
                                channel,
                                challenge,
                                server_command_seq,
                                last_client_command,
                                message_seq,
                                ..
                            }) = session.channel.as_mut()
                            {
                                *message_seq = message_seq.saturating_add(1);
                                let mut ps = Q3PlayerState::zero(
                                    Q3Product::Baseq3,
                                    0,
                                    weapon_slot as i32,
                                    0,
                                );
                                ps.origin = Vec3 {
                                    x: origin[0],
                                    y: origin[1],
                                    z: origin[2],
                                };
                                ps.viewangles = Vec3 {
                                    x: pitch,
                                    y: yaw,
                                    z: 0.0,
                                };
                                let snap = Q3Snapshot {
                                    message_number: *message_seq,
                                    server_time: now_ms as i32,
                                    delta_number: 0,
                                    flags: 0,
                                    server_command_number: *server_command_seq,
                                    parse_entities_number: 0,
                                    area_mask: vec![0xff],
                                    player_state: ps,
                                    entities: Vec::new(),
                                };
                                let ctx = ServerMessageContext {
                                    product: Q3Product::Baseq3,
                                    message_number: *message_seq,
                                    reliable_sequence: *server_command_seq,
                                    server_command_sequence: *server_command_seq,
                                    parse_entities_number: 0,
                                    baseline: &|_| None,
                                    history: &|_| None,
                                };
                                encode_server_message(
                                    0,
                                    &[ServerOperation::Snapshot {
                                        validity: SnapshotValidity::Valid,
                                        snapshot: snap,
                                    }],
                                    &ctx,
                                )
                                .ok()
                                .and_then(|plain| {
                                    let xored = xor_server_message(
                                        &plain,
                                        *challenge,
                                        *message_seq as u32,
                                        last_client_command,
                                    );
                                    channel.transmit(&xored).ok()
                                })
                                .unwrap_or_default()
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        };
                        for pkt in packets {
                            let _ = self.send_to(&pkt, peer);
                        }
                    }
                }
            }
        }
    }

    /// Snapshot of currently active remote peers (pruned after 10s timeout).
    pub fn active_peers(&self) -> Vec<RemotePeerState> {
        self.peers.values().cloned().collect()
    }

    /// Drain pending incoming UDP packets without blocking; handles NetQuake 15/666/999,
    /// QuakeWorld 28, Quake II 34/35/36/1038/4038/2023, Quake III 68, and `QUNI` unified packets.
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

                    if self.protocol_family() == ProtocolFamily::Unified
                        && packet.starts_with(&QUNI_MAGIC)
                    {
                        self.handle_quni(packet, peer, server_name, map_name, now, &mut messages);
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
            ProtocolFamily::Unified => encode_quni_packet(QUNI_MSG_HELLO, b"Player"),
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

    fn send_native_broadcast(&mut self, payload: &[u8], reliable: bool) -> Result<(), String> {
        let now_ms = self.elapsed_ms();
        if let Some(remote) = self.remote_addr {
            let packets = match self.client_channel.as_mut() {
                Some(NativeChannel::NetQuake { channel, .. }) => {
                    if reliable {
                        channel.queue_reliable(payload);
                        channel.next(now_ms as u64)?.into_iter().collect::<Vec<_>>()
                    } else {
                        vec![channel.unreliable(payload)?]
                    }
                }
                Some(NativeChannel::QuakeWorld { channel, .. }) => {
                    if reliable {
                        channel.queue_reliable(payload, 8192);
                        vec![channel.transmit(&[], now_ms, false, 25000, 1200)]
                    } else {
                        vec![channel.transmit(payload, now_ms, false, 25000, 1200)]
                    }
                }
                Some(NativeChannel::Quake2 {
                    channel, dispatch, ..
                }) => {
                    let wire_payload = dispatch
                        .wrap_zpacket(payload, 1300)
                        .unwrap_or_else(|| payload.to_vec());
                    if reliable {
                        channel.queue_reliable(&wire_payload)?;
                        vec![channel.transmit(&[], now_ms as u32)?]
                    } else {
                        vec![channel.transmit(&wire_payload, now_ms as u32)?]
                    }
                }
                Some(NativeChannel::Quake3 { .. }) | None => Vec::new(),
            };
            for pkt in packets {
                let _ = self.send_to(&pkt, remote)?;
            }
            return Ok(());
        }

        let addrs: Vec<SocketAddr> = self.peers.keys().copied().collect();
        for peer in addrs {
            let packets = if let Some(session) = self.peer_sessions.get_mut(&peer) {
                match session.channel.as_mut() {
                    Some(NativeChannel::NetQuake { channel, .. }) => {
                        if reliable {
                            channel.queue_reliable(payload);
                            channel.next(now_ms as u64)?.into_iter().collect::<Vec<_>>()
                        } else {
                            vec![channel.unreliable(payload)?]
                        }
                    }
                    Some(NativeChannel::QuakeWorld { channel, .. }) => {
                        if reliable {
                            channel.queue_reliable(payload, 8192);
                            vec![channel.transmit(&[], now_ms, false, 25000, 1200)]
                        } else {
                            vec![channel.transmit(payload, now_ms, false, 25000, 1200)]
                        }
                    }
                    Some(NativeChannel::Quake2 {
                        channel, dispatch, ..
                    }) => {
                        let wire_payload = dispatch
                            .wrap_zpacket(payload, 1300)
                            .unwrap_or_else(|| payload.to_vec());
                        if reliable {
                            channel.queue_reliable(&wire_payload)?;
                            vec![channel.transmit(&[], now_ms as u32)?]
                        } else {
                            vec![channel.transmit(&wire_payload, now_ms as u32)?]
                        }
                    }
                    Some(NativeChannel::Quake3 { .. }) | None => Vec::new(),
                }
            } else {
                Vec::new()
            };
            for pkt in packets {
                let _ = self.send_to(&pkt, peer)?;
            }
        }
        Ok(())
    }

    fn send_q3_command_to_all(&mut self, command_text: &str) {
        if let Some(remote) = self.remote_addr {
            let packets = if let Some(NativeChannel::Quake3 {
                channel,
                challenge,
                client_command_seq,
                last_server_command,
                message_seq,
                ..
            }) = self.client_channel.as_mut()
            {
                *client_command_seq = client_command_seq.saturating_add(1);
                *message_seq = message_seq.saturating_add(1);
                let header = ClientHeader {
                    server_id: 1,
                    message_acknowledge: *message_seq,
                    reliable_acknowledge: 0,
                };
                let cmds = [ReliableCommand {
                    sequence: *client_command_seq,
                    text: command_text.to_string(),
                }];
                let srv = last_server_command.clone();
                encode_client_message(&header, &cmds, None, 0, &srv)
                    .ok()
                    .and_then(|plain| {
                        let xored = xor_client_message(&plain, *challenge, &|_| srv.clone());
                        channel.transmit(&xored).ok()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            for pkt in packets {
                let _ = self.send_to(&pkt, remote);
            }
            return;
        }

        let addrs: Vec<SocketAddr> = self.peers.keys().copied().collect();
        for peer in addrs {
            let packets = if let Some(session) = self.peer_sessions.get_mut(&peer) {
                if let Some(NativeChannel::Quake3 {
                    channel,
                    challenge,
                    server_command_seq,
                    last_client_command,
                    message_seq,
                    ..
                }) = session.channel.as_mut()
                {
                    *server_command_seq = server_command_seq.saturating_add(1);
                    *message_seq = message_seq.saturating_add(1);
                    let ctx = ServerMessageContext {
                        product: Q3Product::Baseq3,
                        message_number: *message_seq,
                        reliable_sequence: *server_command_seq,
                        server_command_sequence: *server_command_seq,
                        parse_entities_number: 0,
                        baseline: &|_| None,
                        history: &|_| None,
                    };
                    encode_server_message(
                        0,
                        &[ServerOperation::Command {
                            sequence: *server_command_seq,
                            text: command_text.to_string(),
                        }],
                        &ctx,
                    )
                    .ok()
                    .and_then(|plain| {
                        let xored = xor_server_message(
                            &plain,
                            *challenge,
                            *message_seq as u32,
                            last_client_command,
                        );
                        channel.transmit(&xored).ok()
                    })
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            for pkt in packets {
                let _ = self.send_to(&pkt, peer);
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
                last_unified_snapshot: None,
            },
        );
        true
    }

    fn handle_quni(
        &mut self,
        packet: &[u8],
        peer: SocketAddr,
        server_name: &str,
        map_name: &str,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        let Some((msg_kind, payload)) = decode_quni_packet(packet) else {
            return;
        };
        match msg_kind {
            QUNI_MSG_HELLO => {
                let pname = String::from_utf8_lossy(payload).trim().to_string();
                let pname = if pname.is_empty() {
                    "Player".to_string()
                } else {
                    pname
                };
                if !self.register_peer(
                    peer,
                    pname.clone(),
                    ProtocolFamily::Unified,
                    self.protocol_version,
                    None,
                    now,
                ) {
                    return;
                }
                let welcome_text = format!("{server_name} {map_name}");
                let reply = encode_quni_packet(QUNI_MSG_WELCOME, welcome_text.as_bytes());
                let _ = self.send_to(&reply, peer);
                messages.push(format!("[net] {pname} ({peer}) joined"));
            }
            QUNI_MSG_WELCOME => {
                self.connected = true;
                let rest = String::from_utf8_lossy(payload);
                messages.push(format!("[net] Connected to {peer}: {}", rest.trim()));
            }
            QUNI_MSG_FULL_SNAPSHOT | QUNI_MSG_DELTA_SNAPSHOT => {
                let decoded = if msg_kind == QUNI_MSG_FULL_SNAPSHOT {
                    decode_full_snapshot(payload).ok()
                } else if self.remote_addr.is_some() {
                    self.last_unified_received
                        .as_ref()
                        .and_then(|base| decode_delta_snapshot(base, payload).ok())
                } else {
                    self.peer_sessions
                        .get(&peer)
                        .and_then(|s| s.last_unified_snapshot.as_ref())
                        .and_then(|base| decode_delta_snapshot(base, payload).ok())
                };
                let Some(snapshot) = decoded else {
                    return;
                };
                if let Some(ent) = snapshot.entities.first() {
                    if ent.origin.iter().all(|v| v.is_finite())
                        && ent.angles.iter().all(|v| v.is_finite())
                    {
                        if !self.peers.contains_key(&peer) && self.peers.len() >= MAX_PEERS {
                            return;
                        }
                        let entry = self.peers.entry(peer).or_insert_with(|| RemotePeerState {
                            addr: peer,
                            name: format!("Peer-{}", peer.port()),
                            origin: ent.origin,
                            yaw: ent.angles[1],
                            pitch: ent.angles[0],
                            weapon_slot: ent.model_index as usize,
                            last_seen: now,
                        });
                        entry.origin = ent.origin;
                        entry.pitch = ent.angles[0];
                        entry.yaw = ent.angles[1];
                        entry.weapon_slot = ent.model_index as usize;
                        entry.last_seen = now;
                    }
                }
                if self.remote_addr.is_some() {
                    self.last_unified_received = Some(snapshot);
                } else if let Some(session) = self.peer_sessions.get_mut(&peer) {
                    session.last_unified_snapshot = Some(snapshot);
                }
            }
            QUNI_MSG_CHAT => {
                let Some((sender, text)) = decode_two_length_strings(payload) else {
                    return;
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
            }
            QUNI_MSG_EVENT => {
                let Some((kind, body)) = decode_two_length_strings(payload) else {
                    return;
                };
                if kind.is_empty() {
                    return;
                }
                if let Some(p) = self.peers.get_mut(&peer) {
                    p.last_seen = now;
                }
                messages.push(format!("[event] {kind}: {body}"));
                self.events.push(NetworkEvent::GameEvent {
                    from: peer,
                    kind,
                    payload: body,
                });
                if self.remote_addr.is_none() {
                    self.send_to_remote_or_peers(packet, Some(peer));
                }
            }
            QUNI_MSG_RAW => {
                if let Some(p) = self.peers.get_mut(&peer) {
                    p.last_seen = now;
                }
                self.events.push(NetworkEvent::ReliablePayload {
                    from: peer,
                    family: ProtocolFamily::Unified,
                    payload: payload.to_vec(),
                });
            }
            _ => {}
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
                    Some(NativeChannel::NetQuake {
                        channel,
                        version: nq_proto,
                    }),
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
                let target_peer = if port > 0 && port <= 65535 {
                    let updated = SocketAddr::new(peer.ip(), port as u16);
                    self.remote_addr = Some(updated);
                    updated
                } else {
                    peer
                };
                let mut channel = NetQuakeChannel::new(32000, 1024);
                channel.queue_reliable(b"\x04prespawn\0");
                let first = channel.next(self.elapsed_ms() as u64).ok().flatten();
                self.client_channel = Some(NativeChannel::NetQuake {
                    channel,
                    version: self.protocol_version,
                });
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
                self.send_oob("j\n", peer);
                messages.push(format!(
                    "[net] QuakeWorld (28) {player_name} ({peer}) connected"
                ));
            }
            34 | 35 | 36 | 1038 | 4038 | 2023 => {
                let q2_proto = q2_channel_protocol(proto);
                let kind = if matches!(proto, 36 | 1038 | 4038) {
                    Q2ChannelKind::New
                } else {
                    Q2ChannelKind::Old
                };
                let opts = Q2ChannelOptions::new(Q2ChannelSide::Server, q2_proto, kind, qport);
                let Ok(channel) = Q2Channel::new(opts) else {
                    self.send_oob("print\nChannel initialization failed.\n", peer);
                    return;
                };
                let Ok(dispatch) = Q2CodecDispatch::new(q2_proto) else {
                    self.send_oob("print\nCodec dispatch failed.\n", peer);
                    return;
                };
                if !self.register_peer(
                    peer,
                    player_name.clone(),
                    ProtocolFamily::Quake2,
                    proto,
                    Some(NativeChannel::Quake2 {
                        channel,
                        dispatch,
                        last_player_state: Box::new(Q2PlayerState::default()),
                        frame_num: 0,
                    }),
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
            Some(NativeChannel::Quake3 {
                channel,
                challenge,
                server_command_seq: 0,
                client_command_seq: 0,
                last_client_command: String::new(),
                last_server_command: String::new(),
                message_seq: 0,
            }),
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
                self.client_challenge = challenge;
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
                            34 | 35 | 36 | 1038 | 4038 | 2023 => self.protocol_version,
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
                        34 | 35 | 36 | 1038 | 4038 | 2023 => self.protocol_version,
                        _ => 34,
                    };
                    let q2_proto = q2_channel_protocol(proto);
                    let kind = if matches!(proto, 36 | 1038 | 4038) {
                        Q2ChannelKind::New
                    } else {
                        Q2ChannelKind::Old
                    };
                    let opts =
                        Q2ChannelOptions::new(Q2ChannelSide::Client, q2_proto, kind, self.qport);
                    if let (Ok(mut ch), Ok(dispatch)) =
                        (Q2Channel::new(opts), Q2CodecDispatch::new(q2_proto))
                    {
                        let _ = ch.queue_reliable(b"\x04new\0");
                        if let Ok(pkt) = ch.transmit(&[], self.elapsed_ms() as u32) {
                            let _ = self.send_to(&pkt, peer);
                        }
                        self.client_channel = Some(NativeChannel::Quake2 {
                            channel: ch,
                            dispatch,
                            last_player_state: Box::new(Q2PlayerState::default()),
                            frame_num: 0,
                        });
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
                let header = ClientHeader {
                    server_id: 0,
                    message_acknowledge: 0,
                    reliable_acknowledge: 0,
                };
                if let Ok(init_plain) = encode_client_message(&header, &[], None, 0, "") {
                    let init_xored =
                        xor_client_message(&init_plain, self.client_challenge, &|_| String::new());
                    if let Ok(packets) = ch.transmit(&init_xored) {
                        for pkt in packets {
                            let _ = self.send_to(&pkt, peer);
                        }
                    }
                }
                self.client_channel = Some(NativeChannel::Quake3 {
                    channel: ch,
                    challenge: self.client_challenge,
                    server_command_seq: 0,
                    client_command_seq: 0,
                    last_client_command: String::new(),
                    last_server_command: String::new(),
                    message_seq: 0,
                });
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
        let is_client = self.remote_addr.is_some();
        let mut outgoing_replies: Vec<Vec<u8>> = Vec::new();
        let mut delivered: Option<(ProtocolFamily, Vec<u8>)> = None;

        if is_client {
            if let Some(ch) = self.client_channel.as_mut() {
                dispatch_channel_receive(
                    ch,
                    packet,
                    now_ms,
                    true,
                    &mut outgoing_replies,
                    &mut delivered,
                );
            }
        } else if let Some(session) = self.peer_sessions.get_mut(&peer) {
            if let Some(p) = self.peers.get_mut(&peer) {
                p.last_seen = now;
            }
            if let Some(ch) = session.channel.as_mut() {
                dispatch_channel_receive(
                    ch,
                    packet,
                    now_ms,
                    false,
                    &mut outgoing_replies,
                    &mut delivered,
                );
            }
        }

        for reply in outgoing_replies {
            let _ = self.send_to(&reply, peer);
        }
        if let Some((family, payload)) = delivered {
            if !payload.is_empty() {
                self.parse_native_payload(family, &payload, peer, is_client, now, messages);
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

    fn parse_native_payload(
        &mut self,
        family: ProtocolFamily,
        payload: &[u8],
        peer: SocketAddr,
        is_client: bool,
        now: Instant,
        messages: &mut Vec<String>,
    ) {
        match family {
            ProtocolFamily::NetQuake => {
                if !is_client {
                    let version = self
                        .peer_sessions
                        .get(&peer)
                        .map(|s| s.protocol_version as i32)
                        .unwrap_or(15);
                    if let Ok(cmds) = decode_net_quake_client(payload, version, 0) {
                        for cmd in cmds {
                            match cmd {
                                NetQuakeClientMessage::Move(m) => {
                                    if let Some(p) = self.peers.get_mut(&peer) {
                                        p.origin = [
                                            m.forward_move as f32,
                                            m.side_move as f32,
                                            m.up_move as f32,
                                        ];
                                        p.pitch = m.view_angles[0] as f32;
                                        p.yaw = m.view_angles[1] as f32;
                                        p.weapon_slot = m.impulse as usize;
                                        p.last_seen = now;
                                    }
                                }
                                NetQuakeClientMessage::StringCommand(text) => {
                                    self.handle_text_command(&text, peer, messages);
                                }
                                _ => {}
                            }
                        }
                    }
                } else {
                    let mut reader = MessageReader::new(payload);
                    if !payload.is_empty() {
                        let op = reader.byte() as i32;
                        if op == SVC_PRINT {
                            let text = reader.string(1024);
                            self.record_incoming_chat(peer, &text, messages);
                        } else if op == SVC_STUFFTEXT {
                            let text = reader.string(1024);
                            self.handle_text_command(&text, peer, messages);
                        }
                    }
                }
            }
            ProtocolFamily::QuakeWorld => {
                let mut reader = MessageReader::new(payload);
                if payload.is_empty() {
                    return;
                }
                let op = reader.byte();
                if !is_client && op == 3 {
                    let cmd = read_delta_usercmd(&mut reader, &QwUsercmd::default());
                    if let Some(p) = self.peers.get_mut(&peer) {
                        p.origin = [
                            cmd.forwardmove as f32,
                            cmd.sidemove as f32,
                            cmd.upmove as f32,
                        ];
                        p.pitch = cmd.angles[0];
                        p.yaw = cmd.angles[1];
                        p.weapon_slot = cmd.impulse as usize;
                        p.last_seen = now;
                    }
                } else if !is_client && op == 4 {
                    let text = reader.string(1024);
                    self.handle_text_command(&text, peer, messages);
                } else if is_client && op == 8 {
                    let _level = reader.byte();
                    let text = reader.string(1024);
                    self.record_incoming_chat(peer, &text, messages);
                }
            }
            ProtocolFamily::Quake2 => {
                if payload.is_empty() {
                    return;
                }
                let op = payload[0];
                if !is_client && op == 2 {
                    if let Ok(cmd) = decode_q2_move(payload) {
                        if let Some(p) = self.peers.get_mut(&peer) {
                            p.origin = [cmd.forward as f32, cmd.side as f32, cmd.up as f32];
                            p.pitch = cmd.angles.x;
                            p.yaw = cmd.angles.y;
                            p.weapon_slot = cmd.impulse as usize;
                            p.last_seen = now;
                        }
                    }
                } else if !is_client && op == 4 {
                    let mut reader = MessageReader::new(&payload[1..]);
                    let text = reader.string(1024);
                    self.handle_text_command(&text, peer, messages);
                } else if is_client && op == 10 {
                    let mut reader = MessageReader::new(&payload[1..]);
                    let _level = reader.byte();
                    let text = reader.string(1024);
                    self.record_incoming_chat(peer, &text, messages);
                } else if is_client && op == Q2_SVC_FRAME {
                    let mut reader = MessageReader::new(&payload[1..]);
                    let mut areabits = [0u8; 32];
                    let hdr = read_frame_header(&mut areabits, true, &mut reader);
                    let base_ps = if hdr.deltaframe < 0 {
                        Q2PlayerState::default()
                    } else if let Some(NativeChannel::Quake2 {
                        last_player_state, ..
                    }) = self.client_channel.as_ref()
                    {
                        last_player_state.as_ref().clone()
                    } else {
                        Q2PlayerState::default()
                    };
                    let mut ps = base_ps.clone();
                    if read_frame_playerstate(&base_ps, &mut ps, &mut reader).is_ok() {
                        if let Some(NativeChannel::Quake2 {
                            last_player_state,
                            frame_num,
                            ..
                        }) = self.client_channel.as_mut()
                        {
                            **last_player_state = ps.clone();
                            *frame_num = hdr.serverframe;
                        }
                        let entry = self.peers.entry(peer).or_insert_with(|| RemotePeerState {
                            addr: peer,
                            name: format!("Q2-{}", peer.port()),
                            origin: [0.0; 3],
                            yaw: 0.0,
                            pitch: 0.0,
                            weapon_slot: 1,
                            last_seen: now,
                        });
                        entry.origin = [
                            ps.pmove.origin[0] as f32 / 8.0,
                            ps.pmove.origin[1] as f32 / 8.0,
                            ps.pmove.origin[2] as f32 / 8.0,
                        ];
                        entry.pitch = ps.viewangles[0];
                        entry.yaw = ps.viewangles[1];
                        entry.weapon_slot = ps.gunindex.max(0) as usize;
                        entry.last_seen = now;
                    }
                }
            }
            ProtocolFamily::Quake3 => {
                if !is_client {
                    if let Ok(quake_network::q3_client_message::DecodedClientMessage::Accepted {
                        commands,
                        movement,
                        ..
                    }) = decode_client_message(payload, 0, "", 0, 0, i32::MIN)
                    {
                        for cmd in &commands {
                            if let Some(session) = self.peer_sessions.get_mut(&peer) {
                                if let Some(NativeChannel::Quake3 {
                                    last_client_command,
                                    ..
                                }) = session.channel.as_mut()
                                {
                                    *last_client_command = cmd.text.clone();
                                }
                            }
                            self.handle_text_command(&cmd.text, peer, messages);
                        }
                        if let Some(movement) = movement {
                            if let Some(last) = movement.commands.last() {
                                if let Some(p) = self.peers.get_mut(&peer) {
                                    p.origin = [
                                        last.forwardmove as f32,
                                        last.rightmove as f32,
                                        last.upmove as f32,
                                    ];
                                    p.pitch = q3_short_to_angle(last.angles[0]);
                                    p.yaw = q3_short_to_angle(last.angles[1]);
                                    p.weapon_slot = last.weapon.max(0) as usize;
                                    p.last_seen = now;
                                }
                            }
                        }
                    }
                } else {
                    let ctx = ServerMessageContext {
                        product: Q3Product::Baseq3,
                        message_number: 1,
                        reliable_sequence: 0,
                        server_command_sequence: 0,
                        parse_entities_number: 0,
                        baseline: &|_| None,
                        history: &|_| None,
                    };
                    if let Ok(decoded) = decode_server_message(payload, &ctx) {
                        for op in decoded.operations {
                            match op {
                                ServerOperation::Command { text, .. } => {
                                    if let Some(NativeChannel::Quake3 {
                                        last_server_command,
                                        ..
                                    }) = self.client_channel.as_mut()
                                    {
                                        *last_server_command = text.clone();
                                    }
                                    if let Some(chat) = text.strip_prefix("chat ") {
                                        self.record_incoming_chat(
                                            peer,
                                            chat.trim_matches('"'),
                                            messages,
                                        );
                                    } else {
                                        self.handle_text_command(&text, peer, messages);
                                    }
                                }
                                ServerOperation::Snapshot { snapshot, .. } => {
                                    let entry =
                                        self.peers.entry(peer).or_insert_with(|| RemotePeerState {
                                            addr: peer,
                                            name: format!("Q3-{}", peer.port()),
                                            origin: [0.0; 3],
                                            yaw: 0.0,
                                            pitch: 0.0,
                                            weapon_slot: 1,
                                            last_seen: now,
                                        });
                                    entry.origin = [
                                        snapshot.player_state.origin.x,
                                        snapshot.player_state.origin.y,
                                        snapshot.player_state.origin.z,
                                    ];
                                    entry.pitch = snapshot.player_state.viewangles.x;
                                    entry.yaw = snapshot.player_state.viewangles.y;
                                    entry.weapon_slot =
                                        snapshot.player_state.weapon.max(0) as usize;
                                    entry.last_seen = now;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            ProtocolFamily::Unified => {}
        }
    }

    fn handle_text_command(&mut self, raw: &str, peer: SocketAddr, messages: &mut Vec<String>) {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("say ") {
            let text = rest.trim().trim_matches('"').to_string();
            let sender = self
                .peers
                .get(&peer)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("Peer-{}", peer.port()));
            messages.push(format!("[chat] {sender}: {text}"));
            self.events.push(NetworkEvent::Chat {
                from: peer,
                sender,
                text,
            });
        } else if let Some(rest) = trimmed.strip_prefix("event ") {
            let (kind, body) = match rest.trim().split_once(' ') {
                Some((k, p)) => (k.to_string(), p.to_string()),
                None => (rest.trim().to_string(), String::new()),
            };
            if !kind.is_empty() {
                messages.push(format!("[event] {kind}: {body}"));
                self.events.push(NetworkEvent::GameEvent {
                    from: peer,
                    kind,
                    payload: body,
                });
            }
        }
    }

    fn record_incoming_chat(&mut self, peer: SocketAddr, raw: &str, messages: &mut Vec<String>) {
        let trimmed = raw.trim();
        let (sender, text) = match trimmed.split_once(':') {
            Some((s, t)) => (s.trim().to_string(), t.trim().to_string()),
            None => (format!("Peer-{}", peer.port()), trimmed.to_string()),
        };
        messages.push(format!("[chat] {sender}: {text}"));
        self.events.push(NetworkEvent::Chat {
            from: peer,
            sender,
            text,
        });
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
    is_client: bool,
    replies: &mut Vec<Vec<u8>>,
    delivered: &mut Option<(ProtocolFamily, Vec<u8>)>,
) {
    match channel {
        NativeChannel::NetQuake {
            channel: nq,
            version: _,
        } => {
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
        NativeChannel::Quake2 {
            channel: q2,
            dispatch,
            ..
        } => {
            if let Q2ChannelReceive::Message { bytes, .. } = q2.receive(packet, now_ms as u32) {
                let final_bytes = if !bytes.is_empty() && dispatch.is_zpacket(bytes[0]) {
                    dispatch.read_zpacket(&bytes[1..]).unwrap_or(bytes)
                } else {
                    bytes
                };
                *delivered = Some((ProtocolFamily::Quake2, final_bytes));
            }
        }
        NativeChannel::Quake3 {
            channel: q3,
            challenge,
            last_client_command,
            last_server_command,
            ..
        } => {
            if let Q3ChannelResult::Accepted {
                sequence, payload, ..
            } = q3.receive(packet, None)
            {
                let decoded = if is_client {
                    let cmd = last_client_command.clone();
                    xor_server_message_for_client(&payload, *challenge, sequence, &|_| cmd.clone())
                        .unwrap_or(payload)
                } else {
                    let cmd = last_server_command.clone();
                    xor_client_message(&payload, *challenge, &|_| cmd.clone())
                };
                *delivered = Some((ProtocolFamily::Quake3, decoded));
            }
        }
    }
}

fn encode_quni_packet(msg_kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(QUNI_MAGIC.len() + 2 + 1 + 4 + payload.len());
    out.extend_from_slice(&QUNI_MAGIC);
    out.extend_from_slice(&QUNI_VERSION.to_le_bytes());
    out.push(msg_kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn decode_quni_packet(packet: &[u8]) -> Option<(u8, &[u8])> {
    if packet.len() < 11 || &packet[..4] != QUNI_MAGIC.as_slice() {
        return None;
    }
    let version = u16::from_le_bytes([packet[4], packet[5]]);
    if version != QUNI_VERSION {
        return None;
    }
    let msg_kind = packet[6];
    let len = u32::from_le_bytes([packet[7], packet[8], packet[9], packet[10]]) as usize;
    if 11 + len > packet.len() {
        return None;
    }
    Some((msg_kind, &packet[11..11 + len]))
}

fn decode_two_length_strings(bytes: &[u8]) -> Option<(String, String)> {
    if bytes.len() < 2 {
        return None;
    }
    let len1 = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
    if 2 + len1 + 2 > bytes.len() {
        return None;
    }
    let s1 = String::from_utf8_lossy(&bytes[2..2 + len1]).into_owned();
    let off2 = 2 + len1;
    let len2 = u16::from_le_bytes([bytes[off2], bytes[off2 + 1]]) as usize;
    if off2 + 2 + len2 > bytes.len() {
        return None;
    }
    let s2 = String::from_utf8_lossy(&bytes[off2 + 2..off2 + 2 + len2]).into_owned();
    Some((s1, s2))
}

fn angle_to_q3_short(deg: f32) -> i32 {
    (((deg as f64) * 65536.0 / 360.0).round() as i32) & 0xffff
}

fn q3_short_to_angle(short: i32) -> f32 {
    ((short & 0xffff) as f32) * (360.0 / 65536.0)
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
        1038 => Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::Rerelease,
            version: 1038,
        },
        4038 => Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::PrivateClassic,
            version: 4038,
        },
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

        let mut client = LiveUdpHost::open_client("q1-client", &server_addr).expect("open q1");
        client.configure_protocol(15, true);

        pump_pair(&mut server, &mut client, "Slipgate", "e1m1", 30, |s, c| {
            c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
        });
        assert!(client.connected, "q1-client should accept CCREP_ACCEPT");
        assert_eq!(server.active_peers().len(), 1);
        let events = server.drain_events();
        assert!(events.iter().any(|e| matches!(
            e,
            NetworkEvent::ReliablePayload {
                family: ProtocolFamily::NetQuake,
                payload,
                ..
            } if payload == b"\x04prespawn\0"
        )));

        server
            .send_reliable(None, b"\x08Hello NQ15\n\0")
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
            } if payload == b"\x08Hello NQ15\n\0"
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
        assert!(client.connected);
        assert_eq!(server.active_peers().len(), 1);
        let events = server.drain_events();
        assert!(events.iter().any(|e| matches!(
            e,
            NetworkEvent::ReliablePayload {
                family: ProtocolFamily::QuakeWorld,
                ..
            }
        )));
    }

    #[test]
    fn live_udp_host_quake2_protocols_and_zpacket_loopback() {
        for proto in [34u32, 35, 36, 1038, 2023] {
            let mut server =
                LiveUdpHost::bind_server("q2-server", "127.0.0.1", 0).expect("bind q2 server");
            server.configure_protocol(proto, false);
            let server_addr = server.local_addr.to_string();
            let mut client =
                LiveUdpHost::open_client("q2-client", &server_addr).expect("open q2 client");
            client.configure_protocol(proto, false);

            pump_pair(&mut server, &mut client, "Q2DM", "q2dm1", 35, |s, c| {
                c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
            });
            assert!(client.connected, "q2 proto {proto} should connect");
            let peer = server.active_peers()[0].addr;
            assert_eq!(server.peer_protocol(peer), Some(ProtocolFamily::Quake2));
            assert_eq!(server.peer_protocol_version(peer), Some(proto));
        }
    }

    #[test]
    fn live_udp_host_quake3_68_huffman_xor_handshake_and_loopback() {
        let mut server =
            LiveUdpHost::bind_server("q3-server", "127.0.0.1", 0).expect("bind q3 server");
        let server_addr = server.local_addr.to_string();
        let mut client =
            LiveUdpHost::open_client("q3-client", &server_addr).expect("open q3 client");

        pump_pair(&mut server, &mut client, "Q3Arena", "q3dm17", 35, |s, c| {
            c.connected && !s.active_peers().is_empty() && !s.events.is_empty()
        });
        assert!(client.connected);
        assert_eq!(server.active_peers().len(), 1);
        let events = server.drain_events();
        assert!(events.iter().any(|e| matches!(
            e,
            NetworkEvent::ReliablePayload {
                family: ProtocolFamily::Quake3,
                ..
            }
        )));
    }

    #[test]
    fn live_udp_host_unified_quni_handshake_state_chat_and_event_replication() {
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

        client1.broadcast_player_state([128.0, -64.0, 32.0], 90.0, -5.0, 3);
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
}
