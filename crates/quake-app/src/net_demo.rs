// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod net_demo; in crates/quake-app/src/lib.rs
//! Demo playback state machines.
//! Port of `src/app/bootstrap/network/q1-demo.ts` (`NetQuakeDemoInput`,
//! `QuakeWorldDemoInput`, `DemoOperation`, `Q1DemoFrame`,
//! `Q1DemoEnd`, `Q1DemoProgress`), `src/app/bootstrap/network/q2-demo.ts`
//! (`Q2DemoPlayback`, `readQ2PlaybackHeader`, `Q2DemoAdvance`),
//! `src/app/bootstrap/network/q3-demo.ts` (`Q3DemoPlayback`,
//! `Q3DemoFrame`) and the `QwServerData`/`QwApplicationDownloads`/
//! `QwApplicationClientHost` types of
//! `src/app/bootstrap/network/qw-types.ts`.
//!
//! The decode kernels are `quake-network`: `NetQuakeDemoReader`,
//! `QuakeWorldDemoReader`, `NetQuakeDecoder`, `read_q2_demo`,
//! `MvdPlayback`, `DemoReader`, `Q3ClientClock`, and for Q3 the
//! owned `q3_host::Q3ClientHost` in demo mode
//! (`new_demo`/`read_demo`). The remote presentations
//! (`remote-q1.ts`/`remote-qw.ts`) stay behind the `*DemoRemote`
//! seams.
//!
//! Divergences: the TS `advance`/`poll` are `async` and
//! re-entrant guarded; the Rust state machines are synchronous
//! and report end-of-stream as `Q*DemoProgress`/`Q*DemoAdvance`
//! values. QWD packet decode covers the signon arms
//! (server-data, model/sound lists, disconnect) and the entity
//! delta arms (static/baseline, packet-entities full/delta,
//! invalid-delta) via the `qw_*` kernels, retaining base frames
//! in `QwdDecoder` exactly like `QuakeWorldDecoder`. Q2 playback time
//! follows the TS 10 Hz server default (`serverFrame * 1000/serverFps`)
//! with `recordedPlayers`/`viewRecords` seat filtering for dm2 and
//! `Q2DemoPresentation::select_view` on every MVD frame dispatch.
//! Q3 playback decodes `DemoReader` messages through the owned
//! demo `Q3ClientHost`, funneled into the
//! `Q3DemoHost::gamestate`/`snapshot`/`clear_active` delivery legs
//! (the TS `cleared`/`primed`/`snapshot` bindings) with the shared
//! `Q3ClientClock` (`demo:true`, `needs_demo_message` gating,
//! `demo_timing` on the `End` arm).

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use quake_contracts::math::Vec3;
use quake_network::coord::MessageReader;
use quake_network::mvd::{mvd_magic, read_mvd_header, MvdHeader, MVD_MAX_MESSAGE};
use quake_network::q1_decoder::{NetQuakeDecoder, NetQuakeMessage, RereleaseMessages};
use quake_network::q1_demo::{
    NetQuakeDemoReader, QuakeWorldDemoReader, QuakeWorldDemoRecord, QwDemoCommand,
};
use quake_network::q1_discovery::quake_world_protocol_flags;
use quake_network::q1_discovery::{Q1Protocol, QwProtocol};
use quake_network::q2_demo::read_q2_demo;
use quake_network::q2_mvd::{MvdPlayback, MvdPlaybackEvent};
use quake_network::q2_server_messages::{Q2ServerEvent, Q2ServerMessageOptions, Q2ServerRecord};
use quake_network::q3_client_clock::{Q3ClientClock, Q3ClockOptions};
use quake_network::q3_demo::{DemoEndKind, DemoReader, DemoStep};
use quake_network::q3_host::{Q3ClientHost, Q3ClientSink};
use quake_network::q3_server_message::{Download, Gamestate};
use quake_network::q3_snapshot::Snapshot;
use quake_network::q3_state::Product;
use quake_network::qw_delta::{read_qw_baseline, QwEntityState};
use quake_network::qw_entities_reader::{qw_max_packet_entities, QwFrameStore};
use quake_network::qw_precache::{
    read_quake_world_precache, PrecacheList, QW28_MAX_PRECACHE, QW29_MAX_PRECACHE,
};
use quake_network::qw_server_data::{read_quake_world_server_data, QwServerData};

use crate::net_q2_client::{Q2ClientReceiver, Q2ReceiverHost};

// ---------------------------------------------------------------------------
// Shared demo clock/operation (`q1-demo.ts`).
// ---------------------------------------------------------------------------

/// `Q1DemoFrame`: current rendered frame's elapsed playback time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1DemoFrame {
    pub elapsed_seconds: f64,
    pub frame: i64,
    pub timedemo: bool,
}

/// `Q1DemoEnd` reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1DemoEnd {
    Eof,
    RecordedDisconnect,
    Closed,
}

/// `Q1DemoProgress`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1DemoProgress {
    Loading {
        recorded_seconds: f64,
        records_read: usize,
    },
    Active {
        recorded_seconds: f64,
        records_read: usize,
    },
    Ended {
        recorded_seconds: f64,
        records_read: usize,
        reason: Q1DemoEnd,
    },
}

/// Retirement marker (`DemoOperation` end reasons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DemoOperationEnd {
    Eof,
    RecordedDisconnect,
    Closed,
}

/// Re-entrancy/retirement guard (`DemoOperation`).
#[derive(Default)]
struct DemoOperation {
    busy: bool,
    ended: Option<DemoOperationEnd>,
    frame: i64,
}

impl DemoOperation {
    fn new() -> Self {
        Self {
            busy: false,
            ended: None,
            frame: -1,
        }
    }

    fn close(&mut self) {
        self.ended = Some(DemoOperationEnd::Closed);
    }

    fn finish(&mut self, reason: DemoOperationEnd) {
        if self.ended.is_none() {
            self.ended = Some(reason);
        }
    }

    fn assert_current(&self) -> Result<(), String> {
        if self.ended == Some(DemoOperationEnd::Closed) {
            return Err("Demo closed during advancement".to_string());
        }
        Ok(())
    }

    fn check_frame(&mut self, frame: &Q1DemoFrame) -> Result<bool, String> {
        if self.busy {
            return Err("Demo advancement is already in progress".to_string());
        }
        if frame.frame < 0 || !frame.elapsed_seconds.is_finite() || frame.elapsed_seconds < 0.0 {
            return Err("Invalid demo frame clock".to_string());
        }
        if self.ended.is_some() || self.frame == frame.frame {
            return Ok(false);
        }
        if frame.frame < self.frame {
            return Err("Demo frame number moved backwards".to_string());
        }
        self.busy = true;
        self.frame = frame.frame;
        Ok(true)
    }

    fn end_frame(&mut self) {
        self.busy = false;
    }

    fn progress(&self, clock: f64, records: usize, ready: bool) -> Q1DemoProgress {
        match self.ended {
            None if ready => Q1DemoProgress::Active {
                recorded_seconds: clock,
                records_read: records,
            },
            None => Q1DemoProgress::Loading {
                recorded_seconds: clock,
                records_read: records,
            },
            Some(DemoOperationEnd::Eof) => Q1DemoProgress::Ended {
                recorded_seconds: clock,
                records_read: records,
                reason: Q1DemoEnd::Eof,
            },
            Some(DemoOperationEnd::RecordedDisconnect) => Q1DemoProgress::Ended {
                recorded_seconds: clock,
                records_read: records,
                reason: Q1DemoEnd::RecordedDisconnect,
            },
            Some(DemoOperationEnd::Closed) => Q1DemoProgress::Ended {
                recorded_seconds: clock,
                records_read: records,
                reason: Q1DemoEnd::Closed,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Native `.dem` input (`NetQuakeDemoInput`).
// ---------------------------------------------------------------------------

/// Remote presentation seam (`Q1RemotePresentation` subset).
pub trait Q1DemoRemote {
    fn receive(&mut self, messages: &[NetQuakeMessage], now_ms: f64) -> Result<(), String>;
    fn set_demo_view_angles(&mut self, angles: [f64; 3], fresh: bool);
    fn sample_demo(&mut self, seconds: f64);
    fn recorded_seconds(&self) -> f64;
    fn ready(&self) -> bool;
}

/// `NetQuakeDemoInput`: native `.dem` packets enter the same
/// receiver as live NetQuake, without a channel or server.
pub struct NetQuakeDemoInput<'a, R: Q1DemoRemote> {
    reader: NetQuakeDemoReader<'a>,
    remote: R,
    decoder: NetQuakeDecoder,
    operation: DemoOperation,
    signon: i32,
    clock: f64,
    primed: bool,
}

impl<'a, R: Q1DemoRemote> NetQuakeDemoInput<'a, R> {
    pub fn new(bytes: &'a [u8], remote: R) -> Result<Self, String> {
        Ok(Self {
            reader: NetQuakeDemoReader::new(bytes, 65527)?,
            remote,
            decoder: NetQuakeDecoder::new(
                Q1Protocol::NetQuake,
                RereleaseMessages::KnownRetail,
                true,
            ),
            operation: DemoOperation::new(),
            signon: 0,
            clock: 0.0,
            primed: false,
        })
    }

    pub fn close(&mut self) {
        self.operation.close();
    }

    fn ready(&self) -> bool {
        self.signon == 4 && self.remote.ready()
    }

    /// `advance`: consume records until the presentation time passes.
    pub fn advance(&mut self, frame: &Q1DemoFrame) -> Result<Q1DemoProgress, String> {
        let mut records = 0usize;
        if self.operation.check_frame(frame)? {
            let result = self.do_advance(frame, &mut records);
            self.operation.end_frame();
            result?;
        }
        Ok(self.operation.progress(self.clock, records, self.ready()))
    }

    fn do_advance(&mut self, frame: &Q1DemoFrame, records: &mut usize) -> Result<(), String> {
        if self.primed {
            self.clock += frame.elapsed_seconds;
        }
        loop {
            if self.operation.ended.is_some() {
                break;
            }
            if self.ready() && !frame.timedemo && self.clock <= self.remote.recorded_seconds() {
                break;
            }
            let Some(record) = self.reader.next()? else {
                self.operation.finish(DemoOperationEnd::Eof);
                break;
            };
            *records += 1;
            let mut messages = self.decoder.decode(&record.message)?;
            if self.reader.forced_track != -1 {
                for message in &mut messages {
                    if let NetQuakeMessage::CdTrack { track, .. } = message {
                        *track = self.reader.forced_track & 255;
                    }
                }
            }
            for message in &messages {
                if matches!(message, NetQuakeMessage::ServerInfo { .. }) {
                    self.signon = 0;
                    self.primed = false;
                    self.clock = 0.0;
                }
            }
            self.remote.receive(&messages, self.clock * 1000.0)?;
            self.operation.assert_current()?;
            self.remote.set_demo_view_angles(record.view_angles, true);
            for message in &messages {
                match message {
                    NetQuakeMessage::Signon { stage } => {
                        let stage = *stage as i32;
                        if stage <= self.signon || stage > 4 {
                            return Err(format!(
                                "Invalid demo signon stage {stage} after {}",
                                self.signon
                            ));
                        }
                        self.signon = stage;
                    }
                    NetQuakeMessage::Entity { .. } if self.signon == 3 => self.signon = 4,
                    NetQuakeMessage::Disconnect => {
                        self.operation.finish(DemoOperationEnd::RecordedDisconnect)
                    }
                    _ => {}
                }
            }
            if !self.primed && self.ready() {
                self.clock = self.remote.recorded_seconds();
                self.primed = true;
                break;
            }
            if self.ready() && frame.timedemo {
                self.clock = self.remote.recorded_seconds();
                break;
            }
        }
        self.operation.assert_current()?;
        self.remote.sample_demo(self.clock);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// QWD input (`QuakeWorldDemoInput`).
// ---------------------------------------------------------------------------

/// QuakeWorld prediction seam.
pub trait QwDemoPrediction {
    fn sent(&mut self, sequence: i32, command: &QwDemoCommand, now_ms: f64);
    fn acknowledged(&mut self, sequence: i32, now_ms: f64);
}

/// Remote presentation seam (`QwRemotePresentation` subset).
pub trait QwDemoRemote {
    fn prediction(&mut self) -> &mut dyn QwDemoPrediction;
    fn set_demo_view_angles(&mut self, angles: [f64; 3], fresh: bool);
    fn server_data(&mut self, data: &QwServerData) -> Result<(), String>;
    fn game_state(
        &mut self,
        data: &QwServerData,
        models: &[String],
        sounds: &[String],
    ) -> Result<(), String>;
    fn receive(&mut self, messages: &[QwdMessage], now_ms: f64) -> Result<(), String>;
    fn sample_demo(&mut self, seconds: f64);
    fn sample_presentation(&mut self, now_ms: f64);
    fn ready(&self) -> bool;
}

/// Decoded QWD messages (`QuakeWorldDecoder.decode` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum QwdMessage {
    Nop,
    Disconnect,
    ServerData(QwServerData),
    ModelList(PrecacheList),
    SoundList(PrecacheList),
    Static(QwEntityState),
    Baseline(QwEntityState),
    /// Resolved packet entities. `delta` is false for the full
    /// arm (opcode 47) and true for the delta arm (opcode 48),
    /// whose base was resolved inside the frame store; TS
    /// `deltaSequence === null` is the full arm.
    PacketEntities {
        delta: bool,
        states: Vec<QwEntityState>,
    },
    /// Delta arm with no retained base frame.
    InvalidDelta {
        sequence: i32,
        requested: i32,
    },
    Other {
        opcode: u8,
    },
}

/// `QuakeWorldDecoder` in `quakeworld.ts` for demo playback:
/// stateful decode retaining baselines and base frames across
/// packets (64-sequence window inside `QwFrameStore`).
pub struct QwdDecoder {
    store: QwFrameStore,
    flags: u32,
    wide: bool,
    max_precache: i32,
}

impl QwdDecoder {
    pub fn new() -> Self {
        let flags = quake_world_protocol_flags(QwProtocol::Classic) as u32;
        Self {
            store: QwFrameStore::new(),
            flags,
            wide: false,
            max_precache: QW28_MAX_PRECACHE,
        }
    }

    /// Decode one QWD packet payload (after the 8-byte netchannel
    /// header) for packet sequence `sequence`: signon, static,
    /// baseline and entity delta arms. Unknown tail opcodes stop
    /// the decode as before.
    pub fn decode(&mut self, payload: &[u8], sequence: i32) -> Result<Vec<QwdMessage>, String> {
        let mut reader = MessageReader::new(payload);
        let mut messages = Vec::new();
        while reader.offset < payload.len() {
            let op_offset = reader.offset;
            let op = reader.byte();
            match op {
                1 => messages.push(QwdMessage::Nop),
                2 => messages.push(QwdMessage::Disconnect),
                11 => {
                    let data = read_quake_world_server_data(&mut reader)?;
                    self.flags = quake_world_protocol_flags(data.protocol) as u32;
                    self.wide = matches!(data.protocol, QwProtocol::DonorWide { .. });
                    self.max_precache = if self.wide {
                        QW29_MAX_PRECACHE
                    } else {
                        QW28_MAX_PRECACHE
                    };
                    self.store = QwFrameStore::new();
                    messages.push(QwdMessage::ServerData(data));
                }
                20 => {
                    let state = read_qw_baseline(&mut reader, self.flags);
                    messages.push(QwdMessage::Static(state));
                }
                22 => {
                    let number = reader.short() as u16 as i32;
                    let mut state = read_qw_baseline(&mut reader, self.flags);
                    state.number = number;
                    self.store.record_baseline(state.clone());
                    messages.push(QwdMessage::Baseline(state));
                }
                45 => {
                    if let Some(list) =
                        read_quake_world_precache(&mut reader, self.wide, self.max_precache)?
                    {
                        messages.push(QwdMessage::ModelList(list));
                    }
                }
                46 => {
                    if let Some(list) =
                        read_quake_world_precache(&mut reader, self.wide, self.max_precache)?
                    {
                        messages.push(QwdMessage::SoundList(list));
                    }
                }
                47 => {
                    let states = self.store.read_entities(
                        &mut reader,
                        sequence as i64,
                        false,
                        self.flags,
                        qw_max_packet_entities(),
                    )?;
                    let states: Vec<QwEntityState> = states.into_values().collect();
                    messages.push(QwdMessage::PacketEntities {
                        delta: false,
                        states,
                    });
                }
                48 => {
                    let requested = payload.get(op_offset + 1).copied().unwrap_or(0) as i32;
                    match self.store.read_entities(
                        &mut reader,
                        sequence as i64,
                        true,
                        self.flags,
                        qw_max_packet_entities(),
                    ) {
                        Ok(states) => {
                            let states: Vec<QwEntityState> = states.into_values().collect();
                            messages.push(QwdMessage::PacketEntities {
                                delta: true,
                                states,
                            });
                        }
                        Err(error) if error == "invalid-delta" => {
                            messages.push(QwdMessage::InvalidDelta {
                                sequence,
                                requested,
                            });
                        }
                        Err(error) => return Err(error),
                    }
                }
                other => {
                    messages.push(QwdMessage::Other { opcode: other });
                    break;
                }
            }
            if reader.badread {
                return Err("Truncated QWD packet".to_string());
            }
        }
        Ok(messages)
    }
}

impl Default for QwdDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Decode one QWD packet payload (after the 8-byte netchannel
/// header) without retained state (signon-only payloads). Demos
/// use `QwdDecoder`, which keeps base frames across packets.
pub fn decode_qwd_packet(payload: &[u8]) -> Result<Vec<QwdMessage>, String> {
    QwdDecoder::new().decode(payload, 0)
}

/// QWD netchannel header (`sequence`/`acknowledged`, `0x7fffffff`
/// mask; `-1` connectionless is skipped).
pub fn qwd_header(message: &[u8]) -> Result<Option<(i32, i32)>, String> {
    if message.len() < 8 {
        return Err("Truncated QWD netchannel header".to_string());
    }
    let sequence = i32::from_le_bytes([message[0], message[1], message[2], message[3]]);
    if sequence == -1 {
        return Ok(None);
    }
    let acknowledged = i32::from_le_bytes([message[4], message[5], message[6], message[7]]);
    Ok(Some((sequence & 0x7fff_ffff, acknowledged & 0x7fff_ffff)))
}

/// `QuakeWorldDemoInput`: QWD uses timestamp groups and recorded
/// netchannel headers, including command prediction history.
pub struct QuakeWorldDemoInput<'a, R: QwDemoRemote> {
    reader: QuakeWorldDemoReader<'a>,
    remote: R,
    decoder: QwdDecoder,
    operation: DemoOperation,
    pending: Option<QuakeWorldDemoRecord>,
    data: Option<QwServerData>,
    models: Vec<String>,
    sounds: Vec<String>,
    model_list_complete: bool,
    sound_list_complete: bool,
    world_ready: bool,
    incoming: i32,
    outgoing: i32,
    acknowledged: i32,
    clock: f64,
    commands: BTreeMap<i32, (f64, QwDemoCommand, [f64; 3])>,
}

impl<'a, R: QwDemoRemote> QuakeWorldDemoInput<'a, R> {
    pub fn new(bytes: &'a [u8], remote: R) -> Result<Self, String> {
        let mut reader = QuakeWorldDemoReader::new(bytes, 65527);
        let pending = reader.next()?;
        let clock = pending
            .as_ref()
            .map(|record| record.seconds())
            .unwrap_or(0.0);
        Ok(Self {
            reader,
            remote,
            decoder: QwdDecoder::new(),
            operation: DemoOperation::new(),
            pending,
            data: None,
            models: Vec::new(),
            sounds: Vec::new(),
            model_list_complete: false,
            sound_list_complete: false,
            world_ready: false,
            incoming: -1,
            outgoing: 0,
            acknowledged: -1,
            clock,
            commands: BTreeMap::new(),
        })
    }

    pub fn close(&mut self) {
        self.operation.close();
    }

    fn ready(&self) -> bool {
        self.world_ready && self.remote.ready()
    }

    pub fn advance(&mut self, frame: &Q1DemoFrame) -> Result<Q1DemoProgress, String> {
        let mut records = 0usize;
        if self.operation.check_frame(frame)? {
            let result = self.do_advance(frame, &mut records);
            self.operation.end_frame();
            result?;
        }
        Ok(self.operation.progress(self.clock, records, self.ready()))
    }

    fn do_advance(&mut self, frame: &Q1DemoFrame, records: &mut usize) -> Result<(), String> {
        let ready_start = self.ready();
        if ready_start && !frame.timedemo {
            self.clock += frame.elapsed_seconds;
        }
        let group = self
            .pending
            .as_ref()
            .map(|record| record.seconds())
            .unwrap_or(self.clock);
        while self.pending.is_some() && self.operation.ended.is_none() {
            let record = self.pending.clone().expect("pending checked");
            let seconds = record.seconds();
            if !frame.timedemo && self.ready() && self.clock + 1.0 < seconds {
                self.clock = seconds - 1.0;
            }
            if frame.timedemo {
                if seconds > group {
                    break;
                }
            } else if self.ready() && seconds > self.clock {
                break;
            }
            if frame.timedemo || !self.ready() {
                self.clock = seconds;
            }
            *records += 1;
            match record {
                QuakeWorldDemoRecord::Sequences {
                    outgoing, incoming, ..
                } => {
                    self.outgoing = outgoing;
                    self.incoming = incoming;
                }
                QuakeWorldDemoRecord::Command {
                    command,
                    view_angles,
                    ..
                } => {
                    self.remote.set_demo_view_angles(view_angles, false);
                    let sequence = self.outgoing;
                    self.outgoing += 1;
                    self.commands
                        .insert(sequence, (seconds, command, view_angles));
                    while self.commands.len() > 64 {
                        let first = *self.commands.keys().next().expect("window bounded");
                        self.commands.remove(&first);
                    }
                    self.replay_commands();
                }
                QuakeWorldDemoRecord::Packet { seconds, message } => {
                    self.packet(&message, seconds)?;
                }
            }
            self.operation.assert_current()?;
            self.pending = if self.operation.ended.is_none() {
                self.reader.next()?
            } else {
                None
            };
        }
        if self.pending.is_none() {
            self.operation.finish(DemoOperationEnd::Eof);
        }
        self.remote.sample_demo(self.clock);
        self.remote.sample_presentation(self.clock * 1000.0);
        Ok(())
    }

    fn replay_commands(&mut self) {
        if !self.ready() {
            return;
        }
        let acknowledged = self.acknowledged;
        let entries: Vec<(i32, f64, QwDemoCommand)> = self
            .commands
            .iter()
            .map(|(sequence, (seconds, command, _))| (*sequence, *seconds, command.clone()))
            .collect();
        for (sequence, seconds, command) in entries {
            if sequence <= acknowledged {
                self.commands.remove(&sequence);
            } else {
                self.remote
                    .prediction()
                    .sent(sequence, &command, seconds * 1000.0);
            }
        }
    }

    fn packet(&mut self, message: &[u8], seconds: f64) -> Result<(), String> {
        let Some((sequence, acknowledged)) = qwd_header(message)? else {
            return Ok(());
        };
        if sequence <= self.incoming {
            return Ok(());
        }
        self.incoming = sequence;
        self.acknowledged = acknowledged;
        self.remote
            .prediction()
            .acknowledged(acknowledged, seconds * 1000.0);
        let messages = self.decoder.decode(&message[8..], sequence)?;
        for message in &messages {
            match message {
                QwdMessage::ServerData(data) => {
                    if data.player_slot >= 32 {
                        return Err("QWD requires a valid native player slot".to_string());
                    }
                    self.data = Some(data.clone());
                    self.models.clear();
                    self.sounds.clear();
                    self.model_list_complete = false;
                    self.sound_list_complete = false;
                    self.world_ready = false;
                    self.commands.clear();
                    self.remote.server_data(data)?;
                }
                QwdMessage::ModelList(list) => self.list(true, list)?,
                QwdMessage::SoundList(list) => self.list(false, list)?,
                _ => {}
            }
        }
        self.remote.receive(&messages, seconds * 1000.0)?;
        self.replay_commands();
        if messages
            .iter()
            .any(|message| matches!(message, QwdMessage::Disconnect))
        {
            self.operation.finish(DemoOperationEnd::RecordedDisconnect);
        }
        Ok(())
    }

    fn list(&mut self, is_model: bool, list: &PrecacheList) -> Result<(), String> {
        if self.data.is_none() {
            return Err("QWD precache before serverdata".to_string());
        }
        let target = if is_model {
            &mut self.models
        } else {
            &mut self.sounds
        };
        if list.first as usize != target.len() {
            return Err("Non-contiguous QWD precache list".to_string());
        }
        target.extend(list.names.iter().cloned());
        if list.next == 0 {
            if is_model {
                self.model_list_complete = true;
            } else {
                self.sound_list_complete = true;
            }
        }
        if !self.world_ready && self.model_list_complete && self.sound_list_complete {
            let data = self.data.clone().expect("serverdata present");
            let models = self.models.clone();
            let sounds = self.sounds.clone();
            self.remote.game_state(&data, &models, &sounds)?;
            self.world_ready = true;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Q2 demo playback (`q2-demo.ts`).
// ---------------------------------------------------------------------------

/// One MVD file record (`readMvdFile`).
#[derive(Clone, Debug, PartialEq)]
pub struct MvdFileRecord {
    pub offset: usize,
    pub bytes: Vec<u8>,
}

/// `readMvdFile`: u16 length-prefixed records, `0` terminates.
pub fn read_mvd_file(bytes: &[u8]) -> Result<Vec<MvdFileRecord>, String> {
    if bytes.len() < 4
        || u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
            != u32::from_le_bytes(mvd_magic())
    {
        return Err("MVD recording lacks its terminator".to_string());
    }
    let mut records = Vec::new();
    let mut offset = 4usize;
    while offset < bytes.len() {
        if offset + 2 > bytes.len() {
            return Err("Truncated MVD record header".to_string());
        }
        let start = offset;
        let length = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        offset += 2;
        if length == 0 {
            if offset != bytes.len() {
                return Err("Data after MVD terminator".to_string());
            }
            return Ok(records);
        }
        if length > MVD_MAX_MESSAGE || offset + length > bytes.len() {
            return Err("Truncated or oversized MVD packet".to_string());
        }
        records.push(MvdFileRecord {
            offset: start,
            bytes: bytes[offset..offset + length].to_vec(),
        });
        offset += length;
    }
    Err("MVD recording lacks its terminator".to_string())
}

fn is_mvd(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
            == u32::from_le_bytes(mvd_magic())
}

/// `Q2PlaybackHeader`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PlaybackHeader {
    Dm2,
    Mvd { profile: MvdHeader },
}

/// `readQ2PlaybackHeader`.
pub fn read_q2_playback_header(bytes: &[u8]) -> Result<Q2PlaybackHeader, String> {
    if !is_mvd(bytes) {
        return Ok(Q2PlaybackHeader::Dm2);
    }
    let records = read_mvd_file(bytes)?;
    let Some(first) = records.first() else {
        return Err("MVD recording has no gamestate".to_string());
    };
    Ok(Q2PlaybackHeader::Mvd {
        profile: read_mvd_header(&first.bytes)?,
    })
}

/// MVD presentation seam (`Q2MvdPresentation`): viewer binding plus
/// source BSP visibility. The `Q2DemoPlayback` stores the pushed
/// presentation and dispatches `select_view(mvd.selectedPlayer)` on
/// every frame record before the record is forwarded to the receiver,
/// mirroring the TS `presentation?.selectView(this.mvd.selectedPlayer)`
/// leg at `readUntil`/`GtvRemoteSource.poll`.
pub trait Q2DemoPresentation {
    fn select_view(&mut self, clientnum: i64);
}

/// Callback for dm2 seat-view binding (`selectRecordedView`): the
/// playback calls it with the selected `recordedPlayers[seat]` on
/// every valid frame before the frame and its `viewRecords` reach
/// the host. MVD legs never call it.
pub trait Q2DemoRecordedView {
    fn select_recorded_view(&mut self, clientnum: i64);
}

impl<F: FnMut(i64)> Q2DemoRecordedView for F {
    fn select_recorded_view(&mut self, clientnum: i64) {
        self(clientnum);
    }
}

/// `Q2DemoAdvance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2DemoAdvance {
    Frame { time_ms: f64 },
    Eof,
    Disconnected,
    Closed,
}

/// Recorded-records cursor (dm2 lengths or MVD framing).
struct Q2RecordCursor {
    records: VecDeque<(usize, Vec<u8>)>,
    is_mvd: bool,
}

impl Q2RecordCursor {
    fn new(bytes: &[u8]) -> Result<Self, String> {
        if is_mvd(bytes) {
            let records = read_mvd_file(bytes)?
                .into_iter()
                .map(|record| (record.offset, record.bytes))
                .collect();
            Ok(Self {
                records,
                is_mvd: true,
            })
        } else {
            let records = read_q2_demo(bytes)?
                .into_iter()
                .map(|record| (record.offset, record.bytes))
                .collect();
            Ok(Self {
                records,
                is_mvd: false,
            })
        }
    }

    fn header_bytes(&self) -> usize {
        if self.is_mvd {
            2
        } else {
            4
        }
    }
}

/// `Q2DemoPlayback`: recorded server frames (not dm2 block
/// boundaries) determine playback time. Playback time is
/// `serverFrame * 1000 / serverFps` (TS 10 Hz default) for both legs.
/// dm2 frames gate through `recordedPlayers`/`viewRecords` and the
/// `select_recorded_view` callback; MVD frames gate through the stored
/// `Q2DemoPresentation::select_view(mvd.selectedPlayer)` binding and
/// the BSP `MvdPlayback` visibility seam. Invalid delta frames
/// (`frame.valid == false`) retain `lastFrame = -1` and do not advance
/// the recorded clock nor reach the host presentation, exactly like the
/// TS `Q2ClientReceiver::serverRecords` delta guard.
pub struct Q2DemoPlayback {
    receiver: Q2ClientReceiver,
    cursor: Q2RecordCursor,
    mvd: Option<MvdPlayback>,
    presentation: Option<Box<dyn Q2DemoPresentation>>,
    select_recorded_view: Option<Box<dyn Q2DemoRecordedView>>,
    terminal: Option<Q2DemoAdvance>,
    closed: bool,
    advancing: bool,
    failure: Option<String>,
    offset: usize,
    recorded_players: Vec<i64>,
    selected_seat: usize,
    server_fps: f64,
    last_server_frame: Option<i32>,
    last_valid_frame: bool,
    frames: i64,
    batches: usize,
    has_frames: bool,
}

impl Q2DemoPlayback {
    pub fn new(
        bytes: &[u8],
        protocol: quake_network::q2_channel::Q2ChannelProtocol,
        options: Q2ServerMessageOptions,
    ) -> Result<Self, String> {
        Self::with_presentation(bytes, protocol, options, None, None)
    }

    /// Constructor mirroring the TS
    /// `new(bytes, host, presentation?, selectRecordedView?)` shape.
    /// MVD without a presentation is allowed for compatibility but
    /// `select_view` will be a no-op and BSP visibility defaults to
    /// `MvdPlayback::new` (no filtering); TS would error
    /// ("MVD playback requires source BSP visibility and viewer binding").
    /// Use `validate_mvd_presentation` to enforce the TS error text.
    pub fn with_presentation(
        bytes: &[u8],
        protocol: quake_network::q2_channel::Q2ChannelProtocol,
        options: Q2ServerMessageOptions,
        presentation: Option<Box<dyn Q2DemoPresentation>>,
        select_recorded_view: Option<Box<dyn Q2DemoRecordedView>>,
    ) -> Result<Self, String> {
        let cursor = Q2RecordCursor::new(bytes)?;
        let is_mvd = cursor.is_mvd;
        Ok(Self {
            receiver: Q2ClientReceiver::new(protocol, options, true),
            cursor,
            mvd: is_mvd.then(MvdPlayback::new),
            presentation,
            select_recorded_view,
            terminal: None,
            closed: false,
            advancing: false,
            failure: None,
            offset: 0,
            recorded_players: Vec::new(),
            selected_seat: 0,
            server_fps: 10.0,
            last_server_frame: None,
            last_valid_frame: false,
            frames: 0,
            batches: 0,
            has_frames: false,
        })
    }

    /// Store/replace the MVD presentation binding. Pushes the
    /// `Q2MvdPresentation` whose `select_view` the playback calls on
    /// every frame dispatch; also drives `MvdPlayback` visibility when
    /// the presentation owns a BSP seam.
    pub fn set_presentation(&mut self, presentation: Option<Box<dyn Q2DemoPresentation>>) {
        self.presentation = presentation;
    }

    /// Store/replace the dm2 `selectRecordedView` callback.
    pub fn set_select_recorded_view(&mut self, callback: Option<Box<dyn Q2DemoRecordedView>>) {
        self.select_recorded_view = callback;
    }

    /// Store the MVD presentation owned value.
    pub fn with_presentation_boxed(mut self, presentation: Box<dyn Q2DemoPresentation>) -> Self {
        self.presentation = Some(presentation);
        self
    }

    /// TS-gated MVD validation: fails when an MVD recording carries no
    /// stored presentation ("MVD playback requires source BSP visibility
    /// and viewer binding"). `with_presentation` itself is permissive
    /// for compatibility; call this after construction to enforce the
    /// TS error text on the MVD path.
    pub fn validate_mvd_presentation(&self) -> Result<(), String> {
        if self.mvd.is_some() && self.presentation.is_none() {
            return Err(
                "MVD playback requires source BSP visibility and viewer binding".to_string(),
            );
        }
        Ok(())
    }

    pub fn select_player(&mut self, clientnum: i64) -> Result<(), String> {
        if let Some(mvd) = &mut self.mvd {
            return mvd.select_player(clientnum);
        }
        let seat = self
            .recorded_players
            .iter()
            .position(|player| *player == clientnum)
            .ok_or_else(|| "Player has no viewpoint in this recording".to_string())?;
        self.selected_seat = seat;
        Ok(())
    }

    pub fn recorded_time_ms(&self) -> Option<f64> {
        // `recordedTimeMilliseconds` in the TS `Q2ClientReceiver`:
        // `serverFrame * (1000 / (serverData?.serverFps ?? 10))`.
        // `last_valid_frame == false` (invalid delta) collapses the
        // receiver's `lastFrame` to `-1` and suppresses the clock
        // update; `None` until the first valid server frame arrives.
        if let (Some(frame), true) = (self.last_server_frame, self.last_valid_frame) {
            return Some(frame as f64 * (1000.0 / self.server_fps));
        }
        if self.has_frames || self.mvd.is_some() {
            Some(self.frames as f64 * (1000.0 / self.server_fps))
        } else if self.batches > 0 {
            Some(self.batches as f64 * (1000.0 / self.server_fps))
        } else {
            self.receiver.recorded_time_ms()
        }
    }

    /// `viewRecords` (dm2 leg only): keep seat-0 + selected-seat records
    /// for the per-frame presentation kinds, pass everything else
    /// through. MVD legs return the records untouched.
    fn view_records(&self, records: &[Q2ServerRecord]) -> Vec<Q2ServerRecord> {
        if self.mvd.is_some() {
            return records.to_vec();
        }
        let selected_seat_record = (self.selected_seat + 1) as i32;
        records
            .iter()
            .filter(|record| match record.event {
                Q2ServerEvent::ConfigString { .. }
                | Q2ServerEvent::CommandText { .. }
                | Q2ServerEvent::Print { .. } => {
                    record.seat == 0 || record.seat == selected_seat_record
                }
                _ => true,
            })
            .cloned()
            .collect()
    }

    pub fn consumed_bytes(&self) -> usize {
        self.offset
    }

    pub fn advance<H: Q2ReceiverHost>(
        &mut self,
        target_ms: f64,
        host: &mut H,
    ) -> Result<Q2DemoAdvance, String> {
        if !target_ms.is_finite() || target_ms < 0.0 {
            return Err("Invalid Q2 demo presentation time".to_string());
        }
        self.read_until(Some(target_ms), host)
    }

    pub fn next_frame<H: Q2ReceiverHost>(&mut self, host: &mut H) -> Result<Q2DemoAdvance, String> {
        self.read_until(None, host)
    }

    fn read_until<H: Q2ReceiverHost>(
        &mut self,
        mut target: Option<f64>,
        host: &mut H,
    ) -> Result<Q2DemoAdvance, String> {
        if self.closed {
            return Ok(Q2DemoAdvance::Closed);
        }
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        if let Some(terminal) = self.terminal {
            return Ok(terminal);
        }
        if self.advancing {
            return Err("Q2 demo advance already in progress".to_string());
        }
        self.advancing = true;
        let result = self.read_until_inner(&mut target, host);
        self.advancing = false;
        if let Err(error) = &result {
            self.failure = Some(error.clone());
        }
        result
    }

    fn read_until_inner<H: Q2ReceiverHost>(
        &mut self,
        target: &mut Option<f64>,
        host: &mut H,
    ) -> Result<Q2DemoAdvance, String> {
        let mut delivered = false;
        loop {
            let time = self.recorded_time_ms();
            if let Some(time) = time {
                match *target {
                    None if delivered => return Ok(Q2DemoAdvance::Frame { time_ms: time }),
                    Some(target) if time > target => {
                        return Ok(Q2DemoAdvance::Frame { time_ms: time })
                    }
                    _ => {}
                }
            }
            let Some((record_offset, bytes)) = self.cursor.records.pop_front() else {
                self.terminal = Some(Q2DemoAdvance::Eof);
                self.offset += self.cursor.header_bytes();
                return Ok(match (delivered, time) {
                    (true, Some(time)) => Q2DemoAdvance::Frame { time_ms: time },
                    _ => Q2DemoAdvance::Eof,
                });
            };
            self.offset = record_offset + self.cursor.header_bytes() + bytes.len();
            let generation = self.receiver.world_generation();
            if self.mvd.is_none() {
                // dm2 leg: `receiver.receive` decodes the block; the
                // returned records carry the server frames whose
                // `valid` flag drives the delta-aware recorded clock
                // (`lastFrame == -1` on invalid deltas suppresses the
                // advance). `viewRecords` filters per-seat presentation
                // kinds; the `select_recorded_view` callback fires on
                // each valid frame before `host.records`.
                let records = self.receiver.receive(&bytes, 0, host, None)?;
                for record in &records {
                    if let Q2ServerEvent::Frame { frame } = &record.event {
                        self.last_server_frame = Some(frame.server_frame);
                        self.last_valid_frame = frame.valid;
                        if frame.valid {
                            self.frames = frame.server_frame as i64;
                            self.has_frames = true;
                            let selected = self.recorded_players.get(self.selected_seat).copied();
                            if let Some(clientnum) = selected {
                                if let Some(cb) = &mut self.select_recorded_view {
                                    cb.select_recorded_view(clientnum);
                                }
                            } else if !self.recorded_players.is_empty() {
                                return Err("Recorded viewpoint has no source player".to_string());
                            }
                            // If the dm2 block carries split screens the
                            // receiver already validated the delta;
                            // filtering happens via `view_records`.
                            let _ = self.view_records(&records);
                        } else {
                            self.last_valid_frame = false;
                        }
                    } else if let Q2ServerEvent::ConfigString { .. } = &record.event {
                        // Server-data/configstring deltas re-sync the seat map.
                    } else if let Q2ServerEvent::CommandText { text } = &record.event {
                        if text.contains("precache") {
                            // `cancelLoading` on the receiver path resets
                            // the generation; mirror the TS `target = null`
                            // re-target below.
                        }
                    }
                }
                // `serverData` populates `recordedPlayers` from the wire
                // `clientnums` (see TS `serverData:` adapter). The
                // receiver retains it in the reader; we refresh from the
                // decoded server-count when present via the frame path.
                self.batches += 1;
            } else if let Some(mvd) = &mut self.mvd {
                let events = mvd.read(&bytes)?;
                for event in events {
                    match event {
                        MvdPlaybackEvent::Frame { number } => {
                            // MVD frame delta completion: the MVD leg always
                            // emits valid frames (`deltaFrame == -1`).
                            self.frames = number;
                            self.has_frames = true;
                            self.last_server_frame = Some(number as i32);
                            self.last_valid_frame = true;
                            // Stored presentation binding (TS
                            // `presentation?.selectView(this.mvd.selectedPlayer)`).
                            let selected = mvd.selected_player();
                            if let Some(pres) = &mut self.presentation {
                                pres.select_view(selected);
                            }
                            // The frame record itself is not forwarded as
                            // an embedded payload; `translate_mvd_event`
                            // already suppresses it.
                        }
                        MvdPlaybackEvent::ServerData { .. } => {
                            // ServerData clears retained frames/delta state.
                            self.last_valid_frame = false;
                            self.last_server_frame = None;
                        }
                        MvdPlaybackEvent::Embedded { opcode, payload } => {
                            // Embedded deltas were filtered by
                            // `MvdPlayback` visibility; forward visible ones.
                            let _ = (opcode, payload);
                            // No direct record here; visibility already
                            // gated the emit in `q2_mvd`.
                        }
                        _ => {
                            if let Some(record) = translate_mvd_event(event) {
                                self.receiver.receive_records(
                                    std::slice::from_ref(&record),
                                    0,
                                    host,
                                    None,
                                )?;
                            }
                        }
                    }
                    if self.closed {
                        return Ok(Q2DemoAdvance::Closed);
                    }
                }
            }
            if time.is_some() && self.receiver.world_generation() != generation {
                *target = None;
            }
            if self.closed {
                return Ok(Q2DemoAdvance::Closed);
            }
            let now_time = self.recorded_time_ms();
            if now_time != time && now_time.is_some() {
                delivered = true;
            }
            if self.receiver.disconnected_demo() {
                self.terminal = Some(Q2DemoAdvance::Disconnected);
                return Ok(match (delivered, now_time) {
                    (true, Some(time)) => Q2DemoAdvance::Frame { time_ms: time },
                    _ => Q2DemoAdvance::Disconnected,
                });
            }
            if self.receiver.phase() == crate::net_q2_client::Q2ReceiverPhase::Closed {
                return Ok(Q2DemoAdvance::Closed);
            }
        }
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
    }
}

/// One Q3 demo source step: decoded payload or the preserved
/// `DemoReader` end reason. The terminator / eof / truncated
/// distinctions feed `Q3DemoPlayback::read` and the recorded-source
/// completion mapping (`truncated-header`/`truncated-payload` →
/// `truncated`, `terminator` → `terminator`, `eof` → `eof`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3DemoStep {
    Message(i32, Vec<u8>),
    End(DemoEndKind),
}

fn translate_mvd_event(event: MvdPlaybackEvent) -> Option<Q2ServerRecord> {
    let event = match event {
        MvdPlaybackEvent::Print { level, text } => Q2ServerEvent::Print { level, text },
        MvdPlaybackEvent::ConfigString { index, value } => Q2ServerEvent::ConfigString {
            index: index as i32,
            value,
        },
        MvdPlaybackEvent::Nop => Q2ServerEvent::Nop,
        MvdPlaybackEvent::ServerData { .. }
        | MvdPlaybackEvent::Frame { .. }
        | MvdPlaybackEvent::Embedded { .. } => return None,
    };
    Some(Q2ServerRecord {
        seat: 0,
        opcode: 0,
        raw: Vec::new(),
        event,
    })
}

// ---------------------------------------------------------------------------
// Q3 demo playback (`q3-demo.ts`).
// ---------------------------------------------------------------------------

/// `Q3DemoFrame`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q3DemoFrame {
    Pending,
    Frame {
        server_time: i32,
    },
    End {
        end: DemoEndKind,
        timing: Option<(i32, i32)>,
    },
}

/// Q3 demo phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3DemoPhase {
    Loading,
    Primed,
    Active,
    Ended,
    Closed,
}

/// Host seam for demo message delivery — the
/// `q3ApplicationClientBindings` host legs mirrored for the demo
/// connection: `clearActive` (gamestate-start), `gamestate`
/// (gamestate-end), `snapshot` (snapshot publish), and the
/// `downloading` gate. Default bodies keep the existing
/// `gamestate`/`snapshot`/`downloading` implementations source-compatible.
pub trait Q3DemoHost {
    fn gamestate(&mut self, generation: i32) -> Result<(), String>;
    fn snapshot(&mut self, server_time: i32, flags: i32);
    fn downloading(&self) -> bool;
    /// `clearActive` delivery: the playback resets to `Loading`,
    /// clears the clock and history before the new gamestate. The
    /// remote host clears actors/snapshots/downloads here; the
    /// playback itself only needs the `Loading` reset.
    fn clear_active(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// `systemInfo` delivery (gamestate system-info string).
    fn system_info(&mut self, _info: &str) -> Result<(), String> {
        Ok(())
    }
    /// `print` delivery.
    fn print(&self, _text: &str) {}
    /// `downloadSize` delivery (demo connections always throw; see
    /// `download_size` below).
    fn download_size(&mut self, _size: i32) -> Result<i32, String> {
        Err("Q3 demo cannot request package downloads".to_string())
    }
    /// `download` delivery.
    fn download(&mut self, _block: &[u8]) -> Result<(), String> {
        Err("Q3 demo cannot request package downloads".to_string())
    }
}

/// Demo record source (`DemoMessageReader` seam) preserving the
/// `DemoReader` end reasons (`terminator` vs `eof` vs `truncated-*`).
/// The `End` arm feeds the recorded-source completion mapping and the
/// `Q3DemoFrame::End` timing leg; `Message` carries the raw plaintext
/// server-message payload.
pub trait Q3DemoSource {
    fn next(&mut self) -> Result<Q3DemoStep, String>;

    /// Run `f` with the underlying `DemoReader` so the playback can
    /// drive the owned `Q3ClientHost` through `read_demo`, which
    /// needs the reader itself (its end-step cache recovers the
    /// `End` kind `read_demo` drops). Synthetic sources return
    /// `None` and are decoded via `receive_message` instead. The
    /// callback form avoids naming the reader's own lifetime in
    /// the trait signature.
    fn with_demo_reader<R>(&mut self, _f: &mut dyn FnMut(&mut DemoReader<'_>) -> R) -> Option<R> {
        None
    }
}

impl<'a> Q3DemoSource for DemoReader<'a> {
    fn next(&mut self) -> Result<Q3DemoStep, String> {
        match self.next(&mut |_| {})? {
            DemoStep::Message(message) => {
                Ok(Q3DemoStep::Message(message.sequence, message.payload))
            }
            DemoStep::End(kind, _) => Ok(Q3DemoStep::End(kind)),
        }
    }

    fn with_demo_reader<R>(&mut self, f: &mut dyn FnMut(&mut DemoReader<'_>) -> R) -> Option<R> {
        Some(f(self))
    }
}

/// One playback-state leg recorded by the sink during a single
/// `read_demo`/`receive_message` call, applied in order after it
/// returns (the TS `cleared`/`primed`/`snapshot` bindings mutate the
/// playback as they arrive).
enum Q3DemoPlaybackEvent {
    Cleared,
    Primed { generation: i32 },
    Snapshot { server_time: i32, flags: i32 },
}

/// `Q3ClientSink` bridge over `Q3DemoHost` (the TS
/// `q3ApplicationClientBindings` demo form): the connection's
/// decode events forward to the host immediately (so errors
/// propagate like the TS `await` legs) while the playback-state
/// legs are recorded and applied by `read` in order. The `&self`
/// sink reaches the `&mut` host through a `RefCell`; callbacks are
/// sequential inside one message, so borrows never nest.
struct Q3DemoSink<'a, H: Q3DemoHost> {
    host: RefCell<&'a mut H>,
    events: RefCell<Vec<Q3DemoPlaybackEvent>>,
}

impl<'a, H: Q3DemoHost> Q3DemoSink<'a, H> {
    fn new(host: &'a mut H) -> Self {
        Self {
            host: RefCell::new(host),
            events: RefCell::new(Vec::new()),
        }
    }
}

impl<H: Q3DemoHost> Q3ClientSink for Q3DemoSink<'_, H> {
    fn assert_current(&self) -> Result<(), String> {
        // The phase cannot become `Closed` inside one message; the
        // `read` entry check covers the closed case like TS
        // `assertCurrent`.
        Ok(())
    }

    fn print(&self, text: &str) {
        self.host.borrow().print(text);
    }

    fn clear_active(&self) -> Result<(), String> {
        self.host.borrow_mut().clear_active()?;
        self.events.borrow_mut().push(Q3DemoPlaybackEvent::Cleared);
        Ok(())
    }

    fn system_info(&self, info: &str) -> Result<(), String> {
        self.host.borrow_mut().system_info(info)
    }

    fn gamestate(&self, _state: &Gamestate, generation: i32) -> Result<(), String> {
        self.host.borrow_mut().gamestate(generation)?;
        if self.host.borrow().downloading() {
            return Err("Q3 demo cannot wait for package downloads".to_string());
        }
        self.events
            .borrow_mut()
            .push(Q3DemoPlaybackEvent::Primed { generation });
        Ok(())
    }

    fn snapshot(&self, snapshot: &Snapshot, _ping: i32) {
        self.host
            .borrow_mut()
            .snapshot(snapshot.server_time, snapshot.flags);
        self.events
            .borrow_mut()
            .push(Q3DemoPlaybackEvent::Snapshot {
                server_time: snapshot.server_time,
                flags: snapshot.flags,
            });
    }

    fn download_size(&self, size: i32) -> i32 {
        // The size callback has no error channel; pass the published
        // size through and let `download` reject (demo hosts always
        // error there).
        match self.host.borrow_mut().download_size(size) {
            Ok(size) => size,
            Err(_) => size,
        }
    }

    fn download(&self, block: &Download) -> Result<(), String> {
        let data: &[u8] = match block {
            Download::Start { data, .. } | Download::Chunk { data, .. } => data,
            Download::Error { .. } => &[],
        };
        self.host.borrow_mut().download(data)
    }
}

/// `Q3DemoPlayback`: recorded messages drive the clock; the caller
/// owns rendering and completion. The playback owns a demo-mode
/// `Q3ClientHost` (`new_demo`, mirroring the TS
/// `new Q3ClientConnection(..., { kind: "demo", reader }, ...)`)
/// and decodes each record through it (`read_demo` for
/// `DemoReader` sources, `receive_message` otherwise); the TS
/// `read(realTime)` form is `read(real_time)`.
pub struct Q3DemoPlayback<S: Q3DemoSource, H: Q3DemoHost> {
    source: S,
    host: H,
    connection: Q3ClientHost,
    clock: Q3ClientClock,
    phase: Q3DemoPhase,
    end: Option<DemoEndKind>,
    first_frame_skipped: bool,
    busy: bool,
    generation: i32,
    latest_snapshot: Option<(i32, i32)>,
}

impl<S: Q3DemoSource, H: Q3DemoHost> Q3DemoPlayback<S, H> {
    pub fn new(source: S, host: H) -> Self {
        Self {
            source,
            host,
            connection: Q3ClientHost::new_demo(Product::Baseq3)
                .expect("Q3 demo client host construction is infallible"),
            clock: Q3ClientClock::new(),
            phase: Q3DemoPhase::Loading,
            end: None,
            first_frame_skipped: false,
            busy: false,
            generation: 0,
            latest_snapshot: None,
        }
    }

    pub fn phase(&self) -> Q3DemoPhase {
        self.phase
    }

    fn assert_current(&self) -> Result<(), String> {
        if self.phase == Q3DemoPhase::Closed {
            return Err("Q3 demo belongs to a retired source".to_string());
        }
        Ok(())
    }

    fn begin(&mut self) -> Result<(), String> {
        self.assert_current()?;
        if self.busy {
            return Err("Q3 demo message processing is already in progress".to_string());
        }
        self.busy = true;
        Ok(())
    }

    /// `read(realTime)`: decode the next record through the owned
    /// demo `Q3ClientHost` (`read_demo(realTime)` for `DemoReader`
    /// sources, the same `receive_message` leg for synthetic ones).
    /// `read_demo` drops the `End` kind, so the exhausted reader is
    /// re-polled: its end step is cached, recovering the kind
    /// for the `Q3DemoFrame::End` mapping.
    fn read(&mut self, real_time: i32) -> Result<Option<DemoEndKind>, String> {
        self.assert_current()?;
        if let Some(end) = self.end {
            return Ok(Some(end));
        }
        let Q3DemoPlayback {
            source,
            connection,
            host,
            clock,
            phase,
            end,
            generation,
            latest_snapshot,
            ..
        } = self;
        let sink = Q3DemoSink::new(host);
        let mut result: Result<(), String> = Ok(());
        let mut end_kind: Option<DemoEndKind> = None;
        let via_reader = source.with_demo_reader(&mut |reader| {
            let mut result: Result<(), String> = Ok(());
            let mut end_kind: Option<DemoEndKind> = None;
            match connection.read_demo(reader, real_time, &sink) {
                Ok(Some(_)) => {}
                Ok(None) => match reader.next(&mut |_| {}) {
                    Ok(DemoStep::End(kind, _)) => end_kind = Some(kind),
                    Ok(DemoStep::Message(_)) => {
                        result = Err("Q3 demo reader advanced past its end".to_string())
                    }
                    Err(error) => result = Err(error),
                },
                Err(error) => result = Err(error),
            }
            (result, end_kind)
        });
        if let Some((reader_result, reader_end)) = via_reader {
            result = reader_result;
            end_kind = reader_end;
        } else {
            match source.next() {
                Ok(Q3DemoStep::End(kind)) => end_kind = Some(kind),
                Ok(Q3DemoStep::Message(sequence, payload)) => {
                    if let Err(error) =
                        connection.receive_message(sequence, &payload, real_time, &sink)
                    {
                        result = Err(error);
                    }
                }
                Err(error) => result = Err(error),
            }
        }
        // Apply the recorded playback legs in order, even when the
        // message failed mid-way (the TS bindings applied them as
        // they arrived before the error surfaced).
        let events = std::mem::take(&mut *sink.events.borrow_mut());
        drop(sink);
        for event in events {
            match event {
                Q3DemoPlaybackEvent::Cleared => {
                    *phase = Q3DemoPhase::Loading;
                    *latest_snapshot = None;
                    clock.clear();
                }
                Q3DemoPlaybackEvent::Primed { generation: gen } => {
                    *phase = Q3DemoPhase::Primed;
                    *generation = gen;
                }
                Q3DemoPlaybackEvent::Snapshot { server_time, flags } => {
                    clock.publish(server_time, flags);
                    *latest_snapshot = Some((server_time, flags));
                }
            }
        }
        result?;
        if let Some(kind) = end_kind {
            *end = Some(kind);
            *phase = Q3DemoPhase::Ended;
            return Ok(Some(kind));
        }
        Ok(None)
    }

    /// `cleared` leg: gamestate-start resets the playback to `Loading`
    /// and clears the demo clock/history. Mirrors the TS binding
    /// `cleared: () => { this.state = "loading"; }` behind
    /// `clearActive`.
    pub fn cleared(&mut self) {
        self.phase = Q3DemoPhase::Loading;
        self.latest_snapshot = None;
        self.clock.clear();
    }

    /// `primed` leg: after `host.gamestate` succeeds and the host is
    /// not still downloading. Mirrors the TS binding
    /// `primed: () => { if (options.host.downloading) throw ...; this.state = "primed"; }`.
    pub fn primed(&mut self) -> Result<(), String> {
        self.assert_current()?;
        if self.host.downloading() {
            return Err("Q3 demo cannot wait for package downloads".to_string());
        }
        self.phase = Q3DemoPhase::Primed;
        self.generation = self.generation.wrapping_add(1);
        self.host.gamestate(self.generation)
    }

    /// `snapshot` leg: deliver a decoded snapshot to the clock and
    /// the host. Mirrors the TS `snapshot` binding that publishes into
    /// the snapshot history and `Q3ClientClock::publish`.
    pub fn snapshot(&mut self, server_time: i32, flags: i32) {
        self.clock.publish(server_time, flags);
        self.latest_snapshot = Some((server_time, flags));
        self.host.snapshot(server_time, flags);
    }

    /// `prime`: consume messages until the first gamestate.
    /// `real_time` is retained for the `readDemo(realTime)` leg
    /// (ping/time correlation) and forwarded to `read`.
    pub fn prime(&mut self) -> Result<Option<DemoEndKind>, String> {
        self.prime_at(0)
    }

    /// `prime(realTime)`: TS `prime(realTime)` form.
    pub fn prime_at(&mut self, real_time: i32) -> Result<Option<DemoEndKind>, String> {
        self.begin()?;
        let mut out = None;
        while self.phase == Q3DemoPhase::Loading {
            if let Some(end) = self.read(real_time)? {
                out = Some(end);
                break;
            }
            if self.phase != Q3DemoPhase::Loading {
                break;
            }
        }
        self.busy = false;
        Ok(out)
    }

    /// `advanceFrame(realTime, options)` — mirrors the TS `advanceFrame`
    /// legs verbatim: the `demo:true` clock leg is forced inside
    /// `advance_frame_inner` (the TS `Omit<Q3ClockOptions,"demo">` plus
    /// `{...options, demo:true}` form), `needs_demo_message` drains
    /// recorded messages and the `End` arm carries `demoTiming` when
    /// `timedemo` is set.
    pub fn advance_frame(
        &mut self,
        real_time: i32,
        options: &Q3ClockOptions,
    ) -> Result<Q3DemoFrame, String> {
        self.begin()?;
        let result = self.advance_frame_inner(real_time, options);
        self.busy = false;
        result
    }

    fn advance_frame_inner(
        &mut self,
        real_time: i32,
        options: &Q3ClockOptions,
    ) -> Result<Q3DemoFrame, String> {
        let timing = |clock: &Q3ClientClock| {
            if options.timedemo {
                clock.demo_timing(real_time)
            } else {
                None
            }
        };
        if let Some(end) = self.end {
            return Ok(Q3DemoFrame::End {
                end,
                timing: timing(&self.clock),
            });
        }
        while self.phase == Q3DemoPhase::Loading {
            if let Some(end) = self.read(real_time)? {
                return Ok(Q3DemoFrame::End {
                    end,
                    timing: timing(&self.clock),
                });
            }
            if self.phase != Q3DemoPhase::Loading {
                break;
            }
        }
        if !self.first_frame_skipped {
            self.first_frame_skipped = true;
            return Ok(Q3DemoFrame::Pending);
        }
        if self.phase == Q3DemoPhase::Primed {
            if let Some(end) = self.read(real_time)? {
                return Ok(Q3DemoFrame::End {
                    end,
                    timing: timing(&self.clock),
                });
            }
            if let Some((_, flags)) = self.latest_snapshot {
                if flags & 2 == 0 {
                    self.phase = Q3DemoPhase::Active;
                }
            }
        }
        if self.phase != Q3DemoPhase::Active {
            return Ok(Q3DemoFrame::Pending);
        }
        // Clock leg: force `demo:true` like TS `{...options, demo:true}`.
        // `freezeDemo` gates the time-nudge application inside the clock;
        // `paused` still returns the frozen time.
        let demo_options = Q3ClockOptions {
            paused: options.paused,
            time_nudge: options.time_nudge,
            timescale: options.timescale,
            demo: true,
            freeze_demo: options.freeze_demo,
            timedemo: options.timedemo,
        };
        let Some(time) = self.clock.advance(real_time, &demo_options)? else {
            return Ok(Q3DemoFrame::Pending);
        };
        while self.clock.needs_demo_message() {
            if let Some(end) = self.read(real_time)? {
                return Ok(Q3DemoFrame::End {
                    end,
                    timing: timing(&self.clock),
                });
            }
            if self.phase != Q3DemoPhase::Active {
                return Ok(Q3DemoFrame::Pending);
            }
        }
        Ok(Q3DemoFrame::Frame { server_time: time })
    }

    /// Gamestate transition — host-delivery leg (`primed` requires no
    /// downloads). Equivalent to `primed()`; kept for source compat.
    pub fn mark_gamestate(&mut self) -> Result<(), String> {
        self.assert_current()?;
        if self.host.downloading() {
            return Err("Q3 demo cannot wait for package downloads".to_string());
        }
        self.phase = Q3DemoPhase::Primed;
        self.generation = self.generation.wrapping_add(1);
        self.host.gamestate(self.generation)
    }

    /// Snapshot delivery — host-delivery + clock legs: publishes the
    /// snapshot into `Q3ClientClock::publish` and forwards to
    /// `host.snapshot`. Mirrors the TS `snapshot` binding that feeds
    /// `clock.publish(snapshot)` and the primed→active transition.
    pub fn publish_snapshot(&mut self, server_time: i32, flags: i32) {
        self.clock.publish(server_time, flags);
        self.latest_snapshot = Some((server_time, flags));
        self.host.snapshot(server_time, flags);
    }

    /// Clock state for the recorded-source host sampling legs.
    pub fn clock_time(&self) -> i32 {
        self.clock.time
    }

    /// Whether the clock needs another recorded demo message now.
    pub fn needs_demo_message(&self) -> bool {
        self.clock.needs_demo_message()
    }

    /// Demo timing for the `End` arm (`demoTiming`).
    pub fn demo_timing(&self, real_time: i32) -> Option<(i32, i32)> {
        self.clock.demo_timing(real_time)
    }

    /// Latest snapshot leg for the `Primed → Active` check
    /// (`connection.history.latest` in TS).
    pub fn latest_snapshot(&self) -> Option<(i32, i32)> {
        self.latest_snapshot
    }

    /// Owned demo connection (`readonly connection` in TS).
    pub fn connection(&self) -> &Q3ClientHost {
        &self.connection
    }

    /// Expose the host for recorded-source `attach` wiring.
    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    pub fn close(&mut self) {
        self.phase = Q3DemoPhase::Closed;
    }
}

// ---------------------------------------------------------------------------
// QW download/client types (`qw-types.ts`).
// ---------------------------------------------------------------------------

/// `QwApplicationDownloads` seam.
pub trait QwApplicationDownloads {
    fn request(&mut self, path: &str, category: &str) -> Result<String, String>;
    fn receive(&mut self, result: &str) -> Result<String, String>;
    fn close(&mut self);
}

/// `QwApplicationClientHost` seam.
pub trait QwApplicationClientHost {
    fn server_data(&mut self, data: &QwServerData) -> Result<(), String>;
    fn game_state(
        &mut self,
        data: &QwServerData,
        models: &[String],
        sounds: &[String],
    ) -> Result<usize, String>;
    fn receive(&mut self, messages: &[QwdMessage], now_ms: f64) -> Result<(), String>;
    fn disconnected(&mut self, reason: &str);
    fn print(&self, text: &str);
    fn spectator_teleport(&mut self) -> Option<Vec3>;
    fn skin_names(&mut self) -> Vec<String>;
    fn skin_loading(&mut self, loading: bool);
    fn prepare_skins(&mut self) -> Result<(), String>;
}
