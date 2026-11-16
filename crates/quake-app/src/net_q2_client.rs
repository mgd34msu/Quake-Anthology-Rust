// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_q2_client; in crates/quake-app/src/lib.rs
//! Q2 application client reception, layout, MVD visibility and GTV.
//! Port of `src/app/bootstrap/network/q2-client-receiver.ts`
//! (`Q2ClientReceiver`, `Q2ClientReceiverHost`, token helpers),
//! `src/app/bootstrap/network/q2-layout.ts` (`q2ApplicationLayout`,
//! `Q2ApplicationLayout`), `src/app/bootstrap/network/q2-mvd-presentation.ts`
//! (`q2MvdLayout`, `q2MvdVisibility`), `src/app/bootstrap/network/q2-rerelease-hud-events.ts`
//! (`translateQ2RereleaseHudRecord`) and `src/app/bootstrap/network/gtv-source.ts`
//! (`GtvRemoteSource`, `GtvSourceOptions`), plus the Q2 client
//! types of `src/app/bootstrap/network/types.ts`
//! (`Q2ApplicationGameState`, `Q2ApplicationClientHost` subset).
//!
//! The record decode is the `q2_server_messages` kernel
//! (`Q2ServerMessageReader`); MVD playback runs on the
//! `q2_mvd::MvdPlayback` kernel with the `MvdVisibility` seam.
//!
//! Divergences: the Rust kernel `Q2ServerEvent` has no
//! `server-data`/`frame` variants (gamestate and snapshot assembly
//! stay host-side), so the receiver dispatches `command-text`
//! (precache/`cmd`/`changing`), `disconnect`, `reconnect`,
//! `print`, `config-string` and `download` records and leaves
//! raw/unbound opcodes to the host. HUD translation consumes the
//! decoded `Q2HudRecord` seam (the kernel emits `Raw` for unbound
//! svc opcodes). BSP visibility queries stay behind
//! `Q2BspVisibilityHost`; GTV TCP ingress runs over
//! `TcpGtvTransport` (`GtvConnection` in `gtv-transport.ts` plus
//! `GtvClient`/`GtvServerStream` in `gtv.ts`), with `GtvTransport`
//! as the host-shaped seam. Service presentation
//! (`translateQ2ServiceRecords` in
//! `app/bootstrap/network/q2-service-presentation.ts`) runs in
//! `translate_q2_service_records` below.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::Arc;

use quake_contracts::math::Vec3;
use quake_core::math::angle_vectors;
use quake_network::coord::{MessageReader, SizeBuf};
use quake_network::gtv::GtvCompression;
use quake_network::mvd::{frame_mvd_message, mvd_magic, read_mvd_header, MvdHeader, MvdProfile};
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_mvd::{MvdPlayback, MvdVisibility};
use quake_network::q2_server_messages::{
    SvcFogData, Q2ServerEvent, Q2ServerMessageOptions, Q2ServerMessageReader, Q2ServerRecord,
};
use quake_network::q2_temp_entities::{IntFieldName, VecFieldName};

use crate::q2_effects::{effect_by_type, BEAM_TRAILS};
use crate::scores::muzzle_offset;

// ---------------------------------------------------------------------------
// Layout (`q2-layout.ts` + `q2MvdLayout`).
// ---------------------------------------------------------------------------

/// `Q2ApplicationLayout`: configstring offsets/limits by dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ApplicationLayout {
    pub models: i32,
    pub sounds: i32,
    pub images: i32,
    pub lights: i32,
    pub items: i32,
    pub player_skins: i32,
    pub max_models: i32,
    pub max_sounds: i32,
    pub max_images: i32,
    pub max_config_strings: i32,
    pub map_checksum: i32,
    pub max_clients: i32,
    pub air_accelerate: i32,
    pub n64_physics: Option<i32>,
}

/// `q2ApplicationLayout`: rerelease/KEX use the extended layout;
/// protocol 4038 intentionally uses the classic layout.
pub fn q2_application_layout(kind: Q2ChannelProtocolKind) -> Q2ApplicationLayout {
    if matches!(
        kind,
        Q2ChannelProtocolKind::Rerelease
            | Q2ChannelProtocolKind::Kex
            | Q2ChannelProtocolKind::KexDemo
    ) {
        return Q2ApplicationLayout {
            models: 62,
            sounds: 8254,
            images: 10302,
            lights: 10814,
            items: 11326,
            player_skins: 11582,
            max_models: 8192,
            max_sounds: 2048,
            max_images: 512,
            max_config_strings: 12448,
            map_checksum: 61,
            max_clients: 60,
            air_accelerate: 59,
            n64_physics: Some(12103),
        };
    }
    Q2ApplicationLayout {
        models: 32,
        sounds: 288,
        images: 544,
        lights: 800,
        items: 1056,
        player_skins: 1312,
        max_models: 256,
        max_sounds: 256,
        max_images: 256,
        max_config_strings: 2080,
        map_checksum: 31,
        max_clients: 30,
        air_accelerate: 29,
        n64_physics: None,
    }
}

/// `q2MvdLayout`: extended non-rerelease MVD profiles pin the
/// extended offsets; everything else falls back to the protocol.
pub fn q2_mvd_layout(profile: &MvdProfile) -> Q2ApplicationLayout {
    if !profile.extended || profile.rerelease {
        let kind = match &profile.protocol {
            quake_contracts::protocol::Q2ProtocolIdentity::Q2Classic { .. } => {
                Q2ChannelProtocolKind::Classic
            }
            quake_contracts::protocol::Q2ProtocolIdentity::Q2R1Q2 { .. } => {
                Q2ChannelProtocolKind::R1q2
            }
            quake_contracts::protocol::Q2ProtocolIdentity::Q2Q2Pro { .. } => {
                Q2ChannelProtocolKind::Q2pro
            }
            quake_contracts::protocol::Q2ProtocolIdentity::Q2Rerelease { .. } => {
                Q2ChannelProtocolKind::Rerelease
            }
            quake_contracts::protocol::Q2ProtocolIdentity::Q2Kex { .. } => {
                Q2ChannelProtocolKind::Kex
            }
            quake_contracts::protocol::Q2ProtocolIdentity::Q2KexDemo { .. } => {
                Q2ChannelProtocolKind::KexDemo
            }
            quake_contracts::protocol::Q2ProtocolIdentity::Q2PrivateClassic { .. } => {
                Q2ChannelProtocolKind::PrivateClassic
            }
        };
        return q2_application_layout(kind);
    }
    Q2ApplicationLayout {
        models: 62,
        sounds: 8254,
        images: 10302,
        lights: 12350,
        items: 12606,
        player_skins: 12862,
        max_models: 8192,
        max_sounds: 2048,
        max_images: 2048,
        max_config_strings: 13630,
        map_checksum: 61,
        max_clients: 60,
        air_accelerate: 59,
        n64_physics: None,
    }
}

// ---------------------------------------------------------------------------
// Client state (`types.ts` subset).
// ---------------------------------------------------------------------------

/// `Q2ApplicationGameState`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ApplicationGameState {
    pub server_count: i32,
    pub config_strings: BTreeMap<i32, String>,
    pub baselines: BTreeMap<i32, Vec<u8>>,
}

/// Client host seam (`Q2ApplicationClientHost` subset).
pub trait Q2ReceiverHost {
    fn server_data(&mut self, server_count: i32);
    fn game_state(&mut self, state: Q2ApplicationGameState);
    fn records(&mut self, records: &[Q2ServerRecord]);
    fn disconnected(&mut self, reason: &str);
    fn print(&self, text: &str);
}

/// Source of client commands (`Q2ClientReceiverSource` network leg).
pub trait Q2CommandSink {
    fn send_command(&mut self, text: &str);
    fn reset_commands(&mut self);
    fn is_closed(&self) -> bool {
        false
    }
}

/// Download leg (`Q2ApplicationClientDownloads` seam).
pub trait Q2DownloadSink {
    fn prepare(&mut self, state: &Q2ApplicationGameState) -> Result<bool, String>;
    fn receive_download(&mut self, percent: i32, bytes: Option<&[u8]>) -> String;
    fn close(&mut self) {}
}

/// `Q2ClientReceiverSource`.
pub enum Q2ReceiverSource {
    Demo,
    Network {
        commands: Box<dyn Q2CommandSink>,
        downloads: Option<Box<dyn Q2DownloadSink>>,
    },
}

/// Receiver phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ReceiverPhase {
    Loading,
    Active,
    Closed,
}

/// Tokenize one server-command line (`tokens` helper). Splits on
/// whitespace/`;` without quote grouping (TS `parseQ2Token`
/// groups quoted strings; command names here are single words).
pub fn q2_command_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let trimmed = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        let (token, remainder) =
            match trimmed.find(|c: char| c == ' ' || c == '\t' || c == '\n' || c == ';') {
                Some(index) => (&trimmed[..index], &trimmed[index..]),
                None => (trimmed, ""),
            };
        if token.is_empty() {
            break;
        }
        tokens.push(token.to_string());
        rest = remainder;
    }
    tokens
}

/// Signed strict integer (`integer` helper).
pub fn q2_signon_integer(text: Option<&str>) -> Result<i32, String> {
    let text = text.ok_or_else(|| "Invalid Q2 signon number".to_string())?;
    if text.is_empty()
        || !text
            .chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || (i == 0 && c == '-'))
    {
        return Err("Invalid Q2 signon number".to_string());
    }
    text.parse::<i32>()
        .map_err(|_| "Q2 signon number outside range".to_string())
}

/// `Q2ClientReceiver`: record dispatch for demo and network sources.
pub struct Q2ClientReceiver {
    reader: Q2ServerMessageReader,
    phase: Q2ReceiverPhase,
    server_count: Option<i32>,
    last_frame: i32,
    recorded_time_ms: Option<f64>,
    demo_disconnected: bool,
    pending: Option<Q2ApplicationGameState>,
    loading_generation: u64,
    source_is_demo: bool,
    downloads: Option<Box<dyn Q2DownloadSink>>,
}

impl Q2ClientReceiver {
    pub fn new(protocol: Q2ChannelProtocol, options: Q2ServerMessageOptions, demo: bool) -> Self {
        Self {
            reader: Q2ServerMessageReader::new(protocol, options),
            phase: Q2ReceiverPhase::Loading,
            server_count: None,
            last_frame: -1,
            recorded_time_ms: None,
            demo_disconnected: false,
            pending: None,
            loading_generation: 0,
            source_is_demo: demo,
            downloads: None,
        }
    }

    pub fn with_network_downloads(mut self, downloads: Box<dyn Q2DownloadSink>) -> Self {
        self.downloads = Some(downloads);
        self
    }

    pub fn phase(&self) -> Q2ReceiverPhase {
        self.phase
    }

    pub fn acknowledged_frame(&self) -> i32 {
        self.last_frame
    }

    pub fn world_generation(&self) -> u64 {
        self.loading_generation
    }

    pub fn recorded_time_ms(&self) -> Option<f64> {
        self.recorded_time_ms
    }

    pub fn disconnected_demo(&self) -> bool {
        self.demo_disconnected
    }

    pub fn request_full_frame(&mut self) {
        self.last_frame = -1;
    }

    fn cancel_loading(&mut self, commands: &mut Option<&mut dyn Q2CommandSink>) {
        self.loading_generation += 1;
        self.pending = None;
        if let Some(downloads) = &mut self.downloads {
            downloads.close();
        }
        let _ = commands;
    }

    /// `receive`: decode and dispatch one datagram.
    pub fn receive<H: Q2ReceiverHost>(
        &mut self,
        bytes: &[u8],
        now_ms: u64,
        host: &mut H,
        commands: Option<&mut dyn Q2CommandSink>,
    ) -> Result<Vec<Q2ServerRecord>, String> {
        if self.phase == Q2ReceiverPhase::Closed {
            return Ok(Vec::new());
        }
        let records = self.reader.read(bytes)?;
        let mut commands = commands;
        self.dispatch(&records, now_ms, host, &mut commands)?;
        Ok(records)
    }

    /// `receiveRecords`: dispatch already-decoded records (MVD/GTV).
    pub fn receive_records<H: Q2ReceiverHost>(
        &mut self,
        records: &[Q2ServerRecord],
        now_ms: u64,
        host: &mut H,
        commands: Option<&mut dyn Q2CommandSink>,
    ) -> Result<Vec<Q2ServerRecord>, String> {
        if self.phase == Q2ReceiverPhase::Closed {
            return Ok(Vec::new());
        }
        self.reader.accept_decoded(records);
        let mut commands = commands;
        self.dispatch(records, now_ms, host, &mut commands)?;
        Ok(records.to_vec())
    }

    /// `prepareGameState`: run downloads, then publish the state.
    pub fn prepare_game_state<H: Q2ReceiverHost>(
        &mut self,
        host: &mut H,
        commands: &mut Option<&mut dyn Q2CommandSink>,
    ) -> Result<(), String> {
        let Some(state) = self.pending.clone() else {
            return Ok(());
        };
        let ready = match &mut self.downloads {
            Some(downloads) => downloads.prepare(&state)?,
            None => true,
        };
        if !ready {
            return Ok(());
        }
        host.game_state(state.clone());
        self.pending = None;
        if let Some(sink) = commands.as_deref_mut() {
            sink.send_command(&format!("begin {}", state.server_count));
        }
        self.phase = Q2ReceiverPhase::Active;
        Ok(())
    }

    fn server_commands<H: Q2ReceiverHost>(
        &mut self,
        text: &str,
        host: &mut H,
        commands: &mut Option<&mut dyn Q2CommandSink>,
    ) -> Result<(), String> {
        let network = commands;
        for line in text.split(['\n', ';']) {
            let words = q2_command_tokens(line);
            let Some(name) = words.first().map(|s| s.as_str()) else {
                continue;
            };
            match name {
                "cmd"
                    if matches!(
                        words.get(1).map(|s| s.as_str()),
                        Some("configstrings") | Some("baselines")
                    ) =>
                {
                    if let Some(sink) = network.as_deref_mut() {
                        sink.send_command(&words[1..].join(" "));
                    }
                }
                "precache" => {
                    let Some(count) = self.server_count else {
                        return Err("Q2 precache refers to another server generation".to_string());
                    };
                    if (self.source_is_demo || words.get(1).is_some())
                        && q2_signon_integer(words.get(1).map(|s| s.as_str()))? != count
                    {
                        return Err("Q2 precache refers to another server generation".to_string());
                    }
                    self.cancel_loading(network);
                    self.pending = Some(Q2ApplicationGameState {
                        server_count: count,
                        config_strings: self
                            .reader
                            .config_strings
                            .iter()
                            .map(|(k, v)| (*k, v.clone()))
                            .collect(),
                        baselines: BTreeMap::new(),
                    });
                    self.prepare_game_state(host, network)?;
                }
                "changing" => {
                    self.cancel_loading(network);
                    self.last_frame = -1;
                    self.phase = Q2ReceiverPhase::Loading;
                }
                "" => {}
                _ => host.print(&format!(
                    "Server command requires application binding: {line}\n"
                )),
            }
        }
        Ok(())
    }

    fn dispatch<H: Q2ReceiverHost>(
        &mut self,
        records: &[Q2ServerRecord],
        now_ms: u64,
        host: &mut H,
        commands: &mut Option<&mut dyn Q2CommandSink>,
    ) -> Result<(), String> {
        let _ = now_ms;
        for record in records {
            match &record.event {
                Q2ServerEvent::CommandText { text } => {
                    let text = text.clone();
                    self.server_commands(&text, host, commands)?;
                    if self.phase == Q2ReceiverPhase::Closed {
                        return Ok(());
                    }
                }
                Q2ServerEvent::Print { text, .. } => host.print(text),
                Q2ServerEvent::ConfigString { index, value } => {
                    self.reader.config_strings.insert(*index, value.clone());
                }
                Q2ServerEvent::Disconnect => {
                    self.cancel_loading(commands);
                    self.phase = Q2ReceiverPhase::Closed;
                    if self.source_is_demo {
                        self.demo_disconnected = true;
                        host.records(records);
                        return Ok(());
                    }
                    host.disconnected("Server disconnected");
                }
                Q2ServerEvent::Reconnect => {
                    self.cancel_loading(commands);
                    self.last_frame = -1;
                    self.phase = Q2ReceiverPhase::Loading;
                    if let Some(sink) = commands.as_deref_mut() {
                        sink.send_command("new");
                    }
                }
                Q2ServerEvent::Download { percent, bytes } => {
                    if !self.source_is_demo {
                        if let Some(downloads) = &mut self.downloads {
                            let outcome = downloads.receive_download(*percent, bytes.as_deref());
                            if outcome == "complete" {
                                self.prepare_game_state(host, commands)?;
                            }
                        }
                    }
                }
                Q2ServerEvent::LevelRestart => {
                    self.cancel_loading(commands);
                    self.last_frame = -1;
                    self.phase = Q2ReceiverPhase::Loading;
                }
                _ => {}
            }
        }
        host.records(records);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// MVD visibility (`q2-mvd-presentation.ts`).
// ---------------------------------------------------------------------------

/// BSP seam for MVD multicast/entity admission.
pub trait Q2BspVisibilityHost {
    fn set_portal_bits(&mut self, bits: &[u8]);
    fn cluster_visible(&self, target: i32, source: i32, phs: bool) -> bool;
    fn model_bounds(&self, model: i32) -> Option<([f32; 3], [f32; 3])>;
}

/// `Q2MvdVisibility`: BSP-backed `MvdVisibility` kernel seam.
pub struct Q2MvdVisibility<H: Q2BspVisibilityHost> {
    host: Arc<std::sync::Mutex<H>>,
    applied_bits: Vec<u8>,
}

impl<H: Q2BspVisibilityHost> Q2MvdVisibility<H> {
    pub fn new(host: H) -> Self {
        Self {
            host: Arc::new(std::sync::Mutex::new(host)),
            applied_bits: Vec::new(),
        }
    }

    pub fn apply_portals(&self, bits: &[u8]) {
        let mut host = self.host.lock().expect("Q2MvdVisibility host");
        host.set_portal_bits(bits);
    }
}

impl<H: Q2BspVisibilityHost> MvdVisibility for Q2MvdVisibility<H> {
    fn visible(&self, leaf: i32, phs: bool) -> bool {
        let host = self.host.lock().expect("Q2MvdVisibility host");
        host.cluster_visible(leaf, 0, phs)
    }

    fn visible_entities(&self, entity_count: usize) -> usize {
        entity_count
    }
}

// ---------------------------------------------------------------------------
// Rerelease HUD (`q2-rerelease-hud-events.ts`).
// ---------------------------------------------------------------------------

/// Decoded HUD record seam (kernel unbound opcodes arrive as `Raw`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2HudRecord {
    Poi {
        key: i32,
        time: i32,
        image: i32,
        pos: [f64; 3],
        color: i32,
        flags: i32,
    },
    Damage {
        indicators: Vec<Q2DamageIndicator>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2DamageIndicator {
    pub damage: i32,
    pub health: i32,
    pub armor: i32,
    pub shield: i32,
    pub direction: [f64; 3],
}

/// Emitted rerelease presentation events.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2RereleaseEvent {
    RemovePoi {
        actor: i32,
        key: i32,
    },
    KeyedPoi {
        actor: i32,
        key: i32,
        duration: i32,
        position: [f64; 3],
        image: String,
        color: i32,
        flags: i32,
    },
    DirectionalDamage {
        actor: i32,
        damage: i32,
        health: i32,
        armor: i32,
        shield: i32,
        direction: [f64; 3],
    },
}

/// HUD host seam (`Q2ServicePresentationHost` subset).
pub trait Q2HudHost {
    fn player_actor(&self) -> Option<i32>;
    fn next_sequence(&mut self) -> u64;
    fn seconds(&self) -> f64;
    fn config_string(&self, index: i32) -> Option<String>;
    fn emit(&mut self, sequence: u64, seconds: f64, event: Q2RereleaseEvent);
}

/// `translateQ2RereleaseHudRecord`.
pub fn translate_q2_rerelease_hud_record(
    record: &Q2HudRecord,
    image_config_offset: i32,
    host: &mut dyn Q2HudHost,
) -> bool {
    let Some(actor) = host.player_actor() else {
        return false;
    };
    match record {
        Q2HudRecord::Poi {
            key,
            time,
            image,
            pos,
            color,
            flags,
        } => {
            if *time == 65535 {
                let sequence = host.next_sequence();
                host.emit(
                    sequence,
                    host.seconds(),
                    Q2RereleaseEvent::RemovePoi { actor, key: *key },
                );
            } else {
                let Some(image_text) = host.config_string(image_config_offset + *image) else {
                    return true;
                };
                let sequence = host.next_sequence();
                host.emit(
                    sequence,
                    host.seconds(),
                    Q2RereleaseEvent::KeyedPoi {
                        actor,
                        key: *key,
                        duration: *time,
                        position: *pos,
                        image: image_text,
                        color: *color,
                        flags: *flags,
                    },
                );
            }
            true
        }
        Q2HudRecord::Damage { indicators } => {
            for indicator in indicators {
                let sequence = host.next_sequence();
                host.emit(
                    sequence,
                    host.seconds(),
                    Q2RereleaseEvent::DirectionalDamage {
                        actor,
                        damage: indicator.damage,
                        health: indicator.health,
                        armor: indicator.armor,
                        shield: indicator.shield,
                        direction: indicator.direction,
                    },
                );
            }
            true
        }
    }
}

// ---------------------------------------------------------------------------
// GTV source (`gtv-source.ts`).
// ---------------------------------------------------------------------------

/// GTV TCP seam (`GtvConnection`): host-shaped, sockets stay
/// host-side. `start` runs the hello/stream handshake synchronously
/// and delivers the first DATA event through `emit`; `poll` drains
/// later ingress (the default is a no-op for record-only transports).
pub trait GtvTransport {
    fn start(&mut self, emit: &mut dyn FnMut(GtvDataEvent));
    fn poll(&mut self, _now_ms: u64, _emit: &mut dyn FnMut(GtvDataEvent)) {}
    fn close(&mut self);
}

/// Event from the GTV leg (`GtvEvent` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum GtvDataEvent {
    Data(Vec<u8>),
    Closed(String),
    Other,
}

/// `GtvSourceOptions`.
pub struct GtvSourceOptions {
    pub host: String,
    pub port: u16,
    pub username: String,
}

/// GTV phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GtvPhase {
    Loading,
    Active,
    Closed,
}

/// `GtvRemoteSource`: one DATA message waits for the retained
/// presentation; the poll loop decodes MVD records into the receiver.
pub struct GtvRemoteSource {
    header: Option<MvdHeader>,
    phase: GtvPhase,
    ended: bool,
    failure: Option<String>,
    pending: Option<Vec<u8>>,
    playback: MvdPlayback,
    receiver: Q2ClientReceiver,
    recorded_time_ms: Option<f64>,
}

impl GtvRemoteSource {
    /// `GtvRemoteSource.prepare` (synchronous form): connect, admit
    /// the first header through `read_mvd_header`, then bind.
    pub fn prepare<T: GtvTransport>(
        transport: &mut T,
        _options: &GtvSourceOptions,
    ) -> Result<Self, String> {
        let mut source = Self {
            header: None,
            phase: GtvPhase::Loading,
            ended: false,
            failure: None,
            pending: None,
            playback: MvdPlayback::new(),
            receiver: Q2ClientReceiver::new(
                Q2ChannelProtocol::classic(),
                Q2ServerMessageOptions::new(2080, 256)?,
                true,
            ),
            recorded_time_ms: None,
        };
        let mut first = true;
        transport.start(&mut |event| {
            if source.ended {
                return;
            }
            match event {
                GtvDataEvent::Closed(reason) => {
                    source.failure = Some(reason);
                    source.ended = true;
                }
                GtvDataEvent::Data(bytes) => {
                    if source.pending.is_some() {
                        source.failure =
                            Some("GTV DATA dispatch overlapped its consumer".to_string());
                        return;
                    }
                    if first {
                        let header = read_mvd_header(&bytes);
                        match header {
                            Ok(header) => {
                                source.header = Some(header);
                                first = false;
                            }
                            Err(error) => {
                                source.failure = Some(error);
                                source.ended = true;
                                return;
                            }
                        }
                    }
                    source.pending = Some(bytes);
                }
                GtvDataEvent::Other => {}
            }
        });
        if let Some(failure) = &source.failure {
            return Err(failure.clone());
        }
        if source.header.is_none() {
            return Err("GTV source has no admitted header".to_string());
        }
        Ok(source)
    }

    pub fn header(&self) -> Result<&MvdHeader, String> {
        self.header
            .as_ref()
            .ok_or_else(|| "GTV source has no admitted header".to_string())
    }

    pub fn phase(&self) -> GtvPhase {
        self.phase
    }

    pub fn time_ms(&self) -> Option<f64> {
        self.recorded_time_ms
    }

    /// `poll`: decode the pending DATA message into the receiver.
    pub fn poll<H: Q2ReceiverHost>(
        &mut self,
        host: &mut H,
        commands: Option<&mut dyn Q2CommandSink>,
    ) -> Result<(), String> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        if self.ended {
            return Ok(());
        }
        let Some(bytes) = self.pending.take() else {
            return Ok(());
        };
        let events = self.playback.read(&bytes)?;
        let records: Vec<Q2ServerRecord> = events
            .into_iter()
            .filter_map(|event| match event {
                quake_network::q2_mvd::MvdPlaybackEvent::Print { level, text } => {
                    Some(Q2ServerRecord {
                        seat: 0,
                        opcode: 0,
                        raw: Vec::new(),
                        event: Q2ServerEvent::Print { level, text },
                    })
                }
                quake_network::q2_mvd::MvdPlaybackEvent::ConfigString { index, value } => {
                    Some(Q2ServerRecord {
                        seat: 0,
                        opcode: 0,
                        raw: Vec::new(),
                        event: Q2ServerEvent::ConfigString {
                            index: index as i32,
                            value,
                        },
                    })
                }
                quake_network::q2_mvd::MvdPlaybackEvent::Nop => Some(Q2ServerRecord {
                    seat: 0,
                    opcode: 0,
                    raw: Vec::new(),
                    event: Q2ServerEvent::Nop,
                }),
                _ => None,
            })
            .collect();
        if !records.is_empty() {
            self.receiver.receive_records(&records, 0, host, commands)?;
        }
        self.recorded_time_ms = self.receiver.recorded_time_ms();
        self.phase = match self.receiver.phase() {
            Q2ReceiverPhase::Active => GtvPhase::Active,
            Q2ReceiverPhase::Closed => {
                self.ended = true;
                GtvPhase::Closed
            }
            Q2ReceiverPhase::Loading => GtvPhase::Loading,
        };
        Ok(())
    }

    pub fn select_player(&mut self, clientnum: i64) -> Result<(), String> {
        if self.ended {
            return Err("GTV source has no active viewer".to_string());
        }
        self.playback.select_player(clientnum)
    }

    pub fn is_ended(&self) -> bool {
        self.ended
    }

    pub fn mark_closed(&mut self) {
        if !self.ended {
            self.ended = true;
            self.phase = GtvPhase::Closed;
        }
    }
}

// ---------------------------------------------------------------------------
// GTV TCP client (`gtv.ts` `GtvClient`) and connection (`gtv-transport.ts`
// `GtvConnection`) execution over `std::net::TcpStream`.
// ---------------------------------------------------------------------------

/// GTV server opcodes (`GtvServerOpT` in `codecs/mvd.ts`).
pub const GTS_HELLO: u8 = 0;
pub const GTS_PONG: u8 = 1;
pub const GTS_STREAM_START: u8 = 2;
pub const GTS_STREAM_STOP: u8 = 3;
pub const GTS_STREAM_DATA: u8 = 4;
pub const GTS_ERROR: u8 = 5;
pub const GTS_BADREQUEST: u8 = 6;
pub const GTS_NOACCESS: u8 = 7;
pub const GTS_DISCONNECT: u8 = 8;
pub const GTS_RECONNECT: u8 = 9;

/// GTV client opcodes (`GtvClientOpT` in `codecs/mvd.ts`; the
/// `quake_network::gtv` kernel carries the same constants).
pub const GTC_HELLO: u8 = 0;
pub const GTC_PING: u8 = 1;
pub const GTC_STREAM_START: u8 = 2;
pub const GTC_STREAM_STOP: u8 = 3;
pub const GTC_STRINGCMD: u8 = 4;

/// GTV identity (`GtvIdentity` in `gtv.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct GtvIdentity {
    pub username: String,
    pub password: String,
    pub version: String,
}

/// Client-side wire event (`GtvEvent` in `gtv.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum GtvTcpEvent {
    Hello { flags: i32 },
    Data(Vec<u8>),
    Started,
    Stopped,
    Suspended,
    Resumed,
    Pong,
    Closed(String),
}

/// Client phase (`GtvClient` `phase` in `gtv.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GtvTcpPhase {
    Magic,
    Hello,
    Connected,
    Starting,
    Reading,
    Waiting,
    Stopping,
    Closed,
}

fn gtv_checked_text(text: &str) -> Result<(), String> {
    if text.contains('\0') || text.chars().any(|c| (c as u32) > 255) {
        Err("GTV strings must be non-NUL single-byte text".to_string())
    } else {
        Ok(())
    }
}

fn gtv_packet(opcode: u8, body: &[u8]) -> Result<Vec<u8>, String> {
    let mut message = Vec::with_capacity(body.len() + 1);
    message.push(opcode);
    message.extend_from_slice(body);
    frame_mvd_message(&message)
}

/// `GtvClient` in `gtv.ts`: one ordered GTV dictionary for the whole
/// connection. The zlib leg is the `quake-network` `GtvCompression`
/// kernel (single stream, sync flush per push); MVD framing is
/// `frame_mvd_message` (u16 length prefix). Hello bytes are plain;
/// everything after the hello is deflate-decoded when negotiated.
pub struct GtvTcpClient {
    phase: GtvTcpPhase,
    magic: Vec<u8>,
    framer: Vec<u8>,
    compression: Option<GtvCompression>,
    flags: i32,
    identity: GtvIdentity,
    requested_flags: i32,
}

impl GtvTcpClient {
    pub fn new(identity: GtvIdentity) -> Result<Self, String> {
        for value in [&identity.username, &identity.password, &identity.version] {
            gtv_checked_text(value)?;
        }
        Ok(Self {
            phase: GtvTcpPhase::Magic,
            magic: Vec::new(),
            framer: Vec::new(),
            compression: None,
            flags: 0,
            identity,
            requested_flags: quake_network::gtv::gtv_flags(),
        })
    }

    /// `mvdMagic`: the four bytes the client sends first.
    pub fn magic(&self) -> [u8; 4] {
        mvd_magic()
    }

    /// Accumulate the server magic echo. Returns true when the
    /// 4-byte magic completed (the caller then sends `hello_packet`).
    pub fn on_magic_bytes(&mut self, bytes: &[u8]) -> Result<bool, String> {
        if self.phase != GtvTcpPhase::Magic {
            return Err("GTV magic already received".to_string());
        }
        let count = (4 - self.magic.len()).min(bytes.len());
        self.magic.extend_from_slice(&bytes[..count]);
        if self.magic.len() != 4 {
            return Ok(false);
        }
        if self.magic != mvd_magic() {
            self.close();
            return Err("Not a GTV server".to_string());
        }
        self.phase = GtvTcpPhase::Hello;
        Ok(true)
    }

    fn connected(&self) -> Result<(), String> {
        match self.phase {
            GtvTcpPhase::Magic | GtvTcpPhase::Hello | GtvTcpPhase::Closed => {
                Err("GTV is not connected".to_string())
            }
            _ => Ok(()),
        }
    }

    pub fn hello_packet(&self) -> Result<Vec<u8>, String> {
        if self.phase != GtvTcpPhase::Hello {
            return Err("GTV is not ready for hello".to_string());
        }
        let mut buf = SizeBuf::new(quake_network::gtv::MAX_GTC_MSGLEN + 8);
        buf.write_byte(GTC_HELLO);
        buf.write_short(quake_network::mvd::GTV_PROTOCOL_VERSION as i16);
        buf.write_long(self.requested_flags);
        buf.write_long(0);
        buf.write_string(Some(&self.identity.username));
        buf.write_string(Some(&self.identity.password));
        buf.write_string(Some(&self.identity.version));
        if buf.bytes().len() > quake_network::gtv::MAX_GTC_MSGLEN {
            return Err("GTV identity exceeds message limit".to_string());
        }
        gtv_packet(*buf.bytes().first().unwrap_or(&GTC_HELLO), &buf.bytes()[1..])
    }

    pub fn request_start(&mut self, max_buffered: u16) -> Result<Vec<u8>, String> {
        if self.phase != GtvTcpPhase::Connected {
            return Err("GTV is not ready to start".to_string());
        }
        let packet = gtv_packet(GTC_STREAM_START, &max_buffered.to_le_bytes())?;
        self.phase = GtvTcpPhase::Starting;
        Ok(packet)
    }

    pub fn request_stop(&mut self) -> Result<Vec<u8>, String> {
        if self.phase != GtvTcpPhase::Reading && self.phase != GtvTcpPhase::Waiting {
            return Err("GTV is not streaming".to_string());
        }
        let packet = gtv_packet(GTC_STREAM_STOP, &[])?;
        self.phase = GtvTcpPhase::Stopping;
        Ok(packet)
    }

    pub fn ping_packet(&self) -> Result<Vec<u8>, String> {
        self.connected()?;
        gtv_packet(GTC_PING, &[])
    }

    pub fn command_packet(&self, text: &str) -> Result<Vec<u8>, String> {
        self.connected()?;
        gtv_checked_text(text)?;
        if self.flags & quake_network::gtv::GTF_STRINGCMDS as i32 == 0 {
            return Err("GTV command forwarding was not negotiated".to_string());
        }
        let truncated: String = text.chars().take(150).collect();
        let mut buf = SizeBuf::new(quake_network::gtv::MAX_GTC_MSGLEN + 8);
        buf.write_string(Some(&truncated));
        gtv_packet(GTC_STRINGCMD, buf.bytes())
    }

    /// Feed raw TCP bytes; returns the decoded wire events.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Vec<GtvTcpEvent>, String> {
        if self.phase == GtvTcpPhase::Magic {
            return Err("GTV was not started".to_string());
        }
        if self.phase == GtvTcpPhase::Closed {
            return Err("GTV connection is closed".to_string());
        }
        match self.receive_inner(bytes) {
            Ok(events) => Ok(events),
            Err(error) => {
                self.close();
                Err(error)
            }
        }
    }

    fn receive_inner(&mut self, bytes: &[u8]) -> Result<Vec<GtvTcpEvent>, String> {
        let mut events = Vec::new();
        let plaintext = if let Some(compression) = self.compression.as_mut() {
            compression.push(bytes)?
        } else {
            bytes.to_vec()
        };
        self.framer.extend_from_slice(&plaintext);
        loop {
            let Some(message) = self.pop_frame()? else {
                break;
            };
            let switched = self.consume(&message, &mut events)?;
            if switched {
                // Hello was plain; a shared TCP read may switch
                // immediately to zlib. The framer remainder is
                // compressed bytes, not plaintext.
                if !self.framer.is_empty() {
                    let pending = std::mem::take(&mut self.framer);
                    let decoded = self
                        .compression
                        .as_mut()
                        .expect("compression created")
                        .push(&pending)?;
                    self.framer.extend_from_slice(&decoded);
                }
            }
        }
        if self.phase == GtvTcpPhase::Closed {
            events.push(GtvTcpEvent::Closed("end of stream".to_string()));
        }
        Ok(events)
    }

    fn pop_frame(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.framer.len() < 2 {
            return Ok(None);
        }
        let length = u16::from_le_bytes([self.framer[0], self.framer[1]]) as usize;
        if length == 0 || length > quake_network::mvd::MVD_MAX_MESSAGE {
            return Err("Invalid MVD frame length".to_string());
        }
        if self.framer.len() < 2 + length {
            return Ok(None);
        }
        let message = self.framer[2..2 + length].to_vec();
        self.framer.drain(..2 + length);
        Ok(Some(message))
    }

    /// Returns true when the consume switched on compression.
    fn consume(&mut self, bytes: &[u8], events: &mut Vec<GtvTcpEvent>) -> Result<bool, String> {
        let Some((&opcode, body)) = bytes.split_first() else {
            return Err("Empty GTV packet".to_string());
        };
        match opcode {
            GTS_HELLO => {
                if self.phase != GtvTcpPhase::Hello {
                    return Err("Unexpected GTV hello".to_string());
                }
                let mut reader = MessageReader::new(body);
                let flags = reader.long();
                if reader.badread || reader.offset != body.len() {
                    return Err("Trailing GTV control bytes".to_string());
                }
                if flags & !self.requested_flags != 0 {
                    return Err("Unrequested GTV flags".to_string());
                }
                self.flags = flags;
                let switched = flags & quake_network::gtv::GTF_DEFLATE as i32 != 0;
                if switched {
                    self.compression = Some(GtvCompression::decoder());
                }
                self.phase = GtvTcpPhase::Connected;
                events.push(GtvTcpEvent::Hello { flags });
                Ok(switched)
            }
            GTS_STREAM_START => {
                if self.phase != GtvTcpPhase::Starting {
                    return Err("Unexpected GTV start acknowledgement".to_string());
                }
                if !body.is_empty() {
                    return Err("Trailing GTV control bytes".to_string());
                }
                self.phase = GtvTcpPhase::Reading;
                events.push(GtvTcpEvent::Started);
                Ok(false)
            }
            GTS_STREAM_STOP => {
                if self.phase != GtvTcpPhase::Stopping {
                    return Err("Unexpected GTV stop acknowledgement".to_string());
                }
                if !body.is_empty() {
                    return Err("Trailing GTV control bytes".to_string());
                }
                self.phase = GtvTcpPhase::Connected;
                events.push(GtvTcpEvent::Stopped);
                Ok(false)
            }
            GTS_STREAM_DATA => {
                if self.phase == GtvTcpPhase::Stopping {
                    return Ok(false);
                }
                if self.phase != GtvTcpPhase::Reading && self.phase != GtvTcpPhase::Waiting {
                    return Err("Unexpected GTV stream data".to_string());
                }
                if body.is_empty() {
                    self.phase = GtvTcpPhase::Waiting;
                    events.push(GtvTcpEvent::Suspended);
                } else {
                    if self.phase == GtvTcpPhase::Waiting {
                        events.push(GtvTcpEvent::Resumed);
                    }
                    self.phase = GtvTcpPhase::Reading;
                    events.push(GtvTcpEvent::Data(body.to_vec()));
                }
                Ok(false)
            }
            GTS_PONG => {
                self.connected()?;
                if !body.is_empty() {
                    return Err("Trailing GTV control bytes".to_string());
                }
                events.push(GtvTcpEvent::Pong);
                Ok(false)
            }
            GTS_ERROR | GTS_BADREQUEST | GTS_NOACCESS | GTS_DISCONNECT | GTS_RECONNECT => {
                let reason = match opcode {
                    GTS_ERROR => "GTS_ERROR",
                    GTS_BADREQUEST => "GTS_BADREQUEST",
                    GTS_NOACCESS => "GTS_NOACCESS",
                    GTS_DISCONNECT => "GTS_DISCONNECT",
                    _ => "GTS_RECONNECT",
                };
                self.close();
                events.push(GtvTcpEvent::Closed(reason.to_string()));
                Ok(false)
            }
            other => Err(format!("Unknown GTV server opcode {other}")),
        }
    }

    pub fn close(&mut self) {
        self.phase = GtvTcpPhase::Closed;
        self.compression = None;
    }
}

fn gtv_event_reason(event: &GtvTcpEvent) -> Option<&str> {
    match event {
        GtvTcpEvent::Closed(reason) => Some(reason.as_str()),
        _ => None,
    }
}

/// `GtvConnection` in `gtv-transport.ts` over `std::net::TcpStream`:
/// the handshake runs synchronously in `start` (through the first
/// DATA event, which `GtvRemoteSource::prepare` admits), and `poll`
/// drains later ingress with a 60 s keepalive ping.
pub struct TcpGtvTransport {
    stream: Option<std::net::TcpStream>,
    client: GtvTcpClient,
    opened: bool,
    next_ping_ms: Option<u64>,
}

impl TcpGtvTransport {
    /// `GtvConnection.connect`: validate the endpoint, connect, and
    /// keep the socket in blocking mode for the handshake.
    pub fn connect(
        host: &str,
        port: u16,
        username: &str,
        password: &str,
        version: &str,
        timeout_ms: u64,
    ) -> Result<Self, String> {
        if port == 0 || host.is_empty() || timeout_ms < 1 {
            return Err("Invalid GTV endpoint or timeout".to_string());
        }
        let address: std::net::SocketAddr = format!("{host}:{port}")
            .parse()
            .or_else(|_| {
                std::net::ToSocketAddrs::to_socket_addrs(&format!("{host}:{port}"))
                    .map_err(|error| format!("GTV connection failed: {error}"))?
                    .next()
                    .ok_or_else(|| "GTV connection failed: no address".to_string())
            })
            .map_err(|error: String| error)?;
        let stream = std::net::TcpStream::connect_timeout(
            &address,
            std::time::Duration::from_millis(timeout_ms),
        )
        .map_err(|error| format!("GTV connection failed: {error}"))?;
        stream.set_nodelay(true).ok();
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(timeout_ms)))
            .map_err(|error| format!("GTV timeout failed: {error}"))?;
        Ok(Self {
            stream: Some(stream),
            client: GtvTcpClient::new(GtvIdentity {
                username: username.to_string(),
                password: password.to_string(),
                version: version.to_string(),
            })?,
            opened: false,
            next_ping_ms: None,
        })
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), String> {
        let stream = self.stream.as_mut().ok_or_else(|| "GTV transport closed".to_string())?;
        stream
            .write_all(bytes)
            .map_err(|error| format!("GTV transport failed: {error}"))
    }

    fn read_exact(&mut self, length: usize) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; length];
        let stream = self.stream.as_mut().ok_or_else(|| "GTV transport closed".to_string())?;
        stream
            .read_exact(&mut out)
            .map_err(|error| format!("GTV transport failed: {error}"))?;
        Ok(out)
    }

    fn dispatch(&mut self, events: &[GtvTcpEvent], emit: &mut dyn FnMut(GtvDataEvent)) {
        for event in events {
            match event {
                GtvTcpEvent::Data(bytes) => emit(GtvDataEvent::Data(bytes.clone())),
                GtvTcpEvent::Closed(reason) => emit(GtvDataEvent::Closed(reason.clone())),
                _ => emit(GtvDataEvent::Other),
            }
        }
    }

    /// Drive blocking reads until the first DATA event; on a server
    /// close before data, emit Closed and return its reason.
    /// The `start` request goes out on the hello event, mirroring
    /// `GtvRemoteSource::prepare` calling `connection.start()`.
    fn start_until_data(&mut self, emit: &mut dyn FnMut(GtvDataEvent)) -> Result<(), String> {
        let mut buffer = [0u8; 8192];
        loop {
            let count = {
                let stream = self.stream.as_mut().ok_or_else(|| "GTV transport closed".to_string())?;
                match stream.read(&mut buffer) {
                    Ok(0) => return Err("GTV peer ended stream".to_string()),
                    Ok(count) => count,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        return Err("GTV transport timed out".to_string())
                    }
                    Err(error) => return Err(format!("GTV transport failed: {error}")),
                }
            };
            let events = self.client.receive(&buffer[..count])?;
            for event in &events {
                if matches!(event, GtvTcpEvent::Hello { .. }) {
                    let start = self.client.request_start(10)?;
                    self.write_all(&start)?;
                }
            }
            if events.iter().any(|event| matches!(event, GtvTcpEvent::Data(_))) {
                self.dispatch(&events, emit);
                self.opened = true;
                if let Some(stream) = self.stream.as_ref() {
                    let _ = stream.set_nonblocking(true);
                }
                return Ok(());
            }
            if let Some(reason) = events.iter().find_map(|event| gtv_event_reason(event)) {
                self.dispatch(&events, emit);
                return Err(reason.to_string());
            }
            self.dispatch(&events, emit);
        }
    }

    pub fn request_start(&mut self, max_buffered: u16) -> Result<(), String> {
        let packet = self.client.request_start(max_buffered)?;
        self.write_all(&packet)
    }

    pub fn request_stop(&mut self) -> Result<(), String> {
        let packet = self.client.request_stop()?;
        self.write_all(&packet)
    }

    pub fn command(&mut self, text: &str) -> Result<(), String> {
        let packet = self.client.command_packet(text)?;
        self.write_all(&packet)
    }

    pub fn ping(&mut self) -> Result<(), String> {
        let packet = self.client.ping_packet()?;
        self.write_all(&packet)
    }

    fn poll_inner(&mut self, now_ms: u64, emit: &mut dyn FnMut(GtvDataEvent)) -> Result<(), String> {
        if self.stream.is_none() {
            return Ok(());
        }
        let ping_due = match self.next_ping_ms {
            None => {
                self.next_ping_ms = Some(now_ms + 60_000);
                false
            }
            Some(next) => now_ms >= next,
        };
        if ping_due {
            let packet = self.client.ping_packet()?;
            self.write_all(&packet)?;
            self.next_ping_ms = Some(now_ms + 60_000);
        }
        let mut chunks: Vec<Vec<u8>> = Vec::new();
        let mut end_of_stream = false;
        let stream = self.stream.as_mut().expect("stream checked");
        loop {
            let mut buffer = [0u8; 8192];
            match stream.read(&mut buffer) {
                Ok(0) => {
                    end_of_stream = true;
                    break;
                }
                Ok(count) => chunks.push(buffer[..count].to_vec()),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(format!("GTV transport failed: {error}")),
            }
        }
        for chunk in &chunks {
            let events = self.client.receive(chunk)?;
            self.dispatch(&events, emit);
            for event in &events {
                if gtv_event_reason(event).is_some() {
                    self.close();
                    return Ok(());
                }
            }
        }
        if end_of_stream && self.opened {
            emit(GtvDataEvent::Closed("GTV peer ended stream".to_string()));
            self.close();
        }
        Ok(())
    }
}

impl GtvTransport for TcpGtvTransport {
    fn start(&mut self, emit: &mut dyn FnMut(GtvDataEvent)) {
        let result = (|| -> Result<(), String> {
            let magic = self.client.magic();
            self.write_all(&magic)?;
            let server_magic = self.read_exact(4)?;
            if !self.client.on_magic_bytes(&server_magic)? {
                return Err("GTV magic incomplete".to_string());
            }
            let hello = self.client.hello_packet()?;
            self.write_all(&hello)?;
            self.start_until_data(emit)
        })();
        if let Err(error) = result {
            emit(GtvDataEvent::Closed(error));
            self.close();
        }
    }

    fn poll(&mut self, now_ms: u64, emit: &mut dyn FnMut(GtvDataEvent)) {
        if self.stream.is_none() {
            return;
        }
        match self.poll_inner(now_ms, emit) {
            Ok(()) => {}
            Err(error) => {
                emit(GtvDataEvent::Closed(error));
                self.close();
            }
        }
    }

    fn close(&mut self) {
        if let Some(stream) = self.stream.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        self.client.close();
    }
}

// ---------------------------------------------------------------------------
// Q2 service presentation (`q2-service-presentation.ts`).
// ---------------------------------------------------------------------------

/// `Q2ServicePresentationHost` edition (`edition?: "classic" |
/// "rerelease"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ServiceEdition {
    Classic,
    Rerelease,
}

/// Print audience level (`q2ServicePrint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2PrintLevel {
    Chat,
    High,
    Medium,
    Low,
}

/// Fog value (`Q2FogState` subset): the wire fields the rerelease
/// presentation layer consumes. `host.fog` converts `SvcFogData`
/// into this value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2FogState {
    pub bits: i32,
    pub density: f32,
    pub skyfactor: i32,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub time: i32,
    pub hf_falloff: f32,
    pub hf_density: f32,
    pub hf_start_r: i32,
    pub hf_start_g: i32,
    pub hf_start_b: i32,
    pub hf_start_dist: i32,
    pub hf_end_r: i32,
    pub hf_end_g: i32,
    pub hf_end_b: i32,
    pub hf_end_dist: i32,
}

pub fn q2_fog_state(value: &SvcFogData) -> Q2FogState {
    Q2FogState {
        bits: value.bits,
        density: value.density,
        skyfactor: value.skyfactor,
        red: value.red,
        green: value.green,
        blue: value.blue,
        time: value.time,
        hf_falloff: value.hf_falloff,
        hf_density: value.hf_density,
        hf_start_r: value.hf_start_r,
        hf_start_g: value.hf_start_g,
        hf_start_b: value.hf_start_b,
        hf_start_dist: value.hf_start_dist,
        hf_end_r: value.hf_end_r,
        hf_end_g: value.hf_end_g,
        hf_end_b: value.hf_end_b,
        hf_end_dist: value.hf_end_dist,
    }
}

/// Presentation event emitted by `translate_q2_service_records`.
/// The embedded kind mirrors the TS `q2`/`q2-player`/`q2-weapon`/
/// `q2-rerelease` envelope kinds.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ServicePresentationEvent {
    /// `q2-player` userinfo.
    Userinfo { actor: i32, slot: i32, name: String, skin: String },
    /// `q2-player` print.
    Print { target: i32, level: Q2PrintLevel, text: String },
    /// `q2` centerprint. `instant` is `Some` for service prints
    /// (level 4/5) and `None` for the `center-print` record.
    Centerprint { actor: i32, text: String, instant: Option<bool> },
    /// `q2` sound.
    Sound {
        actor: Option<i32>,
        origin: [f64; 3],
        path: String,
        volume: f64,
        attenuation: f64,
        channel: i32,
    },
    /// `q2` monster muzzle flash.
    MonsterMuzzleflash { actor: i32, flash: i32, origin: [f64; 3], direction: [f64; 3] },
    /// `q2-weapon` player muzzle flash.
    Muzzleflash { actor: i32, flash: i32, silenced: bool },
    /// `q2` effect.
    Effect { effect: String, origin: [f64; 3], direction: [f64; 3], count: i32, color: i32 },
    /// `q2-weapon` beam (trail endpoints, no owning entity).
    Beam { effect: String, start: [f64; 3], end: [f64; 3], duration: f64 },
    /// `q2-rerelease` fog.
    Fog { actor: i32, value: Q2FogState, transition_milliseconds: i32 },
    /// `q2-rerelease` achievement.
    Achievement { id: String },
    /// `q2-rerelease` help path.
    HelpPath { actor: i32, first: bool, position: [f64; 3], direction: [f64; 3] },
    /// `q2-rerelease` HUD (POI/damage) event.
    Hud(Q2RereleaseEvent),
}

/// `Q2ServicePresentationHost` in `q2-service-presentation.ts`.
pub trait Q2ServicePresentationHost {
    fn edition(&self) -> Q2ServiceEdition {
        Q2ServiceEdition::Classic
    }
    fn content(&self) -> String;
    fn seconds(&self) -> f64;
    fn next_sequence(&mut self) -> u64;
    fn player(&self) -> Option<(i32, i32)>;
    fn actor(&self, source_entity: i32) -> Option<i32>;
    fn entity(&self, source_entity: i32) -> Option<([f64; 3], [f64; 3])>;
    fn sound_config_offset(&self) -> i32;
    fn image_config_offset(&self) -> i32;
    fn player_skin_config_offset(&self) -> i32;
    fn fog(&self, value: &SvcFogData) -> Q2FogState;
    fn config_string(&self, index: i32) -> Option<String>;
    fn set_config_string(&mut self, index: i32, value: &str);
    fn set_inventory(&mut self, counts: &[i32]);
    fn set_layout(&mut self, text: &str);
    fn emit(&mut self, event: Q2ServicePresentationEvent);
}

/// `q2ServicePlayerInfo` in `q2-service-presentation.ts`.
pub fn q2_service_player_info(
    host: &mut dyn Q2ServicePresentationHost,
    index: i32,
    value: &str,
) -> bool {
    let offset = host.player_skin_config_offset();
    if index < offset || index >= offset + 256 {
        return false;
    }
    let slot = index - offset;
    let Some(actor) = host.actor(slot + 1) else {
        return false;
    };
    let (name, skin) = match value.find('\\') {
        Some(split) => (value[..split].to_string(), value[split + 1..].to_string()),
        None => (value.to_string(), String::new()),
    };
    let _sequence = host.next_sequence();
    host.emit(Q2ServicePresentationEvent::Userinfo { actor, slot, name, skin });
    true
}

/// `q2ServicePrint` in `q2-service-presentation.ts`. Returns true
/// when the record was consumed by the presentation layer.
pub fn q2_service_print(
    host: &mut dyn Q2ServicePresentationHost,
    level: i32,
    text: &str,
) -> bool {
    let Some((actor, _)) = host.player() else {
        return false;
    };
    let _sequence = host.next_sequence();
    if level == 4 || level == 5 {
        host.emit(Q2ServicePresentationEvent::Centerprint {
            actor,
            text: text.to_string(),
            instant: Some(level == 4),
        });
    } else {
        let level = match level {
            3 => Q2PrintLevel::Chat,
            2 => Q2PrintLevel::High,
            1 => Q2PrintLevel::Medium,
            _ => Q2PrintLevel::Low,
        };
        host.emit(Q2ServicePresentationEvent::Print { target: actor, level, text: text.to_string() });
    }
    true
}

/// HUD adapter: `Q2HudHost` over `Q2ServicePresentationHost`.
/// Player identity comes from `player()`; emitted rerelease events
/// arrive as `Q2ServicePresentationEvent::Hud`.
struct Q2HudServiceAdapter<'h> {
    host: &'h mut dyn Q2ServicePresentationHost,
}

impl Q2HudHost for Q2HudServiceAdapter<'_> {
    fn player_actor(&self) -> Option<i32> {
        self.host.player().map(|(actor, _)| actor)
    }

    fn next_sequence(&mut self) -> u64 {
        self.host.next_sequence()
    }

    fn seconds(&self) -> f64 {
        self.host.seconds()
    }

    fn config_string(&self, index: i32) -> Option<String> {
        self.host.config_string(index)
    }

    fn emit(&mut self, _sequence: u64, _seconds: f64, event: Q2RereleaseEvent) {
        self.host.emit(Q2ServicePresentationEvent::Hud(event));
    }
}

fn q2_hud_record(event: &Q2ServerEvent) -> Option<Q2HudRecord> {
    match event {
        Q2ServerEvent::Poi { value } => Some(Q2HudRecord::Poi {
            key: value.key,
            time: value.time,
            image: value.image,
            pos: value.pos,
            color: value.color,
            flags: value.flags,
        }),
        Q2ServerEvent::Damage { indicators } => Some(Q2HudRecord::Damage {
            indicators: indicators
                .iter()
                .map(|indicator| Q2DamageIndicator {
                    damage: indicator.damage,
                    health: indicator.health as i32,
                    armor: indicator.armor as i32,
                    shield: indicator.shield as i32,
                    direction: indicator.direction,
                })
                .collect(),
        }),
        _ => None,
    }
}

/// Presentation effects from already-decoded svc records; command/
/// control handling stays with the receiver. Returns the records
/// the presentation layer did not consume (`remaining`).
pub fn translate_q2_service_records(
    records: &[Q2ServerRecord],
    host: &mut dyn Q2ServicePresentationHost,
) -> Result<Vec<Q2ServerRecord>, String> {
    let mut remaining: Vec<Q2ServerRecord> = Vec::new();
    for record in records {
        if let Some(hud) = q2_hud_record(&record.event) {
            let image_offset = host.image_config_offset();
            let mut adapter = Q2HudServiceAdapter { host: &mut *host };
            if translate_q2_rerelease_hud_record(&hud, image_offset, &mut adapter) {
                continue;
            }
        }
        match &record.event {
            Q2ServerEvent::ConfigString { index, value } => {
                let (index, value) = (*index, value.clone());
                host.set_config_string(index, &value);
                if host.player().is_some() {
                    q2_service_player_info(host, index, &value);
                }
            }
            Q2ServerEvent::Print { level, text } => {
                let (level, text) = (*level, text.clone());
                if !q2_service_print(host, level, &text) {
                    remaining.push(record.clone());
                }
            }
            Q2ServerEvent::Inventory { counts } => {
                let counts = counts.clone();
                host.set_inventory(&counts);
            }
            Q2ServerEvent::Layout { text } => {
                let text = text.clone();
                host.set_layout(&text);
            }
            Q2ServerEvent::TemporaryEntity { value } => {
                if let Some(effect) = q2_effect_from_wire(value) {
                    let _sequence = host.next_sequence();
                    host.emit(effect);
                } else if let Some(beam) = q2_beam_from_wire(value)? {
                    let _sequence = host.next_sequence();
                    host.emit(beam);
                } else {
                    remaining.push(record.clone());
                }
            }
            Q2ServerEvent::Sound { sound } => {
                let offset = host.sound_config_offset();
                let Some(path) = host.config_string(offset + sound.index) else {
                    continue;
                };
                let entity = host.entity(sound.entity);
                let origin = sound
                    .position
                    .map(|[x, y, z]| [x as f64, y as f64, z as f64])
                    .or(entity.map(|(origin, _)| origin))
                    .unwrap_or([0.0; 3]);
                let actor = if sound.entity == 0 {
                    None
                } else {
                    host.actor(sound.entity)
                };
                let _sequence = host.next_sequence();
                host.emit(Q2ServicePresentationEvent::Sound {
                    actor,
                    origin,
                    path,
                    volume: sound.volume,
                    attenuation: sound.attenuation,
                    channel: sound.channel,
                });
            }
            Q2ServerEvent::MuzzleFlash { entity, flash, monster, silenced } => {
                let (entity, flash) = (*entity, *flash);
                if *monster {
                    let Some((origin, angles)) = host.entity(entity) else {
                        remaining.push(record.clone());
                        continue;
                    };
                    let Some(actor) = host.actor(entity) else {
                        remaining.push(record.clone());
                        continue;
                    };
                    let Some(offset) = muzzle_offset(host.edition() == Q2ServiceEdition::Rerelease, flash as usize)
                    else {
                        continue;
                    };
                    let angles_vec = Vec3 {
                        x: angles[0] as f32,
                        y: angles[1] as f32,
                        z: angles[2] as f32,
                    };
                    let axes = angle_vectors(angles_vec);
                    let origin = [
                        origin[0] + axes.forward.x as f64 * offset.0 + axes.right.x as f64 * offset.1,
                        origin[1] + axes.forward.y as f64 * offset.0 + axes.right.y as f64 * offset.1,
                        origin[2] + axes.forward.z as f64 * offset.0 + axes.right.z as f64 * offset.1 + offset.2,
                    ];
                    let direction = [axes.forward.x as f64, axes.forward.y as f64, axes.forward.z as f64];
                    let _sequence = host.next_sequence();
                    host.emit(Q2ServicePresentationEvent::MonsterMuzzleflash {
                        actor,
                        flash,
                        origin,
                        direction,
                    });
                } else {
                    let Some(actor) = host.actor(entity) else {
                        remaining.push(record.clone());
                        continue;
                    };
                    let _sequence = host.next_sequence();
                    host.emit(Q2ServicePresentationEvent::Muzzleflash {
                        actor,
                        flash,
                        silenced: *silenced,
                    });
                }
            }
            Q2ServerEvent::CenterPrint { text } => {
                let text = text.clone();
                let Some((actor, _)) = host.player() else {
                    remaining.push(record.clone());
                    continue;
                };
                let _sequence = host.next_sequence();
                host.emit(Q2ServicePresentationEvent::Centerprint {
                    actor,
                    text,
                    instant: None,
                });
            }
            Q2ServerEvent::Fog { value } => {
                let Some((actor, _)) = host.player() else {
                    remaining.push(record.clone());
                    continue;
                };
                let fog = host.fog(value);
                let transition = if fog.bits & 16 == 0 { 0 } else { fog.time };
                let _sequence = host.next_sequence();
                host.emit(Q2ServicePresentationEvent::Fog {
                    actor,
                    value: fog,
                    transition_milliseconds: transition,
                });
            }
            Q2ServerEvent::Achievement { text } => {
                let text = text.clone();
                let _sequence = host.next_sequence();
                host.emit(Q2ServicePresentationEvent::Achievement { id: text });
            }
            Q2ServerEvent::HelpPath { value } => {
                let Some((actor, _)) = host.player() else {
                    remaining.push(record.clone());
                    continue;
                };
                let _sequence = host.next_sequence();
                host.emit(Q2ServicePresentationEvent::HelpPath {
                    actor,
                    first: value.start,
                    position: value.pos,
                    direction: value.dir,
                });
            }
            _ => remaining.push(record.clone()),
        }
    }
    Ok(remaining)
}

/// `q2EffectFromWire` in `q2-effects.ts`: missing vector/integer
/// fields read as zero; unknown temp types are not effects.
fn q2_effect_from_wire(
    value: &quake_network::q2_temp_entities::Q2TempEntity,
) -> Option<Q2ServicePresentationEvent> {
    let encoding = effect_by_type(value.temp_type as i32)?;
    let vector = |name: quake_network::q2_temp_entities::VecFieldName| -> [f64; 3] {
        for field in &value.fields {
            if let quake_network::q2_temp_entities::Q2TempField::Vector { name: found, value } = field
            {
                if *found == name {
                    return [value.x as f64, value.y as f64, value.z as f64];
                }
            }
        }
        [0.0; 3]
    };
    let integer = |name: quake_network::q2_temp_entities::IntFieldName| -> i32 {
        for field in &value.fields {
            if let quake_network::q2_temp_entities::Q2TempField::Integer { name: found, value } =
                field
            {
                if *found == name {
                    return *value;
                }
            }
        }
        0
    };
    Some(Q2ServicePresentationEvent::Effect {
        effect: encoding.name.to_string(),
        origin: vector(VecFieldName::Position1),
        direction: vector(VecFieldName::Direction),
        count: integer(IntFieldName::Count),
        color: integer(IntFieldName::Color),
    })
}

/// `q2BeamFromWire` in `q2-effects.ts`: trail types carry both
/// endpoints; a missing endpoint is an error, as in TS.
fn q2_beam_from_wire(
    value: &quake_network::q2_temp_entities::Q2TempEntity,
) -> Result<Option<Q2ServicePresentationEvent>, String> {
    let Some((_, effect)) = BEAM_TRAILS
        .iter()
        .find(|(temp_type, _)| *temp_type == value.temp_type as i32)
    else {
        return Ok(None);
    };
    let endpoint = |name: VecFieldName| -> Option<[f64; 3]> {
        for field in &value.fields {
            if let quake_network::q2_temp_entities::Q2TempField::Vector { name: found, value } = field
            {
                if *found == name {
                    return Some([value.x as f64, value.y as f64, value.z as f64]);
                }
            }
        }
        None
    };
    let start = endpoint(VecFieldName::Position1)
        .ok_or_else(|| "Q2 trail requires both source endpoints".to_string())?;
    let end = endpoint(VecFieldName::Position2)
        .ok_or_else(|| "Q2 trail requires both source endpoints".to_string())?;
    Ok(Some(Q2ServicePresentationEvent::Beam {
        effect: effect.to_string(),
        start,
        end,
        duration: 0.1,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_and_extended_layouts() {
        let classic = q2_application_layout(Q2ChannelProtocolKind::Classic);
        assert_eq!(classic.models, 32);
        assert_eq!(classic.max_config_strings, 2080);
        let rerelease = q2_application_layout(Q2ChannelProtocolKind::Rerelease);
        assert_eq!(rerelease.models, 62);
        assert_eq!(rerelease.max_config_strings, 12448);
        let private_classic = q2_application_layout(Q2ChannelProtocolKind::PrivateClassic);
        assert_eq!(private_classic.models, 32);
    }

    #[test]
    fn token_and_integer_helpers() {
        assert_eq!(q2_command_tokens("precache 100"), vec!["precache", "100"]);
        assert_eq!(q2_signon_integer(Some("-3")), Ok(-3));
        assert!(q2_signon_integer(Some("1x")).is_err());
        assert!(q2_signon_integer(None).is_err());
    }

    struct NullReceiverHost {
        printed: Vec<String>,
        disconnected: Option<String>,
        states: Vec<Q2ApplicationGameState>,
    }

    impl Q2ReceiverHost for NullReceiverHost {
        fn server_data(&mut self, _server_count: i32) {}
        fn game_state(&mut self, state: Q2ApplicationGameState) {
            self.states.push(state);
        }
        fn records(&mut self, _records: &[Q2ServerRecord]) {}
        fn disconnected(&mut self, reason: &str) {
            self.disconnected = Some(reason.to_string());
        }
        fn print(&self, text: &str) {
            let _ = text;
        }
    }

    #[test]
    fn receiver_starts_loading_and_closes_on_disconnect() {
        let mut receiver = Q2ClientReceiver::new(
            Q2ChannelProtocol::classic(),
            Q2ServerMessageOptions::new(2080, 256).unwrap(),
            false,
        );
        assert_eq!(receiver.phase(), Q2ReceiverPhase::Loading);
        assert_eq!(receiver.acknowledged_frame(), -1);
        receiver.request_full_frame();
        let mut host = NullReceiverHost {
            printed: Vec::new(),
            disconnected: None,
            states: Vec::new(),
        };
        let records = receiver
            .receive_records(
                &[Q2ServerRecord {
                    seat: 0,
                    opcode: 3,
                    raw: vec![],
                    event: Q2ServerEvent::Disconnect,
                }],
                0,
                &mut host,
                None,
            )
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(receiver.phase(), Q2ReceiverPhase::Closed);
        assert_eq!(host.disconnected.as_deref(), Some("Server disconnected"));
    }

    struct NullHudHost {
        sequence: u64,
        emitted: Vec<Q2RereleaseEvent>,
    }

    impl Q2HudHost for NullHudHost {
        fn player_actor(&self) -> Option<i32> {
            Some(7)
        }

        fn next_sequence(&mut self) -> u64 {
            self.sequence += 1;
            self.sequence
        }

        fn seconds(&self) -> f64 {
            3.5
        }

        fn config_string(&self, index: i32) -> Option<String> {
            Some(format!("img{index}"))
        }

        fn emit(&mut self, _sequence: u64, _seconds: f64, event: Q2RereleaseEvent) {
            self.emitted.push(event);
        }
    }

    #[test]
    fn hud_poi_and_damage_translation() {
        let mut host = NullHudHost {
            sequence: 0,
            emitted: Vec::new(),
        };
        assert!(translate_q2_rerelease_hud_record(
            &Q2HudRecord::Poi {
                key: 1,
                time: 65535,
                image: 0,
                pos: [0.0; 3],
                color: 0,
                flags: 0
            },
            100,
            &mut host,
        ));
        assert_eq!(
            host.emitted,
            vec![Q2RereleaseEvent::RemovePoi { actor: 7, key: 1 }]
        );
        let mut host = NullHudHost {
            sequence: 0,
            emitted: Vec::new(),
        };
        assert!(translate_q2_rerelease_hud_record(
            &Q2HudRecord::Poi {
                key: 2,
                time: 100,
                image: 5,
                pos: [1.0, 2.0, 3.0],
                color: 1,
                flags: 0
            },
            100,
            &mut host,
        ));
        assert_eq!(
            host.emitted,
            vec![Q2RereleaseEvent::KeyedPoi {
                actor: 7,
                key: 2,
                duration: 100,
                position: [1.0, 2.0, 3.0],
                image: "img105".to_string(),
                color: 1,
                flags: 0
            }]
        );
    }
}
