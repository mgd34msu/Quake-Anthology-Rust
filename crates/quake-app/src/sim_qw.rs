// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld application network layers.
//!
//! Ports `src/app/bootstrap/network/qw-types.ts`,
//! `qw-server-types.ts`, `qw-camera.ts` (spectator camera),
//! `qw-downloads.ts` (download lifecycle), `qw-client.ts` (client
//! network core), and `qw-server.ts` (server network core).
//! Datagram transport and the simulation host stay behind the seam
//! traits, matching the TS host-shaped boundaries.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::Vec3;
use quake_contracts::protocol::QwUserCommand;
use quake_network::coord::SizeBuf;
use quake_network::handshake::{quake_world_command_arguments, quake_world_info};
use quake_network::qw_delta::QwEntityState;
use quake_network::qw_player::QwPlayerState;

// ---------------------------------------------------------------------------
// qw-types.ts
// ---------------------------------------------------------------------------

/// `QwServerData`: QuakeWorld server-data wire payload.
#[derive(Clone, Debug, PartialEq)]
pub struct QwServerData {
    pub level: String,
    pub player_slot: i64,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

/// Download request outcome (`QwApplicationDownloads.request`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwDownloadRequest {
    Available,
    Waiting,
    Skipped,
}

/// Download receive outcome (`QwApplicationDownloads.receive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwDownloadReceive {
    Waiting,
    Complete,
    Missing,
}

/// `QwApplicationDownloads`: application download sink for QW.
pub trait QwApplicationDownloads {
    /// Request a resource download.
    fn qw_download_request(&mut self, path: &str, category: &str) -> QwDownloadRequest;
    /// Receive a protocol download block.
    fn qw_download_receive(&mut self, percent: i64, bytes_len: usize) -> QwDownloadReceive;
    /// Close the sink.
    fn qw_download_close(&mut self);
}

/// Prediction hook for QW (`QwApplicationClientHost.prediction`).
pub trait QwPredictionHost {
    /// A command was sent.
    fn prediction_sent(&mut self, sequence: i64, command: &QwUserCommand, now_milliseconds: f64);
    /// A sequence was acknowledged.
    fn prediction_acknowledged(&mut self, sequence: i64, now_milliseconds: f64);
}

/// `QwApplicationClientHost`: application client host for QW.
pub trait QwApplicationClientHost {
    /// Optional download sink.
    fn qw_client_downloads(&mut self) -> Option<&mut dyn QwApplicationDownloads>;
    /// Optional prediction hook.
    fn qw_client_prediction(&mut self) -> Option<&mut dyn QwPredictionHost>;
    /// Server-data payload.
    fn qw_client_server_data(&mut self, data: &QwServerData) -> Result<(), String>;
    /// Game-state payload; returns the first decoded scene index.
    fn qw_client_game_state(
        &mut self,
        data: &QwServerData,
        models: &[String],
        sounds: &[String],
    ) -> Result<i64, String>;
    /// Receive decoded messages.
    fn qw_client_receive(
        &mut self,
        messages_count: usize,
        now_milliseconds: f64,
    ) -> Result<(), String>;
    /// Encode an actor command.
    fn qw_client_command(&self, actor: &ActorId) -> QwUserCommand;
    /// Take a spectator teleport.
    fn qw_client_take_spectator_teleport(&mut self) -> Option<Vec3>;
    /// Disconnect notice.
    fn qw_client_disconnected(&mut self, reason: &str);
    /// Print text.
    fn qw_client_print(&mut self, text: &str);
}

/// `writeClientStringCommand`: a string command frame (byte 4 + text).
pub fn qw_client_string_command(buf: &mut SizeBuf, text: &str) {
    buf.write_byte(4);
    buf.write_string(Some(text));
}

// ---------------------------------------------------------------------------
// qw-server-types.ts
// ---------------------------------------------------------------------------

/// `QwServerMessage`: server message minus packet-entity deltas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwServerMessageKind {
    ServerData,
    Download,
    Print,
    Disconnect,
}

/// `QwApplicationPlayer`: admitted QW player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QwApplicationPlayer {
    pub client: ClientId,
    pub actor: ActorId,
    pub slot: i64,
}

/// Admission outcome (`QwApplicationServerHost.admit`).
pub enum QwAdmission {
    Accepted(QwApplicationPlayer),
    Rejected(String),
}

/// `QwApplicationServerHost`: application server host for QW.
pub trait QwApplicationServerHost {
    /// Maximum clients.
    fn qw_max_clients(&self) -> usize;
    /// Whether the server is paused.
    fn qw_paused(&self) -> bool;
    /// Source wire admission facts.
    fn qw_supports_source_wire(&self) -> bool;
    /// Admit a connecting player.
    fn qw_admit(&mut self, qport: i64) -> QwAdmission;
    /// Carried player for a client.
    fn qw_carried_player(&self, client: &ClientId) -> QwApplicationPlayer;
    /// Client info strings.
    fn qw_client_info(&self, player: &QwApplicationPlayer) -> HashMap<String, String>;
    /// Disconnect a player.
    fn qw_disconnect(&mut self, player: &QwApplicationPlayer, reason: &str);
    /// Feed recovered commands to the authoritative step.
    fn qw_command_group(&mut self, player: &QwApplicationPlayer, sequences: &[i64]);
    /// Execute a server command.
    fn qw_command(&mut self, player: &QwApplicationPlayer, name: &str, args: &[String]);
    /// Print text.
    fn qw_print(&mut self, text: &str);
}

/// `QwServerNetworkOptions`: transport-shaped server options.
#[derive(Clone, Debug, PartialEq)]
pub struct QwServerNetworkOptions {
    pub max_clients: usize,
    pub timeout_milliseconds: f64,
}

/// `QwDownloadOptions` download result block (`qw-downloads.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QwDownloadBlock {
    Missing,
    Data { percent: i64, bytes: Vec<u8> },
}

/// One nail projectile (`nails` message payload).
#[derive(Clone, Debug, PartialEq)]
pub struct QwNailProjectile {
    pub origin: Vec3,
    pub pitch: f64,
    pub yaw: f64,
}

/// `QwServerMessage`: `Exclude<QuakeWorldMessage, "packet-entities" |
/// "invalid-delta">` (`qw-server-types.ts`). Packet-entity deltas stay on
/// the client decode path; every other wire message is representable here.
/// Payloads reuse the sibling state types; the temporary-entity effect
/// stays behind the codec seam (discriminant only).
#[derive(Clone, Debug, PartialEq)]
pub enum QwServerMessage {
    Nop,
    Disconnect,
    KilledMonster,
    FoundSecret,
    SellScreen,
    Stat {
        index: i64,
        value: i64,
    },
    Print {
        level: i64,
        text: String,
    },
    StuffText(String),
    CenterPrint(String),
    Finale(String),
    SetAngle {
        angles: Vec3,
    },
    SetView {
        entity: i64,
    },
    MuzzleFlash {
        entity: i64,
    },
    ServerData(QwServerData),
    LightStyle {
        index: i64,
        value: String,
    },
    Frags {
        slot: i64,
        value: i64,
    },
    Ping {
        slot: i64,
        value: i64,
    },
    EnterTime {
        slot: i64,
        value: f64,
    },
    PacketLoss {
        slot: i64,
        value: i64,
    },
    Userinfo {
        slot: i64,
        user_id: i64,
        value: String,
    },
    SetInfo {
        slot: i64,
        key: String,
        value: String,
    },
    ServerInfo {
        key: String,
        value: String,
    },
    Baseline(QwEntityState),
    Static(QwEntityState),
    Sound {
        entity: i64,
        channel: i64,
        index: i64,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
    },
    StaticSound {
        entity: i64,
        channel: i64,
        index: i64,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
    },
    StopSound {
        entity: i64,
        channel: i64,
    },
    Damage {
        armor: i64,
        blood: i64,
        source: Vec3,
    },
    TemporaryEntity,
    Pause(bool),
    Intermission {
        origin: Vec3,
        angles: Vec3,
    },
    CdTrack {
        track: i64,
    },
    Kick {
        degrees: f64,
    },
    Download(QwDownloadBlock),
    Player(QwPlayerState),
    Nails {
        projectiles: Vec<QwNailProjectile>,
    },
    ChokeCount {
        count: i64,
    },
    ModelList {
        first: i64,
        names: Vec<String>,
        next: i64,
    },
    SoundList {
        first: i64,
        names: Vec<String>,
        next: i64,
    },
    MaxSpeed(f64),
    EntityGravity(f64),
}

// ---------------------------------------------------------------------------
// qw-camera.ts
// ---------------------------------------------------------------------------

/// `QwCameraOptions` cvar hooks.
pub trait QwCameraOptions {
    /// `hightrack` cvar value.
    fn qw_hightrack(&self) -> i64;
    /// `chasecam` cvar value.
    fn qw_chasecam(&self) -> i64;
}

/// `QwCameraPlayer` user info.
#[derive(Clone, Debug, PartialEq)]
pub struct QwCameraPlayer {
    pub name: String,
    pub spectator: bool,
    pub frags: i64,
}

/// `QwCameraTrace` result.
#[derive(Clone, Debug, PartialEq)]
pub struct QwCameraTrace {
    pub fraction: f64,
    pub end: Vec3,
    pub in_water: bool,
}

/// `QwCameraFrame` state.
pub struct QwCameraFrame<'a> {
    pub self_state: &'a QwPlayerState,
    pub players: &'a HashMap<i64, QwPlayerState>,
    pub users: &'a HashMap<i64, QwCameraPlayer>,
    pub seconds: f64,
}

/// `QwCameraView` result.
#[derive(Clone, Debug, PartialEq)]
pub struct QwCameraView {
    pub origin: Vec3,
    pub angles: Vec3,
    pub chase: bool,
    pub target_slot: i64,
}

fn fround_vec(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 {
        x: (x as f32),
        y: (y as f32),
        z: (z as f32),
    }
}

fn subtract_vec(a: Vec3, b: Vec3) -> Vec3 {
    fround_vec(
        a.x as f64 - b.x as f64,
        a.y as f64 - b.y as f64,
        a.z as f64 - b.z as f64,
    )
}

fn add_vec(a: Vec3, b: Vec3) -> Vec3 {
    fround_vec(
        a.x as f64 + b.x as f64,
        a.y as f64 + b.y as f64,
        a.z as f64 + b.z as f64,
    )
}

fn length_vec(v: Vec3) -> f64 {
    ((v.x as f64) * (v.x as f64) + (v.y as f64) * (v.y as f64) + (v.z as f64) * (v.z as f64)).sqrt()
}

/// `viewAngles(v)`: pitch/yaw derived from a direction vector.
pub fn qw_camera_view_angles(v: Vec3) -> Vec3 {
    if v.x == 0.0 && v.y == 0.0 {
        return fround_vec(if v.z > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0);
    }
    let yaw = ((v.y as f64).atan2(v.x as f64) * 180.0 / std::f64::consts::PI).trunc();
    let pitch = ((v.z as f64)
        .atan2(((v.x as f64) * (v.x as f64) + (v.y as f64) * (v.y as f64)).sqrt())
        * 180.0
        / std::f64::consts::PI)
        .trunc();
    fround_vec(
        -(if pitch < 0.0 { pitch + 360.0 } else { pitch }),
        if yaw < 0.0 { yaw + 360.0 } else { yaw },
        0.0,
    )
}

/// Human-readable camera state for tests.
pub struct QwSpectatorCamera<O: QwCameraOptions> {
    options: O,
    tracking: bool,
    locked: bool,
    slot: i64,
    old_buttons: i64,
    desired: Vec3,
    last_view_seconds: f64,
    teleport: Option<Vec3>,
    current: Option<QwCameraView>,
    sent_commands: Vec<String>,
    printed: Vec<String>,
}

impl<O: QwCameraOptions> QwSpectatorCamera<O> {
    /// New spectator camera.
    pub fn new(options: O) -> Self {
        QwSpectatorCamera {
            options,
            tracking: false,
            locked: false,
            slot: 0,
            old_buttons: 0,
            desired: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            last_view_seconds: 0.0,
            teleport: None,
            current: None,
            sent_commands: Vec::new(),
            printed: Vec::new(),
        }
    }

    /// `view`: the resolved camera view while locked.
    pub fn view(&self) -> Option<&QwCameraView> {
        if self.tracking && self.locked {
            self.current.as_ref()
        } else {
            None
        }
    }

    /// `takeTeleport()`.
    pub fn take_teleport(&mut self) -> Option<Vec3> {
        self.teleport.take()
    }

    /// `reset()`.
    pub fn reset(&mut self) {
        self.tracking = false;
        self.locked = false;
        self.slot = 0;
        self.old_buttons = 0;
        self.current = None;
        self.teleport = None;
    }

    /// Commands sent through the `ptrack` path.
    pub fn sent_commands(&self) -> &[String] {
        &self.sent_commands
    }

    /// Printed messages.
    pub fn printed(&self) -> &[String] {
        &self.printed
    }

    fn send_command(&mut self, text: &str) {
        self.sent_commands.push(text.to_string());
    }

    fn print(&mut self, text: &str) {
        self.printed.push(text.to_string());
    }

    fn lock(&mut self, slot: i64) {
        self.send_command(&format!("ptrack {}", slot));
        self.slot = slot;
        self.locked = false;
        self.current = None;
    }

    fn unlock(&mut self) {
        if self.tracking {
            self.send_command("ptrack");
        }
        self.tracking = false;
        self.locked = false;
        self.current = None;
    }

    fn eligible(user: Option<&QwCameraPlayer>) -> bool {
        user.is_some_and(|user| !user.name.is_empty() && !user.spectator)
    }

    fn high_target(&mut self, users: &HashMap<i64, QwCameraPlayer>) {
        let mut best = -1i64;
        let mut frags = -9999i64;
        for slot in 0..32 {
            if let Some(user) = users.get(&slot) {
                if Self::eligible(Some(user)) && user.frags > frags {
                    best = slot;
                    frags = user.frags;
                }
            }
        }
        if best < 0 {
            self.unlock();
        } else if !self.locked || frags > users.get(&self.slot).map_or(-9999, |user| user.frags) {
            self.lock(best);
        }
    }

    fn visible(&self, target: &QwPlayerState, trace: &dyn Fn(Vec3, Vec3) -> QwCameraTrace) -> bool {
        let result = trace(target_origin(target), self.desired);
        result.fraction == 1.0
            && !result.in_water
            && length_vec(subtract_vec(target_origin(target), self.desired)) >= 16.0
    }

    fn flyby(
        &mut self,
        selfish: &QwPlayerState,
        target: &QwPlayerState,
        check_visibility: bool,
        trace: &dyn Fn(Vec3, Vec3) -> QwCameraTrace,
    ) -> bool {
        let yaw = (target.command.angles[1] as f64 * std::f64::consts::PI) / 180.0;
        let roll = (target.command.angles[2] as f64 * std::f64::consts::PI) / 180.0;
        let forward = fround_vec(yaw.cos(), yaw.sin(), 0.0);
        let right = fround_vec(roll.cos() * yaw.sin(), -roll.cos() * yaw.cos(), -roll.sin());
        let up = fround_vec(roll.sin() * yaw.sin(), -roll.sin() * yaw.cos(), roll.cos());
        let directions = [
            add_vec(add_vec(forward, up), right),
            subtract_vec(add_vec(forward, up), right),
            add_vec(forward, right),
            subtract_vec(forward, right),
            add_vec(forward, up),
            subtract_vec(forward, up),
            subtract_vec(subtract_vec(up, right), forward),
            subtract_vec(subtract_vec(up, right), forward),
            fround_vec(-forward.x as f64, -forward.y as f64, -forward.z as f64),
            forward,
            fround_vec(-right.x as f64, -right.y as f64, -right.z as f64),
            right,
        ];
        let mut best = 1000.0;
        let mut position: Option<Vec3> = None;
        for direction in directions {
            let magnitude = length_vec(direction);
            if magnitude == 0.0 {
                continue;
            }
            let unit = fround_vec(
                direction.x as f64 / magnitude,
                direction.y as f64 / magnitude,
                direction.z as f64 / magnitude,
            );
            let origin = target_origin(target);
            let result = trace(
                origin,
                fround_vec(
                    origin.x as f64 + 800.0 * unit.x as f64,
                    origin.y as f64 + 800.0 * unit.y as f64,
                    origin.z as f64 + 800.0 * unit.z as f64,
                ),
            );
            if result.in_water {
                continue;
            }
            let mut distance = length_vec(subtract_vec(result.end, origin));
            if distance < 32.0 || distance > 800.0 {
                continue;
            }
            if check_visibility {
                let self_origin = target_origin(selfish);
                distance = length_vec(subtract_vec(result.end, self_origin));
                let visible = trace(self_origin, result.end);
                if visible.fraction != 1.0 || visible.in_water {
                    continue;
                }
            }
            if distance < best {
                best = distance;
                position = Some(result.end);
            }
        }
        match position {
            None => false,
            Some(position) => {
                self.locked = true;
                self.desired = position;
                true
            }
        }
    }

    /// `command(command, frame)`: advance the spectator camera.
    pub fn command(
        &mut self,
        command: &QwUserCommand,
        frame: &QwCameraFrame<'_>,
        trace: &dyn Fn(Vec3, Vec3) -> QwCameraTrace,
    ) -> QwUserCommand {
        let mut result = command.clone();
        if self.options.qw_hightrack() != 0 && !self.locked {
            self.high_target(frame.users);
        }
        if self.tracking {
            if self.locked && !Self::eligible(frame.users.get(&self.slot)) {
                self.locked = false;
                if self.options.qw_hightrack() != 0 {
                    self.high_target(frame.users);
                } else {
                    self.unlock();
                }
            } else if let Some(target) = frame.players.get(&self.slot) {
                if !self.locked || !self.visible(target, trace) {
                    if !self.locked || frame.seconds - self.last_view_seconds > 0.1 {
                        if !self.flyby(frame.self_state, target, true, trace) {
                            self.flyby(frame.self_state, target, false, trace);
                        }
                        self.last_view_seconds = frame.seconds;
                    }
                } else {
                    self.last_view_seconds = frame.seconds;
                }
                if self.locked {
                    let chase = self.options.qw_chasecam() != 0;
                    if chase {
                        self.desired = target_origin(target);
                    }
                    let delta = subtract_vec(self.desired, target_origin(frame.self_state));
                    if (chase && (delta.x != 0.0 || delta.y != 0.0 || delta.z != 0.0))
                        || (!chase && length_vec(delta) > 16.0)
                    {
                        self.teleport = Some(self.desired);
                    }
                    let angles = if chase {
                        raw_command_angles(&target.command)
                    } else {
                        qw_camera_view_angles(subtract_vec(target_origin(target), self.desired))
                    };
                    self.current = Some(QwCameraView {
                        origin: self.desired,
                        angles,
                        chase,
                        target_slot: self.slot,
                    });
                    result.angles = raw_command_angles_to_contract(&angles);
                    result.forward_move = 0.0;
                    result.side_move = 0.0;
                    result.up_move = 0.0;
                }
            }
        }
        self.finish(&result, frame.users);
        result
    }

    fn finish(&mut self, command: &QwUserCommand, users: &HashMap<i64, QwCameraPlayer>) {
        if (command.buttons as i64 & 1) != 0 {
            if (self.old_buttons & 1) != 0 {
                return;
            }
            self.old_buttons |= 1;
            if self.tracking {
                self.unlock();
                return;
            }
            self.tracking = true;
        } else {
            self.old_buttons &= !1;
            if !self.tracking {
                return;
            }
        }
        if self.options.qw_hightrack() != 0 {
            self.high_target(users);
            return;
        }
        if self.locked {
            if (command.buttons as i64 & 2) != 0 && (self.old_buttons & 2) != 0 {
                return;
            }
            if (command.buttons as i64 & 2) == 0 {
                self.old_buttons &= !2;
                return;
            }
            self.old_buttons |= 2;
        }
        let start = if self.locked {
            (self.slot + 1) % 32
        } else {
            self.slot
        };
        for offset in 0..32 {
            let slot = (start + offset) % 32;
            if Self::eligible(users.get(&slot)) {
                self.lock(slot);
                return;
            }
        }
        self.print("No target found ...\n");
        self.tracking = false;
        self.locked = false;
        self.current = None;
    }
}

fn target_origin(state: &QwPlayerState) -> Vec3 {
    Vec3 {
        x: state.origin[0] as f32,
        y: state.origin[1] as f32,
        z: state.origin[2] as f32,
    }
}

fn raw_command_angles(command: &quake_network::qw_delta::QwUsercmd) -> Vec3 {
    Vec3 {
        x: command.angles[0],
        y: command.angles[1],
        z: command.angles[2],
    }
}

fn raw_command_angles_to_contract(angles: &Vec3) -> quake_contracts::math::Vec3 {
    *angles
}

// ---------------------------------------------------------------------------
// qw-downloads.ts
// ---------------------------------------------------------------------------

/// `QwDownloadReceiver` outcome rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwDownloadOutcome {
    Available,
    Waiting,
    Complete,
    Missing,
    Skipped,
}

/// Permission category for a download path.
pub fn qw_download_permission_category(path: &str) -> &'static str {
    if path.starts_with("skins/") {
        "player"
    } else if path.starts_with("sound/") {
        "sound"
    } else if path.starts_with("maps/") {
        "map"
    } else {
        "model"
    }
}

/// `downloadPath` + `QwDownloadReceiver.request` path validation.
pub fn qw_download_path_ok(path: &str, category: &str) -> bool {
    if category == "model" && path.starts_with('*') {
        return false;
    }
    if path.is_empty()
        || !path
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "+./-".contains(ch))
        || !path.contains('/')
        || path.contains("..")
        || (category == "skin" && !path.starts_with("skins/"))
        || (category == "sound" && !path.starts_with("sound/"))
        || (category == "model" && (path.starts_with("skins/") || path.starts_with("sound/")))
    {
        return false;
    }
    true
}

/// `QwDownloadOptions` (`qw-downloads.ts`): provisioned writable roots,
/// policy flags and the staging size cap. The `exists` / `sendCommand` /
/// `print` / `permission` callbacks stay behind the receiver seam (the
/// lifecycle core records them as `exists` / `sent_commands` / `printed`
/// / `permitted`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QwDownloadOptions {
    pub game_root: String,
    pub skin_root: String,
    pub maximum_bytes: Option<usize>,
    pub demo_recording: bool,
    pub demo_playback: bool,
    pub noskins: bool,
    pub permitted: bool,
}

impl QwDownloadOptions {
    /// New options with default size cap and permissive policies.
    pub fn new(game_root: String, skin_root: String) -> Self {
        QwDownloadOptions {
            game_root,
            skin_root,
            maximum_bytes: None,
            demo_recording: false,
            demo_playback: false,
            noskins: false,
            permitted: true,
        }
    }

    /// Effective staging cap (`maximumBytes ?? 64 * 1024 * 1024`).
    pub fn effective_maximum_bytes(&self) -> usize {
        self.maximum_bytes.unwrap_or(64 * 1024 * 1024)
    }
}

/// `QwDownloadReceiver`: cl_parse.c transfer lifecycle over shared
/// contained staging.
pub struct QwDownloadReceiver {
    active: Option<QwDownloadTransfer>,
    generation: i64,
    waiting_block: bool,
    paused: Option<(String, String)>,
    resume_requested: bool,
    demo_recording: bool,
    demo_playback: bool,
    noskins: bool,
    permitted: bool,
    exists: HashSet<String>,
    sent_commands: Vec<String>,
    printed: Vec<String>,
    received_bytes: Vec<u8>,
}

struct QwDownloadTransfer {
    category: String,
    path: String,
    percent: i64,
    bytes: usize,
}

impl QwDownloadReceiver {
    /// New receiver with policy flags.
    pub fn new(
        demo_recording: bool,
        demo_playback: bool,
        noskins_zero: bool,
        permitted: bool,
    ) -> Self {
        QwDownloadReceiver {
            active: None,
            generation: 0,
            waiting_block: false,
            paused: None,
            resume_requested: false,
            demo_recording,
            demo_playback,
            noskins: noskins_zero,
            permitted,
            exists: HashSet::new(),
            sent_commands: Vec::new(),
            printed: Vec::new(),
            received_bytes: Vec::new(),
        }
    }

    /// New receiver from its options (`QwDownloadOptions`).
    pub fn from_options(options: &QwDownloadOptions) -> Self {
        Self::new(
            options.demo_recording,
            options.demo_playback,
            options.noskins,
            options.permitted,
        )
    }

    /// Mark a path as locally available.
    pub fn mark_exists(&mut self, path: &str) {
        self.exists.insert(path.to_string());
    }

    /// Commands sent on the control channel.
    pub fn sent_commands(&self) -> &[String] {
        &self.sent_commands
    }

    /// Printed messages.
    pub fn printed(&self) -> &[String] {
        &self.printed
    }

    /// Received payload bytes.
    pub fn received_bytes(&self) -> &[u8] {
        &self.received_bytes
    }

    /// `cancel()`.
    pub fn cancel(&mut self) {
        if self.paused.is_some() {
            return;
        }
        let transfer = self.active.take();
        let waiting = self.waiting_block;
        self.close();
        if let Some(transfer) = transfer {
            self.paused = Some((transfer.path, transfer.category));
            self.waiting_block = waiting;
        }
    }

    /// `retry()`.
    pub fn retry(&mut self) -> Result<QwDownloadOutcome, String> {
        let paused = match self.paused.take() {
            None => return Ok(QwDownloadOutcome::Skipped),
            Some(paused) => paused,
        };
        let (path, category) = paused;
        if self.waiting_block {
            self.resume_requested = true;
            self.paused = Some((path, category));
            return Ok(QwDownloadOutcome::Waiting);
        }
        self.resume_requested = false;
        self.request(&path, &category)
    }

    /// `request(path, category)`.
    pub fn request(&mut self, path: &str, category: &str) -> Result<QwDownloadOutcome, String> {
        if self.active.is_some() {
            return Err("QuakeWorld download already active".to_string());
        }
        if category == "model" && path.starts_with('*') {
            return Ok(QwDownloadOutcome::Skipped);
        }
        if !qw_download_path_ok(path, category) {
            return Err("Invalid QuakeWorld download path or category".to_string());
        }
        let generation = self.generation;
        if self.exists.contains(path) {
            return Ok(if generation == self.generation {
                QwDownloadOutcome::Available
            } else {
                QwDownloadOutcome::Skipped
            });
        }
        if generation != self.generation {
            return Ok(QwDownloadOutcome::Skipped);
        }
        let permission_category = if category == "skin" {
            "player"
        } else if path.starts_with("maps/") {
            "map"
        } else {
            category
        };
        let _ = permission_category;
        if !self.permitted {
            self.printed.push(format!(
                "Skipping QuakeWorld download {}: local permission\n",
                path
            ));
            return Ok(QwDownloadOutcome::Skipped);
        }
        if self.demo_recording || self.demo_playback || (category == "skin" && self.noskins) {
            self.printed.push(format!(
                "Skipping QuakeWorld download {}: demo or skin policy\n",
                path
            ));
            return Ok(QwDownloadOutcome::Skipped);
        }
        self.active = Some(QwDownloadTransfer {
            category: category.to_string(),
            path: path.to_string(),
            percent: 0,
            bytes: 0,
        });
        self.waiting_block = true;
        self.sent_commands.push(format!("download {}", path));
        Ok(QwDownloadOutcome::Waiting)
    }

    /// `receive(result)`.
    pub fn receive(&mut self, percent: i64, bytes: &[u8]) -> Result<QwDownloadOutcome, String> {
        if self.demo_playback {
            self.close();
            return Ok(QwDownloadOutcome::Waiting);
        }
        self.waiting_block = false;
        if self.paused.is_some() {
            if self.resume_requested {
                return match self.retry()? {
                    QwDownloadOutcome::Waiting => Ok(QwDownloadOutcome::Waiting),
                    QwDownloadOutcome::Available => Ok(QwDownloadOutcome::Complete),
                    _ => Ok(QwDownloadOutcome::Missing),
                };
            }
            return Ok(QwDownloadOutcome::Waiting);
        }
        let transfer = match self.active.as_ref() {
            None => return Err("Unsolicited QuakeWorld download".to_string()),
            Some(transfer) => transfer,
        };
        let (path, prior_percent) = (transfer.path.clone(), transfer.percent);
        if percent < prior_percent || percent > 100 || bytes.len() > 768 {
            self.close();
            return Err("Invalid QuakeWorld download block".to_string());
        }
        if !self.permitted {
            self.close();
            return Ok(QwDownloadOutcome::Missing);
        }
        if let Some(transfer) = self.active.as_mut() {
            transfer.bytes += bytes.len();
            transfer.percent = percent;
        }
        self.received_bytes.extend_from_slice(bytes);
        if percent != 100 {
            self.waiting_block = true;
            self.sent_commands.push("nextdl".to_string());
            return Ok(QwDownloadOutcome::Waiting);
        }
        let _ = path;
        self.active = None;
        Ok(QwDownloadOutcome::Complete)
    }

    /// `close()`.
    pub fn close(&mut self) {
        self.paused = None;
        self.resume_requested = false;
        self.waiting_block = false;
        self.generation += 1;
        self.active = None;
    }

    /// Current transfer progress percent.
    pub fn progress_percent(&self) -> Option<i64> {
        self.active.as_ref().map(|transfer| transfer.percent)
    }
}

// ---------------------------------------------------------------------------
// qw-client.ts
// ---------------------------------------------------------------------------

/// QW client connection phase (`ApplicationNetworkPhase` in
/// `types.ts`): `challenging`, `connecting`, `loading`, `active`,
/// `closed`, `rejected`. The QW client leg drives
/// `connecting` -> `loading` -> `active` (plus `closed`/`rejected`);
/// `challenging` is kept for the shared phase shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwClientPhase {
    Challenging,
    Connecting,
    Loading,
    Active,
    Rejected,
    Closed,
}

/// `QwClientNetworkOptions` (`qw-client.ts`): `qport` and idle timeout.
/// The `transport` / `remote` / `host` / `userinfo` members stay behind
/// the `QwDatagramTransport` / `QwApplicationClientHost` seams.
#[derive(Clone, Debug, PartialEq)]
pub struct QwClientNetworkOptions {
    pub qport: i64,
    pub timeout_milliseconds: Option<f64>,
}

impl QwClientNetworkOptions {
    /// New options with the default idle timeout.
    pub fn new(qport: i64) -> Self {
        QwClientNetworkOptions {
            qport,
            timeout_milliseconds: None,
        }
    }

    /// Effective idle window (`timeoutMilliseconds ?? 120000`).
    pub fn effective_timeout(&self) -> f64 {
        self.timeout_milliseconds.unwrap_or(120_000.0)
    }
}

/// `QwClientNetwork` state machine core: handshake lifecycle,
/// timeout, command bookkeeping, and download queue state. Datagram
/// transport, the `QuakeWorldConnectClient` / `QuakeWorldChannel` /
/// `QuakeWorldDecoder` wire layers, and the demo recording sink stay
/// behind the `QwDatagramTransport` / sibling seams; this core owns
/// the `qw-client.ts` decisions that are pure over those seams
/// (phase transitions, userinfo diff, precache/download queue,
/// stufftext classification, delta bookkeeping).
pub struct QwClientNetwork {
    phase: QwClientPhase,
    qport: i64,
    connected: bool,
    last_received: Option<f64>,
    last_sent: f64,
    userinfo: String,
    begun: bool,
    downloads_planned: Vec<String>,
    download_index: usize,
    download_category: String,
    download_active: bool,
    last_delta: Option<i64>,
    oldest: QwUserCommand,
    previous: QwUserCommand,
    commands: HashMap<i64, QwUserCommand>,
    pub max_clients: i64,
    disconnected_reason: Option<String>,
    skin_pass_pending: bool,
    server_count: Option<i64>,
    models: Vec<String>,
    sounds: Vec<String>,
    recording_waiting: bool,
}

/// Datagram transport seam for QW (`DatagramTransport<IpAddress>`).
pub trait QwDatagramTransport {
    /// Send a datagram.
    fn qw_send(&mut self, bytes: &[u8]);
}

/// One `stufftext` line classification (`records` in `qw-client.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QwClientStufftextAction {
    /// Forward `args.slice(1).join(" ")` on the reliable lane
    /// (`cmd prespawn|spawn` with a matching `serverCount`).
    ForwardCommand(String),
    /// Set the skin-pass flag (`skins`).
    RequestSkins,
    /// Enter `loading` and send `new` (`reconnect`).
    Reconnect,
    /// `fullserverinfo` and empty lines: ignored.
    Ignored,
    /// Anything else: `Unhandled QW server command: <line>\n` via
    /// `host.print`.
    Unhandled(String),
}

/// Precache-list outcome (`records` sound/model arm).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QwClientPrecacheOutcome {
    /// `next != 0`: send `soundlist|modellist <serverCount> <next>`.
    Continue(String),
    /// `next == 0`: download queue planned for the category.
    StartDownloads,
}

/// Whether a payload is out-of-band (`poll` in `qw-client.ts`:
/// length >= 4 and LE int32 == -1).
pub fn qw_payload_is_oob(payload: &[u8]) -> bool {
    payload.len() >= 4 && i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) == -1
}

/// Spectator-teleport reliable bytes (`submit` in `qw-client.ts`:
/// byte 6 plus three coords in a 7-byte `SizeBuf`).
pub fn qw_spectator_teleport_bytes(origin: Vec3) -> Vec<u8> {
    let mut buf = SizeBuf::new(7);
    buf.write_byte(6);
    buf.write_coord(origin.x);
    buf.write_coord(origin.y);
    buf.write_coord(origin.z);
    buf.bytes().to_vec()
}

impl QwClientNetwork {
    /// New client network state.
    pub fn new(qport: i64) -> Self {
        QwClientNetwork {
            phase: QwClientPhase::Connecting,
            qport,
            connected: false,
            last_received: None,
            last_sent: f64::NEG_INFINITY,
            userinfo: String::new(),
            begun: false,
            downloads_planned: Vec::new(),
            download_index: 0,
            download_category: String::new(),
            download_active: false,
            last_delta: None,
            oldest: qw_idle_command(),
            previous: qw_idle_command(),
            commands: HashMap::new(),
            max_clients: 0,
            disconnected_reason: None,
            skin_pass_pending: false,
            server_count: None,
            models: Vec::new(),
            sounds: Vec::new(),
            recording_waiting: false,
        }
    }

    /// New client network state from its options (`QwClientNetworkOptions`).
    pub fn from_options(options: &QwClientNetworkOptions) -> Self {
        Self::new(options.qport)
    }

    /// Current phase.
    pub fn phase(&self) -> QwClientPhase {
        self.phase
    }

    /// Qport.
    pub fn qport(&self) -> i64 {
        self.qport
    }

    /// Wire descriptor.
    pub fn wire(&self) -> &'static str {
        "source q1-quakeworld v28"
    }

    /// Role descriptor.
    pub fn role(&self) -> &'static str {
        "client"
    }

    /// Note received media for timeout tracking.
    pub fn note_received(&mut self, now_milliseconds: f64) {
        self.last_received = Some(now_milliseconds);
    }

    /// Seed `last_received` on first `poll` (`this.lastReceived ??= now`).
    pub fn note_received_if_absent(&mut self, now_milliseconds: f64) {
        if self.last_received.is_none() {
            self.last_received = Some(now_milliseconds);
        }
    }

    /// Last-received watermark (`None` before the first poll).
    pub fn last_received(&self) -> Option<f64> {
        self.last_received
    }

    /// Timeout check (`poll` in `qw-client.ts`: `now - lastReceived >
    /// timeoutMilliseconds ?? 120000`); the disconnect reason is
    /// `"Connection timed out"`.
    pub fn timed_out(&self, now_milliseconds: f64, timeout_milliseconds: f64) -> Option<String> {
        self.last_received
            .filter(|last| now_milliseconds - last > timeout_milliseconds)
            .map(|_| "Connection timed out".to_string())
    }

    /// Timeout with the `QwClientNetworkOptions` default.
    pub fn timed_out_with_options(
        &self,
        now_milliseconds: f64,
        timeout_milliseconds: Option<f64>,
    ) -> Option<String> {
        self.timed_out(now_milliseconds, timeout_milliseconds.unwrap_or(120_000.0))
    }

    /// Enter `loading` (handshake connected, server-data, `reconnect`).
    pub fn enter_loading(&mut self) {
        self.phase = QwClientPhase::Loading;
    }

    /// Enter `challenging` (shared phase shape; the QW leg itself
    /// starts at `connecting`).
    pub fn enter_challenging(&mut self) {
        self.phase = QwClientPhase::Challenging;
    }

    /// Mark the connection active (`packet-entities` arm).
    pub fn activate(&mut self) {
        self.phase = QwClientPhase::Active;
        self.connected = true;
    }

    /// Reject the connection (`poll` handshake `rejected` arm).
    pub fn reject(&mut self, reason: &str) {
        self.phase = QwClientPhase::Rejected;
        self.disconnected_reason = Some(reason.to_string());
    }

    /// Close the connection.
    pub fn close(&mut self) {
        self.phase = QwClientPhase::Closed;
        self.connected = false;
    }

    /// Server disconnect (`disconnect` arm: `closed` + host notice).
    pub fn handle_disconnect(&mut self) {
        self.phase = QwClientPhase::Closed;
        self.disconnected_reason = Some("Server disconnected".to_string());
    }

    /// `close` drop command (`close` in `qw-client.ts`): `drop` is sent
    /// when connected and not already `closed`.
    pub fn close_drop_command(&self) -> Option<&'static str> {
        if self.connected && self.phase != QwClientPhase::Closed {
            Some("drop")
        } else {
            None
        }
    }

    /// Authoritative `publish` rejection (`publish` in `qw-client.ts`
    /// always throws; the remote client carries no world).
    pub fn reject_publish(&self) -> Result<(), String> {
        Err("Remote client cannot publish authoritative state".to_string())
    }

    /// Whether the connection is live.
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Track a sent user command (`submit` in `qw-client.ts`): store
    /// under `sequence` and prune `<= sequence - 64`. The
    /// oldest/previous bases for the *next* move come from
    /// [`Self::move_base`], which reads the map at `sequence - 2` /
    /// `sequence - 1` and falls back to idle.
    pub fn track_command(&mut self, sequence: i64, command: QwUserCommand) {
        self.commands.insert(sequence, command);
        self.prune_commands(sequence);
    }

    /// Move bases for one `submit` (`commands.get(sequence - 2) ??
    /// idle`, `commands.get(sequence - 1) ?? idle`).
    pub fn move_base(&self, sequence: i64) -> (QwUserCommand, QwUserCommand) {
        let oldest = self
            .commands
            .get(&(sequence - 2))
            .cloned()
            .unwrap_or_else(qw_idle_command);
        let previous = self
            .commands
            .get(&(sequence - 1))
            .cloned()
            .unwrap_or_else(qw_idle_command);
        (oldest, previous)
    }

    /// Oldest tracked command (delta base).
    pub fn oldest(&self) -> &QwUserCommand {
        &self.oldest
    }

    /// Previous tracked command.
    pub fn previous(&self) -> &QwUserCommand {
        &self.previous
    }

    /// Look up a tracked command by sequence.
    pub fn command_at(&self, sequence: i64) -> Option<&QwUserCommand> {
        self.commands.get(&sequence)
    }

    /// Tracked command count.
    pub fn command_count(&self) -> usize {
        self.commands.len()
    }

    /// Prune commands `<= sequence - 64` (`submit` cleanup and
    /// `QuakeWorldDecoder.recordDeltaRequest` window).
    pub fn prune_commands(&mut self, sequence: i64) {
        let cutoff = sequence - 64;
        self.commands.retain(|seq, _| *seq > cutoff);
    }

    /// Prune a single acknowledged sequence (prediction ack runs
    /// through the host seam; this core just drops the row).
    pub fn acknowledge(&mut self, sequence: i64) {
        self.commands.remove(&sequence);
    }

    /// Whether a `submit` may send (`state === "active"`).
    pub fn can_submit(&self) -> bool {
        self.phase == QwClientPhase::Active
    }

    /// `submit` single-player gate (`commands.length > 1`).
    pub fn check_submit_count(count: usize) -> Result<(), String> {
        if count > 1 {
            Err("A QW connection carries one player".to_string())
        } else {
            Ok(())
        }
    }

    /// Delta-request base (`submit` in `qw-client.ts`):
    /// `!recordingWaiting && lastDelta !== null &&
    /// sequence - lastDelta < 63 ? lastDelta : null`.
    pub fn delta_request(&self, sequence: i64) -> Option<i64> {
        if self.recording_waiting {
            return None;
        }
        let last = self.last_delta?;
        if sequence - last < 63 {
            Some(last)
        } else {
            None
        }
    }

    /// Last packet-entity sequence (`packet-entities` arm).
    pub fn last_delta(&self) -> Option<i64> {
        self.last_delta
    }

    /// `packet-entities`: record the sequence and enter `active`.
    pub fn note_packet_entities(&mut self, sequence: i64) {
        self.last_delta = Some(sequence);
        self.phase = QwClientPhase::Active;
    }

    /// `invalid-delta`: forget the delta base.
    pub fn note_invalid_delta(&mut self) {
        self.last_delta = None;
    }

    /// Keepalive due (`poll` tail): `connected && canPacket &&
    /// (state !== "active" || now - lastSent >= 1000)`. `can_packet`
    /// is the `QuakeWorldChannel.canPacket` seam value.
    pub fn keepalive_due(&self, now_milliseconds: f64, can_packet: bool) -> bool {
        self.connected
            && can_packet
            && (self.phase != QwClientPhase::Active || now_milliseconds - self.last_sent >= 1000.0)
    }

    /// Reliable string-command bytes (`command` in `qw-client.ts`):
    /// gated on `connected`, 1450-byte `SizeBuf` via
    /// [`qw_client_string_command`]. The caller queues them on the
    /// `QuakeWorldChannel` reliable lane.
    pub fn command_bytes(&self, text: &str) -> Result<Vec<u8>, String> {
        if !self.connected {
            return Err("QuakeWorld client is not connected".to_string());
        }
        let mut buf = SizeBuf::new(1450);
        qw_client_string_command(&mut buf, text);
        Ok(buf.bytes().to_vec())
    }

    /// Plan downloads from server data (untyped; use
    /// [`Self::plan_downloads_with_category`] for the TS queue).
    /// Activates the queue so the original
    /// `plan_downloads` / `next_download` / `advance_download`
    /// sequence keeps working.
    pub fn plan_downloads(&mut self, paths: Vec<String>) {
        self.downloads_planned = paths;
        self.download_index = 0;
        self.download_active = true;
    }

    /// Typed download queue (`downloads` in `qw-client.ts`:
    /// `{ paths, category, index }`).
    pub fn plan_downloads_with_category(&mut self, paths: Vec<String>, category: &str) {
        self.downloads_planned = paths;
        self.download_index = 0;
        self.download_category = category.to_string();
        self.download_active = true;
    }

    /// Whether a download queue is live (`downloads !== null`).
    pub fn download_queue_active(&self) -> bool {
        self.download_active
    }

    /// Active download category (`"sound" | "model" | "skin"`).
    pub fn download_category(&self) -> Option<&str> {
        if self.download_active {
            Some(self.download_category.as_str())
        } else {
            None
        }
    }

    /// Planned paths for the active queue.
    pub fn download_paths(&self) -> &[String] {
        &self.downloads_planned
    }

    /// Current queue index.
    pub fn download_index(&self) -> usize {
        self.download_index
    }

    /// Next planned download.
    pub fn next_download(&self) -> Option<&str> {
        if !self.download_active {
            return None;
        }
        self.downloads_planned
            .get(self.download_index)
            .map(String::as_str)
    }

    /// Advance the download plan.
    pub fn advance_download(&mut self) {
        self.download_index += 1;
    }

    /// Clear the download queue (`downloads = null`).
    pub fn clear_downloads(&mut self) {
        self.downloads_planned.clear();
        self.download_index = 0;
        self.download_category.clear();
        self.download_active = false;
    }

    /// `resumeDownloads` skip predicate: paths starting with `*`
    /// (and empty slots) never reach `host.downloads.request`.
    pub fn download_path_skipped(path: &str) -> bool {
        path.is_empty() || path.starts_with('*')
    }

    /// Sound download paths (`sound/<name>` per precache entry).
    pub fn sound_download_paths(names: &[String]) -> Vec<String> {
        names.iter().map(|name| format!("sound/{name}")).collect()
    }

    /// `soundlist <serverCount> <next>` / `modellist <serverCount>
    /// <next>` continuation command.
    pub fn precache_continue_command(is_sound: bool, server_count: i64, next: i64) -> String {
        let verb = if is_sound { "soundlist" } else { "modellist" };
        format!("{verb} {server_count} {next}")
    }

    /// `soundlist <serverCount> 0` after the sound queue drains.
    pub fn modellist_command(server_count: i64) -> String {
        format!("modellist {server_count} 0")
    }

    /// `prespawn <serverCount> 0 <checksum|0>` after the model queue
    /// drains (`checksum` is the `host.gameState` result, `| 0`).
    pub fn prespawn_command(server_count: i64, checksum: i64) -> String {
        format!("prespawn {server_count} 0 {}", checksum)
    }

    /// `begin <serverCount>` after the skin queue drains (when
    /// `!begun && state !== "active"`).
    pub fn begin_command(server_count: i64) -> String {
        format!("begin {server_count}")
    }

    /// `soundlist <serverCount> 0` after server-data.
    pub fn soundlist_command(server_count: i64) -> String {
        format!("soundlist {server_count} 0")
    }

    /// Skill-pass flag (`skinPassPending`).
    pub fn skin_pass_pending(&self) -> bool {
        self.skin_pass_pending
    }

    /// Request a skin pass (`refreshSkins` head: set the flag) or a
    /// server `skins` command.
    pub fn request_skin_pass(&mut self) {
        self.skin_pass_pending = true;
    }

    /// Begin the skin pass (`refreshSkins` tail when idle): clear the
    /// flag and plan the skin queue from the host `skins.names()`.
    /// The caller owns `host.skins.loading(true)` and
    /// `resumeDownloads`.
    pub fn begin_skin_pass(&mut self, names: Vec<String>) {
        self.skin_pass_pending = false;
        self.plan_downloads_with_category(names, "skin");
    }

    /// Whether the skin-finish leg must `begin` (`!begun &&
    /// state !== "active"`).
    pub fn should_begin(&self) -> bool {
        !self.begun && self.phase != QwClientPhase::Active
    }

    /// `begun` flag.
    pub fn has_begun(&self) -> bool {
        self.begun
    }

    /// Mark `begin` sent.
    pub fn set_begun(&mut self, begun: bool) {
        self.begun = begun;
    }

    /// Server count from server-data (`data.serverCount`).
    pub fn server_count(&self) -> Option<i64> {
        self.server_count
    }

    /// Server-data reset (`records` server-data arm, host calls
    /// excluded): validate the slot, then reset models/sounds,
    /// `skinPassPending`, `begun`, `lastDelta`, commands,
    /// oldest/previous, phase `loading`, and the download queue.
    pub fn apply_server_data_reset(
        &mut self,
        server_count: i64,
        player_slot: i64,
    ) -> Result<(), String> {
        if !(0..32).contains(&player_slot) {
            return Err(
                "Remote QW requires native protocol 28 and a valid player slot".to_string(),
            );
        }
        self.server_count = Some(server_count);
        self.models.clear();
        self.sounds.clear();
        self.skin_pass_pending = false;
        self.begun = false;
        self.last_delta = None;
        self.commands.clear();
        self.oldest = qw_idle_command();
        self.previous = qw_idle_command();
        self.phase = QwClientPhase::Loading;
        self.clear_downloads();
        Ok(())
    }

    /// Accumulated model names.
    pub fn models(&self) -> &[String] {
        &self.models
    }

    /// Accumulated sound names.
    pub fn sounds(&self) -> &[String] {
        &self.sounds
    }

    /// Precache list arm (`records` sound/model branch): enforce the
    /// contiguous `first`, extend the list, then either request the
    /// next chunk or plan the download queue.
    pub fn apply_precache_list(
        &mut self,
        is_sound: bool,
        first: i64,
        names: &[String],
        next: i64,
    ) -> Result<QwClientPrecacheOutcome, String> {
        let server_count = self
            .server_count
            .ok_or_else(|| "QW list before serverdata".to_string())?;
        let len = if is_sound {
            self.sounds.len()
        } else {
            self.models.len()
        } as i64;
        if first != len {
            return Err("Non-contiguous QW precache list".to_string());
        }
        let list = if is_sound {
            &mut self.sounds
        } else {
            &mut self.models
        };
        list.extend_from_slice(names);
        if next != 0 {
            return Ok(QwClientPrecacheOutcome::Continue(
                Self::precache_continue_command(is_sound, server_count, next),
            ));
        }
        let paths = if is_sound {
            Self::sound_download_paths(list)
        } else {
            list.clone()
        };
        let category = if is_sound { "sound" } else { "model" };
        self.plan_downloads_with_category(paths, category);
        Ok(QwClientPrecacheOutcome::StartDownloads)
    }

    /// Classify one `stufftext` line (`records` stufftext arm).
    /// `server_count` is `data.serverCount` (`None` before
    /// server-data, which never forwards `cmd`).
    pub fn classify_stufftext_line(
        line: &str,
        server_count: Option<i64>,
    ) -> QwClientStufftextAction {
        let args = quake_world_command_arguments(line);
        let name = args.first().map(String::as_str).unwrap_or("");
        if name == "cmd" {
            let second = args.get(1).map(String::as_str).unwrap_or("");
            if second == "prespawn" || second == "spawn" {
                let rest_digits = args
                    .iter()
                    .skip(2)
                    .all(|value| !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()));
                if rest_digits {
                    let count_matches = match (server_count, args.get(2)) {
                        (Some(count), Some(raw)) => raw.parse::<i64>() == Ok(count),
                        _ => false,
                    };
                    if count_matches {
                        return QwClientStufftextAction::ForwardCommand(args[1..].join(" "));
                    }
                }
            }
        }
        match name {
            "skins" => QwClientStufftextAction::RequestSkins,
            "reconnect" => QwClientStufftextAction::Reconnect,
            "" | "fullserverinfo" => QwClientStufftextAction::Ignored,
            _ => QwClientStufftextAction::Unhandled(line.to_string()),
        }
    }

    /// Handle a `stufftext` payload: classify each `\n`-split line,
    /// apply the `skins` / `reconnect` state legs, and collect the
    /// actions for the host (`ForwardCommand` -> `command`,
    /// `Unhandled` -> `host.print`). `Reconnect` also enters
    /// `loading` and yields the `new` forward command.
    pub fn handle_stufftext(&mut self, text: &str) -> Vec<QwClientStufftextAction> {
        let mut out = Vec::new();
        for line in text.split('\n') {
            let action = Self::classify_stufftext_line(line, self.server_count);
            match &action {
                QwClientStufftextAction::RequestSkins => self.request_skin_pass(),
                QwClientStufftextAction::Reconnect => {
                    self.enter_loading();
                    out.push(action);
                    out.push(QwClientStufftextAction::ForwardCommand("new".to_string()));
                    continue;
                }
                _ => {}
            }
            out.push(action);
        }
        out
    }

    /// Userinfo string (raw, unvalidated; see [`Self::sync_userinfo`]
    /// for the `poll` leg).
    pub fn set_userinfo(&mut self, userinfo: String) {
        self.userinfo = userinfo;
    }

    /// Full `syncUserinfo` (`poll` head): validate `/["\n\r"]/` ,
    /// early-out on identical text, and the connected `setinfo`
    /// diff. Returns the `setinfo "k" "v"` commands to send when
    /// connected; when disconnected only the stored string changes
    /// (the `QuakeWorldConnectClient` is rebuilt by the caller
    /// preserving its state). `quakeWorldInfo` is reused from the
    /// sibling handshake module.
    pub fn sync_userinfo(&mut self, new_text: &str) -> Result<Vec<String>, String> {
        if new_text.contains('"') || new_text.contains('\n') || new_text.contains('\r') {
            return Err("Invalid QW userinfo".to_string());
        }
        if new_text == self.userinfo {
            return Ok(Vec::new());
        }
        let commands = if self.connected {
            let previous = quake_world_info(&self.userinfo);
            let current = quake_world_info(new_text);
            let mut keys = std::collections::BTreeSet::new();
            keys.extend(previous.keys().cloned());
            keys.extend(current.keys().cloned());
            let mut cmds = Vec::new();
            for key in keys {
                let value = current.get(&key).cloned().unwrap_or_default();
                if previous.get(&key).map(String::as_str) != Some(value.as_str()) {
                    cmds.push(format!("setinfo \"{key}\" \"{value}\""));
                }
            }
            cmds
        } else {
            Vec::new()
        };
        self.userinfo = new_text.to_string();
        Ok(commands)
    }

    /// Recording-waiting flag (`recordingWaiting`): `true` after an
    /// active `attach` until a non-delta `packet-entities` frame.
    pub fn is_recording_waiting(&self) -> bool {
        self.recording_waiting
    }

    /// `recording.attach` state leg (sink presence is the caller's;
    /// the TS gate is `state === "closed" || "rejected"` throws, and
    /// `waiting = state === "active"`, `lastDelta = null`).
    pub fn recording_attach(&mut self) -> Result<bool, String> {
        if self.phase == QwClientPhase::Closed || self.phase == QwClientPhase::Rejected {
            return Err("QuakeWorld recording cannot attach".to_string());
        }
        self.recording_waiting = self.phase == QwClientPhase::Active;
        self.last_delta = None;
        Ok(self.recording_waiting)
    }

    /// Clear the recording-waiting flag (non-delta first frame).
    pub fn note_recording_frame(&mut self) {
        self.recording_waiting = false;
    }

    /// Set the recording-waiting flag directly (tests / drain legs).
    pub fn set_recording_waiting(&mut self, waiting: bool) {
        self.recording_waiting = waiting;
    }

    /// Disconnected reason recorded by `poll` / `records`.
    pub fn disconnected_reason(&self) -> Option<&str> {
        self.disconnected_reason.as_deref()
    }

    /// Last sent watermark.
    pub fn last_sent(&self) -> f64 {
        self.last_sent
    }

    /// Record a send watermark.
    pub fn note_sent(&mut self, now_milliseconds: f64) {
        self.last_sent = now_milliseconds;
    }

    /// `transmit` seam: stamp the watermark and hand the bytes to the
    /// transport (the `QuakeWorldChannel.transmit` framing is the
    /// sibling seam).
    pub fn transmit(
        &mut self,
        transport: &mut dyn QwDatagramTransport,
        bytes: &[u8],
        now_milliseconds: f64,
    ) {
        self.note_sent(now_milliseconds);
        transport.qw_send(bytes);
    }
}

fn qw_idle_command() -> QwUserCommand {
    QwUserCommand {
        milliseconds: 0.0,
        angles: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        forward_move: 0.0,
        side_move: 0.0,
        up_move: 0.0,
        buttons: 0.0,
        impulse: 0.0,
    }
}

// ---------------------------------------------------------------------------
// qw-server.ts
// ---------------------------------------------------------------------------

/// Maximum peers admitted per remote address (`MAX_PEERS_PER_ADDRESS`).
pub const QW_MAX_PEERS_PER_ADDRESS: usize = 8;

/// Ping frame sample (`PingFrame`).
#[derive(Clone, Debug, PartialEq)]
pub struct QwPingFrame {
    pub sequence: i64,
    pub sent: f64,
    pub ping: i64,
}

/// Peer aggregate (`peerPing`): mean of completed samples, or 9999
/// before the first sample.
pub fn qw_peer_ping(samples: &[QwPingFrame]) -> i64 {
    let completed: Vec<i64> = samples
        .iter()
        .map(|frame| frame.ping)
        .filter(|ping| *ping > 0)
        .collect();
    if completed.is_empty() {
        9999
    } else {
        (completed.iter().sum::<i64>() as f64 / completed.len() as f64).trunc() as i64
    }
}

/// `QwServerNetwork` peer management core: admission gates, ping
/// aggregation, delta/choke tracking, and chat flood state.
/// Transport and signon encoding stay behind the seams.
pub struct QwServerNetwork {
    peers: Vec<QwPeer>,
    ended: bool,
    max_clients: usize,
}

struct QwPeer {
    address_key: String,
    qport: i64,
    active: bool,
    delta: Option<i64>,
    choked: i64,
    last_received: f64,
    message_level: i64,
    loss_percent: f64,
    ping_frames: Vec<QwPingFrame>,
    chat_tokens: i64,
}

impl QwServerNetwork {
    /// New server network state.
    pub fn new(max_clients: usize) -> Self {
        QwServerNetwork {
            peers: Vec::new(),
            ended: false,
            max_clients,
        }
    }

    /// Active peer count.
    pub fn active_count(&self) -> usize {
        self.peers
            .iter()
            .filter(|peer| {
                let _ = (
                    peer.delta,
                    peer.choked,
                    peer.message_level,
                    peer.loss_percent,
                );
                peer.active
            })
            .count()
    }

    /// Admit a peer: duplicate, full, and per-address caps.
    pub fn admit(&mut self, address_key: &str, qport: i64) -> Result<(), String> {
        if let Some(existing) = self
            .peers
            .iter()
            .find(|peer| peer.address_key == address_key && peer.qport == qport)
        {
            if !existing.active {
                return Err("duplicate".to_string());
            }
            self.remove_peer(address_key, qport);
        }
        if self.peers.len() >= self.max_clients {
            return Err("Server is full".to_string());
        }
        if self
            .peers
            .iter()
            .filter(|peer| peer.address_key == address_key)
            .count()
            >= QW_MAX_PEERS_PER_ADDRESS
        {
            return Err("Too many connections from this address".to_string());
        }
        self.peers.push(QwPeer {
            address_key: address_key.to_string(),
            qport,
            active: true,
            delta: None,
            choked: 0,
            last_received: 0.0,
            message_level: 0,
            loss_percent: 0.0,
            ping_frames: Vec::new(),
            chat_tokens: 0,
        });
        Ok(())
    }

    /// Remove a peer (reconnect or disconnect).
    pub fn remove_peer(&mut self, address_key: &str, qport: i64) {
        self.peers
            .retain(|peer| !(peer.address_key == address_key && peer.qport == qport));
    }

    /// Note a received datagram.
    pub fn note_received(&mut self, address_key: &str, qport: i64, now_milliseconds: f64) {
        if let Some(peer) = self
            .peers
            .iter_mut()
            .find(|peer| peer.address_key == address_key && peer.qport == qport)
        {
            peer.last_received = now_milliseconds;
        }
    }

    /// Complete a ping sample.
    pub fn complete_ping(&mut self, address_key: &str, qport: i64, sequence: i64, ping: i64) {
        if let Some(peer) = self
            .peers
            .iter_mut()
            .find(|peer| peer.address_key == address_key && peer.qport == qport)
        {
            if let Some(frame) = peer
                .ping_frames
                .iter_mut()
                .find(|frame| frame.sequence == sequence)
            {
                frame.ping = ping;
            } else {
                peer.ping_frames.push(QwPingFrame {
                    sequence,
                    sent: 0.0,
                    ping,
                });
            }
        }
    }

    /// Client pings by slot order (admission order).
    pub fn client_pings(&self) -> Vec<i64> {
        self.peers
            .iter()
            .filter(|peer| peer.active)
            .map(|peer| qw_peer_ping(&peer.ping_frames))
            .collect()
    }

    /// Chat flood token drain.
    pub fn chat_allowed(&mut self, address_key: &str, qport: i64) -> bool {
        if let Some(peer) = self
            .peers
            .iter_mut()
            .find(|peer| peer.address_key == address_key && peer.qport == qport)
        {
            peer.chat_tokens = peer.chat_tokens.saturating_sub(1);
            peer.chat_tokens > -10
        } else {
            false
        }
    }

    /// Shut the server down.
    pub fn shutdown(&mut self) {
        self.ended = true;
        self.peers.clear();
    }

    /// Whether the server has ended.
    pub fn ended(&self) -> bool {
        self.ended
    }
}
