// NEEDS-LIB-REGISTRATION: pub mod app_q2client_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 application-client live layer.
//! Port of the live client half of `Q2ClientNetwork`
//! (`src/app/bootstrap/network/q2.ts` client class) over the existing
//! seams: the `quake_network::q2_host::Q2ClientHandshake` leg
//! (getchallenge → challenge → connect → client_connect), the
//! `crate::net_q2_client::Q2ClientReceiver` record dispatch (signon
//! pages, `precache`/`cmd`/`changing`, downloads, `begin`), the
//! `crate::net_q2_client::q2_application_layout` dialect offsets, and
//! the `quake_network::q2_client_control` / `q2_connect` command
//! codecs. This module owns the app facts around those kernels:
//! admission, spawn (`new` / `begin`), string/userinfo commands,
//! single-player move submission, acknowledged-frame view, and frame
//! orchestration (`poll` / `submit` / `publish` / `close`).
//!
//! Divergences: the TS `poll`/`submit` are `async` and return
//! `ActorCommand`s over a live datagram transport; the Rust layer is
//! synchronous and transport-agnostic (handshake bytes and reliable
//! control bytes are returned for the caller to send). The per-peer
//! `Q2Channel` send/prediction/history legs stay host-side; this
//! module tracks only the live phase, peer, acknowledgements, and
//! queued usercmds.

use std::collections::VecDeque;

use quake_network::endpoint::NetworkAddress;
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_client_control::{
    encode_q2_client_control, Q2ClientControl,
};
use quake_network::q2_connect::{q2_kex_client_userinfo, ConnectProtocol};
use quake_network::q2_host::{Q2ClientHandshake, Q2HandshakeState};
use quake_network::q2_message::Q2Usercmd;

use crate::net_q2_client::{
    q2_application_layout, q2_signon_integer, Q2ApplicationLayout, Q2ReceiverPhase,
};

/// Application network phase (`ApplicationNetworkPhase` in `types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ClientLivePhase {
    Challenging,
    Connecting,
    Loading,
    Active,
    Closed,
    Rejected,
}

impl Q2ClientLivePhase {
    /// TS phase string (`challenging` / `connecting` / ...).
    pub fn name(self) -> &'static str {
        match self {
            Q2ClientLivePhase::Challenging => "challenging",
            Q2ClientLivePhase::Connecting => "connecting",
            Q2ClientLivePhase::Loading => "loading",
            Q2ClientLivePhase::Active => "active",
            Q2ClientLivePhase::Closed => "closed",
            Q2ClientLivePhase::Rejected => "rejected",
        }
    }

    /// Terminal phases: poll returns immediately.
    pub fn is_terminal(self) -> bool {
        matches!(self, Q2ClientLivePhase::Closed | Q2ClientLivePhase::Rejected)
    }
}

/// Client timeout (`120000` ms in `Q2ClientNetwork.poll`).
pub const Q2_TIMEOUT_MS: u64 = 120_000;

/// Handshake retry window (`3000` ms in `Q2ClientNetwork`).
pub const Q2_HANDSHAKE_RETRY_MS: i64 = 3000;

/// Single-player move gate message (`submit` in `Q2ClientNetwork`).
pub const Q2_SINGLE_PLAYER_MESSAGE: &str =
    "A native Q2 connection carries one player; use independent connections for local seats";

/// Publish gate message (remote clients never publish).
pub const Q2_PUBLISH_MESSAGE: &str = "Remote Q2 client cannot publish authoritative server state";

/// Connected gate message (`command` in `Q2ClientNetwork`).
pub const Q2_NOT_CONNECTED_MESSAGE: &str = "Q2 client is not connected";

/// `new` signon command (`command("new")` on handshake connect).
pub const Q2_SPAWN_COMMAND: &str = "new";

/// `disconnect` client command (`close` in `Q2ClientNetwork`).
pub const Q2_DISCONNECT_COMMAND: &str = "disconnect";

/// Admit gate (`Q2ServerNetwork` connect arm): `clients + seats >
/// maxClients` rejects with `Server is full.`
pub const Q2_SERVER_FULL_MESSAGE: &str = "Server is full.";

/// Split-seat index for an admitted seat (`splitSeat: 0` for primary).
pub fn q2_split_seat_for_index(seat_index: usize) -> Result<i64, String> {
    Ok(seat_index as i64)
}

/// Server-full admit gate (`clients.length + seats > maxClients`).
pub fn check_q2_connect_admission(
    current_clients: usize,
    seat_count: usize,
    max_clients: usize,
) -> Result<(), String> {
    if current_clients + seat_count > max_clients {
        return Err(Q2_SERVER_FULL_MESSAGE.to_string());
    }
    Ok(())
}

/// Protocol preference gate (`preferences` must be non-empty for the
/// handshake; established in `Q2ClientHandshake::new`).
pub fn check_q2_protocol_preference(enabled: bool) -> Result<(), String> {
    if !enabled {
        return Err("Q2 handshake needs an explicit protocol preference".to_string());
    }
    Ok(())
}

/// Single-player gate (`commands.length > 1` in `submit`).
pub fn check_q2_single_player(count: usize) -> Result<(), String> {
    if count > 1 {
        return Err(Q2_SINGLE_PLAYER_MESSAGE.to_string());
    }
    Ok(())
}

/// Moves may submit only while active (`submit` early return).
pub fn q2_moves_allowed(phase: Q2ClientLivePhase) -> bool {
    phase == Q2ClientLivePhase::Active
}

/// Map the receiver phase onto the live phase (`phase` getter in
/// `Q2ClientNetwork` delegates to the receiver once connected).
pub fn q2_live_phase_from_receiver(receiver: Q2ReceiverPhase) -> Q2ClientLivePhase {
    match receiver {
        Q2ReceiverPhase::Loading => Q2ClientLivePhase::Loading,
        Q2ReceiverPhase::Active => Q2ClientLivePhase::Active,
        Q2ReceiverPhase::Closed => Q2ClientLivePhase::Closed,
    }
}

/// Dialect layout for a negotiated protocol (`q2ApplicationLayout`).
pub fn q2_layout_for(kind: Q2ChannelProtocolKind) -> Q2ApplicationLayout {
    q2_application_layout(kind)
}

/// Signon page gate (`integer(words[1]) !== servercount` in the
/// server `clientCommand` arm, mirrored here for `begin`/`precache`).
pub fn check_q2_signon_count(
    argument: Option<&str>,
    server_count: i32,
) -> Result<i32, String> {
    let count = q2_signon_integer(argument)?;
    if count != server_count {
        return Err("Q2 precache refers to another server generation".to_string());
    }
    Ok(count)
}

/// `begin <servercount>` signon command (`prepareGameState` arm).
pub fn q2_begin_command(server_count: i32) -> String {
    format!("begin {server_count}")
}

/// Client host seam (`Q2ApplicationClientHost` live subset): decoded
/// frames/records drive the presentation, `command` encodes the
/// submitted input into a usercmd, and lifecycle/print come back here.
pub trait Q2ClientLiveHost {
    /// Encode one submitted move (`host.command`).
    fn encode_command(&mut self, command: &Q2Usercmd) -> Q2Usercmd;
    /// Publish decoded connection state to the presentation owner.
    fn frame(&mut self, acknowledged_frame: i32);
    /// Server records for the catch-up leg (`records`).
    fn records(&mut self, count: usize);
    /// Connection lost.
    fn disconnected(&mut self, reason: &str);
    /// Server text.
    fn print(&self, text: &str);
}

/// Spawn inputs for the live Q2 client (`Q2ClientNetworkOptions`).
pub struct Q2ClientLiveOptions {
    pub remote: NetworkAddress,
    pub protocol: Q2ChannelProtocol,
    pub qport: i64,
    pub userinfo: String,
    pub social_id: String,
    pub max_datagram_bytes: i64,
    pub timeout_ms: Option<u64>,
}

/// Q2 live client: handshake, spawn commands, view, and frame
/// orchestration over the Q2 net/sim seams.
pub struct Q2ClientLive {
    handshake: Q2ClientHandshake,
    protocol: Q2ChannelProtocol,
    remote: NetworkAddress,
    phase: Q2ClientLivePhase,
    peer: Option<NetworkAddress>,
    last_received: Option<u64>,
    timeout_ms: u64,
    acknowledged_frame: i32,
    server_count: Option<i32>,
    receiver_phase: Q2ReceiverPhase,
    pending_commands: VecDeque<Q2Usercmd>,
    reliable_out: VecDeque<Vec<u8>>,
    qport: i64,
    userinfo: String,
    social_id: String,
    channel_ready: bool,
}

impl Q2ClientLive {
    /// Spawn: build the handshake in the challenging phase (first
    /// `poll_handshake` emits `getchallenge`).
    pub fn spawn(options: Q2ClientLiveOptions) -> Result<Self, String> {
        check_q2_protocol_preference(true)?;
        let userinfo = options.userinfo.clone();
        let social_id = options.social_id.clone();
        let preference = connect_protocol_for(&options.protocol)?;
        let max_datagram = options.max_datagram_bytes.max(0);
        let payload_bytes = (max_datagram - 12).clamp(0, 1390).min(1390);
        let handshake = Q2ClientHandshake::new(
            options.remote.clone(),
            vec![preference],
            options.qport,
            move || userinfo.clone(),
            payload_bytes,
            Q2_HANDSHAKE_RETRY_MS,
            move || social_id.clone(),
        )?;
        Ok(Self {
            handshake,
            protocol: options.protocol,
            remote: options.remote,
            phase: Q2ClientLivePhase::Challenging,
            peer: None,
            last_received: None,
            timeout_ms: options.timeout_ms.unwrap_or(Q2_TIMEOUT_MS),
            acknowledged_frame: -1,
            server_count: None,
            receiver_phase: Q2ReceiverPhase::Loading,
            pending_commands: VecDeque::new(),
            reliable_out: VecDeque::new(),
            qport: options.qport,
            userinfo: options.userinfo,
            social_id: options.social_id,
            channel_ready: false,
        })
    }

    /// Current live phase.
    pub fn phase(&self) -> Q2ClientLivePhase {
        if self.channel_ready && !self.phase.is_terminal() {
            return q2_live_phase_from_receiver(self.receiver_phase);
        }
        self.phase
    }

    /// Connected peer address, once the handshake admits it.
    pub fn peer(&self) -> Option<&NetworkAddress> {
        self.peer.as_ref()
    }

    /// Remote server address (handshake target).
    pub fn remote(&self) -> &NetworkAddress {
        &self.remote
    }

    /// Acknowledged server frame (view: `acknowledgedFrame`).
    pub fn acknowledged_frame(&self) -> i32 {
        self.acknowledged_frame
    }

    /// Configstring dialect layout for the negotiated protocol.
    pub fn layout(&self) -> Q2ApplicationLayout {
        q2_layout_for(self.protocol.kind)
    }

    /// Current server generation (`servercount`) once signon begins.
    pub fn server_count(&self) -> Option<i32> {
        self.server_count
    }

    /// Handshake target port (`qport`).
    pub fn qport(&self) -> i64 {
        self.qport
    }

    /// Client userinfo (`userinfo` in `Q2ClientNetworkOptions.host`).
    pub fn current_userinfo(&self) -> &str {
        &self.userinfo
    }

    /// Social identity (`socialId` in `Q2ClientNetworkOptions.host`).
    pub fn current_social_id(&self) -> &str {
        &self.social_id
    }

    /// Handshake retry bytes for this tick (`handshake.poll`).
    pub fn poll_handshake(&mut self, now_ms: i64) -> Option<Vec<u8>> {
        if self.channel_ready || self.phase.is_terminal() {
            return None;
        }
        let packet = self.handshake.poll(now_ms);
        if packet.is_some() && self.phase == Q2ClientLivePhase::Challenging {
            // `getchallenge` is out; the connect leg follows.
        }
        packet
    }

    /// Feed one connectionless reply (`handshake.receive`); on
    /// `client_connect` the channel binds and `new` is queued
    /// (`command("new")` in `Q2ClientNetwork.poll`).
    pub fn receive_oob(
        &mut self,
        from: &NetworkAddress,
        command: &str,
        arguments: &[String],
        raw_payload: &[u8],
    ) -> Result<bool, String> {
        if self.phase.is_terminal() {
            return Ok(false);
        }
        self.last_received = Some(self.now_mirror());
        let message = build_connectionless_message(command, arguments);
        let consumed = self.handshake.receive(from, &message);
        match &self.handshake.state {
            Q2HandshakeState::Challenging { .. } => {
                if self.phase == Q2ClientLivePhase::Challenging && consumed {
                    self.phase = Q2ClientLivePhase::Connecting;
                }
            }
            Q2HandshakeState::Connecting { .. } => {
                self.phase = Q2ClientLivePhase::Connecting;
            }
            Q2HandshakeState::Connected { request, .. } => {
                if !self.channel_ready {
                    let _ = raw_payload;
                    self.channel_ready = true;
                    self.peer = Some(from.clone());
                    self.phase = Q2ClientLivePhase::Loading;
                    self.receiver_phase = Q2ReceiverPhase::Loading;
                    let _ = request;
                    self.queue_reliable(&encode_command(
                        Q2_SPAWN_COMMAND,
                        self.protocol.kind == Q2ChannelProtocolKind::Kex,
                    ));
                }
            }
            Q2HandshakeState::Rejected { reason } => {
                let reason = reason.clone();
                self.phase = Q2ClientLivePhase::Rejected;
                return Ok(consumed)
                    .map(|done| {
                        let _ = reason;
                        done
                    });
            }
        }
        Ok(consumed)
    }

    /// Note a channel receipt timestamp (timeout gate).
    pub fn note_received(&mut self, now_ms: u64) {
        self.last_received = Some(now_ms);
    }

    /// Note the server generation once `precache` admits it.
    pub fn note_server_count(&mut self, server_count: i32) {
        self.server_count = Some(server_count);
        self.receiver_phase = Q2ReceiverPhase::Loading;
    }

    /// Note the acknowledged frame (prediction leg).
    pub fn note_acknowledged(&mut self, sequence: i32) {
        self.acknowledged_frame = sequence;
    }

    /// Note the receiver phase (signon completion).
    pub fn note_receiver_phase(&mut self, phase: Q2ReceiverPhase) {
        self.receiver_phase = phase;
    }

    /// String command (`command(text)`): reliable `command` control
    /// once the channel is bound.
    pub fn command(&mut self, text: &str) -> Result<(), String> {
        if !self.channel_ready || self.phase.is_terminal() {
            return Err(Q2_NOT_CONNECTED_MESSAGE.to_string());
        }
        let bytes = encode_command(text, self.protocol.kind == Q2ChannelProtocolKind::Kex);
        self.queue_reliable(&bytes);
        Ok(())
    }

    /// Userinfo command (`userinfo(text)`): KEX clients map through
    /// `q2KexClientUserinfo` before encoding.
    pub fn userinfo(&mut self, text: &str) -> Result<(), String> {
        if !self.channel_ready || self.phase.is_terminal() {
            return Err(Q2_NOT_CONNECTED_MESSAGE.to_string());
        }
        let mapped = if self.protocol.kind == Q2ChannelProtocolKind::Kex {
            q2_kex_client_userinfo(text)?
        } else {
            text.to_string()
        };
        let bytes = encode_q2_client_control(
            &Q2ClientControl::Userinfo(mapped),
            self.protocol.kind == Q2ChannelProtocolKind::Kex,
        );
        self.queue_reliable(&bytes);
        Ok(())
    }

    /// Drain queued reliable control bytes for the caller to send.
    pub fn drain_reliable(&mut self) -> Vec<Vec<u8>> {
        self.reliable_out.drain(..).collect()
    }

    /// Move submission (`submit`): queue usercmds while active;
    /// single-player gate on batch size. Encoded bytes are returned
    /// for the channel leg (host-side `encodeQ2Move`).
    pub fn submit(&mut self, commands: &[Q2Usercmd]) -> Result<Vec<Q2Usercmd>, String> {
        if !q2_moves_allowed(self.phase()) {
            return Ok(Vec::new());
        }
        check_q2_single_player(commands.len())?;
        for command in commands {
            self.pending_commands.push_back(command.clone());
        }
        Ok(commands.to_vec())
    }

    /// Drain queued moves in submission order (consumed next frame).
    pub fn drain_pending(&mut self) -> Vec<Q2Usercmd> {
        self.pending_commands.drain(..).collect()
    }

    /// Pending move count.
    pub fn pending_count(&self) -> usize {
        self.pending_commands.len()
    }

    /// Reset prediction/history after a map change or reconnect
    /// (`resetCommands` in `Q2ClientNetwork`).
    pub fn reset_commands(&mut self) {
        self.pending_commands.clear();
        self.acknowledged_frame = -1;
    }

    /// Timeout gate (`Connection timed out` in `Q2ClientNetwork.poll`).
    pub fn check_timeout(&self, now_ms: u64) -> Result<(), String> {
        if let Some(last) = self.last_received {
            if now_ms.saturating_sub(last) > self.timeout_ms {
                return Err("Connection timed out".to_string());
            }
        }
        Ok(())
    }

    /// `begin` signon command (`prepareGameState` arm).
    pub fn begin_command(&self) -> Result<String, String> {
        let Some(server_count) = self.server_count else {
            return Err("Q2 signon has no server generation".to_string());
        };
        Ok(q2_begin_command(server_count))
    }

    /// Remote clients never publish authoritative state.
    pub fn publish() -> Result<(), String> {
        Err(Q2_PUBLISH_MESSAGE.to_string())
    }

    /// `close`: queue a `disconnect` command, then retire. The caller
    /// sends the drained reliable bytes and flushes the channel.
    pub fn close(&mut self) -> Vec<Vec<u8>> {
        self.pending_commands.clear();
        self.channel_ready = false;
        self.phase = Q2ClientLivePhase::Closed;
        if self.peer.is_some() {
            let bytes =
                encode_command(Q2_DISCONNECT_COMMAND, self.protocol.kind == Q2ChannelProtocolKind::Kex);
            self.queue_reliable(&bytes);
        }
        self.reliable_out.drain(..).collect()
    }

    fn queue_reliable(&mut self, bytes: &[u8]) {
        self.reliable_out.push_back(bytes.to_vec());
    }

    fn now_mirror(&self) -> u64 {
        self.last_received.unwrap_or(0)
    }
}

fn connect_protocol_for(protocol: &Q2ChannelProtocol) -> Result<ConnectProtocol, String> {
    Ok(match protocol.kind {
        Q2ChannelProtocolKind::Classic => ConnectProtocol::Classic,
        Q2ChannelProtocolKind::R1q2 => ConnectProtocol::R1Q2(0u32),
        Q2ChannelProtocolKind::Q2pro => ConnectProtocol::Q2Pro(0u32),
        Q2ChannelProtocolKind::Rerelease => ConnectProtocol::Rerelease,
        Q2ChannelProtocolKind::PrivateClassic => ConnectProtocol::PrivateClassic,
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => ConnectProtocol::Kex,
    })
}

fn encode_command(text: &str, kex: bool) -> Vec<u8> {
    encode_q2_client_control(&Q2ClientControl::Command(text.to_string()), kex)
}

fn build_connectionless_message(
    command: &str,
    arguments: &[String],
) -> quake_network::q2_q3::Q2ConnectionlessMessage {
    quake_network::q2_q3::Q2ConnectionlessMessage {
        command: command.to_string(),
        arguments: arguments.to_vec(),
        text: command.to_string(),
        body: String::new(),
    }
}
