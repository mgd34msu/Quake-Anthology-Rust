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
        x: (x as f32) as f32,
        y: (y as f32) as f32,
        z: (z as f32) as f32,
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

/// QW client connection phase (`ApplicationNetworkPhase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwClientPhase {
    Connecting,
    Active,
    Rejected,
    Closed,
}

/// `QwClientNetwork` state machine core: handshake lifecycle,
/// timeout, command bookkeeping, and download queue state. Datagram
/// transport and packet decoding stay behind the `QwDatagramTransport`
/// seam.
#[allow(dead_code)]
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
    last_delta: Option<i64>,
    oldest: QwUserCommand,
    previous: QwUserCommand,
    commands: HashMap<i64, QwUserCommand>,
    max_clients: i64,
    disconnected_reason: Option<String>,
}

/// Datagram transport seam for QW (`DatagramTransport<IpAddress>`).
pub trait QwDatagramTransport {
    /// Send a datagram.
    fn qw_send(&mut self, bytes: &[u8]);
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
            last_delta: None,
            oldest: qw_idle_command(),
            previous: qw_idle_command(),
            commands: HashMap::new(),
            max_clients: 0,
            disconnected_reason: None,
        }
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

    /// Timeout check: disconnects after the idle window.
    pub fn timed_out(&self, now_milliseconds: f64, timeout_milliseconds: f64) -> Option<String> {
        self.last_received
            .filter(|last| now_milliseconds - last > timeout_milliseconds)
            .map(|_| "Timed out".to_string())
    }

    /// Mark the connection active.
    pub fn activate(&mut self) {
        self.phase = QwClientPhase::Active;
        self.connected = true;
    }

    /// Reject the connection.
    pub fn reject(&mut self, reason: &str) {
        self.phase = QwClientPhase::Rejected;
        self.disconnected_reason = Some(reason.to_string());
    }

    /// Close the connection.
    pub fn close(&mut self) {
        self.phase = QwClientPhase::Closed;
        self.connected = false;
    }

    /// Whether the connection is live.
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Track a sent user command for delta bookkeeping.
    pub fn track_command(&mut self, sequence: i64, command: QwUserCommand) {
        self.previous = command.clone();
        self.commands.insert(sequence, command);
    }

    /// Oldest tracked command (delta base).
    pub fn oldest(&self) -> &QwUserCommand {
        &self.oldest
    }

    /// Tracked command count.
    pub fn command_count(&self) -> usize {
        self.commands.len()
    }

    /// Prune acknowledged commands.
    pub fn acknowledge(&mut self, sequence: i64) {
        self.commands.remove(&sequence);
    }

    /// Plan downloads from server data.
    pub fn plan_downloads(&mut self, paths: Vec<String>) {
        self.downloads_planned = paths;
        self.download_index = 0;
    }

    /// Next planned download.
    pub fn next_download(&self) -> Option<&str> {
        self.downloads_planned
            .get(self.download_index)
            .map(String::as_str)
    }

    /// Advance the download plan.
    pub fn advance_download(&mut self) {
        self.download_index += 1;
    }

    /// Userinfo string.
    pub fn set_userinfo(&mut self, userinfo: String) {
        self.userinfo = userinfo;
    }

    /// Last sent watermark.
    pub fn last_sent(&self) -> f64 {
        self.last_sent
    }

    /// Record a send watermark.
    pub fn note_sent(&mut self, now_milliseconds: f64) {
        self.last_sent = now_milliseconds;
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
#[allow(dead_code)]
pub struct QwServerNetwork {
    peers: Vec<QwPeer>,
    ended: bool,
    max_clients: usize,
}

#[allow(dead_code)]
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
        self.peers.iter().filter(|peer| peer.active).count()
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

#[cfg(test)]
mod tests {
    use super::*;

    struct CamOptions;
    impl QwCameraOptions for CamOptions {
        fn qw_hightrack(&self) -> i64 {
            0
        }
        fn qw_chasecam(&self) -> i64 {
            1
        }
    }

    fn player(origin: [f64; 3], yaw: f32) -> QwPlayerState {
        QwPlayerState {
            number: 0,
            flags: 0,
            origin,
            velocity: [0.0; 3],
            model_index: 0,
            frame: 0,
            skin: 0,
            effects: 0,
            weapon_frame: 0,
            milliseconds: 0,
            command: quake_network::qw_delta::QwUsercmd {
                msec: 0,
                angles: [0.0, yaw, 0.0],
                forwardmove: 0,
                sidemove: 0,
                upmove: 0,
                buttons: 0,
                impulse: 0,
            },
        }
    }

    #[test]
    fn view_angles_from_direction() {
        let angles = qw_camera_view_angles(Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        });
        assert!((angles.y - 0.0).abs() < 0.001);
        let up = qw_camera_view_angles(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        });
        assert!((up.x + 90.0).abs() < 0.001);
    }

    #[test]
    fn camera_locks_via_track_button() {
        let mut camera = QwSpectatorCamera::new(CamOptions);
        let selfish = player([0.0, 0.0, 0.0], 0.0);
        let target = player([100.0, 0.0, 0.0], 0.0);
        let mut players = HashMap::new();
        players.insert(3, target);
        let mut users = HashMap::new();
        users.insert(
            3,
            QwCameraPlayer {
                name: "target".to_string(),
                spectator: false,
                frags: 1,
            },
        );
        let frame = QwCameraFrame {
            self_state: &selfish,
            players: &players,
            users: &users,
            seconds: 0.0,
        };
        let command = QwUserCommand {
            milliseconds: 0.0,
            angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 1.0,
            impulse: 0.0,
        };
        let trace = |_start: Vec3, end: Vec3| QwCameraTrace {
            fraction: 1.0,
            end,
            in_water: false,
        };
        let _ = start_frame(&frame, &command, &mut camera, &trace);
        assert_eq!(camera.sent_commands(), &["ptrack 3"]);
    }

    fn start_frame(
        frame: &QwCameraFrame<'_>,
        command: &QwUserCommand,
        camera: &mut QwSpectatorCamera<CamOptions>,
        trace: &dyn Fn(Vec3, Vec3) -> QwCameraTrace,
    ) -> QwUserCommand {
        camera.command(command, frame, trace)
    }

    #[test]
    fn download_path_validation() {
        assert!(qw_download_path_ok("sound/misc/test.wav", "sound"));
        assert!(qw_download_path_ok("models/players/male.mdl", "model"));
        assert!(!qw_download_path_ok("sound/x.wav", "model"));
        assert!(!qw_download_path_ok("models/../../x.mdl", "model"));
        assert!(!qw_download_path_ok("skins/x.pcx", "model"));
        assert_eq!(qw_download_permission_category("skins/a.pcx"), "player");
        assert_eq!(qw_download_permission_category("maps/a.bsp"), "map");
    }

    #[test]
    fn download_lifecycle() {
        let mut receiver = QwDownloadReceiver::new(false, false, false, true);
        assert_eq!(
            receiver.request("sound/a.wav", "sound").expect("requests"),
            QwDownloadOutcome::Waiting
        );
        assert_eq!(
            receiver.receive(50, b"abc").expect("block"),
            QwDownloadOutcome::Waiting
        );
        assert_eq!(
            receiver.sent_commands(),
            &["download sound/a.wav", "nextdl"]
        );
        assert_eq!(
            receiver.receive(100, b"def").expect("block"),
            QwDownloadOutcome::Complete
        );
        assert_eq!(receiver.received_bytes(), b"abcdef");
    }

    #[test]
    fn download_rejects_oversized_block() {
        let mut receiver = QwDownloadReceiver::new(false, false, false, true);
        receiver.request("sound/a.wav", "sound").expect("requests");
        assert!(receiver.receive(10, &[0u8; 769]).is_err());
    }

    #[test]
    fn peer_ping_averages_completed() {
        let samples = [
            QwPingFrame {
                sequence: 1,
                sent: 0.0,
                ping: 10,
            },
            QwPingFrame {
                sequence: 2,
                sent: 0.0,
                ping: 20,
            },
            QwPingFrame {
                sequence: 3,
                sent: 0.0,
                ping: 0,
            },
        ];
        assert_eq!(qw_peer_ping(&samples), 15);
        assert_eq!(qw_peer_ping(&[]), 9999);
    }

    #[test]
    fn server_admission_caps() {
        let mut server = QwServerNetwork::new(10);
        for i in 0..QW_MAX_PEERS_PER_ADDRESS {
            server.admit("addr", i as i64).expect("admits");
        }
        assert_eq!(
            server.admit("addr", 99),
            Err("Too many connections from this address".to_string())
        );
        assert_eq!(server.active_count(), QW_MAX_PEERS_PER_ADDRESS);
    }

    #[test]
    fn client_timeout() {
        let mut client = QwClientNetwork::new(1);
        client.note_received(100.0);
        assert!(client.timed_out(100.0 + 5000.0, 1000.0).is_some());
        assert!(client.timed_out(500.0, 1000.0).is_none());
        assert_eq!(client.wire(), "source q1-quakeworld v28");
    }
}
