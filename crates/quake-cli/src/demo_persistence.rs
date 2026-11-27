// SPDX-License-Identifier: GPL-2.0-or-later
//! Authentic Quake demo recording/playback (`.dem`, `.qwd`, `.mvd`, `.dm2`,
//! `.dm_68`, `.quni`), `DemoSessionController` (`record`/`stop`/`playdemo`/
//! `timedemo`), cinematics playback (`.roq`/`.cin`), and full save/load
//! persistence containers:
//! - Classic Quake I v5/v6 `.sav` (`WinQuake/host_cmd.c` via `quake-persistence::q1_save`)
//! - Quake II multi-map hub unit saves (`Q2SaveStore`: `save/current/`, `.ssv`,
//!   per-map `.sav`/`.sv2`, `map$spawnpoint`, `*map` unit wipe, `& 0xff`
//!   `crosslevel_flags`, `SV_CopySaveGame`)
//! - KEX Quake II Rerelease JSON / `.pak.gz` save archives (`kex_q2_save`)
//! - Unified superset world-state saves (`save_envelope` / `write_save_image`)
//! - Add-on/mod registry (`addons.json`) and Q3 Arena progression (`arena_profile.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use quake_contracts::math::Vec3;
use quake_formats::cin::CinSamples;
use quake_formats::cin_playback::{CinPlayback, CinPlaybackState};
use quake_formats::roq_playback::{PlaybackState as RoqPlaybackState, PlaybackTick, RoqPlayback};
use quake_network::coord::{MessageReader, SizeBuf};
use quake_network::demo_playback::mvd_magic_bytes;
use quake_network::mvd::{
    read_delta_mvd_playerstate, read_mvd_cmd, read_mvd_header, write_delta_mvd_playerstate,
    write_mvd_cmd, write_mvd_players_end, PlayerState as MvdPlayerState, MVD_FRAME_NODELTA,
    MVD_SERVERDATA, PROTOCOL_MVD, PROTOCOL_MVD_DEFAULT,
};
use quake_network::q1_constants::{
    SVC_CLIENTDATA, SVC_SERVERINFO, SVC_SETANGLE, SVC_TIME, U_ANGLE1, U_ANGLE2, U_ANGLE3,
    U_COLORMAP, U_EFFECTS, U_FRAME, U_LONGENTITY, U_MODEL, U_MOREBITS, U_ORIGIN1, U_SIGNAL, U_SKIN,
};
use quake_network::q1_demo::{
    write_net_quake_demo_header, write_net_quake_demo_record, write_quake_world_demo_record,
    NetQuakeDemoReader, NetQuakeDemoRecord, QuakeWorldDemoPlayback, QuakeWorldDemoReader,
    QuakeWorldDemoRecord, QwDemoCommand,
};
use quake_network::q1_nq15::write_clientdata_nq15;
use quake_network::q1_nq15_writers::write_nq15_entity_update;
use quake_network::q1_wide_clientdata::WideClientdata;
use quake_network::q1_wire::EntityState as Q1EntityState;
use quake_network::q2_demo::{finish_q2_demo, read_q2_demo, write_q2_demo_record};
use quake_network::q2_vanilla::{
    read_frame_header, read_frame_playerstate, read_server_data, write_frame, write_server_data,
    Q2FrameWriteParams, Q2PlayerState, Q2ServerDataParams, Q2_SVC_FRAME, Q2_SVC_SERVERDATA,
};
use quake_network::q3_demo::{
    encode_demo, DemoMessage, DemoReader as Q3DemoReader, DemoStep as Q3DemoStep,
};
use quake_network::q3_server_message::{
    decode_server_message, encode_server_message, Gamestate, GamestateEntry, ServerMessageContext,
    ServerOperation, SnapshotValidity,
};
use quake_network::q3_snapshot::Snapshot as Q3Snapshot;
use quake_network::q3_state::{PlayerState as Q3PlayerState, Product as Q3Product};
use quake_network::qw_recording::{QuakeWorldRecordingState, SeedMessage};
use quake_network::qw_replay::{
    split_quake_world_command, CommandReplay, MoveBundle, QwUserCommand,
};
use quake_network::qw_writer::{
    write_server_info as write_qw_server_info, write_set_angle as write_qw_set_angle,
    write_stat as write_qw_stat,
};
use quake_network::unified_snapshot_codec::{
    EntityEra, ReplayStreamReader, ReplayStreamWriter, UnifiedEntity, UnifiedSnapshot,
};
use quake_persistence::kex_q2_save::{
    decode_kex_q2_server_save, pack_kex_q2_save_archive, parse_kex_q2_save_archive,
    KexQ2SaveArchive, KexQ2SaveInfo,
};
use quake_persistence::q1_save::{
    decode_q1_save, encode_q1_save, Q1SaveData, Q1SaveFormat, QcTextPair,
};
use quake_persistence::q2_containers::{
    classic_portal_bytes, classic_portals_from, decode_q2_classic_level_metadata,
    decode_q2_classic_server, decode_q2_rerelease_level_metadata, encode_q2_classic_level_metadata,
    encode_q2_classic_server, encode_q2_rerelease_level_metadata, encode_q2_rerelease_server,
    rerelease_portal_bytes, Q2ClassicServerSave, Q2LevelMetadata, Q2RereleaseServerSave, SavedCvar,
};
use quake_persistence::q2_save_store::{Q2SaveFiles, Q2SaveStore, Q2_CURRENT_SAVE};
use quake_persistence::save_envelope::{
    decode_save_image, encode_save_image, read_save_header, read_save_image_file,
    write_save_image_file, SaveHeader,
};
use quake_persistence::save_image::SaveImage;
use quake_persistence::write::write_save_image;
use serde_json::{json, Value};

/// WinQuake `SAVEGAME_COMMENT_LENGTH` (`WinQuake/host_cmd.c`).
const Q1_SAVEGAME_COMMENT_LENGTH: usize = 39;

/// Supported native Quake and unified superset demo container formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoFormat {
    /// Quake 1 / NetQuake `.dem` (ASCII CD-track line + `[u32 len][f32 angles x3][SVC payload]`).
    Q1Dem,
    /// QuakeWorld `.qwd` (`[f32 seconds][u8 type][command/packet/seq]`).
    QwQwd,
    /// MultiView Demo `.mvd` (`MVD2` header + `MVD_SERVERDATA` + `MVD_FRAME` blocks).
    Q2Mvd,
    /// Quake II `.dm2` (`[u32 len][SVC payload]` blocks terminated by `-1i32`).
    Q2Dm2,
    /// Quake III Arena `.dm_68` (`[i32 seq][i32 len][Huffman MSG]` blocks terminated by `-1/-1`).
    Q3Dm68,
    /// Unified superset mixed-era replay stream `.quni` (`QUNI` full/delta snapshots).
    UnifiedQuni,
}

impl DemoFormat {
    /// Infer demo format from a filename or extension (case-insensitive).
    pub fn from_extension(ext_or_path: &str) -> Option<Self> {
        let lower = ext_or_path.to_ascii_lowercase();
        let ext = lower.rsplit('.').next().unwrap_or(&lower);
        match ext {
            "dem" => Some(Self::Q1Dem),
            "qwd" => Some(Self::QwQwd),
            "mvd" => Some(Self::Q2Mvd),
            "dm2" => Some(Self::Q2Dm2),
            "dm_68" | "dm68" => Some(Self::Q3Dm68),
            "quni" => Some(Self::UnifiedQuni),
            _ => None,
        }
    }

    /// Canonical file extension (without leading dot).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Q1Dem => "dem",
            Self::QwQwd => "qwd",
            Self::Q2Mvd => "mvd",
            Self::Q2Dm2 => "dm2",
            Self::Q3Dm68 => "dm_68",
            Self::UnifiedQuni => "quni",
        }
    }
}

/// Camera & player state sample projected onto native protocol SVC/MSG frames
/// (never written with any synthetic magic header).
#[derive(Clone, Debug, PartialEq)]
pub struct DemoKeyframe {
    pub time_secs: f32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub weapon_slot: u8,
    pub health: i16,
    pub armor: i16,
    pub map_name: String,
}

/// One decoded block from a `.dem`, `.qwd`, `.mvd`, `.dm2`, `.dm_68`, or `.quni` demo stream.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoFrame {
    pub sequence: i32,
    pub view_angles: [f32; 3],
    pub payload: Vec<u8>,
    pub keyframe: Option<DemoKeyframe>,
}

/// Records authentic `.dem`, `.qwd`, `.mvd`, `.dm2`, `.dm_68`, and `.quni` demo streams.
#[derive(Clone, Debug)]
pub struct DemoRecorder {
    format: DemoFormat,
    cd_track: i32,
    next_sequence: i32,
    frames: Vec<DemoFrame>,
    qw_state: QuakeWorldRecordingState,
    last_q2_ps: Q2PlayerState,
}

impl DemoRecorder {
    /// Start a new demo recorder for `format` (with optional Q1 CD track, usually `-1` or `0`).
    pub fn new(format: DemoFormat, cd_track: i32) -> Self {
        Self {
            format,
            cd_track,
            next_sequence: 1,
            frames: Vec::new(),
            qw_state: QuakeWorldRecordingState::new(),
            last_q2_ps: Q2PlayerState::default(),
        }
    }

    /// Demo container format.
    pub fn format(&self) -> DemoFormat {
        self.format
    }

    /// Number of recorded blocks so far.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Record a raw protocol block with view angles (stored in `.dem` headers).
    pub fn record_block(&mut self, view_angles: [f32; 3], payload: &[u8]) {
        let seq = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.frames.push(DemoFrame {
            sequence: seq,
            view_angles,
            payload: payload.to_vec(),
            keyframe: None,
        });
    }

    /// Record a camera & player state snapshot encoded strictly in the target
    /// format's authentic native protocol binary stream (`q1_nq15`, `qw_writer`,
    /// `mvd`, `q2_vanilla`, `q3_server_message`, or `unified_snapshot_codec`).
    pub fn record_keyframe(&mut self, keyframe: &DemoKeyframe) {
        let seq = self.next_sequence;
        let is_first = self.frames.is_empty();
        self.next_sequence = self.next_sequence.saturating_add(1);
        let payload = match self.format {
            DemoFormat::Q1Dem => encode_q1_native_demo_block(keyframe, is_first),
            DemoFormat::QwQwd => {
                let bytes = encode_qw_native_demo_packet(keyframe, is_first);
                let _ = self.qw_state.observe(
                    "set-angle",
                    0,
                    SeedMessage {
                        kind: "set-angle",
                        payload: bytes.clone(),
                    },
                );
                bytes
            }
            DemoFormat::Q2Mvd => encode_mvd_frame_payload(keyframe),
            DemoFormat::Q2Dm2 => {
                let (bytes, next_ps) =
                    encode_q2_native_demo_block(keyframe, seq, is_first, &self.last_q2_ps);
                self.last_q2_ps = next_ps;
                bytes
            }
            DemoFormat::Q3Dm68 => encode_q3_native_demo_block(keyframe, seq, is_first),
            DemoFormat::UnifiedQuni => Vec::new(),
        };
        self.frames.push(DemoFrame {
            sequence: seq,
            view_angles: keyframe.angles,
            payload,
            keyframe: Some(keyframe.clone()),
        });
    }

    /// Serialize the recorded demo into its exact native wire/file byte format.
    pub fn finish_bytes(&self) -> Result<Vec<u8>, String> {
        match self.format {
            DemoFormat::Q1Dem => {
                let mut out = write_net_quake_demo_header(self.cd_track as i64);
                for frame in &self.frames {
                    let rec = NetQuakeDemoRecord {
                        view_angles: [
                            frame.view_angles[0] as f64,
                            frame.view_angles[1] as f64,
                            frame.view_angles[2] as f64,
                        ],
                        message: frame.payload.clone(),
                    };
                    out.extend_from_slice(&write_net_quake_demo_record(&rec));
                }
                Ok(out)
            }
            DemoFormat::QwQwd => {
                let mut out = Vec::new();
                for (idx, frame) in self.frames.iter().enumerate() {
                    let seconds = frame
                        .keyframe
                        .as_ref()
                        .map(|k| k.time_secs as f64)
                        .unwrap_or(idx as f64 / 20.0);
                    if let Some(kf) = &frame.keyframe {
                        let cmd_rec = QuakeWorldDemoRecord::Command {
                            seconds,
                            command: QwDemoCommand {
                                milliseconds: 50,
                                angles: [
                                    kf.angles[0] as f64,
                                    kf.angles[1] as f64,
                                    kf.angles[2] as f64,
                                ],
                                forward_move: (kf.origin[0].clamp(-32767.0, 32767.0)) as i16,
                                side_move: (kf.origin[1].clamp(-32767.0, 32767.0)) as i16,
                                up_move: (kf.origin[2].clamp(-32767.0, 32767.0)) as i16,
                                buttons: 0,
                                impulse: kf.weapon_slot,
                            },
                            view_angles: [
                                kf.angles[0] as f64,
                                kf.angles[1] as f64,
                                kf.angles[2] as f64,
                            ],
                        };
                        out.extend_from_slice(&write_quake_world_demo_record(&cmd_rec));
                    }
                    let pkt_rec = QuakeWorldDemoRecord::Packet {
                        seconds,
                        message: frame.payload.clone(),
                    };
                    out.extend_from_slice(&write_quake_world_demo_record(&pkt_rec));
                }
                Ok(out)
            }
            DemoFormat::Q2Mvd => {
                let mut out = Vec::new();
                out.extend_from_slice(&mvd_magic_bytes());
                let map_name = self
                    .frames
                    .first()
                    .and_then(|f| f.keyframe.as_ref())
                    .map(|k| k.map_name.as_str())
                    .unwrap_or("base1");
                let header = encode_mvd_header_block(map_name);
                out.extend_from_slice(&(header.len() as u16).to_le_bytes());
                out.extend_from_slice(&header);
                for frame in &self.frames {
                    let body = &frame.payload;
                    let chunk_len = body.len().min(u16::MAX as usize) as u16;
                    out.extend_from_slice(&chunk_len.to_le_bytes());
                    out.extend_from_slice(&body[..chunk_len as usize]);
                }
                out.extend_from_slice(&0u16.to_le_bytes());
                Ok(out)
            }
            DemoFormat::Q2Dm2 => {
                let mut out = Vec::new();
                for frame in &self.frames {
                    out.extend_from_slice(&write_q2_demo_record(&frame.payload));
                }
                out.extend_from_slice(&finish_q2_demo());
                Ok(out)
            }
            DemoFormat::Q3Dm68 => {
                let messages: Vec<DemoMessage> = self
                    .frames
                    .iter()
                    .map(|frame| DemoMessage {
                        sequence: frame.sequence,
                        payload: frame.payload.clone(),
                    })
                    .collect();
                encode_demo(&messages)
            }
            DemoFormat::UnifiedQuni => {
                let mut writer = ReplayStreamWriter::new();
                let mut prev: Option<UnifiedSnapshot> = None;
                for (idx, frame) in self.frames.iter().enumerate() {
                    let kf = frame.keyframe.as_ref();
                    let time_ms = kf
                        .map(|k| (k.time_secs.max(0.0) * 1000.0).round() as u64)
                        .unwrap_or((idx as u64) * 50);
                    let mut ent = UnifiedEntity::zero(1, EntityEra::Q3);
                    if let Some(k) = kf {
                        ent.origin = k.origin;
                        ent.angles = k.angles;
                        ent.model_index = k.weapon_slot as u32;
                        ent.solid = k.health.max(0) as u32;
                        ent.effects = k.armor.max(0) as u32;
                    } else {
                        ent.angles = frame.view_angles;
                    }
                    let snap = UnifiedSnapshot {
                        sequence: frame.sequence.max(1) as u32,
                        timestamp_ms: time_ms,
                        entities: vec![ent],
                    };
                    if let Some(base) = &prev {
                        writer
                            .write_delta(base, &snap)
                            .map_err(|err| err.to_string())?;
                    } else {
                        writer.write_full(&snap).map_err(|err| err.to_string())?;
                    }
                    prev = Some(snap);
                }
                Ok(writer.into_bytes())
            }
        }
    }

    /// Atomically persist the finalized demo to `path`.
    pub fn write_to_file(&self, path: &Path) -> Result<(), String> {
        let bytes = self.finish_bytes()?;
        atomic_write_bytes(path, &bytes)
    }
}

/// Plays back recorded `.dem`, `.qwd`, `.mvd`, `.dm2`, `.dm_68`, and `.quni` demos.
#[derive(Clone, Debug)]
pub struct DemoPlayer {
    format: DemoFormat,
    cd_track: i32,
    frames: Vec<DemoFrame>,
    cursor: usize,
    elapsed_secs: f32,
    frame_interval_secs: f32,
    finished: bool,
}

impl DemoPlayer {
    /// Decode a demo from raw bytes using `format`.
    pub fn from_bytes(format: DemoFormat, bytes: &[u8]) -> Result<Self, String> {
        let mut cd_track = -1;
        let mut frames = Vec::new();
        match format {
            DemoFormat::Q1Dem => {
                let mut reader = NetQuakeDemoReader::new(bytes, 65536)?;
                cd_track = reader.forced_track as i32;
                let mut seq = 1i32;
                let mut current_map = String::new();
                while let Some(rec) = reader.next()? {
                    let view_angles = [
                        rec.view_angles[0] as f32,
                        rec.view_angles[1] as f32,
                        rec.view_angles[2] as f32,
                    ];
                    let keyframe =
                        decode_q1_native_demo_block(&rec.message, view_angles, &mut current_map);
                    frames.push(DemoFrame {
                        sequence: seq,
                        view_angles,
                        payload: rec.message,
                        keyframe,
                    });
                    seq = seq.saturating_add(1);
                }
            }
            DemoFormat::QwQwd => {
                let reader = QuakeWorldDemoReader::new(bytes, 65536);
                let mut playback = QuakeWorldDemoPlayback::new(reader)?;
                let mut cmd_replay = CommandReplay::new();
                let mut seq = 1i32;
                let mut current_map = String::new();
                let mut pending_cmd: Option<([f32; 3], [f32; 3], u8)> = None;
                let records = playback.drain(f64::INFINITY, true)?;
                for rec in records {
                    match rec {
                        QuakeWorldDemoRecord::Command {
                            command,
                            view_angles,
                            ..
                        } => {
                            let qw_cmd = QwUserCommand {
                                milliseconds: command.milliseconds as i64,
                                angles: (command.angles[0], command.angles[1], command.angles[2]),
                                buttons: command.buttons as i64,
                                forward_move: command.forward_move as f64,
                                side_move: command.side_move as f64,
                                up_move: command.up_move as f64,
                                impulse: command.impulse as i64,
                                weapon: command.impulse as i64,
                            };
                            let mut replayed_angles = [
                                view_angles[0] as f32,
                                view_angles[1] as f32,
                                view_angles[2] as f32,
                            ];
                            let bundle = MoveBundle {
                                oldest: qw_cmd.clone(),
                                previous: qw_cmd.clone(),
                                current: qw_cmd,
                            };
                            cmd_replay.run(&bundle, 0, false, &mut |applied| {
                                split_quake_world_command(applied, &mut |part| {
                                    replayed_angles = [
                                        part.angles.0 as f32,
                                        part.angles.1 as f32,
                                        part.angles.2 as f32,
                                    ];
                                });
                            });
                            pending_cmd = Some((
                                [
                                    command.forward_move as f32,
                                    command.side_move as f32,
                                    command.up_move as f32,
                                ],
                                replayed_angles,
                                command.impulse,
                            ));
                        }
                        QuakeWorldDemoRecord::Packet { seconds, message } => {
                            let (origin, angles, weapon_slot) =
                                pending_cmd.take().unwrap_or(([0.0; 3], [0.0; 3], 1));
                            let kf = decode_qw_native_demo_packet(
                                &message,
                                seconds as f32,
                                origin,
                                angles,
                                weapon_slot,
                                &mut current_map,
                            );
                            let view_angles = kf.as_ref().map(|k| k.angles).unwrap_or(angles);
                            frames.push(DemoFrame {
                                sequence: seq,
                                view_angles,
                                payload: message,
                                keyframe: kf,
                            });
                            seq = seq.saturating_add(1);
                        }
                        QuakeWorldDemoRecord::Sequences { .. } => {}
                    }
                }
            }
            DemoFormat::Q2Mvd => {
                if bytes.len() < 6 || bytes[..4] != mvd_magic_bytes() {
                    return Err("Invalid MVD magic header".to_string());
                }
                let mut offset = 4usize;
                let mut seq = 1i32;
                let mut map_name = String::new();
                while offset + 2 <= bytes.len() {
                    let len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
                    offset += 2;
                    if len == 0 {
                        break;
                    }
                    if offset + len > bytes.len() {
                        return Err("Truncated MVD block".to_string());
                    }
                    let block = &bytes[offset..offset + len];
                    offset += len;
                    if map_name.is_empty() {
                        if let Ok(hdr) = read_mvd_header(block) {
                            map_name = hdr.level_name;
                            continue;
                        }
                    }
                    let kf = decode_mvd_frame_payload(block, (seq - 1) as f32 * 0.1, &map_name);
                    let view_angles = kf.as_ref().map(|k| k.angles).unwrap_or([0.0; 3]);
                    frames.push(DemoFrame {
                        sequence: seq,
                        view_angles,
                        payload: block.to_vec(),
                        keyframe: kf,
                    });
                    seq = seq.saturating_add(1);
                }
            }
            DemoFormat::Q2Dm2 => {
                let records = read_q2_demo(bytes)?;
                let mut current_map = String::new();
                let mut prev_ps = Q2PlayerState::default();
                for (idx, rec) in records.into_iter().enumerate() {
                    let kf = decode_q2_native_demo_block(
                        &rec.bytes,
                        idx as f32 * 0.1,
                        &mut current_map,
                        &mut prev_ps,
                    );
                    let view_angles = kf.as_ref().map(|k| k.angles).unwrap_or([0.0; 3]);
                    frames.push(DemoFrame {
                        sequence: (idx + 1) as i32,
                        view_angles,
                        payload: rec.bytes,
                        keyframe: kf,
                    });
                }
            }
            DemoFormat::Q3Dm68 => {
                let mut reader = Q3DemoReader::new(bytes);
                let mut current_map = String::new();
                loop {
                    let step = reader.next(&mut |_| {})?;
                    match step {
                        Q3DemoStep::Message(msg) => {
                            let kf = decode_q3_native_demo_block(
                                &msg.payload,
                                msg.sequence,
                                &mut current_map,
                            );
                            let view_angles = kf.as_ref().map(|k| k.angles).unwrap_or([0.0; 3]);
                            frames.push(DemoFrame {
                                sequence: msg.sequence,
                                view_angles,
                                payload: msg.payload,
                                keyframe: kf,
                            });
                        }
                        Q3DemoStep::End(_, _) => break,
                    }
                }
            }
            DemoFormat::UnifiedQuni => {
                let reader = ReplayStreamReader::new(bytes).map_err(|err| err.to_string())?;
                for snap_res in reader.into_snapshots() {
                    let snap = snap_res.map_err(|err| err.to_string())?;
                    let ent = snap.entities.first();
                    let kf = ent.map(|e| DemoKeyframe {
                        time_secs: snap.timestamp_ms as f32 / 1000.0,
                        origin: e.origin,
                        angles: e.angles,
                        weapon_slot: e.model_index as u8,
                        health: e.solid as i16,
                        armor: e.effects as i16,
                        map_name: "unified".to_string(),
                    });
                    let view_angles = kf.as_ref().map(|k| k.angles).unwrap_or([0.0; 3]);
                    frames.push(DemoFrame {
                        sequence: snap.sequence as i32,
                        view_angles,
                        payload: Vec::new(),
                        keyframe: kf,
                    });
                }
            }
        }
        let frame_interval_secs = match format {
            DemoFormat::Q1Dem
            | DemoFormat::QwQwd
            | DemoFormat::Q3Dm68
            | DemoFormat::UnifiedQuni => 1.0 / 20.0,
            DemoFormat::Q2Dm2 | DemoFormat::Q2Mvd => 1.0 / 10.0,
        };
        let finished = frames.is_empty();
        Ok(Self {
            format,
            cd_track,
            frames,
            cursor: 0,
            elapsed_secs: 0.0,
            frame_interval_secs,
            finished,
        })
    }

    /// Load and decode a demo file from disk, inferring format from extension.
    pub fn load(path: &Path) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("Demo path {} has no extension", path.display()))?;
        let format = DemoFormat::from_extension(ext)
            .ok_or_else(|| format!("Unsupported demo extension .{ext}"))?;
        let bytes = fs::read(path)
            .map_err(|err| format!("Failed to read demo {}: {err}", path.display()))?;
        Self::from_bytes(format, &bytes)
    }

    pub fn format(&self) -> DemoFormat {
        self.format
    }

    pub fn cd_track(&self) -> i32 {
        self.cd_track
    }

    pub fn frames(&self) -> &[DemoFrame] {
        &self.frames
    }

    pub fn current_index(&self) -> usize {
        self.cursor
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.elapsed_secs
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Rewind playback to the start.
    pub fn rewind(&mut self) {
        self.cursor = 0;
        self.elapsed_secs = 0.0;
        self.finished = self.frames.is_empty();
    }

    /// Advance demo playback by `dt_secs` and return the active frame, if any.
    pub fn advance(&mut self, dt_secs: f32) -> Option<&DemoFrame> {
        if self.frames.is_empty() {
            self.finished = true;
            return None;
        }
        if dt_secs.is_finite() && dt_secs > 0.0 {
            self.elapsed_secs += dt_secs;
        }
        let has_timestamps = self.frames.iter().any(|f| f.keyframe.is_some());
        if has_timestamps {
            while self.cursor + 1 < self.frames.len() {
                let next_time = self.frames[self.cursor + 1]
                    .keyframe
                    .as_ref()
                    .map(|k| k.time_secs)
                    .unwrap_or((self.cursor + 1) as f32 * self.frame_interval_secs);
                if self.elapsed_secs >= next_time {
                    self.cursor += 1;
                } else {
                    break;
                }
            }
            let last_time = self
                .frames
                .last()
                .and_then(|f| f.keyframe.as_ref().map(|k| k.time_secs))
                .unwrap_or(self.frames.len().saturating_sub(1) as f32 * self.frame_interval_secs);
            if self.cursor + 1 >= self.frames.len() && self.elapsed_secs >= last_time {
                self.finished = true;
            }
        } else {
            let idx = (self.elapsed_secs / self.frame_interval_secs).floor() as usize;
            if idx >= self.frames.len() {
                self.cursor = self.frames.len() - 1;
                self.finished = true;
            } else {
                self.cursor = idx;
            }
        }
        self.frames.get(self.cursor)
    }

    /// Step one frame unconditionally (used by `timedemo`).
    pub fn step_one_frame(&mut self) -> Option<&DemoFrame> {
        if self.frames.is_empty() || self.finished {
            self.finished = true;
            return None;
        }
        let idx = self.cursor;
        if self.cursor + 1 >= self.frames.len() {
            self.finished = true;
        } else {
            self.cursor += 1;
        }
        self.frames.get(idx)
    }

    /// Sample the current (interpolated) camera/player keyframe at `elapsed_secs`.
    pub fn sample_camera(&self) -> Option<DemoKeyframe> {
        let current = self.frames.get(self.cursor)?;
        let Some(cur_kf) = current.keyframe.as_ref() else {
            return Some(DemoKeyframe {
                time_secs: self.elapsed_secs,
                origin: [0.0; 3],
                angles: current.view_angles,
                weapon_slot: 1,
                health: 100,
                armor: 0,
                map_name: String::new(),
            });
        };
        if let Some(next_kf) = self
            .frames
            .get(self.cursor + 1)
            .and_then(|f| f.keyframe.as_ref())
        {
            let span = next_kf.time_secs - cur_kf.time_secs;
            if span > 1e-5 {
                let t = ((self.elapsed_secs - cur_kf.time_secs) / span).clamp(0.0, 1.0);
                let lerp = |a: f32, b: f32| a + (b - a) * t;
                return Some(DemoKeyframe {
                    time_secs: self.elapsed_secs,
                    origin: [
                        lerp(cur_kf.origin[0], next_kf.origin[0]),
                        lerp(cur_kf.origin[1], next_kf.origin[1]),
                        lerp(cur_kf.origin[2], next_kf.origin[2]),
                    ],
                    angles: [
                        lerp(cur_kf.angles[0], next_kf.angles[0]),
                        lerp_angle_deg(cur_kf.angles[1], next_kf.angles[1], t),
                        lerp(cur_kf.angles[2], next_kf.angles[2]),
                    ],
                    weapon_slot: cur_kf.weapon_slot,
                    health: cur_kf.health,
                    armor: cur_kf.armor,
                    map_name: cur_kf.map_name.clone(),
                });
            }
        }
        Some(cur_kf.clone())
    }
}

fn lerp_angle_deg(a: f32, b: f32, t: f32) -> f32 {
    let mut delta = (b - a) % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    a + delta * t
}

// ============================================================================
// Native Protocol Demo Block Encoders / Decoders (ZERO synthetic magic!)
// ============================================================================

fn encode_q1_native_demo_block(kf: &DemoKeyframe, include_serverinfo: bool) -> Vec<u8> {
    let mut buf = SizeBuf::new(1024);
    if include_serverinfo {
        buf.write_byte(SVC_SERVERINFO as u8);
        buf.write_long(15); // PROTOCOL_NETQUAKE
        buf.write_byte(1); // maxclients
        buf.write_byte(0); // gametype
        buf.write_string(Some(&kf.map_name));
        buf.write_string(Some(&kf.map_name)); // model_precache[1]
        buf.write_byte(0); // end model precache
        buf.write_byte(0); // end sound precache
    }
    buf.write_byte(SVC_TIME as u8);
    buf.write_float(kf.time_secs);

    let cd = WideClientdata {
        viewheight: 22,
        idealpitch: 0,
        punchangle: [0; 3],
        velocity: [0; 3],
        items: 0,
        onground: true,
        inwater: false,
        weaponframe: 0,
        armorvalue: kf.armor.clamp(0, 255) as i32,
        weaponmodelindex: kf.weapon_slot as i32,
        health: kf.health as i32,
        currentammo: 0,
        ammo_shells: 0,
        ammo_nails: 0,
        ammo_rockets: 0,
        ammo_cells: 0,
        weapon: kf.weapon_slot as i32,
        alpha: 0,
        standard_quake: true,
    };
    write_clientdata_nq15(&mut buf, &cd);

    buf.write_byte(SVC_SETANGLE as u8);
    buf.write_angle(kf.angles[0]);
    buf.write_angle(kf.angles[1]);
    buf.write_angle(kf.angles[2]);

    let baseline = Q1EntityState::default();
    write_nq15_entity_update(
        &mut buf,
        1,
        [
            kf.origin[0] as f64,
            kf.origin[1] as f64,
            kf.origin[2] as f64,
        ],
        [
            kf.angles[0] as f64,
            kf.angles[1] as f64,
            kf.angles[2] as f64,
        ],
        kf.weapon_slot as i32,
        0,
        0,
        0,
        0,
        false,
        &baseline,
    );
    buf.data[..buf.offset].to_vec()
}

fn decode_q1_native_demo_block(
    bytes: &[u8],
    header_angles: [f32; 3],
    current_map: &mut String,
) -> Option<DemoKeyframe> {
    let mut reader = MessageReader::new(bytes);
    let mut time_secs = 0.0f32;
    let mut origin = [0.0f32; 3];
    let mut angles = header_angles;
    let mut health = 100i16;
    let mut armor = 0i16;
    let mut weapon_slot = 1u8;
    let mut parsed_any = false;

    while reader.offset < bytes.len() && !reader.badread {
        let cmd = reader.byte() as i32;
        if (cmd & U_SIGNAL) != 0 {
            let mut bits = cmd & 0x7f;
            if (bits & U_MOREBITS) != 0 {
                bits |= (reader.byte() as i32) << 8;
            }
            let _ent = if (bits & U_LONGENTITY) != 0 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
            if (bits & U_MODEL) != 0 {
                weapon_slot = reader.byte();
            }
            if (bits & U_FRAME) != 0 {
                let _ = reader.byte();
            }
            if (bits & U_COLORMAP) != 0 {
                let _ = reader.byte();
            }
            if (bits & U_SKIN) != 0 {
                let _ = reader.byte();
            }
            if (bits & U_EFFECTS) != 0 {
                let _ = reader.byte();
            }
            if (bits & U_ORIGIN1) != 0 {
                origin[0] = reader.coord();
            }
            if (bits & U_ANGLE1) != 0 {
                let _ = reader.angle();
            }
            if (bits & (U_ORIGIN1 * 2)) != 0 {
                origin[1] = reader.coord();
            }
            if (bits & U_ANGLE2) != 0 {
                let _ = reader.angle();
            }
            if (bits & (U_ORIGIN1 * 4)) != 0 {
                origin[2] = reader.coord();
            }
            if (bits & U_ANGLE3) != 0 {
                let _ = reader.angle();
            }
            parsed_any = true;
            continue;
        }
        match cmd {
            SVC_SERVERINFO => {
                let _proto = reader.long();
                let _maxclients = reader.byte();
                let _gametype = reader.byte();
                let level_msg = reader.string(256);
                let first_model = reader.string(256);
                if !first_model.is_empty() {
                    *current_map = first_model;
                } else if !level_msg.is_empty() {
                    *current_map = level_msg;
                }
                while !reader.string(256).is_empty() && !reader.badread {}
                while !reader.string(256).is_empty() && !reader.badread {}
                parsed_any = true;
            }
            SVC_TIME => {
                time_secs = reader.float();
                parsed_any = true;
            }
            SVC_SETANGLE => {
                let p = reader.angle();
                let y = reader.angle();
                let r = reader.angle();
                if header_angles == [0.0; 3] {
                    angles = [p, y, r];
                }
                parsed_any = true;
            }
            SVC_CLIENTDATA => {
                let bits = reader.short() as u16 as i32;
                if (bits & (1 << 0)) != 0 {
                    let _ = reader.byte();
                }
                if (bits & (1 << 1)) != 0 {
                    let _ = reader.byte();
                }
                for i in 0..3 {
                    if (bits & (1 << (2 + i))) != 0 {
                        let _ = reader.byte();
                    }
                    if (bits & (1 << (5 + i))) != 0 {
                        let _ = reader.byte();
                    }
                }
                let _items = reader.long();
                if (bits & (1 << 12)) != 0 {
                    let _ = reader.byte();
                }
                if (bits & (1 << 13)) != 0 {
                    armor = reader.byte() as i16;
                }
                if (bits & (1 << 14)) != 0 {
                    weapon_slot = reader.byte();
                }
                health = reader.short();
                let _curammo = reader.byte();
                let _shells = reader.byte();
                let _nails = reader.byte();
                let _rockets = reader.byte();
                let _cells = reader.byte();
                let w = reader.byte();
                if w > 0 {
                    weapon_slot = w;
                }
                parsed_any = true;
            }
            _ => break,
        }
    }

    parsed_any.then(|| DemoKeyframe {
        time_secs,
        origin,
        angles,
        weapon_slot,
        health,
        armor,
        map_name: current_map.clone(),
    })
}

fn encode_qw_native_demo_packet(kf: &DemoKeyframe, include_serverinfo: bool) -> Vec<u8> {
    let mut buf = SizeBuf::new(512);
    if include_serverinfo && !kf.map_name.is_empty() {
        write_qw_server_info(&mut buf, "map", &kf.map_name);
    }
    write_qw_stat(&mut buf, 0, kf.health as i32); // STAT_HEALTH
    write_qw_stat(&mut buf, 2, kf.weapon_slot as i32); // STAT_WEAPON
    write_qw_stat(&mut buf, 4, kf.armor as i32); // STAT_ARMOR
    write_qw_set_angle(
        &mut buf,
        [
            kf.angles[0] as f64,
            kf.angles[1] as f64,
            kf.angles[2] as f64,
        ],
        0,
    );
    buf.data[..buf.offset].to_vec()
}

fn decode_qw_native_demo_packet(
    bytes: &[u8],
    time_secs: f32,
    origin: [f32; 3],
    angles: [f32; 3],
    mut weapon_slot: u8,
    current_map: &mut String,
) -> Option<DemoKeyframe> {
    let mut reader = MessageReader::new(bytes);
    let mut health = 100i16;
    let mut armor = 0i16;
    let mut parsed_any = false;
    while reader.offset < bytes.len() && !reader.badread {
        match reader.byte() {
            3 => {
                // svc_updatestat (byte index, byte value)
                let idx = reader.byte();
                let val = reader.byte() as i32;
                match idx {
                    0 => health = val as i16,
                    2 => weapon_slot = val as u8,
                    4 => armor = val as i16,
                    _ => {}
                }
                parsed_any = true;
            }
            38 => {
                // svc_updatestatlong (byte index, long value) — QW/client/protocol.h
                let idx = reader.byte();
                let val = reader.long();
                match idx {
                    0 => health = val as i16,
                    2 => weapon_slot = val as u8,
                    4 => armor = val as i16,
                    _ => {}
                }
                parsed_any = true;
            }
            10 => {
                // svc_setangle
                let _p = reader.angle();
                let _y = reader.angle();
                let _r = reader.angle();
                parsed_any = true;
            }
            52 => {
                // svc_serverinfo (key, value) — QW/client/protocol.h
                let key = reader.string(256);
                let val = reader.string(256);
                if key == "map" && !val.is_empty() {
                    *current_map = val;
                }
                parsed_any = true;
            }
            _ => break,
        }
    }
    parsed_any.then(|| DemoKeyframe {
        time_secs,
        origin,
        angles,
        weapon_slot,
        health,
        armor,
        map_name: current_map.clone(),
    })
}

fn encode_mvd_header_block(map_name: &str) -> Vec<u8> {
    let mut buf = SizeBuf::new(512);
    write_mvd_cmd(&mut buf, MVD_SERVERDATA, 0);
    buf.write_long(PROTOCOL_MVD as i32);
    buf.write_short(PROTOCOL_MVD_DEFAULT as i16);
    buf.write_long(1); // server_count
    buf.write_string(Some("baseq2")); // game_dir
    buf.write_short(0); // dummy client
                        // Configstring 0: level name; Configstring 30: maxclients
    buf.write_short(0);
    buf.write_string(Some(map_name));
    buf.write_short(30);
    buf.write_string(Some("16"));
    buf.write_short(2080); // max_config_strings sentinel
    buf.data[..buf.offset].to_vec()
}

fn encode_mvd_frame_payload(kf: &DemoKeyframe) -> Vec<u8> {
    let mut buf = SizeBuf::new(512);
    write_mvd_cmd(&mut buf, MVD_FRAME_NODELTA, 0);
    let mut ps = MvdPlayerState {
        origin: [
            (kf.origin[0] * 8.0).round() as i32,
            (kf.origin[1] * 8.0).round() as i32,
            (kf.origin[2] * 8.0).round() as i32,
        ],
        viewangles: [
            kf.angles[0] as f64,
            kf.angles[1] as f64,
            kf.angles[2] as f64,
        ],
        gunindex: kf.weapon_slot as i32,
        ..Default::default()
    };
    ps.stats[1] = kf.health as i32;
    ps.stats[5] = kf.armor as i32;
    let _ = write_delta_mvd_playerstate(&mut buf, None, Some(&ps), 0, true);
    write_mvd_players_end(&mut buf);
    buf.data[..buf.offset].to_vec()
}

fn decode_mvd_frame_payload(bytes: &[u8], time_secs: f32, map_name: &str) -> Option<DemoKeyframe> {
    let mut reader = MessageReader::new(bytes);
    let (op, _extra) = read_mvd_cmd(&mut reader);
    if op != MVD_FRAME_NODELTA {
        return None;
    }
    let (_num, removed, ps) = read_delta_mvd_playerstate(&mut reader, None);
    if removed {
        return None;
    }
    Some(DemoKeyframe {
        time_secs,
        origin: [
            ps.origin[0] as f32 / 8.0,
            ps.origin[1] as f32 / 8.0,
            ps.origin[2] as f32 / 8.0,
        ],
        angles: [
            ps.viewangles[0] as f32,
            ps.viewangles[1] as f32,
            ps.viewangles[2] as f32,
        ],
        weapon_slot: ps.gunindex.max(0) as u8,
        health: ps.stats[1] as i16,
        armor: ps.stats[5] as i16,
        map_name: map_name.to_string(),
    })
}

fn encode_q2_native_demo_block(
    kf: &DemoKeyframe,
    frame_num: i32,
    include_serverdata: bool,
    prev_ps: &Q2PlayerState,
) -> (Vec<u8>, Q2PlayerState) {
    let mut buf = SizeBuf::new(1024);
    if include_serverdata {
        let params = Q2ServerDataParams {
            servercount: 1,
            attractloop: false,
            gamedir: "baseq2".to_string(),
            clientnum: 0,
            levelname: kf.map_name.clone(),
        };
        write_server_data(&params, &mut buf);
    }
    let mut ps = Q2PlayerState::default();
    ps.pmove.origin = [
        (kf.origin[0] * 8.0).round() as i32,
        (kf.origin[1] * 8.0).round() as i32,
        (kf.origin[2] * 8.0).round() as i32,
    ];
    ps.viewangles = [kf.angles[0], kf.angles[1], kf.angles[2]];
    ps.gunindex = kf.weapon_slot as i32;
    ps.stats[1] = kf.health;
    ps.stats[5] = kf.armor;
    ps.pmove.pm_time = (kf.time_secs.max(0.0) * 10.0).round().min(255.0) as i32;
    let frame_params = Q2FrameWriteParams {
        framenum: frame_num,
        lastframe: if include_serverdata {
            -1
        } else {
            frame_num - 1
        },
        suppress_count: 0,
        areabits: &[],
        ps_from: if include_serverdata {
            None
        } else {
            Some(prev_ps)
        },
        ps_to: &ps,
    };
    let _ = write_frame(&frame_params, &mut |_| {}, &mut buf);
    (buf.data[..buf.offset].to_vec(), ps)
}

fn decode_q2_native_demo_block(
    bytes: &[u8],
    default_time_secs: f32,
    current_map: &mut String,
    prev_ps: &mut Q2PlayerState,
) -> Option<DemoKeyframe> {
    let mut reader = MessageReader::new(bytes);
    let mut parsed_frame = false;
    while reader.offset < bytes.len() && !reader.badread {
        let cmd = reader.byte();
        match cmd {
            Q2_SVC_SERVERDATA => {
                let _protocol = reader.long();
                let data = read_server_data(&mut reader);
                if !data.levelname.is_empty() {
                    *current_map = data.levelname;
                }
            }
            Q2_SVC_FRAME => {
                let mut areabits = [0u8; 32];
                let hdr = read_frame_header(&mut areabits, true, &mut reader);
                let base = if hdr.deltaframe < 0 {
                    Q2PlayerState::default()
                } else {
                    prev_ps.clone()
                };
                let mut next_ps = base.clone();
                if read_frame_playerstate(&base, &mut next_ps, &mut reader).is_ok() {
                    *prev_ps = next_ps;
                    parsed_frame = true;
                }
                break;
            }
            _ => break,
        }
    }
    parsed_frame.then(|| DemoKeyframe {
        time_secs: if prev_ps.pmove.pm_time > 0 {
            prev_ps.pmove.pm_time as f32 / 10.0
        } else {
            default_time_secs
        },
        origin: [
            prev_ps.pmove.origin[0] as f32 / 8.0,
            prev_ps.pmove.origin[1] as f32 / 8.0,
            prev_ps.pmove.origin[2] as f32 / 8.0,
        ],
        angles: [
            prev_ps.viewangles[0],
            prev_ps.viewangles[1],
            prev_ps.viewangles[2],
        ],
        weapon_slot: prev_ps.gunindex.clamp(0, 255) as u8,
        health: prev_ps.stats[1],
        armor: prev_ps.stats[5],
        map_name: current_map.clone(),
    })
}

fn encode_q3_native_demo_block(kf: &DemoKeyframe, seq: i32, include_gamestate: bool) -> Vec<u8> {
    let mut ops = Vec::new();
    if include_gamestate {
        ops.push(ServerOperation::Gamestate(Gamestate {
            command_sequence: 0,
            entries: vec![GamestateEntry::Configstring {
                index: 0,
                value: format!("\\mapname\\{}", kf.map_name),
            }],
            client_number: 0,
            checksum_feed: 0,
        }));
    }
    let mut ps = Q3PlayerState::zero(Q3Product::Baseq3, 0, kf.weapon_slot as i32, 0);
    ps.origin = Vec3 {
        x: kf.origin[0],
        y: kf.origin[1],
        z: kf.origin[2],
    };
    ps.viewangles = Vec3 {
        x: kf.angles[0],
        y: kf.angles[1],
        z: kf.angles[2],
    };
    ps.stats.set(0, kf.health as i32);
    ps.stats.set(4, kf.armor as i32);
    let snap = Q3Snapshot {
        message_number: seq,
        server_time: (kf.time_secs.max(0.0) * 1000.0).round() as i32,
        delta_number: 0,
        flags: 0,
        server_command_number: 0,
        parse_entities_number: 0,
        area_mask: vec![0xff],
        player_state: ps,
        entities: Vec::new(),
    };
    ops.push(ServerOperation::Snapshot {
        validity: SnapshotValidity::Valid,
        snapshot: snap,
    });
    let ctx = ServerMessageContext {
        product: Q3Product::Baseq3,
        message_number: seq,
        reliable_sequence: 0,
        server_command_sequence: 0,
        parse_entities_number: 0,
        baseline: &|_| None,
        history: &|_| None,
    };
    encode_server_message(0, &ops, &ctx).unwrap_or_default()
}

fn decode_q3_native_demo_block(
    bytes: &[u8],
    seq: i32,
    current_map: &mut String,
) -> Option<DemoKeyframe> {
    let ctx = ServerMessageContext {
        product: Q3Product::Baseq3,
        message_number: seq,
        reliable_sequence: 0,
        server_command_sequence: 0,
        parse_entities_number: 0,
        baseline: &|_| None,
        history: &|_| None,
    };
    let decoded = decode_server_message(bytes, &ctx).ok()?;
    let mut snapshot_out = None;
    for op in decoded.operations {
        match op {
            ServerOperation::Gamestate(gs) => {
                for entry in gs.entries {
                    if let GamestateEntry::Configstring { index: 0, value } = entry {
                        if let Some(rest) = value.split("\\mapname\\").nth(1) {
                            let map = rest.split('\\').next().unwrap_or(rest);
                            if !map.is_empty() {
                                *current_map = map.to_string();
                            }
                        }
                    }
                }
            }
            ServerOperation::Snapshot { snapshot, .. } => {
                snapshot_out = Some(DemoKeyframe {
                    time_secs: snapshot.server_time as f32 / 1000.0,
                    origin: [
                        snapshot.player_state.origin.x,
                        snapshot.player_state.origin.y,
                        snapshot.player_state.origin.z,
                    ],
                    angles: [
                        snapshot.player_state.viewangles.x,
                        snapshot.player_state.viewangles.y,
                        snapshot.player_state.viewangles.z,
                    ],
                    weapon_slot: snapshot.player_state.weapon.max(0) as u8,
                    health: snapshot.player_state.stats.get(0) as i16,
                    armor: snapshot.player_state.stats.get(4) as i16,
                    map_name: current_map.clone(),
                });
            }
            _ => {}
        }
    }
    snapshot_out
}

// ============================================================================
// DemoSessionController (`record`, `stop`, `playdemo`, `timedemo`)
// ============================================================================

/// Summary returned after completing a `timedemo <name>` benchmark run.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedemoSummary {
    pub demo_name: String,
    pub format: DemoFormat,
    pub frames: usize,
    pub elapsed_secs: f64,
    pub fps: f64,
}

impl TimedemoSummary {
    /// Classic Quake console format (`N frames X.XXX seconds Y.Y fps`).
    pub fn format_console_line(&self) -> String {
        format!(
            "{} frames {:.3} seconds {:.1} fps",
            self.frames, self.elapsed_secs, self.fps
        )
    }
}

/// Outcome of executing a demo console command on [`DemoSessionController`].
#[derive(Clone, Debug, PartialEq)]
pub enum DemoCommandOutput {
    RecordingStarted {
        path: PathBuf,
        format: DemoFormat,
    },
    RecordingStopped {
        path: PathBuf,
        frames: usize,
    },
    PlaybackStarted {
        path: PathBuf,
        format: DemoFormat,
        frames: usize,
    },
    PlaybackStopped,
    TimedemoComplete(TimedemoSummary),
}

/// Manages active demo recording and playback for console commands
/// `record <name>`, `stop`, `playdemo <name>`, and `timedemo <name>`.
#[derive(Clone, Debug, Default)]
pub struct DemoSessionController {
    recording: Option<(PathBuf, DemoRecorder)>,
    playing: Option<(PathBuf, DemoPlayer, bool)>,
    timedemo_started: Option<Instant>,
    timedemo_frames_rendered: usize,
}

impl DemoSessionController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// Start recording a new demo in `demo_dir` (`record <name>`).
    pub fn start_record(
        &mut self,
        demo_dir: &Path,
        name: &str,
        default_format: DemoFormat,
        cd_track: i32,
    ) -> Result<DemoCommandOutput, String> {
        let clean = sanitize_demo_name(name)?;
        let (path, format) = if let Some(fmt) = DemoFormat::from_extension(&clean) {
            (demo_dir.join(&clean), fmt)
        } else {
            (
                demo_dir.join(format!("{clean}.{}", default_format.extension())),
                default_format,
            )
        };
        self.recording = Some((path.clone(), DemoRecorder::new(format, cd_track)));
        Ok(DemoCommandOutput::RecordingStarted { path, format })
    }

    /// Append a keyframe while recording is active.
    pub fn record_frame(&mut self, keyframe: &DemoKeyframe) {
        if let Some((_, rec)) = self.recording.as_mut() {
            rec.record_keyframe(keyframe);
        }
    }

    /// Stop recording (persisting atomically to disk) or stop active playback (`stop`).
    pub fn stop(&mut self) -> Result<DemoCommandOutput, String> {
        if let Some((path, rec)) = self.recording.take() {
            let frames = rec.frame_count();
            rec.write_to_file(&path)?;
            return Ok(DemoCommandOutput::RecordingStopped { path, frames });
        }
        if self.playing.take().is_some() {
            self.timedemo_started = None;
            self.timedemo_frames_rendered = 0;
            return Ok(DemoCommandOutput::PlaybackStopped);
        }
        Err("Not currently recording or playing a demo".to_string())
    }

    /// Start realtime demo playback (`playdemo <name>`).
    pub fn playdemo(&mut self, demo_dir: &Path, name: &str) -> Result<DemoCommandOutput, String> {
        let path = resolve_demo_path(demo_dir, name)?;
        let player = DemoPlayer::load(&path)?;
        let format = player.format();
        let frames = player.frames().len();
        self.playing = Some((path.clone(), player, false));
        self.timedemo_started = None;
        self.timedemo_frames_rendered = 0;
        Ok(DemoCommandOutput::PlaybackStarted {
            path,
            format,
            frames,
        })
    }

    /// Advance active `playdemo` playback by `dt_secs` and sample the camera.
    pub fn tick_playdemo(&mut self, dt_secs: f32) -> Option<DemoKeyframe> {
        let (_, player, is_timedemo) = self.playing.as_mut()?;
        if *is_timedemo {
            let _ = player.step_one_frame();
            self.timedemo_frames_rendered += 1;
        } else {
            let _ = player.advance(dt_secs);
        }
        let sample = player.sample_camera();
        if player.is_finished() && !*is_timedemo {
            self.playing = None;
        }
        sample
    }

    /// Run a complete `timedemo <name>` benchmark across all frames and return
    /// exact frame count, elapsed seconds, and FPS summary.
    pub fn run_timedemo(
        &mut self,
        demo_dir: &Path,
        name: &str,
        mut on_frame: impl FnMut(&DemoFrame, Option<&DemoKeyframe>),
    ) -> Result<TimedemoSummary, String> {
        let path = resolve_demo_path(demo_dir, name)?;
        let mut player = DemoPlayer::load(&path)?;
        let format = player.format();
        let start = Instant::now();
        let mut frames = 0usize;
        while let Some(frame) = player.step_one_frame() {
            let kf = frame.keyframe.clone();
            on_frame(frame, kf.as_ref());
            frames += 1;
        }
        let elapsed_secs = start.elapsed().as_secs_f64().max(1e-6);
        let fps = frames as f64 / elapsed_secs;
        self.playing = None;
        Ok(TimedemoSummary {
            demo_name: path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(name)
                .to_string(),
            format,
            frames,
            elapsed_secs,
            fps,
        })
    }

    /// Parse and dispatch console commands: `record <name>`, `stop`, `playdemo <name>`, `timedemo <name>`.
    pub fn execute_command(
        &mut self,
        line: &str,
        demo_dir: &Path,
        default_format: DemoFormat,
    ) -> Result<DemoCommandOutput, String> {
        let mut parts = line.split_whitespace();
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next();
        match cmd.as_str() {
            "record" => {
                let name = arg.ok_or_else(|| "Usage: record <demoname>".to_string())?;
                self.start_record(demo_dir, name, default_format, -1)
            }
            "stop" => self.stop(),
            "playdemo" => {
                let name = arg.ok_or_else(|| "Usage: playdemo <demoname>".to_string())?;
                self.playdemo(demo_dir, name)
            }
            "timedemo" => {
                let name = arg.ok_or_else(|| "Usage: timedemo <demoname>".to_string())?;
                let summary = self.run_timedemo(demo_dir, name, |_, _| {})?;
                Ok(DemoCommandOutput::TimedemoComplete(summary))
            }
            _ => Err(format!("Unknown demo command: {cmd}")),
        }
    }
}

fn sanitize_demo_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Err(format!("Invalid demo name: {raw}"));
    }
    Ok(trimmed.to_string())
}

fn resolve_demo_path(demo_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let trimmed = name.trim().trim_matches('"');
    let direct = Path::new(trimmed);
    if direct.is_file() && DemoFormat::from_extension(trimmed).is_some() {
        return Ok(direct.to_path_buf());
    }
    let clean = sanitize_demo_name(trimmed)?;
    let exact = demo_dir.join(&clean);
    if exact.is_file() {
        return Ok(exact);
    }
    for ext in ["dem", "qwd", "mvd", "dm2", "dm_68", "quni"] {
        let candidate = demo_dir.join(format!("{clean}.{ext}"));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!("Demo not found: {name}"))
}

// ============================================================================
// Cinematics Wrapper (RoQ & CIN)
// ============================================================================

/// Supported cinematic stream kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicKind {
    Roq,
    Cin,
}

/// Decoded PCM audio chunk emitted alongside a cinematic video frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CinematicAudioChunk {
    pub samples: Vec<i16>,
    pub channels: u32,
    pub sample_rate: i32,
}

/// Decoded RGBA video frame plus any audio chunks decoded during the step.
#[derive(Clone, Debug)]
pub struct CinematicVideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_index: i64,
    pub audio: Vec<CinematicAudioChunk>,
}

enum CinematicBackend {
    Roq(Box<RoqPlayback>),
    Cin(Box<CinPlayback>),
}

/// Live frame-advancing wrapper around `quake-formats`'s `.roq` and `.cin` decoders.
pub struct CinematicPlayer {
    kind: CinematicKind,
    backend: CinematicBackend,
    elapsed_ms: f64,
    audio_cursor: usize,
    initial_cin_emitted: bool,
    finished: bool,
}

impl CinematicPlayer {
    /// Create a live `.roq` cinematic player.
    pub fn from_roq(bytes: Vec<u8>, looping: bool, silent: bool) -> Result<Self, String> {
        let playback = RoqPlayback::from_bytes(bytes, looping, false, silent, false, 0.0)?;
        Ok(Self {
            kind: CinematicKind::Roq,
            backend: CinematicBackend::Roq(Box::new(playback)),
            elapsed_ms: 0.0,
            audio_cursor: 0,
            initial_cin_emitted: true,
            finished: false,
        })
    }

    /// Create a live `.cin` cinematic player.
    pub fn from_cin(bytes: Vec<u8>, looping: bool, silent: bool) -> Result<Self, String> {
        let playback = CinPlayback::from_bytes(bytes, looping, false, silent, 0.0)?;
        let finished = playback.presentation().is_none();
        Ok(Self {
            kind: CinematicKind::Cin,
            backend: CinematicBackend::Cin(Box::new(playback)),
            elapsed_ms: 0.0,
            audio_cursor: 0,
            initial_cin_emitted: false,
            finished,
        })
    }

    /// Create a cinematic player from raw bytes and explicit kind.
    pub fn from_bytes(
        kind: CinematicKind,
        bytes: Vec<u8>,
        looping: bool,
        silent: bool,
    ) -> Result<Self, String> {
        match kind {
            CinematicKind::Roq => Self::from_roq(bytes, looping, silent),
            CinematicKind::Cin => Self::from_cin(bytes, looping, silent),
        }
    }

    /// Open a `.roq` or `.cin` file from disk based on its file extension.
    pub fn from_path(path: &Path, looping: bool, silent: bool) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let kind = match ext.as_str() {
            "roq" => CinematicKind::Roq,
            "cin" => CinematicKind::Cin,
            other => return Err(format!("Unsupported cinematic extension .{other}")),
        };
        let bytes = fs::read(path)
            .map_err(|err| format!("Failed to read cinematic {}: {err}", path.display()))?;
        Self::from_bytes(kind, bytes, looping, silent)
    }

    pub fn kind(&self) -> CinematicKind {
        self.kind
    }

    /// Native playback frame rate (30 fps for RoQ by default, 14 fps for Quake II CIN).
    pub fn native_fps(&self) -> f32 {
        match &self.backend {
            CinematicBackend::Roq(roq) => roq.frame_rate().max(1) as f32,
            CinematicBackend::Cin(_) => 14.0,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Known frame dimensions `(width, height)`, if already decoded from the header.
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match &self.backend {
            CinematicBackend::Roq(roq) => roq.dimensions().map(|(w, h)| (w as u32, h as u32)),
            CinematicBackend::Cin(cin) => {
                let (w, h) = cin.dimensions();
                if w > 0 && h > 0 {
                    Some((w as u32, h as u32))
                } else {
                    None
                }
            }
        }
    }

    /// Rewind the cinematic back to frame 0.
    pub fn restart(&mut self) -> Result<(), String> {
        self.elapsed_ms = 0.0;
        self.finished = false;
        match &mut self.backend {
            CinematicBackend::Roq(roq) => {
                roq.reset(0.0)?;
                self.audio_cursor = roq.audio_events.len();
            }
            CinematicBackend::Cin(cin) => {
                cin.restart(0.0)?;
                self.audio_cursor = 0;
                self.initial_cin_emitted = false;
                self.finished = cin.presentation().is_none();
            }
        }
        Ok(())
    }

    /// Advance the cinematic clock by `dt_secs` and return an RGBA video frame
    /// (plus newly decoded PCM audio chunks) when a new frame becomes due.
    pub fn advance(&mut self, dt_secs: f64) -> Result<Option<CinematicVideoFrame>, String> {
        if self.finished {
            return Ok(None);
        }
        if dt_secs.is_finite() && dt_secs > 0.0 {
            self.elapsed_ms += dt_secs * 1000.0;
        }
        match &mut self.backend {
            CinematicBackend::Roq(roq) => {
                let tick = roq.run(self.elapsed_ms)?;
                let audio = drain_roq_audio(roq, &mut self.audio_cursor);
                match tick {
                    PlaybackTick::Frame { status, frame } => {
                        if status == RoqPlaybackState::Ended {
                            self.finished = true;
                        }
                        Ok(Some(CinematicVideoFrame {
                            width: frame.width as u32,
                            height: frame.height as u32,
                            rgba: frame.rgba,
                            frame_index: frame.index,
                            audio,
                        }))
                    }
                    PlaybackTick::Unchanged { status } => {
                        if status == RoqPlaybackState::Ended {
                            self.finished = true;
                        }
                        Ok(None)
                    }
                }
            }
            CinematicBackend::Cin(cin) => {
                if !self.initial_cin_emitted {
                    self.initial_cin_emitted = true;
                    let audio = drain_cin_audio(cin, &mut self.audio_cursor);
                    if let Some(frame) = cin.presentation() {
                        return Ok(Some(CinematicVideoFrame {
                            width: frame.width.max(0) as u32,
                            height: frame.height.max(0) as u32,
                            rgba: frame.rgba,
                            frame_index: frame.index,
                            audio,
                        }));
                    }
                    self.finished = true;
                    return Ok(None);
                }
                let tick = cin.run(self.elapsed_ms, true)?;
                let audio = drain_cin_audio(cin, &mut self.audio_cursor);
                if tick.status == CinPlaybackState::Ended {
                    self.finished = true;
                }
                if tick.changed {
                    if let Some(frame) = tick.frame {
                        return Ok(Some(CinematicVideoFrame {
                            width: frame.width.max(0) as u32,
                            height: frame.height.max(0) as u32,
                            rgba: frame.rgba,
                            frame_index: frame.index,
                            audio,
                        }));
                    }
                }
                Ok(None)
            }
        }
    }
}

fn drain_roq_audio(roq: &RoqPlayback, cursor: &mut usize) -> Vec<CinematicAudioChunk> {
    let mut chunks = Vec::new();
    while *cursor < roq.audio_events.len() {
        let ev = &roq.audio_events[*cursor];
        *cursor += 1;
        chunks.push(CinematicAudioChunk {
            samples: ev.samples.clone(),
            channels: ev.channels,
            sample_rate: 22050,
        });
    }
    chunks
}

fn drain_cin_audio(cin: &CinPlayback, cursor: &mut usize) -> Vec<CinematicAudioChunk> {
    let mut chunks = Vec::new();
    while *cursor < cin.audio_events.len() {
        let ev = &cin.audio_events[*cursor];
        *cursor += 1;
        let samples = match &ev.samples {
            CinSamples::Words(w) => w.clone(),
            CinSamples::Bytes(b) => b.iter().map(|&v| ((v as i16) - 128) * 256).collect(),
        };
        chunks.push(CinematicAudioChunk {
            samples,
            channels: ev.channels,
            sample_rate: ev.sample_rate,
        });
    }
    chunks
}

// ============================================================================
// 1. Legacy Quake I v5/v6 `.sav` Save Compatibility (`WinQuake/host_cmd.c`)
// ============================================================================

/// Classic Quake 1 `.sav` savegame representation (version 5 / KEX version 6).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyQ1Save {
    pub version: u32,
    pub comment: String,
    pub spawn_parms: [f32; 16],
    pub skill: i32,
    pub mapname: String,
    pub time: f32,
    pub lightstyles: Vec<String>,
    pub globals: Vec<(String, String)>,
    pub edicts: Vec<Vec<(String, String)>>,
}

impl LegacyQ1Save {
    /// Construct a valid Quake 1 version 5 save with 16 zeroed spawn parms and 64 `"m"` lightstyles.
    pub fn new(
        mapname: impl Into<String>,
        comment: impl Into<String>,
        skill: i32,
        time: f32,
    ) -> Self {
        Self {
            version: 5,
            comment: comment.into(),
            spawn_parms: [0.0; 16],
            skill,
            mapname: mapname.into(),
            time,
            lightstyles: vec!["m".to_string(); 64],
            globals: Vec::new(),
            edicts: Vec::new(),
        }
    }

    /// Construct a full-world Quake 1 `.sav` including serialized globals and all world edicts.
    pub fn from_world_edicts(
        mapname: impl Into<String>,
        comment: impl Into<String>,
        skill: i32,
        time: f32,
        world: Q1WorldSnapshot,
    ) -> Self {
        let mut save = Self::new(mapname, comment, skill, time);
        save.spawn_parms = world.spawn_parms;
        if !world.lightstyles.is_empty() {
            save.lightstyles = world.lightstyles;
        }
        save.globals = world.globals;
        save.edicts = world.edicts;
        save
    }
}

/// Full-world Q1 `.sav` payload fields (`spawn_parms`, `lightstyles`, `globals`, `edicts`).
#[derive(Clone, Debug, Default)]
pub struct Q1WorldSnapshot {
    pub spawn_parms: [f32; 16],
    pub lightstyles: Vec<String>,
    pub globals: Vec<(String, String)>,
    pub edicts: Vec<Vec<(String, String)>>,
}

/// Parse a classic Quake 1 `.sav` text file (version 5 or KEX version 6).
pub fn parse_legacy_q1_sav(text: &str) -> Result<LegacyQ1Save, String> {
    let parsed = decode_q1_save(text.as_bytes()).map_err(|err| err.to_string())?;
    let version = match parsed.format {
        Q1SaveFormat::V5 => 5,
        Q1SaveFormat::V6 { .. } => 6,
    };
    let mut spawn_parms = [0.0f32; 16];
    for (slot, val) in spawn_parms.iter_mut().zip(parsed.spawn_parameters.iter()) {
        *slot = *val as f32;
    }
    let globals = parsed
        .globals
        .into_iter()
        .map(|p| (p.key, p.value))
        .collect();
    let edicts = parsed
        .entities
        .into_iter()
        .map(|ent| ent.into_iter().map(|p| (p.key, p.value)).collect())
        .collect();
    Ok(LegacyQ1Save {
        version,
        comment: parsed.comment,
        spawn_parms,
        skill: parsed.skill as i32,
        mapname: parsed.map,
        time: parsed.time as f32,
        lightstyles: parsed.light_styles,
        globals,
        edicts,
    })
}

/// Serialize a `LegacyQ1Save` into classic Quake 1 version 5 (or KEX v6) `.sav` text
/// enforcing WinQuake's 39-char `_`-escaped comment, 16 spawn parms, 64 lightstyles,
/// and full globals + edict blocks.
pub fn write_legacy_q1_sav(save: &LegacyQ1Save) -> String {
    let mut sanitized_comment = sanitize_sav_token(&save.comment, "Untitled");
    if sanitized_comment.len() > Q1_SAVEGAME_COMMENT_LENGTH {
        sanitized_comment.truncate(Q1_SAVEGAME_COMMENT_LENGTH);
    }
    let sanitized_map = sanitize_sav_token(&save.mapname, "start");
    let mut light_styles = Vec::with_capacity(64);
    for i in 0..64 {
        let style = save
            .lightstyles
            .get(i)
            .map(|s| sanitize_sav_token(s, "m"))
            .unwrap_or_else(|| "m".to_string());
        light_styles.push(style);
    }
    let format = if save.version == 6 {
        Q1SaveFormat::V6 {
            game_directories: "id1".to_string(),
        }
    } else {
        Q1SaveFormat::V5
    };
    let data = Q1SaveData {
        format,
        comment: sanitized_comment,
        spawn_parameters: save
            .spawn_parms
            .iter()
            .map(|&v| if v.is_finite() { v as f64 } else { 0.0 })
            .collect(),
        skill: save.skill as i64,
        map: sanitized_map,
        time: if save.time.is_finite() {
            save.time as f64
        } else {
            0.0
        },
        light_styles,
        globals: save
            .globals
            .iter()
            .map(|(k, v)| QcTextPair {
                key: sanitize_sav_quoted(k),
                value: sanitize_sav_quoted(v),
            })
            .collect(),
        entities: save
            .edicts
            .iter()
            .map(|edict| {
                edict
                    .iter()
                    .map(|(k, v)| QcTextPair {
                        key: sanitize_sav_quoted(k),
                        value: sanitize_sav_quoted(v),
                    })
                    .collect()
            })
            .collect(),
        extension_text: String::new(),
    };
    match encode_q1_save(&data) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}

fn sanitize_sav_token(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '\0' && c != '"')
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

fn sanitize_sav_quoted(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '\0')
        .map(|c| if c == '"' { '\'' } else { c })
        .collect()
}

// ============================================================================
// 2. Quake II Multi-Map Hub Unit Saves (`Q2SaveStore`)
// ============================================================================

/// Parsed Quake II `map` / `changelevel` target (`[*]<map>[$<spawnpoint>]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2MapCommandTarget {
    /// Leading `*` triggers `SV_WipeSavegame("current")` (new unit wipe).
    pub new_unit: bool,
    pub map_name: String,
    /// Optional hub entry target after `$` (e.g. `base2$base1` -> `Some("base1")`).
    pub spawnpoint: Option<String>,
}

/// Parse a Quake II hub map command (`*base1`, `base2$base1`, `*unit2$start`).
pub fn parse_q2_map_command(raw: &str) -> Q2MapCommandTarget {
    let trimmed = raw.trim();
    let (new_unit, rest) = match trimmed.strip_prefix('*') {
        Some(stripped) => (true, stripped),
        None => (false, trimmed),
    };
    let (map_part, spawnpoint) = match rest.split_once('$') {
        Some((m, sp)) => (
            m.trim(),
            if sp.trim().is_empty() {
                None
            } else {
                Some(sp.trim().to_string())
            },
        ),
        None => (rest.trim(), None),
    };
    Q2MapCommandTarget {
        new_unit,
        map_name: map_part.to_string(),
        spawnpoint,
    }
}

/// Decoded Quake II multi-map hub unit save slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HubLoadedSlot {
    pub server: Q2ClassicServerSave,
    pub target: Q2MapCommandTarget,
    /// Masked `crosslevel_flags & 0xff` recovered from `game.ssv` / cvars.
    pub crosslevel_flags: u8,
    pub game_ssv: Vec<u8>,
    pub level_sav_files: BTreeMap<String, Vec<u8>>,
    pub level_metadata: BTreeMap<String, Q2LevelMetadata>,
}

/// Quake II multi-map hub save manager built directly over
/// `quake_persistence::q2_save_store::Q2SaveStore` and `q2_containers`.
#[derive(Clone, Debug)]
pub struct Q2HubSaveManager {
    store: Q2SaveStore,
    crosslevel_flags: u8,
    active_map_command: String,
}

impl Q2HubSaveManager {
    /// Create a hub save manager rooted at `<gamedir>/save`.
    pub fn new(save_root: &Path) -> Self {
        Self {
            store: Q2SaveStore::new(save_root.to_string_lossy().into_owned()),
            crosslevel_flags: 0,
            active_map_command: String::new(),
        }
    }

    pub fn store(&self) -> &Q2SaveStore {
        &self.store
    }

    /// Current cross-level flags (`& 0xff` masked per `game/g_save.c`).
    pub fn crosslevel_flags(&self) -> u8 {
        self.crosslevel_flags
    }

    pub fn active_map_command(&self) -> &str {
        &self.active_map_command
    }

    /// Save the current level's `.sav` entity state and `.sv2` metadata into `save/current/`.
    pub fn write_current_level(&mut self, level: &Q2HubLevelState<'_>) -> Result<(), String> {
        let stem = level
            .map_name
            .strip_prefix("maps/")
            .unwrap_or(level.map_name)
            .strip_suffix(".bsp")
            .unwrap_or(level.map_name);
        if self.active_map_command.is_empty() {
            self.active_map_command = stem.to_string();
        }
        let mut server_cvars = level.cvars.clone();
        server_cvars.push(SavedCvar {
            name: "crosslevel_flags".to_string(),
            value: self.crosslevel_flags.to_string(),
        });
        let server_save = Q2ClassicServerSave {
            comment: level.comment.chars().take(31).collect(),
            map_command: self.active_map_command.clone(),
            cvars: server_cvars,
        };
        let server_bytes = encode_q2_classic_server(&server_save).map_err(|err| err.message)?;
        let portal_bytes = classic_portal_bytes(level.open_portals).map_err(|err| err.message)?;
        let metadata = Q2LevelMetadata {
            configstrings: level.configstrings.to_vec(),
            portal_bytes,
        };
        let sv2_bytes = encode_q2_classic_level_metadata(&metadata).map_err(|err| err.message)?;

        let mut existing = self
            .store
            .read(Q2_CURRENT_SAVE)
            .map_err(|err| format!("Failed to read current save dir: {err}"))?;
        existing.insert("server.ssv".to_string(), server_bytes);
        existing.insert("game.ssv".to_string(), level.game_ssv_bytes.to_vec());
        existing.insert(format!("{stem}.sav"), level.level_sav_bytes.to_vec());
        existing.insert(format!("{stem}.sv2"), sv2_bytes);
        self.store
            .write(Q2_CURRENT_SAVE, &existing)
            .map_err(|err| format!("Failed to write current save dir: {err}"))
    }

    /// Execute a Q2 hub level transition (`map$spawnpoint` or `*newunit`),
    /// masking `crosslevel_flags & 0xff` and wiping `save/current/` on `*`.
    pub fn transition_level(
        &mut self,
        map_command: &str,
        next_crosslevel_flags: u32,
    ) -> Result<Q2MapCommandTarget, String> {
        let target = parse_q2_map_command(map_command);
        self.crosslevel_flags = (next_crosslevel_flags & 0xff) as u8;
        if target.new_unit {
            self.store
                .wipe(Q2_CURRENT_SAVE)
                .map_err(|err| format!("Failed to wipe Q2 current unit save: {err}"))?;
            self.crosslevel_flags = 0;
        }
        self.active_map_command = map_command.trim().to_string();
        Ok(target)
    }

    /// Copy `save/current/` into named slot `slot_name` (`SV_CopySaveGame`).
    pub fn save_slot(&self, slot_name: &str) -> Result<(), String> {
        self.store
            .copy(Q2_CURRENT_SAVE, slot_name)
            .map_err(|err| format!("Failed to copy current save to slot '{slot_name}': {err}"))
    }

    /// Load named slot `slot_name` via `Q2SaveStore::load` (copies slot -> `current/`
    /// and decodes `server.ssv`, `game.ssv`, and all per-map `.sav`/`.sv2` files).
    pub fn load_slot(&mut self, slot_name: &str) -> Result<Q2HubLoadedSlot, String> {
        let files: Q2SaveFiles = self
            .store
            .load(slot_name)
            .map_err(|err| format!("Failed to load Q2 save slot '{slot_name}': {err}"))?;
        let server_bytes = files
            .get("server.ssv")
            .ok_or_else(|| format!("Q2 save slot '{slot_name}' missing server.ssv"))?;
        let server = decode_q2_classic_server(server_bytes).map_err(|err| err.message)?;
        let target = parse_q2_map_command(&server.map_command);
        let flags = server
            .cvars
            .iter()
            .find(|c| c.name == "crosslevel_flags")
            .and_then(|c| c.value.parse::<u32>().ok())
            .map(|v| (v & 0xff) as u8)
            .unwrap_or(0);
        self.crosslevel_flags = flags;
        self.active_map_command = server.map_command.clone();
        let game_ssv = files.get("game.ssv").cloned().unwrap_or_default();

        let mut level_sav_files = BTreeMap::new();
        let mut level_metadata = BTreeMap::new();
        for (name, bytes) in files {
            let lower = name.to_ascii_lowercase();
            if let Some(stem) = lower.strip_suffix(".sav") {
                level_sav_files.insert(stem.to_string(), bytes);
            } else if let Some(stem) = lower.strip_suffix(".sv2") {
                let meta = decode_q2_classic_level_metadata(&bytes).map_err(|err| err.message)?;
                // Verify portal array integrity against MAX_MAP_AREAPORTALS.
                let _ = classic_portals_from(&meta.portal_bytes).map_err(|err| err.message)?;
                level_metadata.insert(stem.to_string(), meta);
            }
        }
        Ok(Q2HubLoadedSlot {
            server,
            target,
            crosslevel_flags: flags,
            game_ssv,
            level_sav_files,
            level_metadata,
        })
    }
}

/// Per-level payload written into `save/current/` by [`Q2HubSaveManager::write_current_level`].
#[derive(Clone, Debug)]
pub struct Q2HubLevelState<'a> {
    pub map_name: &'a str,
    pub comment: &'a str,
    pub level_sav_bytes: &'a [u8],
    pub configstrings: &'a [(usize, String)],
    pub open_portals: &'a [(usize, bool)],
    pub game_ssv_bytes: &'a [u8],
    pub cvars: Vec<SavedCvar>,
}

/// Payload for [`write_kex_q2_save_archive`].
#[derive(Clone, Debug)]
pub struct KexQ2SaveBundle<'a> {
    pub comment: &'a str,
    pub map_command: &'a str,
    pub timestamp: u64,
    pub kind: u8,
    pub cvars: Vec<SavedCvar>,
    pub game_json: &'a Value,
    pub map_stem: &'a str,
    pub configstrings: &'a [(usize, String)],
    pub portal_count: usize,
    pub open_portals: &'a [(usize, bool)],
}

// ============================================================================
// 3. KEX Quake II Rerelease JSON / `.pak.gz` Save Archives (`kex_q2_save`)
// ============================================================================

/// Encode a KEX Quake II Rerelease save archive (`EVAS` `server.ssv` + JSON
/// `game.ssv` + per-map sparse `.sv2`/`.sav` packed inside gzipped `PACK`).
pub fn write_kex_q2_save_archive(
    path: &Path,
    bundle: &KexQ2SaveBundle<'_>,
) -> Result<Vec<u8>, String> {
    let server = Q2RereleaseServerSave {
        comment: bundle.comment.to_string(),
        map_command: bundle.map_command.to_string(),
        cvars: bundle.cvars.clone(),
        timestamp: bundle.timestamp,
        kind: bundle.kind,
    };
    let server_bytes = encode_q2_rerelease_server(&server).map_err(|err| err.message)?;
    let game_bytes = serde_json::to_vec_pretty(bundle.game_json)
        .map_err(|err| format!("Failed to encode KEX game.ssv JSON: {err}"))?;
    let portal_bytes = rerelease_portal_bytes(bundle.open_portals, bundle.portal_count)
        .map_err(|err| err.message)?;
    let level_meta = Q2LevelMetadata {
        configstrings: bundle.configstrings.to_vec(),
        portal_bytes,
    };
    let sv2_bytes = encode_q2_rerelease_level_metadata(&level_meta).map_err(|err| err.message)?;
    let entries = vec![
        ("server.ssv".to_string(), server_bytes),
        ("game.ssv".to_string(), game_bytes),
        (format!("{}.sv2", bundle.map_stem), sv2_bytes),
    ];
    let archive_bytes = pack_kex_q2_save_archive(&entries).map_err(|err| err.message)?;
    atomic_write_bytes(path, &archive_bytes)?;
    Ok(archive_bytes)
}

/// Read and decode a KEX Quake II Rerelease save archive (`server.ssv` + JSON `game.ssv` + `.sv2`).
pub fn read_kex_q2_save_archive(
    path: &Path,
) -> Result<
    (
        KexQ2SaveArchive,
        KexQ2SaveInfo,
        BTreeMap<String, Q2LevelMetadata>,
    ),
    String,
> {
    let bytes = fs::read(path)
        .map_err(|err| format!("Failed to read KEX save {}: {err}", path.display()))?;
    let archive = parse_kex_q2_save_archive(&bytes).map_err(|err| err.message)?;
    let server_entry = archive
        .entries
        .iter()
        .find(|(name, _)| name == "server.ssv")
        .map(|(_, data)| data.as_slice())
        .ok_or_else(|| "KEX save archive missing server.ssv".to_string())?;
    let info = decode_kex_q2_server_save(server_entry).map_err(|err| err.message)?;
    let mut levels = BTreeMap::new();
    for (name, data) in &archive.entries {
        if let Some(stem) = name.strip_suffix(".sv2") {
            let meta = decode_q2_rerelease_level_metadata(data).map_err(|err| err.message)?;
            levels.insert(stem.to_string(), meta);
        }
    }
    Ok((archive, info, levels))
}

// ============================================================================
// 4. Unified Superset World-State Save/Load (`save_envelope` / `write_save_image`)
// ============================================================================

/// Encode and atomically persist a mixed-era unified [`SaveImage`] (`QTSAVE5\n`).
pub fn save_unified_world_image(image: &SaveImage, path: &Path) -> Result<Vec<u8>, String> {
    let bytes = encode_save_image(image)?;
    // Also exercise canonical `write_save_image` serialization path for integrity.
    let _canonical_json = write_save_image(image);
    write_save_image_file(image, path).map_err(|err| err.message)?;
    Ok(bytes)
}

/// Read and decode a unified [`SaveImage`] from disk (`QTSAVE5\n`).
pub fn load_unified_world_image(path: &Path) -> Result<SaveImage, String> {
    read_save_image_file(path).map_err(|err| err.message)
}

/// Decode a unified [`SaveImage`] directly from raw bytes (`QTSAVE5\n`).
pub fn decode_unified_world_bytes(bytes: &[u8]) -> Result<(Option<SaveHeader>, SaveImage), String> {
    let header = read_save_header(bytes);
    let image = decode_save_image(bytes).map_err(|err| err.message)?;
    Ok((header, image))
}

// ============================================================================
// Add-on / Mod Activation Registry (`addons.json`)
// ============================================================================

/// One registered mod or community add-on entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonEntry {
    pub id: String,
    pub game: String,
    pub title: String,
    pub enabled: bool,
    pub load_order: usize,
    pub source_path: Option<String>,
}

/// Persistent registry of enabled add-ons/mods and their deterministic load order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonStateStore {
    pub schema_version: u32,
    pub addons: Vec<AddonEntry>,
}

impl Default for AddonStateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl AddonStateStore {
    pub fn new() -> Self {
        Self {
            schema_version: 1,
            addons: Vec::new(),
        }
    }

    pub fn path_in(user_data_dir: &Path) -> PathBuf {
        user_data_dir.join("addons.json")
    }

    /// Load add-on state from `<user_data_dir>/addons.json` (defaults to empty if missing).
    pub fn load(user_data_dir: &Path) -> Result<Self, String> {
        let path = Self::path_in(user_data_dir);
        if !path.exists() {
            return Ok(Self::new());
        }
        let text = fs::read_to_string(&path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|err| format!("Malformed {}: {err}", path.display()))?;
        let schema_version = root
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;
        let mut addons = Vec::new();
        if let Some(arr) = root.get("addons").and_then(|v| v.as_array()) {
            for (idx, item) in arr.iter().enumerate() {
                let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let game = item
                    .get("game")
                    .and_then(|v| v.as_str())
                    .unwrap_or("q1")
                    .to_string();
                let title = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .to_string();
                let enabled = item
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let load_order = item
                    .get("load_order")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as usize)
                    .unwrap_or(idx);
                let source_path = item
                    .get("source_path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                addons.push(AddonEntry {
                    id: id.to_string(),
                    game,
                    title,
                    enabled,
                    load_order,
                    source_path,
                });
            }
        }
        let mut store = Self {
            schema_version,
            addons,
        };
        store.normalize_order();
        Ok(store)
    }

    /// Atomically persist `<user_data_dir>/addons.json`.
    pub fn save(&self, user_data_dir: &Path) -> Result<(), String> {
        let path = Self::path_in(user_data_dir);
        let items: Vec<Value> = self
            .addons
            .iter()
            .map(|a| {
                json!({
                    "id": a.id,
                    "game": a.game,
                    "title": a.title,
                    "enabled": a.enabled,
                    "load_order": a.load_order,
                    "source_path": a.source_path,
                })
            })
            .collect();
        let doc = json!({
            "schema_version": self.schema_version,
            "addons": items,
        });
        let text = serde_json::to_string_pretty(&doc)
            .map_err(|err| format!("Failed to serialize addons.json: {err}"))?;
        atomic_write_bytes(&path, text.as_bytes())
    }

    /// Register or update an add-on entry while preserving existing enable/order state.
    pub fn register(
        &mut self,
        id: impl Into<String>,
        game: impl Into<String>,
        title: impl Into<String>,
        source_path: Option<String>,
    ) {
        let id = id.into();
        let game = game.into();
        let title = title.into();
        if let Some(existing) = self.addons.iter_mut().find(|a| a.id == id) {
            existing.game = game;
            existing.title = title;
            existing.source_path = source_path;
        } else {
            let load_order = self.addons.len();
            self.addons.push(AddonEntry {
                id,
                game,
                title,
                enabled: false,
                load_order,
                source_path,
            });
        }
    }

    /// Enable or disable a registered add-on by `id`.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(entry) = self.addons.iter_mut().find(|a| a.id == id) {
            entry.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Reposition an add-on to `new_index` in the load order and renormalize indices.
    pub fn set_load_order(&mut self, id: &str, new_index: usize) -> bool {
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        let entry = self.addons.remove(pos);
        let clamped = new_index.min(self.addons.len());
        self.addons.insert(clamped, entry);
        for (i, item) in self.addons.iter_mut().enumerate() {
            item.load_order = i;
        }
        true
    }

    pub fn move_up(&mut self, id: &str) -> bool {
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        self.set_load_order(id, pos - 1)
    }

    pub fn move_down(&mut self, id: &str) -> bool {
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos + 1 >= self.addons.len() {
            return false;
        }
        self.set_load_order(id, pos + 1)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.addons.len();
        self.addons.retain(|a| a.id != id);
        if self.addons.len() != before {
            for (i, item) in self.addons.iter_mut().enumerate() {
                item.load_order = i;
            }
            true
        } else {
            false
        }
    }

    /// Return all enabled add-ons sorted by `load_order`, optionally filtered by `game`.
    pub fn enabled_in_order(&self, game: Option<&str>) -> Vec<&AddonEntry> {
        let mut list: Vec<&AddonEntry> = self
            .addons
            .iter()
            .filter(|a| a.enabled && game.is_none_or(|g| a.game.eq_ignore_ascii_case(g)))
            .collect();
        list.sort_by_key(|a| a.load_order);
        list
    }

    fn normalize_order(&mut self) {
        self.addons.sort_by_key(|a| a.load_order);
        for (i, item) in self.addons.iter_mut().enumerate() {
            item.load_order = i;
        }
    }
}

// ============================================================================
// Arena Progression & Achievements Persistence (`arena_profile.json`)
// ============================================================================

/// Classic Quake III Arena awards/medals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArenaMedals {
    pub excellent: u32,
    pub impressive: u32,
    pub humiliation: u32,
    pub accuracy: u32,
    pub perfect: u32,
}

/// Per-map completion record and best stats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArenaMapRecord {
    pub map: String,
    pub best_skill: u32,
    pub wins: u32,
    pub best_frags: u32,
    pub best_time_secs: Option<f32>,
    pub medals: ArenaMedals,
}

/// Unlocked cross-game achievement metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AchievementRecord {
    pub id: String,
    pub title: String,
    pub unlocked_at_epoch_secs: u64,
}

/// Persistent Q3 Arena tier progression, medals, career stats, and cross-game achievements.
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaProfile {
    pub schema_version: u32,
    pub player_name: String,
    pub unlocked_tier: u32,
    pub map_completions: BTreeMap<String, ArenaMapRecord>,
    pub medals: ArenaMedals,
    pub total_frags: u64,
    pub total_deaths: u64,
    pub total_captures: u64,
    pub horde_best_wave: u32,
    pub achievements: BTreeMap<String, AchievementRecord>,
}

impl Default for ArenaProfile {
    fn default() -> Self {
        Self::new("Player")
    }
}

impl ArenaProfile {
    pub fn new(player_name: impl Into<String>) -> Self {
        Self {
            schema_version: 1,
            player_name: player_name.into(),
            unlocked_tier: 0,
            map_completions: BTreeMap::new(),
            medals: ArenaMedals::default(),
            total_frags: 0,
            total_deaths: 0,
            total_captures: 0,
            horde_best_wave: 0,
            achievements: BTreeMap::new(),
        }
    }

    pub fn path_in(user_data_dir: &Path) -> PathBuf {
        user_data_dir.join("arena_profile.json")
    }

    /// Load `<user_data_dir>/arena_profile.json` (returns default profile if missing).
    pub fn load(user_data_dir: &Path) -> Result<Self, String> {
        let path = Self::path_in(user_data_dir);
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|err| format!("Malformed {}: {err}", path.display()))?;
        let mut profile = Self::new(
            root.get("player_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Player"),
        );
        profile.schema_version = root
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;
        profile.unlocked_tier = root
            .get("unlocked_tier")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        profile.total_frags = root
            .get("total_frags")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        profile.total_deaths = root
            .get("total_deaths")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        profile.total_captures = root
            .get("total_captures")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        profile.horde_best_wave = root
            .get("horde_best_wave")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        if let Some(m) = root.get("medals") {
            profile.medals = parse_medals(m);
        }
        if let Some(maps) = root.get("map_completions").and_then(|v| v.as_object()) {
            for (map_key, val) in maps {
                let record = ArenaMapRecord {
                    map: val
                        .get("map")
                        .and_then(|v| v.as_str())
                        .unwrap_or(map_key)
                        .to_string(),
                    best_skill: val.get("best_skill").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    wins: val.get("wins").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    best_frags: val.get("best_frags").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    best_time_secs: val
                        .get("best_time_secs")
                        .and_then(|v| v.as_f64())
                        .map(|n| n as f32),
                    medals: val.get("medals").map(parse_medals).unwrap_or_default(),
                };
                profile.map_completions.insert(map_key.clone(), record);
            }
        }
        if let Some(achs) = root.get("achievements").and_then(|v| v.as_object()) {
            for (ach_id, val) in achs {
                let title = val
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(ach_id)
                    .to_string();
                let unlocked_at_epoch_secs = val
                    .get("unlocked_at_epoch_secs")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                profile.achievements.insert(
                    ach_id.clone(),
                    AchievementRecord {
                        id: ach_id.clone(),
                        title,
                        unlocked_at_epoch_secs,
                    },
                );
            }
        }
        Ok(profile)
    }

    /// Atomically persist `<user_data_dir>/arena_profile.json`.
    pub fn save(&self, user_data_dir: &Path) -> Result<(), String> {
        let path = Self::path_in(user_data_dir);
        let mut map_obj = serde_json::Map::new();
        for (k, rec) in &self.map_completions {
            map_obj.insert(
                k.clone(),
                json!({
                    "map": rec.map,
                    "best_skill": rec.best_skill,
                    "wins": rec.wins,
                    "best_frags": rec.best_frags,
                    "best_time_secs": rec.best_time_secs,
                    "medals": medals_json(&rec.medals),
                }),
            );
        }
        let mut ach_obj = serde_json::Map::new();
        for (k, ach) in &self.achievements {
            ach_obj.insert(
                k.clone(),
                json!({
                    "id": ach.id,
                    "title": ach.title,
                    "unlocked_at_epoch_secs": ach.unlocked_at_epoch_secs,
                }),
            );
        }
        let doc = json!({
            "schema_version": self.schema_version,
            "player_name": self.player_name,
            "unlocked_tier": self.unlocked_tier,
            "map_completions": map_obj,
            "medals": medals_json(&self.medals),
            "total_frags": self.total_frags,
            "total_deaths": self.total_deaths,
            "total_captures": self.total_captures,
            "horde_best_wave": self.horde_best_wave,
            "achievements": ach_obj,
        });
        let text = serde_json::to_string_pretty(&doc)
            .map_err(|err| format!("Failed to serialize arena_profile.json: {err}"))?;
        atomic_write_bytes(&path, text.as_bytes())
    }

    /// Record a frag and award applicable Q3 Arena medals and milestone achievements.
    pub fn record_kill(
        &mut self,
        weapon: &str,
        gauntlet_humiliation: bool,
        rail_streak: bool,
        rapid_double: bool,
    ) {
        self.total_frags = self.total_frags.saturating_add(1);
        if self.total_frags == 1 {
            self.unlock_achievement("first_blood", "First Blood");
        }
        if self.total_frags >= 100 {
            self.unlock_achievement("centurion", "Centurion (100 Frags)");
        }
        let is_gauntlet = gauntlet_humiliation
            || weapon.eq_ignore_ascii_case("gauntlet")
            || weapon.eq_ignore_ascii_case("axe");
        if is_gauntlet {
            self.medals.humiliation = self.medals.humiliation.saturating_add(1);
            self.unlock_achievement("humiliation", "Humiliation!");
        }
        if rail_streak {
            self.medals.impressive = self.medals.impressive.saturating_add(1);
            self.unlock_achievement("impressive", "Impressive!");
        }
        if rapid_double {
            self.medals.excellent = self.medals.excellent.saturating_add(1);
            self.unlock_achievement("excellent", "Excellent!");
        }
    }

    pub fn record_death(&mut self) {
        self.total_deaths = self.total_deaths.saturating_add(1);
    }

    pub fn record_capture(&mut self) {
        self.total_captures = self.total_captures.saturating_add(1);
        if self.total_captures == 1 {
            self.unlock_achievement("first_capture", "Flag Runner");
        }
    }

    pub fn record_horde_wave(&mut self, wave: u32) {
        if wave > self.horde_best_wave {
            self.horde_best_wave = wave;
        }
        if wave >= 5 {
            self.unlock_achievement("horde_survivor", "Horde Survivor (Wave 5)");
        }
        if wave >= 10 {
            self.unlock_achievement("horde_champion", "Horde Champion (Wave 10)");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_map_win(
        &mut self,
        map: &str,
        tier: u32,
        skill: u32,
        frags: u32,
        deaths: u32,
        accuracy_pct: f32,
        elapsed_secs: f32,
    ) {
        let key = map.to_ascii_lowercase();
        let entry = self
            .map_completions
            .entry(key)
            .or_insert_with(|| ArenaMapRecord {
                map: map.to_string(),
                ..ArenaMapRecord::default()
            });
        entry.wins = entry.wins.saturating_add(1);
        entry.best_skill = entry.best_skill.max(skill);
        entry.best_frags = entry.best_frags.max(frags);
        if elapsed_secs.is_finite() && elapsed_secs > 0.0 {
            entry.best_time_secs = Some(match entry.best_time_secs {
                Some(prev) => prev.min(elapsed_secs),
                None => elapsed_secs,
            });
        }
        if deaths == 0 {
            entry.medals.perfect = entry.medals.perfect.saturating_add(1);
            self.medals.perfect = self.medals.perfect.saturating_add(1);
        }
        if accuracy_pct.is_finite() && accuracy_pct >= 50.0 {
            entry.medals.accuracy = entry.medals.accuracy.saturating_add(1);
            self.medals.accuracy = self.medals.accuracy.saturating_add(1);
        }
        if tier >= self.unlocked_tier {
            self.unlocked_tier = (tier + 1).min(7);
        }
        if deaths == 0 {
            self.unlock_achievement("flawless_victory", "Perfect Match");
        }
        if accuracy_pct.is_finite() && accuracy_pct >= 50.0 {
            self.unlock_achievement("sharpshooter", "Accuracy Award");
        }
        if tier >= 7 {
            self.unlock_achievement("arena_eternal_champion", "Arena Eternal Champion");
        }
    }

    pub fn unlock_achievement(&mut self, id: &str, title: &str) -> bool {
        if self.achievements.contains_key(id) {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.achievements.insert(
            id.to_string(),
            AchievementRecord {
                id: id.to_string(),
                title: title.to_string(),
                unlocked_at_epoch_secs: now,
            },
        );
        true
    }

    pub fn has_achievement(&self, id: &str) -> bool {
        self.achievements.contains_key(id)
    }
}

fn parse_medals(val: &Value) -> ArenaMedals {
    ArenaMedals {
        excellent: val.get("excellent").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        impressive: val.get("impressive").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        humiliation: val.get("humiliation").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        accuracy: val.get("accuracy").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        perfect: val.get("perfect").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
    }
}

fn medals_json(m: &ArenaMedals) -> Value {
    json!({
        "excellent": m.excellent,
        "impressive": m.impressive,
        "humiliation": m.humiliation,
        "accuracy": m.accuracy,
        "perfect": m.perfect,
    })
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Failed to create dir {}: {err}", parent.display()))?;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(".{file_name}.tmp.{pid}.{nanos}"));
    fs::write(&tmp, bytes)
        .map_err(|err| format!("Failed to write temp file {}: {err}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to rename temp file to {}: {err}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "quake_anthology_dp_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn demo_record_and_playback_roundtrip_all_formats_without_synthetic_magic() {
        for format in [
            DemoFormat::Q1Dem,
            DemoFormat::QwQwd,
            DemoFormat::Q2Mvd,
            DemoFormat::Q2Dm2,
            DemoFormat::Q3Dm68,
            DemoFormat::UnifiedQuni,
        ] {
            let mut recorder = DemoRecorder::new(format, 2);
            let kf0 = DemoKeyframe {
                time_secs: 0.0,
                origin: [16.0, 32.0, 48.0],
                angles: [0.0, 45.0, 0.0],
                weapon_slot: 2,
                health: 100,
                armor: 50,
                map_name: "e1m1".to_string(),
            };
            let kf1 = DemoKeyframe {
                time_secs: 1.0,
                origin: [112.0, 224.0, 48.0],
                angles: [10.0, 135.0, 0.0],
                weapon_slot: 5,
                health: 85,
                armor: 25,
                map_name: "e1m1".to_string(),
            };
            recorder.record_keyframe(&kf0);
            recorder.record_keyframe(&kf1);
            assert_eq!(recorder.frame_count(), 2);

            let bytes = recorder.finish_bytes().expect("finish demo bytes");
            assert!(
                !bytes.windows(4).any(|w| w == b"QAKF"),
                "format {format:?} must never emit synthetic QAKF magic"
            );
            match format {
                DemoFormat::Q1Dem => assert!(bytes.starts_with(b"2\n")),
                DemoFormat::QwQwd => assert!(!bytes.is_empty()),
                DemoFormat::Q2Mvd => assert!(bytes.starts_with(&mvd_magic_bytes())),
                DemoFormat::Q2Dm2 => assert!(bytes.ends_with(&[0xff, 0xff, 0xff, 0xff])),
                DemoFormat::Q3Dm68 => assert!(bytes.ends_with(&[0xff; 8])),
                DemoFormat::UnifiedQuni => assert!(bytes.starts_with(b"QUNI")),
            }

            let mut player = DemoPlayer::from_bytes(format, &bytes).expect("decode demo");
            assert_eq!(player.frames().len(), 2);
            if format == DemoFormat::Q1Dem {
                assert_eq!(player.cd_track(), 2);
            }
            let _ = player.advance(0.0);
            let cam0 = player.sample_camera().expect("cam0");
            assert!(
                (cam0.origin[0] - 16.0).abs() < 1.0,
                "format={format:?} expected origin[0]~=16.0 got cam0={cam0:?}"
            );
            assert_eq!(cam0.health, 100);
            let _ = player.advance(1.1);
            assert!(player.is_finished());
        }
    }

    #[test]
    fn legacy_q1_sav_parse_and_write_roundtrip() {
        let mut save = LegacyQ1Save::new("e1m2", "Castle of the Damned", 2, 142.5);
        save.spawn_parms[0] = 100.0;
        save.spawn_parms[1] = 75.0;
        save.spawn_parms[7] = 15.0;
        save.lightstyles[0] = "m".to_string();
        save.lightstyles[1] = "mmnmmommommnonmmonqnmmo".to_string();
        save.globals.push(("time".into(), "142.5".into()));
        save.globals.push(("mapname".into(), "e1m2".into()));
        save.edicts.push(vec![
            ("classname".into(), "worldspawn".into()),
            ("message".into(), "Castle of the Damned".into()),
        ]);
        save.edicts.push(vec![
            ("classname".into(), "player".into()),
            ("origin".into(), "128 -64 32".into()),
            ("health".into(), "100".into()),
        ]);

        let text = write_legacy_q1_sav(&save);
        assert!(text.starts_with("5\nCastle_of_the_Damned\n"));

        let parsed = parse_legacy_q1_sav(&text).expect("parse written legacy sav");
        assert_eq!(parsed.version, 5);
        assert_eq!(parsed.comment, "Castle_of_the_Damned");
        assert_eq!(parsed.skill, 2);
        assert_eq!(parsed.mapname, "e1m2");
        assert!((parsed.time - 142.5).abs() < 1e-3);
        assert_eq!(parsed.lightstyles.len(), 64);
        assert_eq!(parsed.globals.len(), 2);
        assert_eq!(parsed.edicts.len(), 2);
    }

    #[test]
    fn addon_state_store_persistence_and_load_order() {
        let dir = temp_test_dir("addons");
        let mut store = AddonStateStore::new();
        store.register("ad", "q1", "Arcane Dimensions", Some("/mods/ad".into()));
        store.register("copper", "q1", "Copper", Some("/mods/copper".into()));
        store.register("osp", "q3", "OSP Tourney", None);
        assert!(store.set_enabled("ad", true));
        assert!(store.set_enabled("copper", true));
        assert!(store.set_enabled("osp", true));
        assert!(store.move_up("copper"));
        store.save(&dir).expect("save addons.json");

        let reloaded = AddonStateStore::load(&dir).expect("reload addons.json");
        assert_eq!(reloaded, store);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn arena_profile_progression_medals_and_achievements_persistence() {
        let dir = temp_test_dir("arena");
        let mut profile = ArenaProfile::new("Ranger");
        profile.record_kill("gauntlet", true, false, false);
        profile.record_kill("railgun", false, true, true);
        profile.record_capture();
        profile.record_horde_wave(7);
        profile.record_map_win("q3dm1", 0, 4, 20, 0, 58.0, 115.2);
        profile.save(&dir).expect("save arena_profile.json");
        let loaded = ArenaProfile::load(&dir).expect("load arena_profile.json");
        assert_eq!(loaded, profile);
        let _ = fs::remove_dir_all(&dir);
    }
}
