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
use quake_network::endpoint::NetworkAddress;
use quake_network::q1_decoder::NetQuakeMessage;
use quake_network::q1_discovery::Q1Protocol;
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
}

impl<T: Q1DatagramTransport, H: Q1ClientLiveHost> Q1ClientLive<T, H> {
    /// Spawn: validate the seat, then construct the net client in the
    /// connecting phase (handshake retries start on the first `poll`).
    pub fn spawn(options: Q1ClientLiveOptions<T, H>) -> Result<Self, String> {
        admit_q1_seat(&options.seat)?;
        let timeout_ms = options.timeout_ms;
        let inner = Q1ClientNetwork::new(Q1ClientNetworkOptions {
            transport: options.transport,
            remote: options.remote,
            host: options.host,
            seat: options.seat,
            protocol: options.protocol,
            rerelease_messages: options.rerelease_messages,
            timeout_ms,
        })?;
        Ok(Self { inner, last_received: 0 })
    }

    /// Current application phase.
    pub fn phase(&self) -> Q1LivePhase {
        self.inner.phase()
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
    /// for the first two move messages (signon window).
    pub fn submit(
        &mut self,
        commands: &[Q1UserCommand],
    ) -> Result<Vec<Q1LiveSend>, String> {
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
