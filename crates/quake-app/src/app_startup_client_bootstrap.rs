// Registered in crates/quake-app/src/lib.rs as `pub mod app_startup_client_bootstrap;`.
// SPDX-License-Identifier: GPL-2.0-or-later
//! Client bootstrap live layer.
//! Port of `src/app/bootstrap/client-bootstrap.ts` plus the live
//! owners of its contracts in `startup.ts` (retained-client
//! construction, `routeCommand`, `frontendCommand`,
//! `dispatchApplicationRequest`, `stopRecording`, demo-recording
//! seed/attach guards, `publishPendingSource`,
//! `returnToFrontend`, `activateFrontend`), `input.ts`
//! (`publishClientSeats`/`publishClientPlatform`),
//! `application.ts`/`remote-application.ts` (`ClientSourceLifetime`
//! guards), `gtv-commands.ts` (connect/disconnect matching), and
//! `video-restart.ts` (`ApplicationVideoRestart`, `VideoRestartHost`,
//! `VideoGuestSeat` behind the traits below).
//!
//! The string-shaped kernels (`ClientBootstrap`, `ClientAccounts`,
//! `route_command`, `has_pending_source`) stay for hosts without
//! live owners; the `Live*`/`Bootstrap*` items below are the live
//! port. Rendering/capture/audio/console owners stay host-bound
//! behind opaque handles and the [`SourceLifetime`] /
//! [`RecordingFeed`] seams.
//!
//! Adaptations: TS promises resolve inline (synchronous results),
//! the `WeakMap` account cache keys on the identity session token,
//! `AggregateError` keeps its message list, and detach closures
//! become explicit `detach_*` calls keyed by source token.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::bootstrap::VideoRestartKind;
use quake_contracts::common::CommandDialect;
use quake_contracts::content::ProviderReference;
use quake_contracts::identity::{ClientId, IdentityOwner, SeatId, SessionId};
use quake_network::services_online::Account;

/// `ClientSourcePublicationError`: AggregateError shape (message only).
#[derive(Clone, Debug)]
pub struct ClientSourcePublicationError {
    pub messages: Vec<String>,
}

impl ClientSourcePublicationError {
    pub fn new(errors: &[String]) -> Self {
        Self {
            messages: errors.to_vec(),
        }
    }
    pub fn message(&self) -> String {
        "Client source failed after publication began".to_string()
    }
}

/// `ClientBootstrapSeat` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientBootstrapSeat {
    pub client: String,
    pub seat: String,
    pub prepared: String,
}

/// `ClientInputPublication` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientInputPublication {
    Menu {
        router: String,
        controller_settings: String,
    },
    World {
        input: String,
    },
}

/// `ClientRecordingFeed` in TS (seed/attach facts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientRecordingFeed {
    pub root: String,
    pub seed: String,
}

/// `ClientSourceLifetime` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientSourceLifetime {
    pub capture_map: Option<String>,
    pub has_prepared_recording: bool,
    pub has_prepared_video_restart: bool,
    pub has_prepared_retirement: bool,
}

/// `ClientBootstrap` handle in TS.
#[derive(Clone, Debug)]
pub struct ClientBootstrap {
    pub keys: String,
    pub recording: String,
    pub video_restart: String,
    pub music_controls: String,
    pub capture: String,
    pub identity: String,
    pub session: String,
    pub locals: Vec<ClientBootstrapSeat>,
    pub prepared: String,
    pub renderer: String,
    pub image_settings: String,
    pub controllers: String,
    pub input_devices: String,
    pub settings: String,
    pub has_local_lobby: bool,
    pub has_pending_source: bool,
}

static NEXT_ACCOUNT: AtomicU64 = AtomicU64::new(0);

/// `localClientAccount`: WeakMap-cached per identity, stable account id.
pub struct ClientAccounts {
    map: HashMap<String, String>,
}

impl Default for ClientAccounts {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientAccounts {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn local_client_account(&mut self, identity: &str, session_name: &str) -> String {
        if let Some(existing) = self.map.get(identity) {
            return existing.clone();
        }
        let id = NEXT_ACCOUNT.fetch_add(1, Ordering::Relaxed) + 1;
        let account = format!("account:{id:016x}:{session_name}");
        self.map.insert(identity.to_string(), account.clone());
        account
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Route a command name: known application commands route, else unknown.
pub fn route_command(known: &[&str], name: &str) -> bool {
    known.contains(&name)
}

/// `hasPendingSource` fact: a current source lifetime blocks retirement.
pub fn has_pending_source(current: Option<&ClientSourceLifetime>) -> bool {
    current.is_some()
}

// ------------------------------------------------------------------
// Live port: origins, pending intents, and the retained-client
// machine from `startup.ts`. The kernels above summarize shapes;
// everything below carries the TS decision logic.
// ------------------------------------------------------------------

/// `CommandOrigin` in `contracts/common.ts`, chain-carrying so the
/// `while (origin.kind === "script") origin = origin.caller` unwraps
/// in `routeCommand`/`dispatchApplicationRequest` port exactly.
/// The contracts `CommandOrigin::Script` has no caller edge (same
/// seam as `StartupOrigin` in `app_startup_config`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootstrapOrigin {
    LocalConsole,
    ServerConsole,
    LocalSeat {
        seat: SeatId,
        client: ClientId,
    },
    RemoteClient {
        client: ClientId,
    },
    Script {
        name: String,
        caller: Box<BootstrapOrigin>,
    },
}

impl BootstrapOrigin {
    /// Base origin under any script chain.
    pub fn base(&self) -> &BootstrapOrigin {
        let mut origin = self;
        while let BootstrapOrigin::Script { caller, .. } = origin {
            origin = caller;
        }
        origin
    }

    /// Whether the base origin is a remote client.
    pub fn is_remote_client(&self) -> bool {
        matches!(self.base(), BootstrapOrigin::RemoteClient { .. })
    }

    /// Seat/client pair of the base origin, when it is a local seat.
    pub fn local_seat(&self) -> Option<(SeatId, ClientId)> {
        match self.base() {
            BootstrapOrigin::LocalSeat { seat, client } => Some((seat.clone(), client.clone())),
            _ => None,
        }
    }
}

/// `CommandContext` facts this module consumes (`producer` is
/// provenance only and never consulted for authority in TS).
#[derive(Clone, Debug)]
pub struct BootstrapCommandContext {
    pub session: SessionId,
    pub origin: BootstrapOrigin,
}

/// `DemoRecordingIntent` in `demo-recording-commands.ts`.
#[derive(Clone, Debug)]
pub enum RecordingIntent {
    Record {
        name: Option<String>,
        source: BootstrapCommandContext,
    },
    Rerecord {
        name: String,
        source: BootstrapCommandContext,
    },
    MvdRecord {
        name: String,
        source: BootstrapCommandContext,
    },
    ServerRecord {
        name: String,
        source: BootstrapCommandContext,
    },
    Stop {
        source: BootstrapCommandContext,
    },
    MvdStop {
        source: BootstrapCommandContext,
    },
    ServerStop {
        source: BootstrapCommandContext,
    },
}

impl RecordingIntent {
    /// TS `kind` label.
    pub fn kind(&self) -> &'static str {
        match self {
            RecordingIntent::Record { .. } => "record",
            RecordingIntent::Rerecord { .. } => "rerecord",
            RecordingIntent::MvdRecord { .. } => "mvdrecord",
            RecordingIntent::ServerRecord { .. } => "serverrecord",
            RecordingIntent::Stop { .. } => "stop",
            RecordingIntent::MvdStop { .. } => "mvdstop",
            RecordingIntent::ServerStop { .. } => "serverstop",
        }
    }
}

/// `ScreenCinematicRequest` in `campaign-cinematic.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CinematicRequest {
    pub name: String,
    pub loop_: bool,
    pub hold: bool,
    pub silent: bool,
}

/// `GtvConnectRequest` in `gtv-commands.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GtvConnectRequest {
    pub address: String,
    pub username: String,
    pub password: String,
    pub label: Option<String>,
}

/// A live GTV connection (`gtv.id`/`gtv.label` in `startup.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GtvConnection {
    pub id: u64,
    pub label: String,
}

/// `parseGtvConnect` in `gtv-commands.ts`: `Ok(None)` is the TS
/// `null` (`-h`/`--help`); usage and option errors propagate as
/// `Err` without a trailing newline (callers print with one).
pub fn parse_gtv_connect(
    args: &[String],
    username: &str,
    password: &str,
) -> Result<Option<GtvConnectRequest>, String> {
    let (mut username, mut password) = (username.to_string(), password.to_string());
    let mut label: Option<String> = None;
    let mut index = 0usize;
    while index < args.len() {
        let option = &args[index];
        if option == "--" {
            index += 1;
            break;
        }
        if !option.starts_with('-') {
            break;
        }
        if option == "-h" || option == "--help" {
            return Ok(None);
        }
        if !matches!(
            option.as_str(),
            "-u" | "--user" | "-p" | "--pass" | "-n" | "--name"
        ) {
            return Err(format!("Unknown mvdconnect option: {option}"));
        }
        index += 1;
        let Some(value) = args.get(index) else {
            return Err(format!("Missing value for {option}"));
        };
        if value.contains('\0') || value.chars().any(|c| (c as u32) > 255) {
            return Err("GTV options require non-NUL single-byte text".to_string());
        }
        match option.as_str() {
            "-u" | "--user" => username = value.clone(),
            "-p" | "--pass" => password = value.clone(),
            _ => label = Some(value.clone()),
        }
        index += 1;
    }
    let address = args.get(index);
    if address.is_none_or(|a| a.is_empty()) || index + 1 != args.len() {
        return Err(
            "Usage: mvdconnect [-u user] [-p password] [-n name] <address[:port]>".to_string(),
        );
    }
    Ok(Some(GtvConnectRequest {
        address: address.expect("checked above").clone(),
        username,
        password,
        label,
    }))
}

/// `matchesGtvDisconnect` in `gtv-commands.ts`. Help short-circuits
/// to `false` before the no-connections error, as in TS.
pub fn matches_gtv_disconnect(
    args: &[String],
    current: Option<&GtvConnection>,
) -> Result<bool, String> {
    if args.len() > 1 {
        return Err("Usage: mvdisconnect [-a|--all] [conn_id]".to_string());
    }
    let selected = args.first().map(String::as_str);
    if matches!(selected, Some("-h") | Some("--help")) {
        return Ok(false);
    }
    let Some(current) = current else {
        return Err("No GTV connections.".to_string());
    };
    match selected {
        None => Ok(true),
        Some(value)
            if value == "-a"
                || value == "--all"
                || value == current.id.to_string()
                || value == current.label =>
        {
            Ok(true)
        }
        Some(value) => Err(format!("No such connection ID: {value}")),
    }
}

/// `mapResourcePath` in `options.ts`: backslashes normalize, the
/// charset is `[a-zA-Z0-9_/-]` behind an optional `maps/` prefix
/// and an optional `.bsp` suffix, and `..` segments are rejected.
pub fn map_resource_path(name: &str) -> Result<String, String> {
    let normalized = name.replace('\\', "/");
    let body = normalized.strip_suffix(".bsp").unwrap_or(&normalized);
    let valid = !body.is_empty()
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'-'))
        && !body.split('/').any(|part| part == "..");
    if !valid {
        return Err(format!("Invalid map name: {name}"));
    }
    let prefix = if normalized.starts_with("maps/") {
        ""
    } else {
        "maps/"
    };
    if normalized.ends_with(".bsp") {
        Ok(format!("{prefix}{normalized}"))
    } else {
        Ok(format!("{prefix}{normalized}.bsp"))
    }
}

/// `Q3MapLaunch` in `q3-map-command.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MapLaunch {
    pub game_type: f64,
    pub kill_bots: bool,
    pub single_player: bool,
    pub max_clients: Option<u32>,
    pub cvars: Vec<(String, String)>,
}

/// JS `String(number)` for the values `q3MapLaunch` emits.
fn js_number_string(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_string()
    } else if value == value.trunc() && value.abs() < 1.0e21 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// `q3MapLaunch` in `q3-map-command.ts`. `allowed` is
/// `q3ProductMapCommands(policy)`; `current_game_type` is
/// `Number(g_gametype latched ?? variableString)`. spdevmap follows
/// the single-player branch, which disables cheats.
pub fn q3_map_launch(
    allowed: &[String],
    command: &str,
    current_game_type: f64,
) -> Result<Q3MapLaunch, String> {
    if !allowed.iter().any(|name| name == command) {
        return Err(format!("Unknown Q3 map command: {command}"));
    }
    let single_player = command.starts_with("sp");
    let game_type = if single_player {
        2.0
    } else if current_game_type == 2.0 {
        0.0
    } else {
        current_game_type
    };
    let mut cvars = vec![
        ("g_gametype".to_string(), js_number_string(game_type)),
        (
            "sv_cheats".to_string(),
            if command == "devmap" { "1" } else { "0" }.to_string(),
        ),
    ];
    if single_player {
        cvars.push(("g_doWarmup".to_string(), "0".to_string()));
        cvars.push(("sv_maxclients".to_string(), "8".to_string()));
    }
    Ok(Q3MapLaunch {
        game_type,
        kill_bots: single_player || command == "devmap",
        single_player,
        max_clients: if single_player { Some(8) } else { None },
        cvars,
    })
}

/// Network override of an `initial` pending action (`connect`/`map`
/// in `routeCommand`): offline, or a client kind with its remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingNetwork {
    Offline,
    Client { kind: String, remote: String },
}

/// The `pending` slot (`StartupAction` subset `routeCommand`
/// stages). `options` names the retained options bag the overrides
/// apply to (`game?.options ?? remote?.options ?? model.options`).
#[derive(Clone, Debug)]
pub enum PendingAction {
    Gtv(GtvConnectRequest),
    Frontend,
    Initial {
        options: String,
        network: PendingNetwork,
        map: Option<String>,
        mode: Option<String>,
        q3_launch: Option<Q3MapLaunch>,
        drop_team_arena_skirmish: bool,
    },
    Load {
        path: String,
        source_product: Option<String>,
    },
}

/// A resolved `load` request (`parseLoadRequest` +
/// `saveCommandPath` + `assertLoadPathAllowed`, owned by the saves
/// modules; the host resolves it for the `load` route branch).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadIntent {
    pub path: String,
    pub source_product: Option<String>,
}

/// `ClientDemoIntent` in `demo-commands.ts` (`request` stays with
/// the demo-commands owner; only its identity crosses here).
#[derive(Clone, Debug)]
pub enum DemoIntent {
    Start {
        request: String,
        source: BootstrapCommandContext,
    },
    Stop {
        source: BootstrapCommandContext,
    },
}

/// The five pending slots behind `hasPendingSource` in
/// `startup.ts` (`pending`, `lobbyTransition`, `pendingDemo`,
/// `pendingRecording`, `pendingMovie`).
#[derive(Default)]
pub struct PendingSources {
    pub action: Option<PendingAction>,
    pub lobby_transition: bool,
    pub demo: Option<DemoIntent>,
    pub recording: Option<RecordingIntent>,
    pub movie: Option<CinematicRequest>,
}

impl PendingSources {
    /// `hasPendingSource`: any of the five slots is occupied. The
    /// kernel [`has_pending_source`] above predates this machine;
    /// this is the TS truth (a published source alone does not
    /// count).
    pub fn has_pending_source(&self) -> bool {
        self.action.is_some()
            || self.lobby_transition
            || self.demo.is_some()
            || self.recording.is_some()
            || self.movie.is_some()
    }
}

/// After client construction, a `run` entry with nothing staged
/// seeds the initial launch (`startup.ts` open path).
pub fn seed_initial_pending(pending: &mut PendingSources, entry_is_run: bool, options: String) {
    if pending.action.is_none() && pending.demo.is_none() && entry_is_run {
        pending.action = Some(PendingAction::Initial {
            options,
            network: PendingNetwork::Offline,
            map: None,
            mode: None,
            q3_launch: None,
            drop_team_arena_skirmish: false,
        });
    }
}

/// One step of `publishPendingSource`, in TS order.
#[derive(Debug)]
pub enum PendingStep {
    OpenMovie(CinematicRequest),
    Recording(RecordingIntent),
    RunLobbyTransition,
    Launch(PendingAction),
    PublishDemo(Option<DemoIntent>),
}

/// `publishPendingSource` drain order. Blocked readback/video
/// leaves every slot untouched; each slot is taken before its step
/// runs; the closed/stopping check after the movie keeps the
/// remaining slots; a stopping launch still consumes its action
/// without launching, and the demo step runs only when not
/// stopping. The recording step's preparation clearing is
/// [`clear_recording_preparation_after_publish`].
pub fn drain_pending(
    pending: &mut PendingSources,
    capture_pending_readback: bool,
    video_restart_pending: bool,
    closed_or_stopping_after_movie: bool,
    stopping: bool,
) -> Vec<PendingStep> {
    if capture_pending_readback || video_restart_pending {
        return Vec::new();
    }
    let mut steps = Vec::new();
    if let Some(movie) = pending.movie.take() {
        steps.push(PendingStep::OpenMovie(movie));
    }
    if closed_or_stopping_after_movie {
        return steps;
    }
    if let Some(recording) = pending.recording.take() {
        steps.push(PendingStep::Recording(recording));
    }
    if pending.lobby_transition {
        pending.lobby_transition = false;
        steps.push(PendingStep::RunLobbyTransition);
    }
    if let Some(action) = pending.action.take() {
        if !stopping {
            steps.push(PendingStep::Launch(action));
        }
    }
    if !stopping {
        steps.push(PendingStep::PublishDemo(pending.demo.take()));
    }
    steps
}

/// `publishPendingSource` recording `finally`: the preparation
/// clears only when a recorder exists and reports no path (a null
/// recorder reads `undefined`, which never equals `null`).
pub fn clear_recording_preparation_after_publish(
    recorder_present: bool,
    recorder_path: Option<&str>,
) -> bool {
    recorder_present && recorder_path.is_none()
}

/// Recording dispatch inside `publishPendingSource`: which
/// `ClientDemoRecording` entry an intent drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingDispatch {
    Start,
    Rerecord,
    StartMvd,
    StartServer,
    StopServer,
    StopMvd,
    Stop,
}

impl RecordingIntent {
    /// Dispatch leg for this intent (`stop` is the fallthrough).
    pub fn dispatch(&self) -> RecordingDispatch {
        match self {
            RecordingIntent::Record { .. } => RecordingDispatch::Start,
            RecordingIntent::Rerecord { .. } => RecordingDispatch::Rerecord,
            RecordingIntent::MvdRecord { .. } => RecordingDispatch::StartMvd,
            RecordingIntent::ServerRecord { .. } => RecordingDispatch::StartServer,
            RecordingIntent::ServerStop { .. } => RecordingDispatch::StopServer,
            RecordingIntent::MvdStop { .. } => RecordingDispatch::StopMvd,
            RecordingIntent::Stop { .. } => RecordingDispatch::Stop,
        }
    }
}

/// Host facts `routeCommand` reads (`startup.ts` fields and the
/// prepared command owner). `gtv_current` is already gated on
/// `gtv.source === client.source.current`.
#[derive(Clone, Debug)]
pub struct RouteFacts {
    pub demos_handled: bool,
    pub has_game: bool,
    pub has_remote: bool,
    pub has_frontend_movie: bool,
    pub frontend_movie_paused: bool,
    pub has_client: bool,
    pub platform_is_world: bool,
    pub platform_present: bool,
    pub has_prepared: bool,
    pub dialect: CommandDialect,
    pub options: String,
    pub gtv_current: Option<GtvConnection>,
    pub mvd_username_registered: bool,
    pub mvd_username: String,
    pub mvd_password: Option<String>,
    pub g_gametype: f64,
    pub q3_map_commands: Vec<String>,
}

/// Side effects `routeCommand` performs inline in TS, returned for
/// the host to run in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteEffect {
    RequestQuit,
    /// `frontendMovie.movie.pause(paused)` (the negated status).
    PauseFrontendMovie(bool),
    CloseFrontendMovie,
    MidiInfo,
    /// `in_restart`: release the world or prepared seats, restart
    /// devices, then restart the router when one is published.
    InputRestart {
        world: bool,
        restart_router: bool,
    },
}

/// Outcome of one `routeCommand` call: TS `true` is `handled`;
/// prints carry their trailing newlines; staged slots and
/// `prepared.noteWorldAction()` surface as fields.
#[derive(Debug, Default)]
pub struct RouteOutcome {
    pub handled: bool,
    pub prints: Vec<String>,
    pub pending_action: Option<PendingAction>,
    pub pending_recording: Option<RecordingIntent>,
    pub pending_movie: Option<CinematicRequest>,
    pub effects: Vec<RouteEffect>,
    pub note_world_action: bool,
}

impl RouteOutcome {
    fn handled() -> Self {
        Self {
            handled: true,
            ..Self::default()
        }
    }
    fn printed(text: String) -> Self {
        Self {
            handled: true,
            prints: vec![text],
            ..Self::default()
        }
    }
}

/// `routeCommand` in `startup.ts`. Branch order is load-bearing:
/// remote-client rejection, demos, the eight recording names,
/// frontend cinematic, movie controls, `in_restart`/`midiinfo`,
/// `quit`, GTV connect/disconnect, `disconnect`, then
/// `connect`/`map`/`load`.
/// Throws (`Err`): input commands or `connect` without their
/// retained owners, and an unknown Q3 map command. `resolve_load`
/// is the saves-owned `load` parse (`startup-saves.ts`).
pub fn route_command_live(
    name: &str,
    args: &[String],
    source: &BootstrapCommandContext,
    facts: &RouteFacts,
    resolve_load: &dyn Fn(&[String]) -> Result<LoadIntent, String>,
) -> Result<RouteOutcome, String> {
    if source.origin.is_remote_client() {
        return Ok(RouteOutcome::default());
    }
    if facts.demos_handled {
        return Ok(RouteOutcome::handled());
    }
    if matches!(
        name,
        "record"
            | "rerecord"
            | "stop"
            | "stoprecord"
            | "mvdrecord"
            | "mvdstop"
            | "serverrecord"
            | "serverstop"
    ) {
        let mut outcome = RouteOutcome::handled();
        outcome.note_world_action = true;
        if matches!(name, "record" | "rerecord" | "mvdrecord" | "serverrecord") {
            let filename = args.first().cloned();
            if args.len() > 1 || (name != "record" && filename.is_none()) {
                return Ok(RouteOutcome::printed(format!("Usage: {name} <name>\n")));
            }
            outcome.pending_recording = Some(match (name, filename) {
                ("rerecord", Some(file)) => RecordingIntent::Rerecord {
                    name: file,
                    source: source.clone(),
                },
                ("mvdrecord", Some(file)) => RecordingIntent::MvdRecord {
                    name: file,
                    source: source.clone(),
                },
                ("serverrecord", Some(file)) => RecordingIntent::ServerRecord {
                    name: file,
                    source: source.clone(),
                },
                (_, file) => RecordingIntent::Record {
                    name: file,
                    source: source.clone(),
                },
            });
        } else {
            if !args.is_empty() {
                return Ok(RouteOutcome::printed(format!("Usage: {name}\n")));
            }
            outcome.pending_recording = Some(match name {
                "serverstop" => RecordingIntent::ServerStop {
                    source: source.clone(),
                },
                "mvdstop" => RecordingIntent::MvdStop {
                    source: source.clone(),
                },
                _ => RecordingIntent::Stop {
                    source: source.clone(),
                },
            });
        }
        return Ok(outcome);
    }
    if !facts.has_game && !facts.has_remote && name == "cinematic" {
        let (Some(selected), true) = (args.first(), args.len() <= 2) else {
            return Ok(RouteOutcome::printed(
                "Usage: cinematic <name> [loop|hold]\n".to_string(),
            ));
        };
        let mode = args.get(1).map(String::as_str);
        let mut outcome = RouteOutcome::handled();
        outcome.note_world_action = true;
        outcome.pending_movie = Some(CinematicRequest {
            name: selected.clone(),
            loop_: matches!(mode, Some("loop") | Some("2")),
            hold: matches!(mode, Some("hold") | Some("1")),
            silent: false,
        });
        return Ok(outcome);
    }
    if facts.has_frontend_movie && matches!(name, "cinematicpause" | "stopcinematic") {
        let mut outcome = RouteOutcome::handled();
        outcome.effects.push(if name == "cinematicpause" {
            RouteEffect::PauseFrontendMovie(!facts.frontend_movie_paused)
        } else {
            RouteEffect::CloseFrontendMovie
        });
        return Ok(outcome);
    }
    if matches!(name, "in_restart" | "midiinfo") {
        if !facts.has_client {
            return Err("Input command requires the retained client".to_string());
        }
        let mut outcome = RouteOutcome::handled();
        outcome.effects.push(if name == "midiinfo" {
            RouteEffect::MidiInfo
        } else {
            RouteEffect::InputRestart {
                world: facts.platform_is_world,
                restart_router: facts.platform_is_world || facts.platform_present,
            }
        });
        return Ok(outcome);
    }
    route_after_input_commands(name, args, source, facts, resolve_load)
}

/// Second half of `routeCommand`: `quit`, GTV, `disconnect`, and
/// the `connect`/`map`/`load` launches. `map` and `load` gate on
/// the local game only (a remote session does not block them).
fn route_after_input_commands(
    name: &str,
    args: &[String],
    _source: &BootstrapCommandContext,
    facts: &RouteFacts,
    resolve_load: &dyn Fn(&[String]) -> Result<LoadIntent, String>,
) -> Result<RouteOutcome, String> {
    if name == "quit" {
        let mut outcome = RouteOutcome::handled();
        outcome.effects.push(RouteEffect::RequestQuit);
        return Ok(outcome);
    }
    if name == "mvdconnect" {
        let username = if facts.mvd_username_registered {
            facts.mvd_username.as_str()
        } else {
            "unnamed"
        };
        let password = facts.mvd_password.as_deref().unwrap_or("");
        return Ok(match parse_gtv_connect(args, username, password) {
            Ok(None) => RouteOutcome::printed(
                "Usage: mvdconnect [-u user] [-p password] [-n name] <address[:port]>\n"
                    .to_string(),
            ),
            Ok(Some(request)) => {
                let mut outcome = RouteOutcome::handled();
                outcome.note_world_action = true;
                outcome.pending_action = Some(PendingAction::Gtv(request));
                outcome
            }
            Err(message) => RouteOutcome::printed(format!("{message}\n")),
        });
    }
    if name == "mvdisconnect" {
        return Ok(
            match matches_gtv_disconnect(args, facts.gtv_current.as_ref()) {
                Ok(true) => {
                    let mut outcome = RouteOutcome::handled();
                    outcome.note_world_action = true;
                    outcome.pending_action = Some(PendingAction::Frontend);
                    outcome
                }
                Ok(false) => {
                    RouteOutcome::printed("Usage: mvdisconnect [-a|--all] [conn_id]\n".to_string())
                }
                Err(message) => RouteOutcome::printed(format!("{message}\n")),
            },
        );
    }
    if name == "disconnect" {
        let mut outcome = RouteOutcome::handled();
        outcome.pending_action = Some(PendingAction::Frontend);
        return Ok(outcome);
    }
    if name == "connect" {
        if args.len() != 1 {
            return Ok(RouteOutcome::printed(
                "Usage: connect <address>; use qts://<address> for mixed-game servers\n"
                    .to_string(),
            ));
        }
        if !facts.has_prepared {
            return Err("Connect has no prepared command owner".to_string());
        }
        let target = &args[0];
        let (unified, remote) = match target.strip_prefix("qts://") {
            Some(rest) => (true, rest),
            None => (false, target.as_str()),
        };
        if remote.is_empty() {
            return Ok(RouteOutcome::printed(
                "Connect requires a server address.\n".to_string(),
            ));
        }
        let kind = if unified {
            "unified-client"
        } else {
            match facts.dialect {
                CommandDialect::Q1Netquake => "q1-client",
                CommandDialect::Q1Quakeworld => "qw-client",
                CommandDialect::Q3 => "q3-client",
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => "q2-client",
            }
        };
        let mut outcome = RouteOutcome::handled();
        outcome.pending_action = Some(PendingAction::Initial {
            options: facts.options.clone(),
            network: PendingNetwork::Client {
                kind: kind.to_string(),
                remote: remote.to_string(),
            },
            map: None,
            mode: None,
            q3_launch: None,
            drop_team_arena_skirmish: false,
        });
        return Ok(outcome);
    }
    let is_map = name == "map"
        || (facts.dialect == CommandDialect::Q3 && matches!(name, "devmap" | "spmap" | "spdevmap"));
    if !facts.has_game && is_map {
        if args.len() != 1 {
            return Ok(RouteOutcome::printed(format!("Usage: {name} <name>\n")));
        }
        let map_name = match map_resource_path(&args[0]) {
            Ok(path) => path,
            Err(message) => return Ok(RouteOutcome::printed(format!("{message}\n"))),
        };
        let mut outcome = RouteOutcome::handled();
        outcome.pending_action = Some(if facts.dialect == CommandDialect::Q3 {
            let launch = q3_map_launch(&facts.q3_map_commands, name, facts.g_gametype)?;
            let mode = if launch.single_player {
                "singleplayer"
            } else {
                "deathmatch"
            }
            .to_string();
            PendingAction::Initial {
                options: facts.options.clone(),
                network: PendingNetwork::Offline,
                map: Some(map_name),
                mode: Some(mode),
                q3_launch: Some(launch),
                drop_team_arena_skirmish: true,
            }
        } else {
            PendingAction::Initial {
                options: facts.options.clone(),
                network: PendingNetwork::Offline,
                map: Some(map_name),
                mode: None,
                q3_launch: None,
                drop_team_arena_skirmish: false,
            }
        });
        return Ok(outcome);
    }
    if !facts.has_game && name == "load" {
        return Ok(match resolve_load(args) {
            Ok(intent) => {
                let mut outcome = RouteOutcome::handled();
                outcome.pending_action = Some(PendingAction::Load {
                    path: intent.path,
                    source_product: intent.source_product,
                });
                outcome
            }
            Err(message) => RouteOutcome::printed(format!("{message}\n")),
        });
    }
    Ok(RouteOutcome::default())
}

/// `frontendCommand` outcome (`startup.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontendOutcome {
    Routed,
    RestartAudioOutput,
    QueueMusic,
    QueueCd,
    CannotExecute,
}

/// `frontendCommand`: routed commands end there; with graphics,
/// `snd_restart`/`music`/`cd` drive the frontend audio owner;
/// anything else cannot run without an active world.
pub fn frontend_command(
    routed: bool,
    name: &str,
    has_graphics: bool,
) -> (FrontendOutcome, Option<String>) {
    if routed {
        return (FrontendOutcome::Routed, None);
    }
    if has_graphics && name == "snd_restart" {
        return (FrontendOutcome::RestartAudioOutput, None);
    }
    if has_graphics && name == "music" {
        return (FrontendOutcome::QueueMusic, None);
    }
    if has_graphics && name == "cd" {
        return (FrontendOutcome::QueueCd, None);
    }
    (
        FrontendOutcome::CannotExecute,
        Some(format!("Cannot execute {name} without an active world.\n")),
    )
}

/// `ConfigurationCommandRequest` in `configuration.ts`.
#[derive(Clone, Debug)]
pub struct ApplicationRequest {
    pub name: String,
    pub arguments: Vec<String>,
    pub seat: Option<SeatId>,
    pub source: BootstrapCommandContext,
}

/// `dispatchApplicationRequest` outcome (`startup.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchOutcome {
    /// Stopping: the request is dropped silently.
    IgnoredStopping,
    /// Local-seat caller is not an active seat (message printed).
    IgnoredInactiveSeat,
    /// Routed; the host then publishes pending sources.
    RoutedPublishPending,
    /// Forward to the active game/remote source.
    ExecuteOnSource,
    /// Fall back to `frontendCommand` and flush frontend audio.
    FrontendFallback,
}

/// `dispatchApplicationRequest` decision. Active seats are the
/// world input locals in world mode, otherwise only the first
/// retained local; non-seat origins (including remote clients)
/// skip the seat check and fall through routing, as in TS.
pub fn dispatch_application_request(
    stopping: bool,
    request: &ApplicationRequest,
    platform_is_world: bool,
    world_seats: &[(SeatId, ClientId)],
    first_retained: Option<&(SeatId, ClientId)>,
    routed: bool,
    has_source: bool,
) -> (DispatchOutcome, Option<String>) {
    if stopping {
        return (DispatchOutcome::IgnoredStopping, None);
    }
    if let Some(caller) = request.source.origin.local_seat() {
        let active = if platform_is_world {
            world_seats.contains(&caller)
        } else {
            first_retained.is_some_and(|seat| *seat == caller)
        };
        if !active {
            return (
                DispatchOutcome::IgnoredInactiveSeat,
                Some(
                    "Ignoring application request from an inactive or retired client seat.\n"
                        .to_string(),
                ),
            );
        }
    }
    if routed {
        return (DispatchOutcome::RoutedPublishPending, None);
    }
    if has_source {
        (DispatchOutcome::ExecuteOnSource, None)
    } else {
        (DispatchOutcome::FrontendFallback, None)
    }
}

/// `publishDemoIntent` guards and failure disposition: a
/// publication failure stops the client and rethrows; any other
/// failure prints and the frontend survives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoFailureDisposition {
    StopAndRethrow,
    PrintMessage,
}

pub fn demo_failure_disposition(is_publication_error: bool) -> DemoFailureDisposition {
    if is_publication_error {
        DemoFailureDisposition::StopAndRethrow
    } else {
        DemoFailureDisposition::PrintMessage
    }
}

/// `publishDemoIntent` owner checks, in TS order.
pub fn demo_publish_guard(has_client: bool, has_browser: bool) -> Result<(), String> {
    if !has_client {
        return Err("Demo playback has no retained client".to_string());
    }
    if !has_browser {
        return Err("Startup browser is unavailable".to_string());
    }
    Ok(())
}

/// Aggregate failure of `stopRecording` (`AggregateError` in TS).
#[derive(Clone, Debug)]
pub struct RecordingRetirementError {
    pub messages: Vec<String>,
}

impl RecordingRetirementError {
    pub fn message(&self) -> String {
        "Recording retirement failed".to_string()
    }
}

/// One prepared feed (`recordingPreparation` /
/// `serverRecordingPreparation` entries). Sources are opaque
/// tokens; TS compares object identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingPreparation {
    pub source: u64,
    pub feed_root: String,
}

/// Recording ownership on the retained client (`recordingOwner`,
/// `serverRecordingOwner`, both preparations, `recordingRoot`).
/// Client and multiview recording share one preparation/owner
/// pair; classic server recording has its own, exactly as in
/// `bindDemoCommands`.
#[derive(Clone, Debug, Default)]
pub struct RecordingOwners {
    pub recording_owner: Option<u64>,
    pub server_recording_owner: Option<u64>,
    pub recording_preparation: Option<RecordingPreparation>,
    pub server_recording_preparation: Option<RecordingPreparation>,
    pub recording_root: Option<String>,
}

impl RecordingOwners {
    /// `DemoRecordingHost.root()`: no selected source is an error.
    pub fn root(&self) -> Result<&str, String> {
        self.recording_root
            .as_deref()
            .ok_or_else(|| "Recording has no selected source".to_string())
    }

    /// Client `seed`: requires the current source, which must
    /// survive preparation; stores the shared preparation and root.
    pub fn seed_client(
        &mut self,
        current_before: Option<u64>,
        current_after: Option<u64>,
        feed_root: String,
    ) -> Result<u64, String> {
        let Some(source) = current_before else {
            return Err("Recording requires an active source".to_string());
        };
        if current_after != Some(source) {
            return Err("Recording source changed during preparation".to_string());
        }
        self.recording_root = Some(feed_root.clone());
        self.recording_preparation = Some(RecordingPreparation { source, feed_root });
        Ok(source)
    }

    /// Server `seed`: hosted classic Quake II only; stores the
    /// server preparation (the current source is captured by the
    /// host's `instanceof Application` check).
    pub fn seed_server(
        &mut self,
        source_is_application: bool,
        source: u64,
        feed_root: String,
    ) -> Result<u64, String> {
        if !source_is_application {
            return Err("serverrecord requires a hosted classic Quake II server".to_string());
        }
        self.recording_root = Some(feed_root.clone());
        self.server_recording_preparation = Some(RecordingPreparation { source, feed_root });
        Ok(source)
    }

    /// Multiview `seed`: hosted Quake II only; stores into the
    /// shared client preparation, as in TS.
    pub fn seed_mvd(
        &mut self,
        source_is_application: bool,
        source: u64,
        feed_root: String,
    ) -> Result<u64, String> {
        if !source_is_application {
            return Err("mvdrecord requires a hosted Quake II server".to_string());
        }
        self.recording_root = Some(feed_root.clone());
        self.recording_preparation = Some(RecordingPreparation { source, feed_root });
        Ok(source)
    }

    /// Client/multiview `attach`: the prepared source must still
    /// be current; the error names the requesting family.
    pub fn attach_client(&mut self, current: Option<u64>, multiview: bool) -> Result<u64, String> {
        let prepared = self.recording_preparation.as_ref().map(|prep| prep.source);
        if prepared.is_none() || current != prepared {
            return Err(if multiview {
                "Multiview source was retired before attachment".to_string()
            } else {
                "Recording source was retired before attachment".to_string()
            });
        }
        let source = prepared.expect("checked above");
        self.recording_owner = Some(source);
        Ok(source)
    }

    /// Server `attach` against the server preparation.
    pub fn attach_server(&mut self, current: Option<u64>) -> Result<u64, String> {
        let prepared = self
            .server_recording_preparation
            .as_ref()
            .map(|prep| prep.source);
        if prepared.is_none() || current != prepared {
            return Err("Server demo source was retired before attachment".to_string());
        }
        let source = prepared.expect("checked above");
        self.server_recording_owner = Some(source);
        Ok(source)
    }

    /// Client/multiview detach: clears the owner and the shared
    /// preparation when they still name this attachment.
    pub fn detach_client(&mut self, source: u64) {
        if self.recording_owner == Some(source) {
            self.recording_owner = None;
        }
        if self
            .recording_preparation
            .as_ref()
            .is_some_and(|prep| prep.source == source)
        {
            self.recording_preparation = None;
        }
    }

    /// Server detach against the server owner/preparation pair.
    pub fn detach_server(&mut self, source: u64) {
        if self.server_recording_owner == Some(source) {
            self.server_recording_owner = None;
        }
        if self
            .server_recording_preparation
            .as_ref()
            .is_some_and(|prep| prep.source == source)
        {
            self.server_recording_preparation = None;
        }
    }

    /// `reconnectRecording`: the previous preparation must be a
    /// live QuakeWorld remote, and reconnecting must publish a
    /// different current source. Success moves ownership to the
    /// new source and drops the preparation.
    pub fn reconnect(
        &mut self,
        previous_is_qw_remote: bool,
        next: Option<u64>,
        current: Option<u64>,
    ) -> Result<u64, String> {
        let previous = self.recording_preparation.as_ref().map(|prep| prep.source);
        if previous.is_none() || !previous_is_qw_remote {
            return Err("rerecord requires a live QuakeWorld connection".to_string());
        }
        let Some(next) = next.filter(|next| Some(*next) != previous && current == Some(*next))
        else {
            return Err("QuakeWorld reconnect did not publish a new connection".to_string());
        };
        self.recording_owner = Some(next);
        self.recording_preparation = None;
        Ok(next)
    }

    /// Reconnect detach clears only the owner (the preparation is
    /// already gone), as in TS.
    pub fn detach_reconnect(&mut self, source: u64) {
        if self.recording_owner == Some(source) {
            self.recording_owner = None;
        }
    }

    /// `ClientBootstrap.stopRecording`: stops each family only
    /// when this source owns it, aggregates both failures, and in
    /// `finally` clears the client owner/preparation — the server
    /// pair is deliberately left for its own detach, as in TS.
    pub fn stop_recording(
        &mut self,
        source: u64,
        stop: &mut dyn FnMut() -> Result<(), String>,
        stop_server: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), RecordingRetirementError> {
        let mut messages = Vec::new();
        if self.recording_owner == Some(source) {
            if let Err(message) = stop() {
                messages.push(message);
            }
        }
        if self.server_recording_owner == Some(source) {
            if let Err(message) = stop_server() {
                messages.push(message);
            }
        }
        if self.recording_owner == Some(source) {
            self.recording_owner = None;
        }
        if self
            .recording_preparation
            .as_ref()
            .is_some_and(|prep| prep.source == source)
        {
            self.recording_preparation = None;
        }
        if messages.is_empty() {
            Ok(())
        } else {
            Err(RecordingRetirementError { messages })
        }
    }
}

/// Server-feed family for the `prepare*Recording` guards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerFeedKind {
    Server,
    Mvd,
}

/// `Application.prepareRecording` authority: session first, then
/// remote-client rejection, then the requested local seat (or the
/// first local player for console origins).
pub fn recording_player(
    session_matches: bool,
    origin: &BootstrapOrigin,
    players: &[(SeatId, ClientId)],
) -> Result<(SeatId, ClientId), String> {
    if !session_matches {
        return Err("Recording command belongs to another session".to_string());
    }
    if origin.is_remote_client() {
        return Err("Recording requires a local player".to_string());
    }
    let requested = origin.local_seat();
    players
        .iter()
        .find(|player| requested.as_ref().is_none_or(|seat| *player == seat))
        .cloned()
        .ok_or_else(|| "Recording requires an active local player".to_string())
}

/// `prepareServerRecording`/`prepareMvdRecording` authority and
/// capability gates, with each family's own error text.
pub fn server_recording_guard(
    kind: ServerFeedKind,
    session_matches: bool,
    origin: &BootstrapOrigin,
    network_is_q2: bool,
    feed_supported: bool,
) -> Result<(), String> {
    let (session, console, hosted, support) = match kind {
        ServerFeedKind::Server => (
            "Server demo command belongs to another session",
            "Server demo recording requires the local server console",
            "serverrecord requires a hosted Quake II server",
            "The hosted Quake II server does not support classic server demo recording",
        ),
        ServerFeedKind::Mvd => (
            "Multiview command belongs to another session",
            "Multiview recording requires the local server console",
            "mvdrecord requires a hosted Quake II server",
            "The hosted Quake II server does not support multiview recording",
        ),
    };
    if !session_matches {
        return Err(session.to_string());
    }
    if origin.is_remote_client() {
        return Err(console.to_string());
    }
    if !network_is_q2 {
        return Err(hosted.to_string());
    }
    if !feed_supported {
        return Err(support.to_string());
    }
    Ok(())
}

/// Feed `attach` retirement gate (`closed || closing`, plus the
/// captured-network identity for server feeds).
pub fn feed_attach_guard(kind: ServerFeedKind, retired: bool) -> Result<(), String> {
    if !retired {
        return Ok(());
    }
    Err(match kind {
        ServerFeedKind::Server => "Server demo source was retired before attachment".to_string(),
        ServerFeedKind::Mvd => "Multiview server was retired before attachment".to_string(),
    })
}

/// Client feed `attach` retirement gate.
pub fn client_feed_attach_guard(retired: bool) -> Result<(), String> {
    if retired {
        Err("Recording source was retired".to_string())
    } else {
        Ok(())
    }
}

/// `standaloneRecording` feed-presence guards (`application.ts`):
/// borrowed sources never reach the owned recorder, and each
/// family names its own missing-feed error.
pub fn standalone_feed_guard(
    owned: bool,
    kind: Option<ServerFeedKind>,
    feed_present: bool,
) -> Result<(), String> {
    if !owned {
        return Err("Borrowed sources use the retained client recorder".to_string());
    }
    if feed_present {
        return Ok(());
    }
    Err(match kind {
        None => "Recording has no prepared feed".to_string(),
        Some(ServerFeedKind::Server) => "Server recording has no prepared feed".to_string(),
        Some(ServerFeedKind::Mvd) => "Multiview recording has no prepared feed".to_string(),
    })
}

/// Standalone `rerecord` always needs the retained client owner.
pub fn standalone_rerecord_guard() -> String {
    "rerecord requires the retained client connection owner".to_string()
}

/// `DemoRecordingSeed` facts (`demo-recording.ts`): identity kind
/// plus the initial packet kinds, in seed order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingSeedFacts {
    pub identity_kind: String,
    pub packet_kinds: Vec<String>,
}

/// Ordered recording sink (`DemoRecordingSink`); synchronous here.
pub trait RecordingPacketSink {
    fn append(&mut self, kind: &str, message: &[u8]) -> Result<(), String>;
}

/// `ClientRecordingFeed` in `client-bootstrap.ts`. `attach`
/// returns a detach token for [`RecordingFeed::detach`] (the TS
/// detach closure).
pub trait RecordingFeed {
    fn root(&self) -> &str;
    fn seed(&mut self) -> RecordingSeedFacts;
    fn attach(&mut self, sink: Box<dyn RecordingPacketSink>) -> Result<u64, String>;
    fn detach(&mut self, token: u64);
}

/// One failure out of the video-restart machinery: a plain cause, or an
/// aggregate (`AggregateError` in TS). The drain treats an aggregate (and
/// any failure after publication) as fatal and reports it through the
/// host; a lone plain failure is only printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoFailure {
    /// `Error` in TS: a single cause.
    Message(String),
    /// `AggregateError` in TS: the aggregate message plus member causes,
    /// in order (members keep their own identity, like TS `errors`).
    Aggregate {
        message: String,
        failures: Vec<VideoFailure>,
    },
}

impl VideoFailure {
    /// TS `error instanceof Error ? error.message : String(error)`: for an
    /// aggregate, the aggregate's own message (not its members).
    pub fn message(&self) -> &str {
        match self {
            VideoFailure::Message(message) => message,
            VideoFailure::Aggregate { message, .. } => message,
        }
    }

    /// TS `error instanceof AggregateError`.
    pub fn is_aggregate(&self) -> bool {
        matches!(self, VideoFailure::Aggregate { .. })
    }
}

impl From<String> for VideoFailure {
    fn from(message: String) -> Self {
        VideoFailure::Message(message)
    }
}

impl From<&str> for VideoFailure {
    fn from(message: &str) -> Self {
        VideoFailure::Message(message.to_string())
    }
}

/// Publication failure of one drained video restart: the aggregate the
/// drain hands to `VideoRestartHost::failed` (`AggregateError(failures,
/// "Video restart publication failed")` in TS), keeping the member
/// messages in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoRestartPublicationError {
    pub messages: Vec<String>,
}

impl VideoRestartPublicationError {
    pub fn new(failures: &[String]) -> Self {
        Self {
            messages: failures.to_vec(),
        }
    }

    pub fn message(&self) -> String {
        "Video restart publication failed".to_string()
    }
}

/// `PreparedVideoPresentation` in `video-restart.ts`. `restart` keeps
/// aggregate identity (`VideoFailure`) for the drain's fatal check;
/// `validatePublication` is a plain cause.
pub trait PreparedVideoPresentation {
    fn validate_publication(&self) -> Result<(), String>;
    fn restart(&mut self) -> Result<(), VideoFailure>;
}

/// `ClientSourceLifetime` in `client-bootstrap.ts`, synchronous.
/// Borrowers receive the existing client objects without their
/// final close authority; `retire` is that close.
pub trait SourceLifetime {
    fn prepare_recording(
        &mut self,
        source: &BootstrapCommandContext,
    ) -> Result<Box<dyn RecordingFeed>, String>;
    fn prepare_video_restart(
        &mut self,
    ) -> Result<Option<Box<dyn PreparedVideoPresentation>>, String>;
    fn capture_map(&self) -> Option<String>;
    fn prepare_retirement(&mut self) -> Result<(), String>;
    fn release_settings(&mut self);
    fn retire(&mut self) -> Result<(), String>;
}

/// Capture map display name: the current source's map, else the
/// frontend `"menu"` (`startup.ts` capture host).
pub fn capture_map_name(source_map: Option<&str>) -> String {
    source_map.unwrap_or("menu").to_string()
}

/// `Application.prepareVideoRestart` gates: a retired graphical
/// source throws; every QVM seat needs its current presentation.
pub fn application_video_guard(
    has_graphical: bool,
    closed: bool,
    all_seats_presented: bool,
) -> Result<(), String> {
    if !has_graphical || closed {
        return Err("Video source has retired".to_string());
    }
    if !all_seats_presented {
        return Err("Guest video seat has no current presentation".to_string());
    }
    Ok(())
}

/// Video-preparation stability checks (`prepareVideoGuests`
/// validators in both applications).
pub fn video_stability_guard(remote: bool, changed: bool) -> Result<(), String> {
    if !changed {
        return Ok(());
    }
    Err(if remote {
        "Remote guest changed during video preparation".to_string()
    } else {
        "Guest video source changed during preparation".to_string()
    })
}

// ---------------------------------------------------------------------------
// Video restarts (`video-restart.ts`): the `vid_restart` owner, the host
// seams it drives, and the QVM guest presentation. Owners stay
// host-bound behind traits: the renderer prepares surfaces, the host
// publishes windows, and guests shut down/reopen through their own
// seams. TS promises resolve inline, so the drain is a synchronous state
// machine over failures that keep aggregate identity.
// ---------------------------------------------------------------------------

/// Capture readback facts the drain gates on (`ApplicationCapture`
/// subset: `pendingReadback` / `drain`).
pub trait VideoRestartCapture {
    /// `pendingReadback`.
    fn pending_readback(&self) -> bool;
    /// `drain()`.
    fn drain(&mut self) -> Result<(), VideoFailure>;
}

/// `VideoRestartHost` in `video-restart.ts`: the application seams the
/// drain drives (capture, guest preparation, window publication, and
/// the fatal-failure escape).
pub trait VideoRestartHost {
    /// `capture()`: the current capture, when one is published.
    fn capture(&mut self) -> Option<Box<dyn VideoRestartCapture>>;
    /// `renderWorker?()`: the host's worker selection, when published.
    fn render_worker(&self) -> Option<bool>;
    /// `prepare()`: the guest presentation for this restart, if any.
    fn prepare(&mut self) -> Result<Option<Box<dyn PreparedVideoPresentation>>, VideoFailure>;
    /// `publishWindow(window)`: publish a renderer window to the input owner.
    fn publish_window(&mut self, window: u64) -> Result<(), VideoFailure>;
    /// `published(kind)`: the restart landed; the host records the backend.
    fn published(&mut self, kind: VideoRestartKind) -> Result<(), VideoFailure>;
    /// `settled()`: the frame clock nudges after every attempt.
    fn settled(&mut self);
    /// `print(text, source?)`.
    fn print(&mut self, text: &str, source: Option<&BootstrapCommandContext>);
    /// `failed(error)`: fatal failure — the host aborts the application.
    /// TS `Promise<never>`: never reports success; yields the error the
    /// drain returns (`"Video restart and client shutdown failed"` at
    /// most, after the host's own close runs).
    fn failed(&mut self, error: VideoRestartPublicationError) -> String;
}

/// The `CommandBuffer` slice `register`/`close` drive (`registerEngine` /
/// `unregister` under `"vid_restart"`; the handler itself is
/// `vid_restart_decision` run by the host).
pub trait VideoRestartCommands {
    /// `registerEngine(name, handler, documentation)` verdict.
    fn register_engine(&mut self, name: &str) -> bool;
    /// `unregister(name, handler)`.
    fn unregister(&mut self, name: &str);
}

/// Retirement handle from `VideoRestartSurface::publish` (the TS `retire`
/// closure). Like TS, it is idempotent: the drain may call it again on
/// the failure path after a failed call.
pub type VideoRetire = Box<dyn FnMut() -> Result<(), VideoFailure>>;

/// The prepared renderer surface (`PreparedRendererRestart` in
/// `renderer.ts`): a candidate window plus its publication legs.
pub trait VideoRestartSurface {
    /// The candidate window (`SdlWindow` is host-owned; an opaque handle).
    fn window(&self) -> u64;
    /// `published`: the candidate became current.
    fn is_published(&self) -> bool;
    /// `publish()`: make the candidate current; returns the retirement handle.
    fn publish(&mut self) -> Result<VideoRetire, VideoFailure>;
    /// `discard()`: drop the candidate (no-op once published).
    fn discard(&mut self) -> Result<(), VideoFailure>;
}

/// The retained renderer (`NativeRenderer` subset `video-restart.ts`
/// drives). Windows are opaque host handles.
pub trait VideoRestartRenderer {
    /// `renderWorker`: the current worker selection.
    fn render_worker(&self) -> bool;
    /// `renderer.window.backend` at request time.
    fn current_kind(&self) -> VideoRestartKind;
    /// `renderer.window`, read before the attempt.
    fn current_window(&self) -> u64;
    /// `prepareRestart(kind, renderWorker)`.
    fn prepare_restart(
        &mut self,
        kind: VideoRestartKind,
        render_worker: bool,
    ) -> Result<Box<dyn VideoRestartSurface>, VideoFailure>;
}

/// One queued video restart (`ApplicationVideoRestart.requested` in
/// `video-restart.ts`): the backend plus the render-worker selection
/// captured at request time, with the originating command source.
#[derive(Clone, Debug)]
pub struct VideoRestartRequest {
    pub kind: VideoRestartKind,
    pub render_worker: bool,
    pub source: Option<BootstrapCommandContext>,
}

/// `ApplicationVideoRestart` in `video-restart.ts`: a retained-client
/// video restart queued between source frames. The request slot holds
/// at most one entry (a new `request` replaces it); the generation
/// counts drains that began.
#[derive(Clone, Debug, Default)]
pub struct ApplicationVideoRestart {
    requested: Option<VideoRestartRequest>,
    running: bool,
    closed: bool,
    registered: bool,
    completed: u64,
}

impl ApplicationVideoRestart {
    pub fn new() -> Self {
        Self::default()
    }

    /// `pending`: a restart is queued or a drain is running.
    pub fn pending(&self) -> bool {
        self.requested.is_some() || self.running
    }

    /// `generation`: drained attempts so far (`completed`).
    pub fn generation(&self) -> u64 {
        self.completed
    }

    /// `request`: queue a restart, replacing a pending one. `kind` keeps
    /// the current renderer backend; the worker selection reads
    /// `renderWorker?() ?? renderer.renderWorker` (host first).
    pub fn request(
        &mut self,
        renderer: &dyn VideoRestartRenderer,
        host: &dyn VideoRestartHost,
        kind: Option<VideoRestartKind>,
        source: Option<BootstrapCommandContext>,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Video restart owner has retired".to_string());
        }
        self.requested = Some(VideoRestartRequest {
            kind: kind.unwrap_or_else(|| renderer.current_kind()),
            render_worker: host
                .render_worker()
                .unwrap_or_else(|| renderer.render_worker()),
            source,
        });
        Ok(())
    }

    /// `register`: claim the `vid_restart` command. The handler body is
    /// `vid_restart_decision`; the host registers its verdict and carries
    /// the engine docs (`"Restart the client renderer while retaining
    /// the current game."`, usage `"vid_restart [cpu|gl]"`, examples
    /// `vid_restart`, `vid_restart cpu`, `vid_restart gl`).
    pub fn register(&mut self, commands: &mut dyn VideoRestartCommands) -> Result<(), String> {
        if self.registered {
            return Err("Video restart command already registered".to_string());
        }
        if !commands.register_engine("vid_restart") {
            return Err("Video restart command belongs to another owner".to_string());
        }
        self.registered = true;
        Ok(())
    }

    /// Drain one queued restart between source frames (`drain` in
    /// `video-restart.ts`, synchronous). `Ok(false)` while closed,
    /// unrequested, or blocked on capture readback; `Err` is the
    /// preparing throw or the host's fatal error. A lone plain failure
    /// prints `Video restart rejected: <message>` and returns `Ok(false)`;
    /// any failure after publication, more than one failure, or an
    /// aggregate goes through `host.failed`. Every attempt that starts
    /// bumps the generation and `settled()` in `finally` order, after
    /// the success banner or the failure disposition.
    pub fn drain(
        &mut self,
        renderer: &mut dyn VideoRestartRenderer,
        host: &mut dyn VideoRestartHost,
    ) -> Result<bool, String> {
        if self.running {
            return Err("Video restart is already preparing".to_string());
        }
        if self.closed
            || self.requested.is_none()
            || host
                .capture()
                .is_some_and(|capture| capture.pending_readback())
        {
            return Ok(false);
        }
        let request = self.requested.take().expect("checked above");
        self.running = true;
        let previous_window = renderer.current_window();

        let mut surface: Option<Box<dyn VideoRestartSurface>> = None;
        let mut presentation: Option<Box<dyn PreparedVideoPresentation>> = None;
        let mut retire: Option<VideoRetire> = None;
        let mut input_published = false;

        let attempt = (|| -> Result<(), VideoFailure> {
            if let Some(mut capture) = host.capture() {
                capture.drain()?;
            }
            surface = Some(renderer.prepare_restart(request.kind, request.render_worker)?);
            presentation = host.prepare()?;
            if self.closed {
                return Err(VideoFailure::from(
                    "Video restart was cancelled during preparation",
                ));
            }
            if let Some(presentation) = presentation.as_ref() {
                presentation.validate_publication()?;
            }
            let window = surface.as_ref().expect("prepared above").window();
            host.publish_window(window)?;
            input_published = true;
            retire = Some(surface.as_mut().expect("prepared above").publish()?);
            if let Some(presentation) = presentation.as_mut() {
                presentation.restart()?;
            }
            if self.closed {
                return Err(VideoFailure::from(
                    "Video restart was cancelled after publication",
                ));
            }
            host.published(request.kind)?;
            if let Some(retire) = retire.as_mut() {
                retire()?;
            }
            retire = None;
            Ok(())
        })();

        let outcome = match attempt {
            Ok(()) => {
                host.print(
                    &format!("Renderer restarted ({}).\n", request.kind.as_str()),
                    request.source.as_ref(),
                );
                Ok(true)
            }
            Err(primary) => {
                let mut failures = vec![primary.clone()];
                let published = surface
                    .as_ref()
                    .is_some_and(|surface| surface.is_published());
                if !published {
                    if input_published {
                        if let Err(cleanup) = host.publish_window(previous_window) {
                            failures.push(cleanup);
                        }
                    }
                    if let Some(surface) = surface.as_mut() {
                        if let Err(cleanup) = surface.discard() {
                            failures.push(cleanup);
                        }
                    }
                } else if let Some(retire) = retire.as_mut() {
                    if let Err(cleanup) = retire() {
                        failures.push(cleanup);
                    }
                }
                if published || failures.len() > 1 || primary.is_aggregate() {
                    let messages: Vec<String> = failures
                        .iter()
                        .map(|failure| failure.message().to_string())
                        .collect();
                    Err(host.failed(VideoRestartPublicationError::new(&messages)))
                } else {
                    host.print(
                        &format!("Video restart rejected: {}\n", primary.message()),
                        request.source.as_ref(),
                    );
                    Ok(false)
                }
            }
        };
        self.completed = self.completed.wrapping_add(1);
        self.running = false;
        host.settled();
        outcome
    }

    /// `close`: retire the owner; queued requests drop, the command
    /// unregisters, and further `request` calls throw. Drains on a
    /// retired owner no-op.
    pub fn close(&mut self, commands: &mut dyn VideoRestartCommands) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.requested = None;
        if self.registered {
            commands.unregister("vid_restart");
            self.registered = false;
        }
    }
}

/// `vid_restart` command decision (`ApplicationVideoRestart.register`
/// handler): a remote-client base origin is rejected with the
/// local-command message; any args other than an optional `cpu`/`gl`
/// print the usage line; anything else queues a restart (`None` keeps
/// the current renderer backend).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VidRestartDecision {
    /// Remote-client origin: print the local-command rejection.
    RemoteClient,
    /// Malformed args: print the usage line.
    Usage,
    /// Queue a restart; `None` keeps the current renderer backend.
    Request(Option<VideoRestartKind>),
}

impl VidRestartDecision {
    /// The `host.print` line for a no-op decision (`None` when it requests).
    pub fn print_line(&self) -> Option<&'static str> {
        match self {
            VidRestartDecision::RemoteClient => Some("vid_restart is a local client command.\n"),
            VidRestartDecision::Usage => Some("vid_restart [cpu|gl]\n"),
            VidRestartDecision::Request(_) => None,
        }
    }
}

/// The `vid_restart` handler body: unwrap the script chain, reject
/// remote clients, validate the optional backend arg, then request.
pub fn vid_restart_decision(
    args: &[String],
    source: &BootstrapCommandContext,
) -> VidRestartDecision {
    if source.origin.is_remote_client() {
        return VidRestartDecision::RemoteClient;
    }
    match args {
        [] => VidRestartDecision::Request(None),
        [kind] if kind == "cpu" => VidRestartDecision::Request(Some(VideoRestartKind::Cpu)),
        [kind] if kind == "gl" => VidRestartDecision::Request(Some(VideoRestartKind::Gl)),
        _ => VidRestartDecision::Usage,
    }
}

/// Guest viewport rectangle (`Rect` in `contracts/render.ts`, behind
/// `ApplicationQ3Client`'s `viewport()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoViewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// `ApplicationQ3Client` video legs (`q3-client.ts`): the one-shot reopen
/// capture plus shutdown/close across a restart.
pub trait VideoGuestClient {
    /// `options.local.player.seat.id`.
    fn seat(&self) -> SeatId;
    /// `captureVideoReopen()`: the one-shot reopen for this client
    /// (throws unless this is a QVM presentation).
    fn capture_video_reopen(&mut self) -> Result<Box<dyn VideoGuestReopen>, String>;
    /// `shutdown()`.
    fn shutdown(&mut self) -> Result<(), VideoFailure>;
    /// `close()`.
    fn close(&mut self) -> Result<(), VideoFailure>;
}

/// One captured reopen (`captureVideoReopen`): the single-attempt
/// factory for the replacement client. Host impls reject a second
/// attempt, as TS (`"Video guest reopen was already attempted"`).
pub trait VideoGuestReopen {
    fn reopen(
        &mut self,
        overrides: VideoReopenOverrides<'_>,
    ) -> Result<Box<dyn VideoGuestClient>, VideoFailure>;
}

/// Reopen overrides (`QvmVideoReopenOptions` in `q3-client.ts`): the
/// retained renderer handle, the seat viewport on the new window, and
/// the fresh command registration. The registration stays borrowed so
/// a failed reopen can close it (TS keeps the same reference).
pub struct VideoReopenOverrides<'a> {
    pub renderer: u64,
    pub viewport: VideoViewport,
    pub registration: &'a mut dyn VideoCommandRegistration,
}

/// `ClientCommandRegistration` (guest leg: the restart only closes;
/// `register`/`remove` stay with the client-commands owner).
pub trait VideoCommandRegistration {
    /// `close()`.
    fn close(&mut self) -> Result<(), VideoFailure>;
}

/// `ApplicationInput` slice the guest restart reads.
pub trait VideoGuestInput {
    /// `clientCommandRegistration(seat, handler?)`: the guest leg
    /// registers nothing explicitly; the reopened client owns the
    /// commands (`createOwner` throws for a foreign seat, in TS).
    fn client_command_registration(
        &mut self,
        seat: &SeatId,
    ) -> Result<Box<dyn VideoCommandRegistration>, VideoFailure>;
}

/// `VideoGuestSeat` in `video-restart.ts`: one QVM guest's live client
/// plus its viewport and publication legs.
pub trait VideoGuestSeat {
    /// `client`: the guest's current client.
    fn client(&mut self) -> &mut dyn VideoGuestClient;
    /// `viewport(window)`: the guest's rect on the given window.
    fn viewport(&mut self, window: u64) -> VideoViewport;
    /// `publish(client)`: seat the replacement client (TS shares the
    /// object reference; the caller keeps the box so a failed publish
    /// can close it).
    fn publish(&mut self, client: &mut dyn VideoGuestClient) -> Result<(), VideoFailure>;
}

/// One guest mid-restart: the seat plus its captured reopen.
struct PreparedGuest {
    seat: Box<dyn VideoGuestSeat>,
    reopen: Box<dyn VideoGuestReopen>,
}

/// `prepareVideoGuests` guests: shutdown/close in order, then one
/// reopen per guest with its fresh command registration. `renderer` is
/// an opaque retained-renderer handle, forwarded to the reopen
/// overrides; `current_window` reads the live window at reopen time.
pub struct PreparedVideoGuests {
    guests: Vec<PreparedGuest>,
    input: Box<dyn VideoGuestInput>,
    renderer: u64,
    current_window: Box<dyn Fn() -> u64>,
    assert_current: Box<dyn Fn() -> Result<(), VideoFailure>>,
}

impl PreparedVideoPresentation for PreparedVideoGuests {
    fn validate_publication(&self) -> Result<(), String> {
        (self.assert_current)().map_err(|failure| failure.message().to_string())
    }

    fn restart(&mut self) -> Result<(), VideoFailure> {
        let mut failures: Vec<VideoFailure> = Vec::new();
        for guest in &mut self.guests {
            let client = guest.seat.client();
            if let Err(failure) = client.shutdown() {
                failures.push(failure);
            }
            if let Err(failure) = client.close() {
                failures.push(failure);
            }
        }
        if !failures.is_empty() {
            return Err(VideoFailure::Aggregate {
                message: "Previous guest video shutdown failed".to_string(),
                failures,
            });
        }
        for guest in &mut self.guests {
            let seat_id = guest.seat.client().seat();
            let mut registration = self.input.client_command_registration(&seat_id)?;
            let viewport = guest.seat.viewport((self.current_window)());
            let mut replacement: Option<Box<dyn VideoGuestClient>> = None;
            let attempt = (|| -> Result<(), VideoFailure> {
                let overrides = VideoReopenOverrides {
                    renderer: self.renderer,
                    viewport,
                    registration: registration.as_mut(),
                };
                let client = guest.reopen.reopen(overrides)?;
                replacement = Some(client);
                guest
                    .seat
                    .publish(replacement.as_mut().expect("just set").as_mut())?;
                Ok(())
            })();
            if let Err(primary) = attempt {
                let mut failures = vec![primary];
                if let Some(replacement) = replacement.as_mut() {
                    if let Err(cleanup) = replacement.close() {
                        failures.push(cleanup);
                    }
                }
                if let Err(cleanup) = registration.close() {
                    failures.push(cleanup);
                }
                if failures.len() > 1 {
                    return Err(VideoFailure::Aggregate {
                        message: "Guest video reopen and cleanup failed".to_string(),
                        failures,
                    });
                }
                return Err(failures.into_iter().next().expect("only failure"));
            }
        }
        Ok(())
    }
}

/// `prepareVideoGuests` in `video-restart.ts`: build the presentation
/// that keeps every QVM guest across a video restart. `None` for no
/// seats. The reopen for each seat is captured now (a non-QVM client
/// throws), while the command registration, the viewport, and the
/// renderer handle evaluate at restart time against the new window.
pub fn prepare_video_guests(
    input: Box<dyn VideoGuestInput>,
    seats: Vec<Box<dyn VideoGuestSeat>>,
    renderer: u64,
    current_window: Box<dyn Fn() -> u64>,
    assert_current: Box<dyn Fn() -> Result<(), VideoFailure>>,
) -> Result<Option<Box<dyn PreparedVideoPresentation>>, String> {
    if seats.is_empty() {
        return Ok(None);
    }
    let mut guests = Vec::with_capacity(seats.len());
    for mut seat in seats {
        let reopen = seat.client().capture_video_reopen()?;
        guests.push(PreparedGuest { seat, reopen });
    }
    Ok(Some(Box::new(PreparedVideoGuests {
        guests,
        input,
        renderer,
        current_window,
        assert_current,
    })))
}

/// `ClientBootstrapSeat` with contract identities (`prepared` is
/// the prepared seat id; TS keeps the whole `PreparedSeat`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveBootstrapSeat {
    pub client: ClientId,
    pub seat: SeatId,
    pub prepared: SeatId,
}

/// `locals` construction in `startup.ts`: every prepared seat
/// must resolve to a session seat owner.
pub fn build_locals(
    prepared: &[SeatId],
    session_seats: &[(SeatId, ClientId)],
) -> Result<Vec<LiveBootstrapSeat>, String> {
    prepared
        .iter()
        .map(|id| {
            let (seat, client) = session_seats
                .iter()
                .find(|(candidate, _)| candidate == id)
                .ok_or_else(|| "Prepared startup seat has no session owner".to_string())?;
            Ok(LiveBootstrapSeat {
                client: client.clone(),
                seat: seat.clone(),
                prepared: id.clone(),
            })
        })
        .collect()
}

/// `captureClient`: console capture requires the published owner.
pub fn capture_client<T>(client: Option<&T>) -> Result<&T, String> {
    client.ok_or_else(|| "Client console output has no published owner".to_string())
}

/// `ClientInputPublication` live shape. Menu `retireCommands`
/// releases the startup menu-input binding (see
/// [`retire_menu_commands`]); world carries the chat capability
/// and seats the capture/input hosts read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveInputPublication {
    Menu {
        router: String,
        controller_settings: String,
    },
    World {
        input: String,
        chat: bool,
        locals: Vec<(SeatId, ClientId)>,
    },
}

impl LiveInputPublication {
    /// TS `kind` label.
    pub fn kind(&self) -> &'static str {
        match self {
            LiveInputPublication::Menu { .. } => "menu",
            LiveInputPublication::World { .. } => "world",
        }
    }

    /// Capture `canChat`: world input with chat bindings only.
    pub fn can_chat(&self) -> bool {
        matches!(self, LiveInputPublication::World { chat: true, .. })
    }
}

/// Menu `retireCommands`: invoke and clear the retained
/// menu-input release (`releaseMenuInput`). Returns the release
/// handle to run, when one was installed.
pub fn retire_menu_commands(release_menu_input: &mut Option<u64>) -> Option<u64> {
    release_menu_input.take()
}

/// The mutable cells of `ClientBootstrap` (`output`, `platform`,
/// `source`, `sourceProfile`, `configuration`, `consoles`).
/// Retained owners keep their string handles from the kernel
/// [`ClientBootstrap`]; `source` is a [`SourceLifetime`] token.
#[derive(Clone, Debug)]
pub struct LiveCells {
    pub output: String,
    pub platform: Option<LiveInputPublication>,
    pub source: Option<u64>,
    pub source_profile: Option<ProviderReference>,
    pub configuration_scripts: String,
    pub configuration_options: String,
    pub consoles: HashMap<SeatId, String>,
}

/// `captureSeats`: world seats in world mode, otherwise only the
/// first retained local.
pub fn capture_seats(
    platform: Option<&LiveInputPublication>,
    retained: &[LiveBootstrapSeat],
) -> Vec<SeatId> {
    match platform {
        Some(LiveInputPublication::World { locals, .. }) => {
            locals.iter().map(|(seat, _)| seat.clone()).collect()
        }
        _ => retained
            .first()
            .map(|local| vec![local.seat.clone()])
            .unwrap_or_default(),
    }
}

/// `inputSeat`: only the menu platform names an input seat.
pub fn input_seat(
    platform: Option<&LiveInputPublication>,
    menu_seat: Option<SeatId>,
) -> Option<SeatId> {
    match platform {
        Some(LiveInputPublication::Menu { .. }) => menu_seat,
        _ => None,
    }
}

/// Whether seat input routes to the world (`startup.ts` `input`)
/// instead of the first prepared frontend seat.
pub fn input_routes_to_world(platform: Option<&LiveInputPublication>) -> bool {
    matches!(platform, Some(LiveInputPublication::World { .. }))
}

/// Whether frontend `print` also reaches the first local's
/// console (menu platform only).
pub fn print_reaches_console(
    platform: Option<&LiveInputPublication>,
    has_first_local: bool,
) -> bool {
    matches!(platform, Some(LiveInputPublication::Menu { .. })) && has_first_local
}

/// Caption fallback of the retained client: no graphics owner
/// means no caption commands (`?? []` in `startup.ts`).
pub fn caption_commands_or_empty<T>(commands: Option<Vec<T>>) -> Vec<T> {
    commands.unwrap_or_default()
}

/// Seat publication mode (`"replace" | "retain"` in `input.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatPublication {
    Replace,
    Retain,
}

/// One incoming local for `publishClientSeats` (console and
/// registry-owner facts; input owners stay host-side).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingSeat {
    pub seat: SeatId,
    pub client: ClientId,
    pub console: String,
    pub has_mouse: bool,
    pub has_cvars: bool,
}

/// Result of `publishClientSeats`: updated retained tables plus
/// the consoles adopted from, or published into, the client.
#[derive(Clone, Debug)]
pub struct PublishedSeats {
    pub consoles: HashMap<SeatId, String>,
    pub prepared_seats: Vec<SeatId>,
    pub active_seats: Vec<SeatId>,
    pub locals: Vec<LiveBootstrapSeat>,
    pub adopted_consoles: Vec<SeatId>,
    pub published_consoles: Vec<SeatId>,
}

/// `publishClientSeats` in `input.ts`. Retained consoles adopt
/// incoming ones; replace splices `locals` and prunes consoles,
/// retain merges prepared seats (new first, unmentioned previous
/// kept) and swaps each local in place — a local with no retained
/// predecessor is an error, never an insertion.
pub fn publish_client_seats(
    mode: SeatPublication,
    incoming: &[IncomingSeat],
    mut consoles: HashMap<SeatId, String>,
    prepared_seats: &[SeatId],
    mut locals: Vec<LiveBootstrapSeat>,
    binding_choice_seats: &[SeatId],
) -> Result<PublishedSeats, String> {
    let (mut adopted, mut published) = (Vec::new(), Vec::new());
    for local in incoming {
        match consoles.get(&local.seat) {
            Some(retained) if *retained != local.console => adopted.push(local.seat.clone()),
            Some(_) => {}
            None => {
                published.push(local.seat.clone());
                consoles.insert(local.seat.clone(), local.console.clone());
            }
        }
    }
    if incoming
        .iter()
        .any(|local| !local.has_mouse || !local.has_cvars)
    {
        return Err("Published client seat has no registry owners".to_string());
    }
    let seat_ids: Vec<SeatId> = incoming.iter().map(|local| local.seat.clone()).collect();
    let next_prepared: Vec<SeatId> = match mode {
        SeatPublication::Replace => seat_ids.clone(),
        SeatPublication::Retain => seat_ids
            .iter()
            .cloned()
            .chain(
                prepared_seats
                    .iter()
                    .filter(|id| !seat_ids.contains(id))
                    .cloned(),
            )
            .collect(),
    };
    if binding_choice_seats
        .iter()
        .any(|id| !next_prepared.contains(id))
    {
        return Err("Published configuration seat is missing".to_string());
    }
    let mut next_locals = Vec::with_capacity(incoming.len());
    for local in incoming {
        if !next_prepared.contains(&local.seat) {
            return Err("Published input seat is missing".to_string());
        }
        next_locals.push(LiveBootstrapSeat {
            client: local.client.clone(),
            seat: local.seat.clone(),
            prepared: local.seat.clone(),
        });
    }
    match mode {
        SeatPublication::Replace => {
            consoles.retain(|seat, _| next_locals.iter().any(|local| local.seat == *seat));
            locals = next_locals;
        }
        SeatPublication::Retain => {
            for local in next_locals {
                let Some(index) = locals.iter().position(|previous| {
                    previous.seat == local.seat && previous.client == local.client
                }) else {
                    return Err("Source input attempted to replace a retained client".to_string());
                };
                locals[index] = local;
            }
        }
    }
    Ok(PublishedSeats {
        consoles,
        prepared_seats: next_prepared,
        active_seats: seat_ids,
        locals,
        adopted_consoles: adopted,
        published_consoles: published,
    })
}

/// Platform publication step (`publishClientPlatform` in
/// `input.ts`), in TS order for each previous platform kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformStep {
    ReleaseIntoCandidate,
    ReleasePreparedSeats,
    PublishCandidateCommands,
    PublishSeats,
    TransferPlatform,
    RetirePreviousCommands,
    AdoptStartup,
    AttachWindow,
    TransferWindow,
    ActivateCommands,
    UpdateCapture,
    PublishWorld,
}

/// `publishClientPlatform`: retained controllers and commands
/// must be identical, then the previous platform hands over by
/// kind and the world publication lands last.
pub fn publish_client_platform(
    same_controllers: bool,
    same_commands: bool,
    previous: Option<&LiveInputPublication>,
) -> Result<Vec<PlatformStep>, String> {
    if !same_controllers || !same_commands {
        return Err("Client input publication changed retained owners".to_string());
    }
    let mut steps = Vec::new();
    match previous {
        Some(LiveInputPublication::World { .. }) => {
            steps.push(PlatformStep::ReleaseIntoCandidate);
            steps.push(PlatformStep::PublishCandidateCommands);
            steps.push(PlatformStep::PublishSeats);
            steps.push(PlatformStep::TransferPlatform);
        }
        _ => {
            steps.push(PlatformStep::ReleasePreparedSeats);
            steps.push(PlatformStep::PublishCandidateCommands);
            steps.push(PlatformStep::PublishSeats);
            if previous.is_some() {
                steps.push(PlatformStep::RetirePreviousCommands);
            }
            steps.push(PlatformStep::AdoptStartup);
            steps.push(if previous.is_none() {
                PlatformStep::AttachWindow
            } else {
                PlatformStep::TransferWindow
            });
            steps.push(PlatformStep::ActivateCommands);
            steps.push(PlatformStep::UpdateCapture);
        }
    }
    steps.push(PlatformStep::PublishWorld);
    Ok(steps)
}

/// Frontend activation step (`activateFrontend` in `startup.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivateStep {
    RebuildRouter,
    TransferWorldToFrontend,
    TransferOutput,
    ReleasePrimaryWithCommands,
    FocusMenu,
    SetActiveSeats,
    PublishMenuPlatform,
    PublishFrontendRouting,
    PublishConfiguration,
    BindFrontendConsole,
    ActivateInputDevices,
    UpdateCapture,
}

/// Facts `activateFrontend` reads about the retained frontend.
#[derive(Clone, Debug)]
pub struct ActivateFacts {
    pub has_client: bool,
    pub has_graphics: bool,
    pub primary_seat: Option<SeatId>,
    pub router_has_primary: bool,
    pub platform_is_world: bool,
    pub output_is_frontend_engine: bool,
    pub with_configuration: bool,
}

/// `activateFrontend` plan: the router rebuilds only when it no
/// longer holds the primary seat; world and output transfers are
/// gated; a caller configuration releases the primary input with
/// its release commands and publishes itself instead of frontend
/// routing; the menu platform always lands before publishing.
pub fn activate_frontend(facts: &ActivateFacts) -> Result<Vec<ActivateStep>, String> {
    if !facts.has_client || !facts.has_graphics {
        return Err("Retained frontend is unavailable".to_string());
    }
    if facts.primary_seat.is_none() {
        return Err("Frontend has no retained primary seat".to_string());
    }
    let mut steps = Vec::new();
    if !facts.router_has_primary {
        steps.push(ActivateStep::RebuildRouter);
    }
    if facts.platform_is_world {
        steps.push(ActivateStep::TransferWorldToFrontend);
    }
    if !facts.output_is_frontend_engine {
        steps.push(ActivateStep::TransferOutput);
    }
    if facts.with_configuration {
        steps.push(ActivateStep::ReleasePrimaryWithCommands);
    }
    steps.push(ActivateStep::FocusMenu);
    steps.push(ActivateStep::SetActiveSeats);
    steps.push(ActivateStep::PublishMenuPlatform);
    steps.push(if facts.with_configuration {
        ActivateStep::PublishConfiguration
    } else {
        ActivateStep::PublishFrontendRouting
    });
    steps.push(ActivateStep::BindFrontendConsole);
    steps.push(ActivateStep::ActivateInputDevices);
    steps.push(ActivateStep::UpdateCapture);
    Ok(steps)
}

/// Source-return step (`returnToFrontend` in `startup.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnStep {
    CompleteLobby,
    PrepareRetirement,
    ActivateFrontend,
    ReleaseSettings,
    DetachWorld,
    ClearSources,
    RetireSource,
    CloseRetiredWorld,
    SelectSeats,
    ClearActiveDemo,
    SetMenuStatus,
    RefreshDemos,
    OpenLocalLobby,
    OpenMainMenu,
}

/// Facts `returnToFrontend` reads. `local_player_count` is `None`
/// while a demo is active (TS reads it only for game/remote).
#[derive(Clone, Debug)]
pub struct ReturnFacts {
    pub has_client: bool,
    pub has_source: bool,
    pub source_is_lobby_source: bool,
    pub lobby_owner_is_account: bool,
    pub lobby_phase_playing: bool,
    pub local_player_count: Option<usize>,
    pub lobby_present: bool,
}

/// `returnToFrontend` plan: retirement is prepared before the
/// frontend reactivates, settings release after it, and the
/// retired world closes in `finally` whether `retire` throws or
/// not; the lobby completes first only for its own playing room.
pub fn return_to_frontend(facts: &ReturnFacts) -> Result<Vec<ReturnStep>, String> {
    if !facts.has_client {
        return Err("Retained client is unavailable".to_string());
    }
    let mut steps = Vec::new();
    if facts.has_source
        && facts.source_is_lobby_source
        && facts.lobby_owner_is_account
        && facts.lobby_phase_playing
    {
        steps.push(ReturnStep::CompleteLobby);
    }
    if facts.has_source {
        steps.push(ReturnStep::PrepareRetirement);
    }
    steps.push(ReturnStep::ActivateFrontend);
    if facts.has_source {
        steps.push(ReturnStep::ReleaseSettings);
    }
    steps.push(ReturnStep::DetachWorld);
    steps.push(ReturnStep::ClearSources);
    if facts.has_source {
        steps.push(ReturnStep::RetireSource);
    }
    steps.push(ReturnStep::CloseRetiredWorld);
    if facts.local_player_count.is_some() {
        steps.push(ReturnStep::SelectSeats);
    }
    steps.push(ReturnStep::ClearActiveDemo);
    steps.push(ReturnStep::SetMenuStatus);
    steps.push(ReturnStep::RefreshDemos);
    steps.push(if facts.lobby_present {
        ReturnStep::OpenLocalLobby
    } else {
        ReturnStep::OpenMainMenu
    });
    Ok(steps)
}

/// Whether a failure becomes a [`ClientSourcePublicationError`]:
/// only once publication began (`sourcePublished` /
/// `publicationStarted` in the two applications); earlier
/// failures keep their own error.
pub fn publication_failed(
    publication_started: bool,
    errors: &[String],
) -> Option<ClientSourcePublicationError> {
    if publication_started && !errors.is_empty() {
        Some(ClientSourcePublicationError::new(errors))
    } else {
        None
    }
}

/// Hex mint for account ids: TS `randomBytes(16).toString("hex")`
/// (32 chars). Mirrors the `services_online` LCG so saved account
/// text keeps the same shape (see that module's divergence note).
fn account_hex(bytes: usize) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    let mut state = nanos
        ^ 0x2545_f491_4f6c_dd1d
        ^ NEXT_ACCOUNT
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut out = String::with_capacity(bytes * 2);
    for _ in 0..bytes {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push_str(&format!("{:02x}", (state >> 32) & 0xff));
    }
    out
}

/// `localAccounts` WeakMap, keyed by identity session token.
/// Entries live as long as the registry (no weak eviction).
#[derive(Default)]
pub struct LocalClientAccounts {
    map: HashMap<u64, Account>,
}

impl LocalClientAccounts {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// `localClientAccount`: one stable `account:<32 hex>` per
/// identity, named for its session.
pub fn local_client_account(
    registry: &mut LocalClientAccounts,
    identity: &IdentityOwner,
) -> Account {
    let key = identity.session().token();
    if let Some(previous) = registry.map.get(&key) {
        return previous.clone();
    }
    let account = Account {
        id: format!("account:{}", account_hex(16)),
        name: identity.session().name().to_string(),
    };
    registry.map.insert(key, account.clone());
    account
}
