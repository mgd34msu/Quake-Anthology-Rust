// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_q3_client; in crates/quake-app/src/lib.rs
//! Q3 application client and content matching.
//! Port of `src/app/bootstrap/network/q3-client.ts` (`Q3ClientNetwork`,
//! `Q3ApplicationClientHost`, `q3ApplicationClientBindings`), the
//! types of `src/app/bootstrap/network/q3-types.ts`
//! (`Q3ApplicationAdmission`, `Q3SourceRoundBinding`,
//! `Q3NetworkRoundRestart`, `Q3GameCallbackError`,
//! `q3GameCallback`) and
//! `src/app/bootstrap/network/q3-client-content.ts`
//! (`Q3ClientContent`, `systemInfo`).
//!
//! The wire leg is the wave-7 `q3_host::Q3ClientHost` (channel,
//! reliable commands, snapshots) with the connectionless kernels
//! (`encode_connect`, `decode_connectionless`) over the
//! `DatagramTransport` seam (loopback by value, no sockets). The
//! simulation side stays behind `Q3ApplicationClientHost`;
//! `Q3ApplicationPlayer` is reused from `network_family_hosts`.
//!
//! Divergences: the TS `poll`/`submit` are `async` and return no
//! datagrams; the Rust loop returns outbound datagrams for the
//! caller to `flush`. There is no `Q3ClientAdmission` kernel in
//! Rust, so the admission retry/challenge leg is the small
//! `Q3Admission` state machine below (getchallenge → challenge →
//! `Q3ClientHost`). The lifecycle legs (`clearActive`/`primed`)
//! are applied from generation/sink-event observation after
//! `receive_datagram`. Recording (`q3DemoGamestate`) stays
//! host-side. `remoteContentSelection` catalog mapping stays
//! host-side; `Q3ClientContent` compares the raw `fs_game` value.

use std::cell::Cell;

use quake_contracts::protocol::Q3UserCommand as ProtocolCommand;
use quake_network::endpoint::NetworkAddress;
use quake_network::q3_connectionless::{
    decode_connectionless, encode_connect, ConnectionlessPacket, Receiver as OobReceiver,
};
use quake_network::q3_host::{Q3ClientHost, Q3ClientSendOptions, Q3ClientSink};
use quake_network::q3_message::WireUserCommand;
use quake_network::q3_netchan::ChannelDelivery;
use quake_network::q3_pak_references::ServerPakSet;
use quake_network::q3_server_message::{Download, Gamestate};
use quake_network::q3_snapshot::Snapshot;
use quake_network::q3_state::Product;

use crate::net_downloads_app::Q3ApplicationPackages;

pub use crate::network_family_hosts::Q3ApplicationPlayer;

/// `ApplicationNetworkPhase` subset used by the Q3 client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ClientPhase {
    Connecting,
    Loading,
    Active,
    Closed,
    Rejected,
}

/// Datagram seam (`DatagramTransport<IpAddress | IpxAddress>`).
pub trait Q3DatagramTransport {
    fn send(&mut self, to: &NetworkAddress, bytes: &[u8]);
    fn poll(&mut self) -> Option<(NetworkAddress, Vec<u8>)>;
    fn is_closed(&self) -> bool {
        false
    }
    fn close(&mut self) {}
}

/// Client host seam (`Q3ApplicationClientHost` subset).
pub trait Q3ApplicationClientHost {
    /// Current userinfo (resent on change).
    fn userinfo(&self) -> String;
    fn disconnected(&self, reason: &str);
    fn print(&self, text: &str);
    fn downloading(&self) -> bool;
    /// Translate the submitted input into the wire command.
    fn encode_command(&self, command: &ProtocolCommand) -> WireUserCommand;
    // `Q3ClientBindings` sink legs.
    fn clear_active(&self) -> Result<(), String>;
    fn system_info(&self, info: &str) -> Result<(), String>;
    fn gamestate(&self, state: &Gamestate, generation: i32) -> Result<(), String>;
    fn snapshot(&self, snapshot: &Snapshot, ping: i32);
    fn download_size(&self, size: i32) -> i32;
    fn download(&self, block: &Download) -> Result<(), String>;
}

/// `Q3ClientNetworkOptions`.
pub struct Q3ClientNetworkOptions<T: Q3DatagramTransport, H: Q3ApplicationClientHost> {
    pub transport: T,
    pub remote: NetworkAddress,
    pub host: H,
    pub qport: u16,
    pub timeout_ms: Option<u64>,
    pub packet_dup: i32,
    pub max_packets: i32,
}

/// One outbound datagram.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3TransportSend {
    pub to: NetworkAddress,
    pub bytes: Vec<u8>,
}

/// Collecting channel delivery (loopback/test owner).
struct DrainDelivery {
    packets: Vec<Vec<u8>>,
}

impl ChannelDelivery for DrainDelivery {
    fn send(&mut self, packet: &[u8]) {
        self.packets.push(packet.to_vec());
    }

    fn trace(&mut self, _message: String) {}
}

/// Admission phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdmissionPhase {
    Connecting,
    Admitted,
}

/// getchallenge → challenge → admitted (`Q3ClientAdmission`).
struct Q3Admission {
    attempts: u32,
    sent_at: u64,
    stopped: bool,
    phase: AdmissionPhase,
    challenge: Option<i32>,
}

impl Q3Admission {
    fn new() -> Self {
        Self {
            attempts: 0,
            sent_at: 0,
            stopped: false,
            phase: AdmissionPhase::Connecting,
            challenge: None,
        }
    }

    fn resend(&mut self, now: u64, userinfo: &str) -> Option<Vec<u8>> {
        if self.stopped || self.phase != AdmissionPhase::Connecting {
            return None;
        }
        if self.attempts > 0 && now.saturating_sub(self.sent_at) < 2500 {
            return None;
        }
        let packet = encode_connect(userinfo).ok()?;
        self.attempts += 1;
        self.sent_at = now;
        Some(packet)
    }

    /// Challenge reply: first four payload bytes are the challenge.
    fn receive_challenge(&mut self, packet: &ConnectionlessPacket) -> Result<bool, String> {
        if self.phase != AdmissionPhase::Connecting || packet.command != "challenge" {
            return Ok(false);
        }
        if packet.payload.len() < 4 {
            return Err("Q3 challenge reply is truncated".to_string());
        }
        self.challenge = Some(i32::from_le_bytes([
            packet.payload[0],
            packet.payload[1],
            packet.payload[2],
            packet.payload[3],
        ]));
        self.phase = AdmissionPhase::Admitted;
        Ok(true)
    }

    fn disconnect(&mut self) {
        self.stopped = true;
    }
}

/// Sink events observed after `receive_datagram`.
#[derive(Default)]
struct SinkEvents {
    cleared: Cell<bool>,
    gamestate: Cell<bool>,
    non_delta_snapshot: Cell<bool>,
}

/// `Q3ClientSink` adapter over `Q3ApplicationClientHost`.
struct Q3Sink<'h> {
    host: &'h dyn Q3ApplicationClientHost,
    events: SinkEvents,
}

impl Q3ClientSink for Q3Sink<'_> {
    fn assert_current(&self) -> Result<(), String> {
        Ok(())
    }

    fn print(&self, text: &str) {
        self.host.print(text);
    }

    fn clear_active(&self) -> Result<(), String> {
        self.events.cleared.set(true);
        self.host.clear_active()
    }

    fn system_info(&self, info: &str) -> Result<(), String> {
        self.host.system_info(info)
    }

    fn gamestate(&self, state: &Gamestate, generation: i32) -> Result<(), String> {
        self.events.gamestate.set(true);
        self.host.gamestate(state, generation)
    }

    fn snapshot(&self, snapshot: &Snapshot, ping: i32) {
        if snapshot.flags & 2 == 0 {
            self.events.non_delta_snapshot.set(true);
        }
        self.host.snapshot(snapshot, ping);
    }

    fn download_size(&self, size: i32) -> i32 {
        self.host.download_size(size)
    }

    fn download(&self, block: &Download) -> Result<(), String> {
        self.host.download(block)
    }
}

/// Native Q3 client (`Q3ClientNetwork`).
pub struct Q3ClientNetwork<T: Q3DatagramTransport, H: Q3ApplicationClientHost> {
    transport: T,
    remote: NetworkAddress,
    host: H,
    qport: u16,
    phase: Q3ClientPhase,
    admission: Q3Admission,
    connection: Option<Q3ClientHost>,
    peer: Option<NetworkAddress>,
    generation: i32,
    primed: bool,
    entered: bool,
    last_received: u64,
    last_userinfo: String,
    timeout_ms: u64,
    packet_dup: i32,
    max_packets: i32,
}

impl<T: Q3DatagramTransport, H: Q3ApplicationClientHost> Q3ClientNetwork<T, H> {
    pub fn new(options: Q3ClientNetworkOptions<T, H>) -> Result<Self, String> {
        Ok(Self {
            transport: options.transport,
            remote: options.remote,
            host: options.host,
            qport: options.qport,
            phase: Q3ClientPhase::Connecting,
            admission: Q3Admission::new(),
            connection: None,
            peer: None,
            generation: -1,
            primed: false,
            entered: false,
            last_received: 0,
            last_userinfo: String::new(),
            timeout_ms: options.timeout_ms.unwrap_or(120_000),
            packet_dup: options.packet_dup,
            max_packets: options.max_packets,
        })
    }

    pub fn phase(&self) -> Q3ClientPhase {
        self.phase
    }

    pub fn peer(&self) -> Option<&NetworkAddress> {
        self.peer.as_ref()
    }

    /// Reliable string command (`command(text)`).
    pub fn command(&mut self, text: &str) -> Result<(), String> {
        let Some(connection) = &mut self.connection else {
            return Err("Q3 client has no connection".to_string());
        };
        connection
            .reliable
            .add(text)
            .map_err(|_| "Cannot queue Q3 reliable command".to_string())?;
        Ok(())
    }

    fn finish_sends(&self, delivery: DrainDelivery) -> Vec<Q3TransportSend> {
        let peer = self.peer.clone().expect("peer connected");
        delivery
            .packets
            .into_iter()
            .map(|bytes| Q3TransportSend {
                to: peer.clone(),
                bytes,
            })
            .collect()
    }

    fn lifecycle(&mut self, gamestate_seen: bool, non_delta_seen: bool) {
        {
            let connection = self.connection.as_ref().expect("connection present");
            let generation = connection.generation();
            if generation != self.generation {
                self.generation = generation;
                self.phase = Q3ClientPhase::Loading;
                self.primed = false;
                self.entered = false;
            }
        }
        if gamestate_seen {
            if !self.host.downloading() {
                self.primed = true;
            }
        }
        if non_delta_seen && self.primed {
            self.phase = Q3ClientPhase::Active;
        }
    }

    /// `poll`: admission resends, datagram delivery, lifecycle,
    /// timeout and ready-gated transmission.
    pub fn poll(&mut self, now: u64) -> Result<Vec<Q3TransportSend>, String> {
        let mut sends = Vec::new();
        if matches!(self.phase, Q3ClientPhase::Closed | Q3ClientPhase::Rejected) {
            return Ok(sends);
        }
        if self.connection.is_none() {
            if let Some(packet) = self.admission.resend(now, &self.host.userinfo()) {
                sends.push(Q3TransportSend {
                    to: self.remote.clone(),
                    bytes: packet,
                });
            }
        }
        loop {
            let Some((from, payload)) = self.transport.poll() else {
                break;
            };
            if self.connection.is_none() {
                let Ok(packet) = decode_connectionless(&payload, OobReceiver::Client, "q3-client")
                else {
                    continue;
                };
                if self.admission.receive_challenge(&packet)? {
                    let challenge = self.admission.challenge.expect("challenge admitted");
                    self.connection =
                        Some(Q3ClientHost::new(challenge, self.qport, Product::Baseq3)?);
                    self.peer = Some(from.clone());
                    self.phase = Q3ClientPhase::Loading;
                    self.last_received = now;
                } else if packet.command == "print" {
                    self.host.print(&packet.line);
                }
                continue;
            }
            let sink = Q3Sink {
                host: &self.host,
                events: SinkEvents::default(),
            };
            let accepted = {
                let connection = self.connection.as_mut().expect("connection present");
                connection.receive_datagram(&payload, now as i32, &sink)?
            };
            if accepted.is_some() {
                let gamestate_seen = sink.events.gamestate.get();
                let non_delta_seen = sink.events.non_delta_snapshot.get();
                self.last_received = now;
                self.lifecycle(gamestate_seen, non_delta_seen);
                continue;
            }
            if let Ok(packet) = decode_connectionless(&payload, OobReceiver::Client, "q3-client") {
                if packet.command == "print" {
                    self.host.print(&packet.line);
                } else if packet.command == "disconnect"
                    && self.peer.as_ref() == Some(&from)
                    && now.saturating_sub(self.last_received) >= 3000
                {
                    self.phase = Q3ClientPhase::Closed;
                    self.host.disconnected("Server disconnected");
                    return Ok(sends);
                }
            }
        }
        if let Some(connection) = &mut self.connection {
            let userinfo = self.host.userinfo();
            if userinfo != self.last_userinfo {
                connection
                    .reliable
                    .add(&format!("userinfo \"{userinfo}\""))
                    .map_err(|_| "Cannot queue Q3 userinfo".to_string())?;
                self.last_userinfo = userinfo;
            }
        }
        if now.saturating_sub(self.last_received) > self.timeout_ms && self.connection.is_some() {
            self.phase = Q3ClientPhase::Rejected;
            self.host.disconnected("Q3 connection timed out");
            return Ok(sends);
        }
        let mut primed_command = false;
        if self.primed && !self.entered {
            if let Some(connection) = &mut self.connection {
                connection.commands.append(WireUserCommand::zero());
                primed_command = true;
            }
        }
        if primed_command {
            self.entered = true;
        }
        let lan = matches!(self.peer.as_ref(), Some(NetworkAddress::Loopback { .. }));
        let ready = self
            .connection
            .as_ref()
            .map(|connection| {
                connection.ready_to_send(
                    now as i32,
                    self.phase == Q3ClientPhase::Active,
                    self.primed,
                    false,
                    self.host.downloading(),
                    false,
                    lan,
                    self.max_packets,
                )
            })
            .unwrap_or(false);
        if ready {
            let mut delivery = DrainDelivery {
                packets: Vec::new(),
            };
            let sink = Q3Sink {
                host: &self.host,
                events: SinkEvents::default(),
            };
            let connection = self.connection.as_mut().expect("connection present");
            connection.transmit(
                &Q3ClientSendOptions {
                    real_time: now as i32,
                    packet_dup: self.packet_dup,
                    no_delta: false,
                },
                &mut delivery,
                &sink,
            )?;
            sends.extend(self.finish_sends(delivery));
        }
        Ok(sends)
    }

    /// Push outbound datagrams through the transport.
    pub fn flush(&mut self, sends: Vec<Q3TransportSend>) {
        for send in sends {
            self.transport.send(&send.to, &send.bytes);
        }
    }

    /// `submit`: one player command per call (native Q3 carries one
    /// player).
    pub fn submit(&mut self, commands: &[ProtocolCommand]) -> Result<(), String> {
        if self.phase != Q3ClientPhase::Active {
            return Ok(());
        }
        if commands.len() > 1 {
            return Err("A native Q3 connection carries one player".to_string());
        }
        let Some(connection) = &mut self.connection else {
            return Ok(());
        };
        for command in commands {
            connection
                .commands
                .append(self.host.encode_command(command));
        }
        Ok(())
    }

    /// Remote clients never publish authoritative state.
    pub fn publish() -> Result<(), String> {
        Err("Remote client cannot publish authoritative state".to_string())
    }

    /// `close`: flush disconnect packets, then retire.
    pub fn close(&mut self, now_ms: u64) -> Result<Vec<Q3TransportSend>, String> {
        let mut sends = Vec::new();
        if let Some(connection) = &mut self.connection {
            if !matches!(self.phase, Q3ClientPhase::Closed | Q3ClientPhase::Rejected) {
                let mut delivery = DrainDelivery {
                    packets: Vec::new(),
                };
                let sink = Q3Sink {
                    host: &self.host,
                    events: SinkEvents::default(),
                };
                connection.disconnect_packets(now_ms as i32, &mut delivery, &sink)?;
                sends.extend(self.finish_sends(delivery));
            }
        }
        self.phase = Q3ClientPhase::Closed;
        self.admission.disconnect();
        self.transport.close();
        Ok(sends)
    }
}

// ---------------------------------------------------------------------------
// Types (`q3-types.ts`).
// ---------------------------------------------------------------------------

/// `Q3ApplicationAdmission`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3ApplicationAdmission {
    Accepted { player: Q3ApplicationPlayer },
    Rejected { reason: String },
}

/// `Q3SourceRoundBinding` seam.
pub trait Q3SourceRoundBinding {
    fn preflight(&mut self);
    fn rebind(&mut self);
    fn reconnect(
        &mut self,
        client: u32,
        userinfo: &str,
        last_command: &WireUserCommand,
    ) -> Result<Q3ApplicationAdmission, String>;
}

/// `Q3NetworkRoundRestart` seam.
pub trait Q3NetworkRoundRestart {
    fn clients(&self) -> Vec<u32>;
    fn snapshot_server_bit(&self) -> i32;
    fn bind_source(&mut self) -> Result<(), String>;
    fn receive_events(&mut self, events: &[String]) -> Result<(), String>;
    fn reconnect_client(&mut self, client: u32) -> Result<bool, String>;
}

/// `Q3GameCallbackError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GameCallbackError(pub String);

impl std::fmt::Display for Q3GameCallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Q3 game callback failed: {}", self.0)
    }
}

impl std::error::Error for Q3GameCallbackError {}

/// `q3GameCallback`.
pub fn q3_game_callback<T>(
    callback: impl FnOnce() -> Result<T, String>,
) -> Result<T, Q3GameCallbackError> {
    callback().map_err(Q3GameCallbackError)
}

// ---------------------------------------------------------------------------
// Content matching (`q3-client-content.ts`).
// ---------------------------------------------------------------------------

/// `PureSystemInfo`.
#[derive(Clone, Debug, PartialEq)]
pub struct PureSystemInfo {
    pub pure: bool,
    pub game: String,
    pub checksums: Vec<i64>,
    pub checksum_feed: u32,
}

/// `q3InfoValue`: backslash-delimited info lookup.
pub fn q3_info_value(info: &str, key: &str) -> String {
    let parts: Vec<&str> = info.split('\\').collect();
    for (index, part) in parts.iter().enumerate() {
        if *part == key {
            return parts.get(index + 1).copied().unwrap_or("").to_string();
        }
    }
    String::new()
}

/// `systemInfo` (pure leg). The catalog directory mapping stays
/// host-side; `game` is the raw `fs_game` value.
pub fn system_info(info: &str, checksum_feed: i64) -> Result<PureSystemInfo, String> {
    if !(-0x8000_0000..=0xffff_ffffi64).contains(&checksum_feed) {
        return Err("Q3 checksum feed must be a 32-bit integer".to_string());
    }
    let mut loaded = ServerPakSet::new();
    loaded.set_checksums(&q3_info_value(info, "sv_paks"));
    Ok(PureSystemInfo {
        pure: crate::net_downloads_app::native_atoi(&q3_info_value(info, "sv_pure")) != 0,
        game: q3_info_value(info, "fs_game"),
        checksums: loaded
            .checksums()
            .iter()
            .map(|value| *value as i64)
            .collect(),
        checksum_feed: checksum_feed as u32,
    })
}

/// `Q3ClientContent`: matches server systeminfo against the opened
/// packages; each filesystem restart owns fresh mounts.
pub struct Q3ClientContent {
    pure_settings: PureSystemInfo,
    packages: Q3ApplicationPackages,
    closed: bool,
}

impl Q3ClientContent {
    pub fn open(
        info: &str,
        checksum_feed: i64,
        requested_game: &str,
        packages: Q3ApplicationPackages,
    ) -> Result<Self, String> {
        let settings = system_info(info, checksum_feed)?;
        if settings.game.to_lowercase() != requested_game.to_lowercase() {
            return Err("Server game directory differs from the selected Q3 content".to_string());
        }
        Ok(Self {
            pure_settings: settings,
            packages,
            closed: false,
        })
    }

    pub fn pure(&self) -> bool {
        self.pure_settings.pure
    }

    pub fn matches(&self, info: &str, checksum_feed: i64) -> bool {
        if self.closed {
            return false;
        }
        let Ok(next) = system_info(info, checksum_feed) else {
            return false;
        };
        let previous = &self.pure_settings;
        next.pure == previous.pure
            && next.game == previous.game
            && next.checksum_feed == previous.checksum_feed
            && next.checksums.len() == previous.checksums.len()
            && next
                .checksums
                .iter()
                .zip(previous.checksums.iter())
                .all(|(current, saved)| (*current as u32) == (*saved as u32))
    }

    /// `referencedPureCommand`: pure servers require actually loaded
    /// cgame/UI modules.
    pub fn referenced_pure_command(
        &self,
        server_id: i32,
        cgame_loaded: bool,
        ui_loaded: bool,
    ) -> Result<String, String> {
        if self.closed {
            return Err("Q3 client content is closed".to_string());
        }
        if self.pure() {
            if !cgame_loaded {
                return Err(
                    "Pure Q3 admission requires an actually loaded cgame module".to_string()
                );
            }
            if !ui_loaded {
                return Err("Pure Q3 admission requires an actually loaded UI module".to_string());
            }
        }
        Ok(self.packages.referenced_pure_command(server_id))
    }

    pub fn close(&mut self) {
        self.closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_value_pairs() {
        let info = "\\sv_pure\\1\\fs_game\\baseq3\\sv_paks\\11 -22";
        assert_eq!(q3_info_value(info, "sv_pure"), "1");
        assert_eq!(q3_info_value(info, "fs_game"), "baseq3");
        assert_eq!(q3_info_value(info, "missing"), "");
        let settings = system_info(info, 0x1234_5678).unwrap();
        assert!(settings.pure);
        assert_eq!(settings.game, "baseq3");
        assert_eq!(settings.checksum_feed, 0x1234_5678);
        assert!(system_info(info, 0x1_0000_0000).is_err());
    }

    struct StubTransport;

    impl Q3DatagramTransport for StubTransport {
        fn send(&mut self, _to: &NetworkAddress, _bytes: &[u8]) {}
        fn poll(&mut self) -> Option<(NetworkAddress, Vec<u8>)> {
            None
        }
    }

    struct StubHost;

    impl Q3ApplicationClientHost for StubHost {
        fn userinfo(&self) -> String {
            String::new()
        }
        fn disconnected(&self, _reason: &str) {}
        fn print(&self, _text: &str) {}
        fn downloading(&self) -> bool {
            false
        }
        fn encode_command(&self, command: &ProtocolCommand) -> WireUserCommand {
            WireUserCommand {
                server_time: command.server_time_milliseconds as i32,
                angles: command.angle_words,
                forwardmove: command.forward_move as i32,
                rightmove: command.right_move as i32,
                upmove: command.up_move as i32,
                buttons: command.buttons as i32,
                weapon: command.weapon as i32,
            }
        }
        fn clear_active(&self) -> Result<(), String> {
            Ok(())
        }
        fn system_info(&self, _info: &str) -> Result<(), String> {
            Ok(())
        }
        fn gamestate(&self, _state: &Gamestate, _generation: i32) -> Result<(), String> {
            Ok(())
        }
        fn snapshot(&self, _snapshot: &Snapshot, _ping: i32) {}
        fn download_size(&self, size: i32) -> i32 {
            size
        }
        fn download(&self, _block: &Download) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn publish_always_fails() {
        assert!(Q3ClientNetwork::<StubTransport, StubHost>::publish().is_err());
    }

    #[test]
    fn game_callback_wraps_errors() {
        let ok: Result<i32, _> = q3_game_callback(|| Ok(3));
        assert_eq!(ok, Ok(3));
        let err: Result<i32, _> = q3_game_callback(|| Err("boom".to_string()));
        assert_eq!(err, Err(Q3GameCallbackError("boom".to_string())));
    }
}
