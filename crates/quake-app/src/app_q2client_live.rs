// NEEDS-LIB-REGISTRATION: pub mod app_q2client_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 application-client live layer.
//! Port of `Q2ClientNetwork` (`src/app/bootstrap/network/q2.ts`
//! client class) over the existing seams: the
//! `quake_network::q2_host::Q2ClientHandshake` leg (getchallenge →
//! challenge → connect → client_connect), a real
//! `quake_network::q2_channel::Q2Channel` bound from the negotiated
//! connect request, the `crate::net_q2_client::Q2ClientReceiver`
//! record dispatch (signon pages, `precache`/`cmd`/`changing`,
//! downloads, `begin`), the
//! `quake_network::q2_client_messages::encode_q2_move` history codec
//! (`[oldest, previous, command]`), the `q2_client_control` command
//! codec, and the `q2_application_layout` dialect offsets. This
//! module owns the app facts around those kernels: admission gates,
//! spawn (`new` / `begin`), string/userinfo commands, single-player
//! move submission with prediction callbacks, acknowledged-frame
//! view, demo recording attach/tee, the `Q2ServerDropError` drop
//! leg, timeout, and frame orchestration (`poll` / `submit` /
//! `publish` / `close`).
//!
//! Divergences: the TS `poll`/`submit` are `async` and pull from a
//! live `DatagramTransport` (the transport-owning loop lives in
//! `crate::net_transports::Q2ClientNetwork`); this layer is
//! synchronous and transport-agnostic — inbound datagrams are fed
//! to `poll` and outbound datagrams are returned for the caller to
//! send, and transport error/closed facts arrive through
//! `transport_error` / `set_transport_closed`. The KEX LAN envelope
//! (`lan.tick` / `lan.ready` handshake gate) stays with the
//! transport owner. The Rust receiver kernel emits no server-data
//! event (`svc_serverdata` arrives as `Raw` opcode 12) and never
//! sets its own servercount/last-frame, so this layer mirrors the
//! TS server-data side effects it can see (command reset, recording
//! full-frame wait) from the returned records, mirrors the
//! acknowledged frame from `Frame` records, and accepts the server
//! generation through `note_server_count` until the receiver gains
//! a server-data arm; `recording.seed()` likewise waits on that
//! arm (it re-encodes the stored server-data). Receiver `close()`
//! has no Rust counterpart yet and is modelled by the
//! `receiver_closed` gate. `Q2ServerDropError` collapses to
//! `String` at the `Q2DownloadSink` seam, so drop classification
//! matches the two TS drop message shapes.

use std::collections::VecDeque;

use quake_network::endpoint::{same_address, NetworkAddress};
use quake_network::q2_channel::{
    ChannelKind, ChannelSide, Q2Channel, Q2ChannelOptions, Q2ChannelProtocol,
    Q2ChannelProtocolKind, Q2ChannelReceive,
};
use quake_network::q2_client_control::{encode_q2_client_control, Q2ClientControl};
use quake_network::q2_connect::{q2_kex_client_userinfo, ConnectProtocol};
use quake_network::q2_host::{Q2ClientHandshake, Q2HandshakeState};
use quake_network::q2_message::Q2Usercmd;
use quake_network::q2_q3::read_q2_out_of_band;
use quake_network::q2_server_messages::{
    Q2ServerEvent, Q2ServerMessageOptions, Q2ServerRecord, ServerFrame,
};

use crate::net_q2_client::{
    q2_application_layout, q2_signon_integer, Q2ApplicationGameState, Q2ApplicationLayout,
    Q2ClientReceiver, Q2CommandSink, Q2DownloadSink, Q2ReceiverHost, Q2ReceiverPhase,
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
        matches!(
            self,
            Q2ClientLivePhase::Closed | Q2ClientLivePhase::Rejected
        )
    }
}

/// Client timeout (`120000` ms in `Q2ClientNetwork.poll`).
pub const Q2_TIMEOUT_MS: u64 = 120_000;

/// Timeout disconnect reason (`Connection timed out` in `poll`).
pub const Q2_TIMEOUT_MESSAGE: &str = "Connection timed out";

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

/// `disconnect` client command (`close` / drop leg).
pub const Q2_DISCONNECT_COMMAND: &str = "disconnect";

/// Recording attach gate (`recording.attach` already-owner arm).
pub const Q2_ALREADY_RECORDING_MESSAGE: &str = "Q2 connection is already recording";

/// Recording attach gate (`recording.attach` inactive arm).
pub const Q2_RECORDING_REQUIRES_ACTIVE_MESSAGE: &str = "Recording requires an active Q2 connection";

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
pub fn check_q2_signon_count(argument: Option<&str>, server_count: i32) -> Result<i32, String> {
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

/// `Q2ServerDropError` classification (`dropOnServerError`): the
/// typed TS error collapses to `String` at the download seam, so
/// the two TS drop message shapes identify it.
pub fn is_q2_server_drop_error(message: &str) -> bool {
    message.starts_with("Couldn't load ")
        || message.starts_with("Local map version differs from server:")
}

/// Concatenate datagram parts (`joinPackets` in `q2.ts`).
pub fn q2_join_packets(packets: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(packets.iter().map(|packet| packet.len()).sum());
    for packet in packets {
        bytes.extend_from_slice(packet);
    }
    bytes
}

/// Recording sink seam (`DemoRecordingSink` `q2` packet leg):
/// receives one joined `q2` message per recorded datagram.
pub trait Q2RecordingSink {
    fn append_q2(&mut self, message: &[u8]) -> Result<(), String>;
}

/// Client host seam (`Q2ApplicationClientHost` live subset):
/// `command` encodes submitted input into a usercmd, decoded
/// frames/records drive the presentation, prediction tracks the
/// channel sequence history, and lifecycle/print come back here.
pub trait Q2ClientLiveHost {
    /// Encode one submitted move (`host.command`).
    fn encode_command(&mut self, command: &Q2Usercmd) -> Q2Usercmd;
    /// Server generation admitted (`host.serverData` subset).
    fn server_data(&mut self, _server_count: i32) {}
    /// Publish the prepared game state (`host.gameState`).
    fn game_state(&mut self, state: Q2ApplicationGameState);
    /// One decoded valid frame with its datagram records
    /// (`host.frame`, fired by the receiver frame arm).
    fn frame(&mut self, _frame: &ServerFrame, _records: &[Q2ServerRecord], _now_ms: u64) {}
    /// All records of one datagram (`host.records`).
    fn records(&mut self, records: &[Q2ServerRecord]);
    /// HTTP download server from `client_connect`
    /// (`downloads.setHttpServer`).
    fn set_http_server(&mut self, _server: Option<&str>) {}
    /// Move history sent under a channel sequence
    /// (`prediction.sent`).
    fn prediction_sent(&mut self, _sequence: u32, _command: &Q2Usercmd, _now_ms: u64) {}
    /// Channel acknowledgement received (`prediction.acknowledged`).
    fn prediction_acknowledged(&mut self, _sequence: u32, _now_ms: u64) {}
    /// Connection lost (`host.disconnected`).
    fn disconnected(&mut self, reason: &str);
    /// Server text (`host.print`).
    fn print(&self, text: &str);
}

/// Receiver-host adapter: forwards to the live host and captures
/// the admitted server generation for the live view.
struct LiveReceiverHost<'a, H: Q2ClientLiveHost> {
    host: &'a mut H,
    server_count: Option<i32>,
}

impl<H: Q2ClientLiveHost> Q2ReceiverHost for LiveReceiverHost<'_, H> {
    fn server_data(&mut self, server_count: i32) {
        self.server_count = Some(server_count);
        self.host.server_data(server_count);
    }

    fn game_state(&mut self, state: Q2ApplicationGameState) {
        self.host.game_state(state);
    }

    fn records(&mut self, records: &[Q2ServerRecord]) {
        self.host.records(records);
    }

    fn disconnected(&mut self, reason: &str) {
        self.host.disconnected(reason);
    }

    fn print(&self, text: &str) {
        self.host.print(text);
    }
}

/// Command-sink collector (`Q2ClientReceiverSource` network leg):
/// receiver-issued commands and resets are applied to the channel
/// and move history once the receiver borrow ends, in issue order.
#[derive(Default)]
struct LiveCommandSink {
    commands: Vec<String>,
    reset: bool,
    closed: bool,
}

impl Q2CommandSink for LiveCommandSink {
    fn send_command(&mut self, text: &str) {
        self.commands.push(text.to_string());
    }

    fn reset_commands(&mut self) {
        self.reset = true;
    }

    fn is_closed(&self) -> bool {
        self.closed
    }
}

/// Recording owner (`recordingOwner` in `Q2ClientNetwork`).
struct RecordingOwner {
    token: u64,
    sink: Box<dyn Q2RecordingSink>,
    waiting_full_frame: bool,
}

/// Spawn inputs for the live Q2 client (`Q2ClientNetworkOptions`).
pub struct Q2ClientLiveOptions {
    pub remote: NetworkAddress,
    pub protocol: Q2ChannelProtocol,
    pub message_options: Q2ServerMessageOptions,
    pub qport: i64,
    pub userinfo: String,
    pub social_id: String,
    pub max_datagram_bytes: i64,
    pub timeout_ms: Option<u64>,
    pub downloads: Option<Box<dyn Q2DownloadSink>>,
}

/// Q2 live client: handshake, channel, receiver, spawn commands,
/// view, and frame orchestration over the Q2 net/sim seams.
pub struct Q2ClientLive {
    handshake: Q2ClientHandshake,
    receiver: Q2ClientReceiver,
    channel: Option<Q2Channel>,
    protocol: Q2ChannelProtocol,
    remote: NetworkAddress,
    state: Q2ClientLivePhase,
    receiver_closed: bool,
    transport_closed: bool,
    peer: Option<NetworkAddress>,
    last_received: Option<u64>,
    timeout_ms: u64,
    acknowledged_frame: i32,
    server_count: Option<i32>,
    previous: Q2Usercmd,
    oldest: Q2Usercmd,
    pending_commands: VecDeque<Q2Usercmd>,
    recording: Option<RecordingOwner>,
    recording_token: u64,
    max_datagram_bytes: usize,
    qport: i64,
    userinfo: String,
    social_id: String,
}

impl Q2ClientLive {
    /// Spawn: build the receiver and the handshake in the
    /// challenging phase (first `poll` emits `getchallenge`).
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
        let mut receiver = Q2ClientReceiver::new(options.protocol, options.message_options, false);
        if let Some(downloads) = options.downloads {
            receiver = receiver.with_network_downloads(downloads);
        }
        Ok(Self {
            handshake,
            receiver,
            channel: None,
            protocol: options.protocol,
            remote: options.remote,
            state: Q2ClientLivePhase::Challenging,
            receiver_closed: false,
            transport_closed: false,
            peer: None,
            last_received: None,
            timeout_ms: options.timeout_ms.unwrap_or(Q2_TIMEOUT_MS),
            acknowledged_frame: -1,
            server_count: None,
            previous: Q2Usercmd::default(),
            oldest: Q2Usercmd::default(),
            pending_commands: VecDeque::new(),
            recording: None,
            recording_token: 0,
            max_datagram_bytes: max_datagram as usize,
            qport: options.qport,
            userinfo: options.userinfo,
            social_id: options.social_id,
        })
    }

    /// Current live phase (`phase` getter): the receiver phase
    /// once the channel is bound, unless closed/rejected.
    pub fn phase(&self) -> Q2ClientLivePhase {
        if self.channel.is_none() || self.state.is_terminal() {
            return self.state;
        }
        if self.receiver_closed {
            return Q2ClientLivePhase::Closed;
        }
        q2_live_phase_from_receiver(self.receiver.phase())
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

    /// Record decoder (`reader` getter subset: the receiver owns
    /// the kernel reader).
    pub fn receiver(&self) -> &Q2ClientReceiver {
        &self.receiver
    }

    /// Mutable record decoder.
    pub fn receiver_mut(&mut self) -> &mut Q2ClientReceiver {
        &mut self.receiver
    }

    /// Whether the channel is bound (`channel !== null`).
    pub fn channel_bound(&self) -> bool {
        self.channel.is_some()
    }

    /// Outgoing channel sequence, once bound.
    pub fn outgoing_sequence(&self) -> Option<u32> {
        self.channel
            .as_ref()
            .map(|channel| channel.outgoing_sequence())
    }

    /// Note the caller-owned transport retired (`transport.closed`
    /// in the receiver source and `close`).
    pub fn set_transport_closed(&mut self, closed: bool) {
        self.transport_closed = closed;
    }

    /// Transport error packet (`packet.kind === "error"` arm).
    pub fn transport_error<H: Q2ClientLiveHost>(&self, host: &H, message: &str) {
        host.print(&format!("{message}\n"));
    }
}

impl Q2ClientLive {
    /// Frame orchestration (`poll` in `Q2ClientNetwork`): emit the
    /// handshake retry, dispatch every inbound datagram from the
    /// remote (OOB into the handshake, sequenced bytes through the
    /// channel and receiver under the drop leg, recording tee),
    /// apply the timeout, prepare the pending game state, then
    /// flush pending moves. Returns the outbound datagrams for the
    /// caller to send; non-drop receiver/recording failures and
    /// channel failures propagate like the TS throws.
    pub fn poll<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        now_ms: u64,
        packets: &[(NetworkAddress, Vec<u8>)],
    ) -> Result<Vec<Vec<u8>>, String> {
        if self.phase().is_terminal() {
            return Ok(Vec::new());
        }
        let mut outbound: Vec<Vec<u8>> = Vec::new();
        if self.channel.is_none() {
            if let Some(packet) = self.handshake.poll(now_ms as i64) {
                outbound.push(packet);
            }
        }
        for (from, payload) in packets {
            if !same_address(from, &self.remote, true) {
                continue;
            }
            self.last_received = Some(now_ms);
            if let Some(message) = read_q2_out_of_band(payload) {
                if message.command == "print" {
                    host.print(&message.body);
                }
                self.handshake.receive(from, &message);
                match &self.handshake.state {
                    Q2HandshakeState::Connecting { .. } => {
                        self.state = Q2ClientLivePhase::Connecting;
                    }
                    Q2HandshakeState::Rejected { reason } => {
                        let reason = reason.clone();
                        self.state = Q2ClientLivePhase::Rejected;
                        host.disconnected(&reason);
                    }
                    Q2HandshakeState::Connected {
                        request,
                        download_server,
                    } => {
                        if self.channel.is_none() {
                            let request = request.clone();
                            let download_server = download_server.clone();
                            host.set_http_server(download_server.as_deref());
                            let mut channel_options = Q2ChannelOptions::new(
                                ChannelSide::Client,
                                channel_protocol_for(&request.protocol),
                                if request.channel_new {
                                    ChannelKind::New
                                } else {
                                    ChannelKind::Old
                                },
                                request.qport as u16,
                            );
                            channel_options.payload_bytes =
                                Some(request.payload_bytes.max(0) as usize);
                            channel_options.max_datagram_bytes = Some(self.max_datagram_bytes);
                            self.channel = Some(Q2Channel::new(channel_options)?);
                            self.peer = Some(from.clone());
                            self.state = Q2ClientLivePhase::Loading;
                            self.command(Q2_SPAWN_COMMAND)?;
                        }
                    }
                    Q2HandshakeState::Challenging { .. } => {}
                }
            } else if self.channel.is_some() {
                let result = {
                    let channel = self.channel.as_mut().expect("channel checked");
                    channel.receive(payload, now_ms as u32)
                };
                if let Q2ChannelReceive::Message {
                    acknowledged,
                    bytes,
                    ..
                } = result
                {
                    host.prediction_acknowledged(acknowledged, now_ms);
                    match self.receive_records(host, &bytes, now_ms, &mut outbound)? {
                        true => {}
                        // Drop leg already flushed `disconnect`.
                        false => return Ok(outbound),
                    }
                }
            }
        }
        let timed_out = self
            .last_received
            .is_some_and(|last| now_ms.saturating_sub(last) > self.timeout_ms);
        if timed_out {
            self.receiver_closed = true;
            self.state = Q2ClientLivePhase::Rejected;
            host.disconnected(Q2_TIMEOUT_MESSAGE);
        } else if !self.prepare_game_state(host, now_ms, &mut outbound)? {
            return Ok(outbound);
        }
        outbound.extend(self.send_pending(host, now_ms)?);
        Ok(outbound)
    }

    /// Receiver dispatch under the drop leg (`dropOnServerError`
    /// around `receiver.receive`): returns `false` when a server
    /// drop retired the connection (the flush is in `outbound`).
    fn receive_records<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        bytes: &[u8],
        now_ms: u64,
        outbound: &mut Vec<Vec<u8>>,
    ) -> Result<bool, String> {
        if self.receiver_closed {
            return Ok(true);
        }
        let (result, sink, server_count) = {
            let mut sink = LiveCommandSink {
                closed: self.transport_closed,
                ..LiveCommandSink::default()
            };
            let mut adapter = LiveReceiverHost {
                host,
                server_count: None,
            };
            let result = self.receiver.receive(
                bytes,
                now_ms,
                &mut adapter,
                Some(&mut sink as &mut dyn Q2CommandSink),
            );
            (result, sink, adapter.server_count)
        };
        let records = match result {
            Ok(records) => records,
            Err(error) if is_q2_server_drop_error(&error) => {
                self.drop_on_server_error(host, &error, now_ms, outbound);
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        if let Some(server_count) = server_count {
            self.server_count = Some(server_count);
        }
        self.apply_sink(sink)?;
        self.mirror_records(host, &records, now_ms);
        self.tee_recording(&records)?;
        Ok(true)
    }

    /// Pending game-state preparation under the drop leg
    /// (`dropOnServerError` around `receiver.prepareGameState`):
    /// returns `false` when a server drop retired the connection.
    fn prepare_game_state<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        now_ms: u64,
        outbound: &mut Vec<Vec<u8>>,
    ) -> Result<bool, String> {
        if self.receiver_closed {
            return Ok(true);
        }
        let (result, sink) = {
            let mut sink = LiveCommandSink {
                closed: self.transport_closed,
                ..LiveCommandSink::default()
            };
            let mut adapter = LiveReceiverHost {
                host,
                server_count: None,
            };
            let mut sink_option: Option<&mut dyn Q2CommandSink> =
                Some(&mut sink as &mut dyn Q2CommandSink);
            let result = self
                .receiver
                .prepare_game_state(&mut adapter, &mut sink_option);
            (result, sink)
        };
        match result {
            Ok(()) => {
                self.apply_sink(sink)?;
                Ok(true)
            }
            Err(error) if is_q2_server_drop_error(&error) => {
                self.drop_on_server_error(host, &error, now_ms, outbound);
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// Apply receiver-issued resets/commands in issue order.
    fn apply_sink(&mut self, sink: LiveCommandSink) -> Result<(), String> {
        if sink.reset {
            self.reset_commands();
        }
        for text in &sink.commands {
            self.command(text)?;
        }
        Ok(())
    }

    /// Mirror the TS receiver arms the Rust kernel leaves to the
    /// host: server-data (`Raw` opcode 12) resets the move history
    /// and acknowledged frame; frames advance the acknowledged
    /// frame and fire `host.frame` when valid.
    fn mirror_records<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        records: &[Q2ServerRecord],
        now_ms: u64,
    ) {
        for record in records {
            match &record.event {
                Q2ServerEvent::Raw { opcode: 12, .. } => {
                    self.reset_commands();
                    self.acknowledged_frame = -1;
                }
                Q2ServerEvent::Frame { frame } => {
                    self.acknowledged_frame = if frame.valid { frame.server_frame } else { -1 };
                    if frame.valid {
                        host.frame(frame, records, now_ms);
                    }
                }
                _ => {}
            }
        }
    }

    /// Recording tee (`recordingOwner` arm in `poll`): wait for a
    /// full (non-delta) frame after attach/server-data, skipping
    /// invalid and delta frames meanwhile.
    fn tee_recording(&mut self, records: &[Q2ServerRecord]) -> Result<(), String> {
        let Some(owner) = &mut self.recording else {
            return Ok(());
        };
        let mut messages: Vec<Vec<u8>> = Vec::new();
        for record in records {
            match &record.event {
                Q2ServerEvent::Raw { opcode: 12, .. } => {
                    owner.waiting_full_frame = true;
                }
                Q2ServerEvent::Frame { frame } => {
                    if !frame.valid {
                        continue;
                    }
                    if owner.waiting_full_frame && frame.delta_frame > 0 {
                        continue;
                    }
                    owner.waiting_full_frame = false;
                }
                _ => {}
            }
            messages.push(record.raw.clone());
        }
        if owner.waiting_full_frame {
            self.receiver.request_full_frame();
            self.acknowledged_frame = -1;
        }
        if !messages.is_empty() {
            let joined = q2_join_packets(&messages);
            owner.sink.append_q2(&joined)?;
        }
        Ok(())
    }

    /// `Com_Error(ERR_DROP)` leg (`dropOnServerError`): tell the
    /// server, leave it, and report the reason.
    fn drop_on_server_error<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        reason: &str,
        now_ms: u64,
        outbound: &mut Vec<Vec<u8>>,
    ) {
        if self.channel.is_some() && !self.phase().is_terminal() {
            let _ = self.command(Q2_DISCONNECT_COMMAND);
            self.flush_channel(now_ms, outbound);
        }
        self.receiver_closed = true;
        self.state = Q2ClientLivePhase::Rejected;
        self.pending_commands.clear();
        host.disconnected(reason);
    }

    /// Flush one empty unreliable datagram through the channel
    /// (`channel.send(..., new Uint8Array(0), ...)`), collecting
    /// the framed bytes for the caller to send.
    fn flush_channel(&mut self, now_ms: u64, outbound: &mut Vec<Vec<u8>>) {
        let remote = self.remote.clone();
        if let Some(channel) = &mut self.channel {
            let mut collected: Vec<Vec<u8>> = Vec::new();
            let _ = channel.send(&remote, &[], now_ms as u32, &mut |_, bytes| {
                collected.push(bytes.to_vec());
                true
            });
            outbound.extend(collected);
        }
    }

    /// Move flush (`sendPending`): encode each queued command with
    /// its two-deep history under the outgoing sequence, report
    /// `prediction.sent`, then keepalive when the channel is due.
    pub fn send_pending<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        now_ms: u64,
    ) -> Result<Vec<Vec<u8>>, String> {
        let mut outbound: Vec<Vec<u8>> = Vec::new();
        if self.channel.is_none() || self.phase().is_terminal() {
            return Ok(outbound);
        }
        let remote = self.remote.clone();
        while let Some(command) = self.pending_commands.pop_front() {
            let sequence = self
                .channel
                .as_ref()
                .expect("channel checked")
                .outgoing_sequence();
            let bytes = quake_network::q2_client_messages::encode_q2_move(
                self.protocol,
                sequence,
                self.acknowledged_frame,
                [self.oldest.clone(), self.previous.clone(), command.clone()],
            )?;
            {
                let channel = self.channel.as_mut().expect("channel checked");
                let mut collected: Vec<Vec<u8>> = Vec::new();
                channel.send(&remote, &bytes, now_ms as u32, &mut |_, sent| {
                    collected.push(sent.to_vec());
                    true
                })?;
                outbound.extend(collected);
            }
            host.prediction_sent(sequence, &command, now_ms);
            self.oldest = std::mem::replace(&mut self.previous, command);
        }
        let due = self
            .channel
            .as_ref()
            .expect("channel checked")
            .should_update(now_ms as u32);
        if due {
            self.flush_channel(now_ms, &mut outbound);
        }
        Ok(outbound)
    }
}

impl Q2ClientLive {
    /// String command (`command(text)`): reliable `command`
    /// control once the channel is bound.
    pub fn command(&mut self, text: &str) -> Result<(), String> {
        let Some(channel) = &mut self.channel else {
            return Err(Q2_NOT_CONNECTED_MESSAGE.to_string());
        };
        channel.queue_reliable(&encode_command(
            text,
            self.protocol.kind == Q2ChannelProtocolKind::Kex,
        ))
    }

    /// Userinfo command (`userinfo(text)`): silently dropped
    /// before the channel binds; KEX clients map through
    /// `q2KexClientUserinfo` before encoding.
    pub fn userinfo(&mut self, text: &str) -> Result<(), String> {
        let Some(channel) = &mut self.channel else {
            return Ok(());
        };
        let mapped = if self.protocol.kind == Q2ChannelProtocolKind::Kex {
            q2_kex_client_userinfo(text)?
        } else {
            text.to_string()
        };
        channel.queue_reliable(&encode_q2_client_control(
            &Q2ClientControl::Userinfo(mapped),
            self.protocol.kind == Q2ChannelProtocolKind::Kex,
        ))
    }

    /// Move submission (`submit`): encode through the host and
    /// queue while active; single-player gate on batch size.
    pub fn submit<H: Q2ClientLiveHost>(
        &mut self,
        host: &mut H,
        commands: &[Q2Usercmd],
    ) -> Result<(), String> {
        if !q2_moves_allowed(self.phase()) {
            return Ok(());
        }
        check_q2_single_player(commands.len())?;
        for command in commands {
            let encoded = host.encode_command(command);
            self.pending_commands.push_back(encoded);
        }
        Ok(())
    }

    /// Pending move count.
    pub fn pending_count(&self) -> usize {
        self.pending_commands.len()
    }

    /// Reset prediction/history after a map change or reconnect
    /// (`resetCommands` in the receiver source).
    pub fn reset_commands(&mut self) {
        self.previous = Q2Usercmd::default();
        self.oldest = Q2Usercmd::default();
        self.pending_commands.clear();
    }

    /// Note the server generation once `precache` admits it (the
    /// receiver server-data arm is still host-side; see header).
    pub fn note_server_count(&mut self, server_count: i32) {
        self.server_count = Some(server_count);
    }

    /// Timeout gate (`Connection timed out` in `poll`), for
    /// callers driving their own packet loop.
    pub fn check_timeout(&self, now_ms: u64) -> Result<(), String> {
        if let Some(last) = self.last_received {
            if now_ms.saturating_sub(last) > self.timeout_ms {
                return Err(Q2_TIMEOUT_MESSAGE.to_string());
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

    /// Attach a demo recording (`recording.attach`): requests a
    /// full frame and tees recorded datagrams from `poll`.
    /// Returns the owner token for `detach_recording`.
    pub fn attach_recording(&mut self, sink: Box<dyn Q2RecordingSink>) -> Result<u64, String> {
        if self.recording.is_some() {
            return Err(Q2_ALREADY_RECORDING_MESSAGE.to_string());
        }
        if self.phase() != Q2ClientLivePhase::Active {
            return Err(Q2_RECORDING_REQUIRES_ACTIVE_MESSAGE.to_string());
        }
        self.recording_token += 1;
        let token = self.recording_token;
        self.recording = Some(RecordingOwner {
            token,
            sink,
            waiting_full_frame: true,
        });
        self.receiver.request_full_frame();
        self.acknowledged_frame = -1;
        Ok(token)
    }

    /// Detach the demo recording (the closure `attach` returns):
    /// only the current owner retires it.
    pub fn detach_recording(&mut self, token: u64) {
        if self
            .recording
            .as_ref()
            .is_some_and(|owner| owner.token == token)
        {
            self.recording = None;
        }
    }

    /// Whether a recording owner is attached.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Remote clients never publish authoritative state.
    pub fn publish() -> Result<(), String> {
        Err(Q2_PUBLISH_MESSAGE.to_string())
    }

    /// `close`: retire the recording and receiver, queue a
    /// `disconnect` command and flush it unless the transport
    /// already retired, then close. The caller sends the returned
    /// datagrams and closes its transport.
    pub fn close(&mut self, now_ms: u64) -> Vec<Vec<u8>> {
        self.recording = None;
        let phase = self.phase();
        self.receiver_closed = true;
        if self.transport_closed {
            return Vec::new();
        }
        let mut outbound: Vec<Vec<u8>> = Vec::new();
        if self.channel.is_some() && phase != Q2ClientLivePhase::Closed {
            let _ = self.command(Q2_DISCONNECT_COMMAND);
            self.flush_channel(now_ms, &mut outbound);
        }
        self.state = Q2ClientLivePhase::Closed;
        self.pending_commands.clear();
        self.transport_closed = true;
        outbound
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

/// Channel protocol for a negotiated connect dialect (the
/// `request.protocol` the channel binds with).
fn channel_protocol_for(protocol: &ConnectProtocol) -> Q2ChannelProtocol {
    match protocol {
        ConnectProtocol::Classic => Q2ChannelProtocol::classic(),
        ConnectProtocol::R1Q2(_) => Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::R1q2,
            version: 35,
        },
        ConnectProtocol::Q2Pro(_) => Q2ChannelProtocol::q2pro(),
        ConnectProtocol::Rerelease => Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::Rerelease,
            version: 1038,
        },
        ConnectProtocol::PrivateClassic => Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::PrivateClassic,
            version: 4038,
        },
        ConnectProtocol::Kex => Q2ChannelProtocol::kex(),
    }
}

fn encode_command(text: &str, kex: bool) -> Vec<u8> {
    encode_q2_client_control(&Q2ClientControl::Command(text.to_string()), kex)
}
