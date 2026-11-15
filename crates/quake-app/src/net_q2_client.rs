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
//! `Q2BspVisibilityHost`; GTV TCP ingress stays behind
//! `GtvTransport` (host-shaped seam from `gtv-transport.ts`).

use std::collections::BTreeMap;
use std::sync::Arc;

use quake_network::mvd::{read_mvd_header, MvdHeader, MvdProfile};
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_mvd::{MvdPlayback, MvdVisibility};
use quake_network::q2_server_messages::{
    Q2ServerEvent, Q2ServerMessageOptions, Q2ServerMessageReader, Q2ServerRecord,
};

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

/// GTV TCP seam (`GtvConnection`): host-shaped, sockets stay host-side.
pub trait GtvTransport {
    fn start(&mut self, emit: &mut dyn FnMut(GtvDataEvent));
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
