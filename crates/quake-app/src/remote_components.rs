// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote component and seat view host.
//! Port of `src/app/bootstrap/remote-components.ts`
//! (`RemoteComponentView`), `src/app/bootstrap/remote-seat-view.ts`
//! (`RemoteSeatView`), and the wiring kernels of
//! `src/app/bootstrap/q3-client.ts` (`ApplicationQ3Client` client-state
//! and command routing).
//!
//! A remote seat uses the same cgame collection and retained media as
//! a local seat. The remote presentation, UI construction, and QVM
//! guest stay behind the [`RemoteHost`] seam; command queueing,
//! media-event filtering, phase mapping, and error aggregation are
//! real and tested.

/// Q3 client phase (`clientState` in `RemoteSeatView::prepare`):
/// active 8, loading 6, otherwise 5.
pub fn q3_client_phase(network_phase: &str) -> u32 {
    match network_phase {
        "active" => 8,
        "loading" => 6,
        _ => 5,
    }
}

/// Q3 view-angle decode: signed short scaled to degrees.
pub fn q3_view_angle(quantized: i16) -> f64 {
    (quantized as f64) * (360.0 / 65536.0)
}

/// Q3 remote seat without its guest owners is an error.
pub fn q3_guest_required(has_guest: bool) -> Result<(), String> {
    if has_guest {
        Ok(())
    } else {
        Err("Q3 remote seat requires its admitted guest owners".to_string())
    }
}

/// Remote component media host seam.
pub trait RemoteHost {
    /// Drain queued commands through the mod presentations.
    fn dispatch(&mut self, commands: &[String]);
    /// Prepare presentation audio; `music` keeps every event.
    fn prepare_audio(&mut self, events: &[String], music: bool);
    /// Prepare presentation shaders.
    fn prepare_shaders(&mut self);
}

/// Event is a presentation-owner event (kept when `music` is false).
pub fn is_owner_event(kind: &str) -> bool {
    kind == "presentation-owner"
}

/// `RemoteComponentView` command queue and media preparation.
///
/// Commands queue while inputs arrive; `prepare_media` drains them
/// first, then prepares audio (music keeps all events, otherwise
/// only presentation-owner events survive) and shaders.
pub struct RemoteComponentViewKernel<H: RemoteHost> {
    host: H,
    queued: Vec<String>,
    closed: bool,
    /// `clients.pendingCommands` stand-in.
    mod_pending: bool,
}

impl<H: RemoteHost> RemoteComponentViewKernel<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            queued: Vec::new(),
            closed: false,
            mod_pending: false,
        }
    }

    pub fn queue_command(&mut self, command: String) -> Result<(), String> {
        if self.closed {
            return Err("Remote component view is retired".to_string());
        }
        self.queued.push(command);
        Ok(())
    }

    pub fn pending_commands(&self) -> bool {
        !self.queued.is_empty() || self.mod_pending
    }

    pub fn prepare_media(&mut self, events: &[String], music: bool) -> Result<(), String> {
        if self.closed {
            return Err("Remote component view is retired".to_string());
        }
        let commands = std::mem::take(&mut self.queued);
        self.host.dispatch(&commands);
        let filtered: Vec<String> = if music {
            events.to_vec()
        } else {
            events
                .iter()
                .filter(|kind| is_owner_event(kind))
                .cloned()
                .collect()
        };
        self.host.prepare_audio(&filtered, music);
        self.host.prepare_shaders();
        Ok(())
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.queued.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// `RemoteSeatView` preparation failure aggregation.
pub fn aggregate_failures(mut errors: Vec<String>, context: &str) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else if errors.len() == 1 {
        Err(errors.remove(0))
    } else {
        Err(format!("{context}: {}", errors.join("; ")))
    }
}

/// `RemoteSeatView::close` seat detach: clear only when the seat
/// still presents this view.
pub fn should_clear_presentation(seat_view_is_this: bool) -> bool {
    seat_view_is_this
}

// ---------------------------------------------------------------------------
// `ApplicationQ3Client` option/source/round family
// (`src/app/bootstrap/q3-client.ts`): the discriminated client options,
// the snapshot source, the local round binding, and the QVM video reopen
// overrides. Heavy TS owners (assets, audio, browser, keys, guest cvars)
// stay behind opaque handles/flags, as in sibling kernels; the dispatch
// shape (kinds, modes, optionals) is real.
// ---------------------------------------------------------------------------

/// Snapshot source mode (`ApplicationQ3ClientSource.sourceMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplicationQ3SourceMode {
    #[default]
    Live,
    Demo,
}

/// `sourceMode === "live"`.
pub fn q3_source_is_live(mode: ApplicationQ3SourceMode) -> bool {
    mode == ApplicationQ3SourceMode::Live
}

/// `sourceMode === "demo"`.
pub fn q3_source_is_demo(mode: ApplicationQ3SourceMode) -> bool {
    mode == ApplicationQ3SourceMode::Demo
}

/// Discriminator for `ApplicationQ3ClientOptions`
/// (`{ kind?: "local" } | { kind: "remote" } | { kind: "qvm" }`;
/// the local leg omits the field, so it is the default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplicationQ3ClientKind {
    #[default]
    Local,
    Remote,
    Qvm,
}

/// Parse the optional TS `kind` string; absent means local.
pub fn q3_client_kind(kind: Option<&str>) -> ApplicationQ3ClientKind {
    match kind {
        Some("remote") => ApplicationQ3ClientKind::Remote,
        Some("qvm") => ApplicationQ3ClientKind::Qvm,
        _ => ApplicationQ3ClientKind::Local,
    }
}

/// `kind === "local"`.
pub fn q3_kind_is_local(kind: ApplicationQ3ClientKind) -> bool {
    kind == ApplicationQ3ClientKind::Local
}

/// `kind === "remote"`.
pub fn q3_kind_is_remote(kind: ApplicationQ3ClientKind) -> bool {
    kind == ApplicationQ3ClientKind::Remote
}

/// `kind === "qvm"`.
pub fn q3_kind_is_qvm(kind: ApplicationQ3ClientKind) -> bool {
    kind == ApplicationQ3ClientKind::Qvm
}

/// Client snapshot/command source (`ApplicationQ3ClientSource`, which
/// `extends SnapshotSource`). Optional TS members are `Option` /
/// defaulted methods: the caller mirrors `?? 0`,
/// `systemInfo?.()`, `snapshotPing?.(n) ?? 0`, and the
/// `soundActor === undefined ? actorAt(n)` fallback in the services
/// `actorAt` wiring.
pub trait ApplicationQ3ClientSource {
    /// `sourceMode`.
    fn source_mode(&self) -> ApplicationQ3SourceMode;
    /// `clientNumber`.
    fn client_number(&self) -> i32;
    /// `time`.
    fn time(&self) -> i32;
    /// `serverMessageSequence` (default `0`).
    fn server_message_sequence(&self) -> Option<i32> {
        None
    }
    /// `lastExecutedServerCommand` (default `0`).
    fn last_executed_server_command(&self) -> Option<i32> {
        None
    }
    /// `getGameState()`.
    fn game_state(&self) -> Vec<String>;
    /// `systemInfo?()`.
    fn system_info(&self) -> Option<String> {
        None
    }
    /// `getServerCommand(sequence)` (`null` when absent).
    fn server_command(&self, sequence: i32) -> Option<Vec<String>> {
        let _ = sequence;
        None
    }
    /// `actorAt(number)`.
    fn actor_at(&self, number: i32) -> u32;
    /// `soundActor?(number)` (absent => the caller falls back to
    /// `actor_at`; `null` => the entry is skipped, never thrown).
    fn sound_actor(&self, number: i32) -> Option<Option<u32>> {
        let _ = number;
        None
    }
    /// `snapshotPing?(number)`.
    fn snapshot_ping(&self, number: i32) -> Option<i32> {
        let _ = number;
        None
    }
}

/// Effective server message sequence (`source.serverMessageSequence ?? 0`).
pub fn q3_server_message_sequence(source: &dyn ApplicationQ3ClientSource) -> i32 {
    source.server_message_sequence().unwrap_or(0)
}

/// Effective last executed server command
/// (`source.lastExecutedServerCommand ?? 0`).
pub fn q3_last_executed_server_command(source: &dyn ApplicationQ3ClientSource) -> i32 {
    source.last_executed_server_command().unwrap_or(0)
}

/// Effective snapshot ping (`source.snapshotPing?.(n) ?? 0`).
pub fn q3_snapshot_ping(source: &dyn ApplicationQ3ClientSource, number: i32) -> i32 {
    source.snapshot_ping(number).unwrap_or(0)
}

/// Services `actorAt` wiring: `source.soundActor === undefined
/// ? source.actorAt(n) : source.soundActor(n)`. A `Some(None)` sound
/// actor means the stale sound entity is skipped (never thrown).
pub fn q3_sound_actor(source: &dyn ApplicationQ3ClientSource, number: i32) -> Option<u32> {
    match source.sound_actor(number) {
        None => Some(source.actor_at(number)),
        Some(actor) => actor,
    }
}

/// Whether the source carries a live `systemInfo` string at all
/// (`source.systemInfo === undefined`; drives the `sv_cheats`
/// fallback the cvar owner installs).
pub fn q3_source_has_system_info(source: &dyn ApplicationQ3ClientSource) -> bool {
    source.system_info().is_some()
}

/// Common option legs (`ApplicationQ3ClientCommonOptions`). Opaque
/// handles replace the TS owner types (assets, renderer, audio,
/// seat input, command registration) so this kernel stays
/// dependency-free; `split_screen` is `options.splitScreen === true`,
/// `settings`/`server_settings` are the cvar-snapshot names the
/// client seeds, and `has_*` flags mirror the optional TS members.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationQ3ClientCommonOptions {
    pub has_system_cinematics: bool,
    pub has_remap_shader: bool,
    pub save_font_data: bool,
    pub has_render_settings: bool,
    pub has_cvars: bool,
    pub has_time_cvars: bool,
    pub has_weapon_hud: bool,
    pub has_assert_current: bool,
    pub renderer: u64,
    pub has_settings: bool,
    pub settings_names: Vec<String>,
    pub split_screen: bool,
    pub has_server_settings: bool,
    pub server_settings_names: Vec<String>,
    pub viewport: quake_contracts::ui::Rect,
    pub commands_reliable: bool,
    pub commands_console: bool,
    pub commands_print: bool,
    pub has_hooks: bool,
}

impl Default for ApplicationQ3ClientCommonOptions {
    fn default() -> Self {
        Self {
            has_system_cinematics: false,
            has_remap_shader: false,
            save_font_data: false,
            has_render_settings: false,
            has_cvars: false,
            has_time_cvars: false,
            has_weapon_hud: false,
            has_assert_current: false,
            renderer: 0,
            has_settings: false,
            settings_names: Vec::new(),
            split_screen: false,
            has_server_settings: false,
            server_settings_names: Vec::new(),
            viewport: quake_contracts::ui::Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            commands_reliable: false,
            commands_console: false,
            commands_print: false,
            has_hooks: false,
        }
    }
}

impl ApplicationQ3ClientCommonOptions {
    /// The `options.splitScreen === true` gate (supplemental weapon
    /// camera and world-model split paths).
    pub fn is_split_screen(&self) -> bool {
        self.split_screen
    }
}

/// Local-leg bindings (`ApplicationQ3ClientOptions` local variant):
/// movement host, initial source state, leaf link bounds, source
/// actor lookup, and the optional prediction-command binding.
/// `actor` is the seat actor (`options.local.player.actor`);
/// bound/presence flags stand in for the TS function references.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplicationQ3LocalRound {
    pub actor: u32,
    pub has_initial: bool,
    pub has_movement: bool,
    pub has_link_bounds: bool,
    pub has_source_actor: bool,
    pub has_prediction_command: bool,
    pub has_server_settings: bool,
    pub server_settings_names: Vec<String>,
}

impl ApplicationQ3LocalRound {
    /// `round !== null` (a native local round exists only on the
    /// local leg; remote/QVM construct `null`).
    pub fn is_bound(&self) -> bool {
        self.has_initial && self.has_movement
    }
}

/// Fallback prediction-command error when the local round carries no
/// binding (`"Foreign movement requires prediction command binding"`).
pub fn q3_local_prediction_error() -> String {
    "Foreign movement requires prediction command binding".to_string()
}

/// Whether a local prediction command is available for a movement
/// command (`localRound().predictionCommand !== undefined`). Without
/// it the foreign-movement path throws; with it the binding is used.
pub fn q3_local_has_prediction(round: &ApplicationQ3LocalRound) -> bool {
    round.has_prediction_command
}

/// Remote-leg bindings (`ApplicationQ3ClientOptions` remote variant):
/// movement host, snapshot source presence, and the initial player
/// state. The player payload itself stays with the snapshot owner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplicationQ3RemoteRound {
    pub has_movement: bool,
    pub has_source: bool,
    pub has_initial_player: bool,
}

impl ApplicationQ3RemoteRound {
    /// A remote client requires both its source and initial player
    /// (`"Q3 cgame seat lacks a source player"` / the source gate).
    pub fn is_bootable(&self) -> bool {
        self.has_source && self.has_initial_player
    }
}

/// QVM-leg bindings (`ApplicationQ3ClientOptions` qvm variant).
/// `local_server` is `options.localServer === true` (drives
/// `sv_running` and the game-state source); the remaining owners
/// stay as opaque handles/presence flags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplicationQ3QvmRound {
    pub local_server: bool,
    pub has_source: bool,
    pub has_connection: bool,
    pub has_equipment_weapon: bool,
    pub has_browser: bool,
    pub has_keys: bool,
    pub has_guest_cvars: bool,
    pub has_guest_input: bool,
    pub has_queries: bool,
    pub has_command_buffer: bool,
    pub has_client_state: bool,
}

impl ApplicationQ3QvmRound {
    /// `options.localServer === true`.
    pub fn is_local_server(&self) -> bool {
        self.local_server
    }

    /// `sv_running` is `"1"` only for the local leg or a QVM local
    /// server (`kind === "remote" || (kind === "qvm" &&
    /// options.localServer !== true)` in the constructor).
    pub fn sv_running(&self) -> &'static str {
        if self.local_server {
            "1"
        } else {
            "0"
        }
    }
}

/// Full `ApplicationQ3ClientOptions`: the common legs plus the
/// discriminated variant (`kind?: "local" | "remote" | "qvm"`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApplicationQ3ClientOptions {
    pub common: ApplicationQ3ClientCommonOptions,
    pub kind: ApplicationQ3ClientKind,
    pub local: Option<ApplicationQ3LocalRound>,
    pub remote: Option<ApplicationQ3RemoteRound>,
    pub qvm: Option<ApplicationQ3QvmRound>,
}

impl ApplicationQ3ClientOptions {
    /// Variant discriminant (`options.kind`); an absent local `kind`
    /// reports [`ApplicationQ3ClientKind::Local`].
    pub fn kind(&self) -> ApplicationQ3ClientKind {
        self.kind
    }

    /// The active local round, if this is a local client.
    pub fn local_round(&self) -> Option<&ApplicationQ3LocalRound> {
        if self.kind == ApplicationQ3ClientKind::Local {
            self.local.as_ref()
        } else {
            None
        }
    }

    /// The remote leg, if this is a remote client.
    pub fn remote_round(&self) -> Option<&ApplicationQ3RemoteRound> {
        if self.kind == ApplicationQ3ClientKind::Remote {
            self.remote.as_ref()
        } else {
            None
        }
    }

    /// The QVM leg, if this is a QVM client.
    pub fn qvm_round(&self) -> Option<&ApplicationQ3QvmRound> {
        if self.kind == ApplicationQ3ClientKind::Qvm {
            self.qvm.as_ref()
        } else {
            None
        }
    }

    /// Constructor validation for a QVM client: the source and
    /// connection are required (`"Local Q3 client has no snapshot
    /// source"` analogue for the guest leg).
    pub fn qvm_requirements(&self) -> Result<(), String> {
        if self.kind != ApplicationQ3ClientKind::Qvm {
            return Ok(());
        }
        let qvm = self
            .qvm
            .as_ref()
            .ok_or_else(|| "Q3 cgame seat lacks a source player".to_string())?;
        if !qvm.has_source {
            return Err("Local Q3 client has no snapshot source".to_string());
        }
        if !qvm.has_connection {
            return Err("Q3 cgame seat lacks a source player".to_string());
        }
        Ok(())
    }

    /// `serverSettings()`: the local leg reads the round settings,
    /// otherwise the option-level settings. The names are empty when
    /// the corresponding optional TS member is absent.
    pub fn server_settings(&self) -> &[String] {
        if self.kind == ApplicationQ3ClientKind::Local {
            if let Some(local) = &self.local {
                return &local.server_settings_names;
            }
        }
        &self.common.server_settings_names
    }
}

/// `sv_running` seed (`options.kind === "remote" ||
/// (options.kind === "qvm" && options.localServer !== true)`).
pub fn q3_sv_running(options: &ApplicationQ3ClientOptions) -> &'static str {
    match (
        options.kind,
        options.qvm.as_ref().map(|qvm| qvm.local_server),
    ) {
        (ApplicationQ3ClientKind::Local, _) => "1",
        (ApplicationQ3ClientKind::Qvm, Some(true)) => "1",
        _ => "0",
    }
}

/// `QvmVideoReopenOptions` (`Pick<Extract<ApplicationQ3ClientOptions,
/// { kind: "qvm" }>, "renderer" | "viewport" | "commandRegistration">`):
/// the retained renderer handle, the seat viewport on the new
/// window, and the fresh command-registration handle. The
/// registration is borrowed so a failed reopen can close it.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmVideoReopenOptions {
    pub renderer: u64,
    pub viewport: quake_contracts::ui::Rect,
    pub command_registration: u64,
}

impl QvmVideoReopenOptions {
    /// Pick the reopen overrides out of a QVM client option set.
    pub fn from_qvm_options(
        options: &ApplicationQ3ClientOptions,
        viewport: quake_contracts::ui::Rect,
        command_registration: u64,
    ) -> Option<Self> {
        if options.kind != ApplicationQ3ClientKind::Qvm {
            return None;
        }
        Some(Self {
            renderer: options.common.renderer,
            viewport,
            command_registration,
        })
    }
}

/// `captureVideoReopen()` gate: the client must be a QVM
/// presentation (`"Video guest reopen requires QVM presentation"`).
pub fn qvm_video_reopen_requires_qvm(kind: ApplicationQ3ClientKind) -> Result<(), String> {
    if kind == ApplicationQ3ClientKind::Qvm {
        Ok(())
    } else {
        Err("Video guest reopen requires QVM presentation".to_string())
    }
}

/// The captured reopen requires the previous guest to be closed
/// (`"Previous guest presentation must shut down before reopening"`).
pub fn qvm_video_reopen_requires_closed(closed: bool) -> Result<(), String> {
    if closed {
        Ok(())
    } else {
        Err("Previous guest presentation must shut down before reopening".to_string())
    }
}

/// The reopen is single-attempt
/// (`"Video guest reopen was already attempted"`).
pub fn qvm_video_reopen_single_attempt(opened: bool) -> Result<(), String> {
    if opened {
        Err("Video guest reopen was already attempted".to_string())
    } else {
        Ok(())
    }
}

/// Full capture gate combining the three TS checks in order.
pub fn qvm_video_reopen_gate(
    kind: ApplicationQ3ClientKind,
    closed: bool,
    opened: bool,
) -> Result<(), String> {
    qvm_video_reopen_requires_qvm(kind)?;
    qvm_video_reopen_requires_closed(closed)?;
    qvm_video_reopen_single_attempt(opened)
}

/// `captureVideoReopen()` retained options: `settings`,
/// `serverSettings`, and `timeCvars` are stripped from the captured
/// option set; `cvars` (and `timeCvars` when present) are carried over
/// separately at reopen time instead.
pub fn qvm_video_reopen_retained_options(
    options: &ApplicationQ3ClientOptions,
) -> ApplicationQ3ClientOptions {
    let mut retained = options.clone();
    retained.common.has_settings = false;
    retained.common.settings_names.clear();
    retained.common.has_server_settings = false;
    retained.common.server_settings_names.clear();
    retained.common.has_time_cvars = false;
    retained
}

/// Apply the one-shot reopen overrides (`renderer`, `viewport`,
/// `commandRegistration`) onto the retained QVM option set.
pub fn qvm_video_reopen_applied(
    retained: &ApplicationQ3ClientOptions,
    overrides: &QvmVideoReopenOptions,
) -> ApplicationQ3ClientOptions {
    let mut applied = retained.clone();
    applied.common.renderer = overrides.renderer;
    applied.common.viewport = overrides.viewport.clone();
    applied
}

// ---------------------------------------------------------------------------
// `ApplicationQ3Client` orchestration kernel
// (`src/app/bootstrap/q3-client.ts`): the seat-owned cgame client state
// machine. Heavy TS owners (assets/media, audio, services, browser,
// keys, guest cvars, frame builder, scene renderer) stay behind the
// backend flags; the dispatch shape (kinds, gates, selection, HUD,
// input routing, body visibility) is real. Actor identity is keyed by
// actor slot (`u32`); the TS `.get(slot)?.equals(actor)` generation
// check stays with the caller-owned tables.
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

use quake_contracts::ui::{Q3CgameEventHandling, SeatInputEvent, SeatInputEventKind};

/// `MoveType::PM_INTERMISSION` (`movement/q3/constants.ts`).
pub const Q3_PM_INTERMISSION: i32 = 5;
/// `Team.TEAM_SPECTATOR` (`definitions.ts`).
pub const Q3_TEAM_SPECTATOR: i32 = 3;

/// `eventHandling` range error (`"Invalid Q3 event handling mode"`).
pub const Q3_EVENT_HANDLING_ERROR: &str = "Invalid Q3 event handling mode";
/// `rebindRound` movement-timing error.
pub const Q3_REBIND_TIMING_ERROR: &str = "Q3 restart changed movement timing";
/// `requireBackend` error.
pub const Q3_BACKEND_ERROR: &str = "Q3 cgame seat is closed or uninitialized";
/// `requireServices` error.
pub const Q3_SERVICES_ERROR: &str = "Q3 presentation services are closed or uninitialized";
/// `requireGame` error (must run the native guest cgame).
pub const Q3_NATIVE_GUEST_ERROR: &str = "This seat runs native guest cgame";
/// `refreshSystemInfo` / mirror guard error.
pub const Q3_PRESENTATION_CLOSED: &str = "Q3 presentation is closed";
/// Session guard error (`"Q3 cgame belongs to a retired world"`).
pub const Q3_RETIRED_WORLD: &str = "Q3 cgame belongs to a retired world";
/// `localRound()` error (`"Q3 client has no native local round"`).
pub const Q3_LOCAL_ROUND_ERROR: &str = "Q3 client has no native local round";
/// `beginRoundRestart` dead-check error (`"Missing native local source"`).
pub const Q3_MISSING_LOCAL_SOURCE: &str = "Missing native local source";

/// Which cgame backend the seat runs (`backend` null until `initialize`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Q3BackendKind {
    #[default]
    Uninitialized,
    Typescript,
    Qvm,
}

/// User-command selection (`selection` + QVM equipment override).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q3UserCommandSelection {
    pub weapon: i32,
    pub sensitivity: i32,
}

/// HUD visibility (`weaponHudView`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q3WeaponHudView {
    pub visible: bool,
    pub aggregate_warning: bool,
}

/// One seat-input effect (key presses / mouse deltas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q3InputEffect {
    Key { code: u32, down: bool },
    MouseMotion { dx: f64, dy: f64 },
}

/// Supplemental presentation row facts for `prepare()` body
/// classification (`SimulationPresentation` minimal shape).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q3PresentationRow {
    pub actor_slot: u32,
    pub is_source_client: bool,
    pub visible: bool,
    pub view_weapon: bool,
    pub held_weapon: bool,
    pub path_nonempty: bool,
    pub replaces_body: bool,
}

/// Character-hook dispatch (`character` in `initialize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3CharacterAction {
    Render,
    Hooks,
    PoseSkip,
}

/// Command dispatch route (`command` / `handlesCommand`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3CommandRoute {
    TypescriptConsole,
    QvmDirect,
}

impl Q3CommandRoute {
    /// Which command-name table the QVM leg consults (`commandNames`).
    pub fn uses_command_names(self) -> bool {
        self == Q3CommandRoute::QvmDirect
    }
}

/// Command route for a backend (`command`/`handlesCommand` split).
pub fn q3_command_route(backend: Q3BackendKind) -> Q3CommandRoute {
    match backend {
        Q3BackendKind::Typescript => Q3CommandRoute::TypescriptConsole,
        Q3BackendKind::Qvm => Q3CommandRoute::QvmDirect,
        Q3BackendKind::Uninitialized => Q3CommandRoute::TypescriptConsole,
    }
}

/// Client product: remote/QVM run `baseq3`, local uses the initial
/// state product (`this.product`).
pub fn q3_product(kind: ApplicationQ3ClientKind, local_product: &str) -> String {
    match kind {
        ApplicationQ3ClientKind::Local => local_product.to_string(),
        _ => "baseq3".to_string(),
    }
}

/// Constructor camera origin (`player.origin.z + player.viewheight`).
pub fn q3_camera_origin_z(origin_z: f64, viewheight: f64) -> f64 {
    origin_z + viewheight
}

/// Effective user-command selection with the QVM equipment override
/// (`equipment.primaryWeapon` replaces the selection weapon).
pub fn q3_user_command_selection(
    selection: Q3UserCommandSelection,
    equipment_weapon: Option<i32>,
) -> Q3UserCommandSelection {
    match equipment_weapon {
        Some(weapon) => Q3UserCommandSelection {
            weapon,
            sensitivity: selection.sensitivity,
        },
        None => selection,
    }
}

/// QVM leg HUD (`backend.game.sharedEquipmentHud`); the TS leg is the
/// player-state predicate below and shares the `aggregateWarning`
/// arm. `Some(shared)` selects the QVM leg.
pub fn q3_weapon_hud_view(
    qvm_shared_hud: Option<bool>,
    has_player_state: bool,
    level_shot: bool,
    show_scores: bool,
    health: i32,
    pm_type: i32,
    team: i32,
    draw_2d: i32,
    draw_status: i32,
    draw_ammo_warning: i32,
) -> Q3WeaponHudView {
    if let Some(shared) = qvm_shared_hud {
        return Q3WeaponHudView {
            visible: shared,
            aggregate_warning: false,
        };
    }
    let visible = has_player_state
        && !level_shot
        && !show_scores
        && health > 0
        && pm_type != Q3_PM_INTERMISSION
        && team != Q3_TEAM_SPECTATOR
        && draw_2d != 0
        && draw_status != 0;
    Q3WeaponHudView {
        visible,
        aggregate_warning: draw_ammo_warning != 0,
    }
}

/// `refreshSystemInfo` apply gate: apply a changed `systemInfo`
/// (`initializing || info !== appliedSystemInfo`).
pub fn q3_system_info_due(initializing: bool, info: Option<&str>, applied: Option<&str>) -> bool {
    let Some(info) = info else {
        return false;
    };
    initializing || applied != Some(info)
}

/// `refreshSystemInfo` skip predicate for one server setting:
/// time cvars are never overwritten, and `timescale` keeps its
/// server value only while `systemInfo` repeats the applied entry.
pub fn q3_time_cvar_skip(name: &str, time_names: &[String], timescale_repeat: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    if time_names.iter().any(|entry| entry == &lower) {
        return true;
    }
    lower == "timescale" && timescale_repeat
}

/// `bindFrameTime` mirror gate: a distinct time-cvar owner needs a
/// `SharedCvarMirror` (`owner !== undefined && owner !== this.cvars`).
pub fn q3_needs_time_mirror(has_time_cvars: bool, same_owner: bool) -> bool {
    has_time_cvars && !same_owner
}

/// Session `assertCurrent` after close (`"Q3 cgame belongs to a
/// retired world"`).
pub fn q3_session_alive(closed: bool) -> Result<(), String> {
    if closed {
        Err(Q3_RETIRED_WORLD.to_string())
    } else {
        Ok(())
    }
}

/// `eventHandling(type)`: 0 none, 1 team-menu, 2 scoreboard,
/// 3 edit-hud; anything else is a range error.
pub fn q3_event_handling_mode(ty: i32) -> Result<Q3CgameEventHandling, String> {
    match ty {
        0 => Ok(Q3CgameEventHandling::None),
        1 => Ok(Q3CgameEventHandling::TeamMenu),
        2 => Ok(Q3CgameEventHandling::Scoreboard),
        3 => Ok(Q3CgameEventHandling::EditHud),
        _ => Err(Q3_EVENT_HANDLING_ERROR.to_string()),
    }
}

/// `capturesInput`: QVM guests report their own capture state,
/// the TS leg reports `keyCatcher !== 0`.
pub fn q3_captures_input(backend: Q3BackendKind, qvm_captures: bool, key_catcher: i32) -> bool {
    match backend {
        Q3BackendKind::Qvm => qvm_captures,
        _ => key_catcher != 0,
    }
}

/// Demo playback flag (`sourceMode === "demo"`) for the per-frame draw.
pub fn q3_demo_playback(mode: ApplicationQ3SourceMode) -> bool {
    mode == ApplicationQ3SourceMode::Demo
}

/// Seat gate for `input()` (`"Q3 input belongs to another seat"`).
pub fn q3_input_seat_ok(
    event: &SeatInputEvent,
    expected: &quake_contracts::identity::SeatId,
) -> Result<(), String> {
    if event.seat == *expected {
        Ok(())
    } else {
        Err("Q3 input belongs to another seat".to_string())
    }
}

/// Expand one seat input event into key/mouse effects (`input()`).
pub fn q3_input_effects(event: &SeatInputEvent) -> Vec<Q3InputEffect> {
    match &event.kind {
        SeatInputEventKind::Key { code, down, .. } => {
            vec![Q3InputEffect::Key {
                code: *code,
                down: *down,
            }]
        }
        SeatInputEventKind::Text { text } => text
            .chars()
            .map(|character| Q3InputEffect::Key {
                code: character as u32 | crate::ui_runtime::KEY_CHAR_FLAG,
                down: true,
            })
            .collect(),
        SeatInputEventKind::MouseButton { button, down } => {
            let code = quake_core::key_codes::KeyCode::Mouse1 as i64
                + quake_core::mouse_buttons::quake_mouse_button(*button as i64)
                - 1;
            vec![Q3InputEffect::Key {
                code: code as u32,
                down: *down,
            }]
        }
        SeatInputEventKind::MouseMotion { delta, .. } => vec![Q3InputEffect::MouseMotion {
            dx: delta.x as f64,
            dy: delta.y as f64,
        }],
        SeatInputEventKind::MouseWheel { delta } => {
            let key = if delta.y > 0.0 {
                quake_core::key_codes::KeyCode::MouseWheelUp as u32
            } else {
                quake_core::key_codes::KeyCode::MouseWheelDown as u32
            };
            let count = delta.y.abs() as i64;
            let mut effects = Vec::new();
            for _ in 0..count {
                effects.push(Q3InputEffect::Key {
                    code: key,
                    down: true,
                });
                effects.push(Q3InputEffect::Key {
                    code: key,
                    down: false,
                });
            }
            effects
        }
        SeatInputEventKind::ControllerButton { button, down, .. } => {
            if *button < 32 {
                vec![Q3InputEffect::Key {
                    code: quake_core::key_codes::KeyCode::Joy1 as u32 + button,
                    down: *down,
                }]
            } else {
                Vec::new()
            }
        }
        SeatInputEventKind::ControllerAxis { .. } | SeatInputEventKind::Focus { .. } => Vec::new(),
    }
}

/// Body hidden gate (`bodyHidden`).
pub fn q3_body_hidden(hidden: &HashSet<u32>, slot: u32) -> bool {
    hidden.contains(&slot)
}

/// Body selected gate (`bodySelected`): an empty selection set or a
/// hidden body selects nothing.
pub fn q3_body_selected(selected: &HashSet<u32>, hidden: &HashSet<u32>, slot: u32) -> bool {
    !selected.is_empty() && !q3_body_hidden(hidden, slot) && selected.contains(&slot)
}

/// Held-weapon actor gate (`heldWeaponActor`): the actor must be a
/// selected held actor and not hidden.
pub fn q3_held_weapon_visible(
    selected_held: &HashSet<u32>,
    hidden: &HashSet<u32>,
    slot: u32,
) -> bool {
    !q3_body_hidden(hidden, slot) && selected_held.contains(&slot)
}

/// `submitBody` result: not selected submits nothing, a changed
/// reference kind is an error, an unprepared model submits nothing,
/// and lost geometry ownership is an error.
pub fn q3_submit_body_gate(
    selected: bool,
    is_model: bool,
    prepared_ok: bool,
    content_ok: bool,
) -> Result<bool, String> {
    if !selected {
        return Ok(false);
    }
    if !is_model {
        return Err("Source body changed reference kind".to_string());
    }
    if !prepared_ok {
        return Ok(false);
    }
    if !content_ok {
        return Err("Source body lost its registered geometry owner".to_string());
    }
    Ok(true)
}

/// `character` hook dispatch: hidden bodies always render, hooks
/// delegate to the supplemental presentation, otherwise a posited
/// supplemental body (`poseActors` match) skips the cgame render.
pub fn q3_character_action(hidden: bool, has_hooks: bool, pose_matches: bool) -> Q3CharacterAction {
    if hidden {
        Q3CharacterAction::Render
    } else if has_hooks {
        Q3CharacterAction::Hooks
    } else if pose_matches {
        Q3CharacterAction::PoseSkip
    } else {
        Q3CharacterAction::Render
    }
}

/// `viewWeapon` hook gate: hidden or supplemental view weapons
/// render nothing, hooks delegate, otherwise a `q3:` provider
/// weapon is required.
pub fn q3_view_weapon_renders(
    view_weapon_visible: bool,
    supplemental: bool,
    has_hooks: bool,
    has_q3_weapon: bool,
) -> bool {
    if !view_weapon_visible || supplemental {
        return false;
    }
    if has_hooks {
        return true;
    }
    has_q3_weapon
}

/// Supplemental view-weapon detection (`prepare()`):
/// a non-source-client, visible, view-weapon presentation owned by
/// the local player.
pub fn q3_supplemental_view_weapon(rows: &[Q3PresentationRow], local_player_slot: u32) -> bool {
    rows.iter().any(|row| {
        !row.is_source_client
            && row.visible
            && row.view_weapon
            && row.actor_slot == local_player_slot
    })
}

/// `prepare()` body classification: held-weapon actors, hidden
/// (replaced) bodies, and pose actors, each keyed by actor slot.
pub fn q3_prepare_visibility(
    rows: &[Q3PresentationRow],
) -> (HashSet<u32>, HashSet<u32>, HashSet<u32>) {
    let mut held = HashSet::new();
    let mut hidden = HashSet::new();
    let mut pose = HashSet::new();
    for row in rows {
        if !row.is_source_client && row.view_weapon && (row.path_nonempty || row.held_weapon) {
            held.insert(row.actor_slot);
        }
        if row.replaces_body {
            hidden.insert(row.actor_slot);
        }
        if !row.is_source_client && row.visible && !row.view_weapon {
            pose.insert(row.actor_slot);
        }
    }
    (held, hidden, pose)
}

/// Supplemental weapon camera gate: QVM passes the camera through,
/// the TS leg composes `weaponViewCamera` (`splitScreen` leg owned
/// by `app_q3client_view`).
pub fn q3_supplemental_camera_passthrough(backend: Q3BackendKind) -> bool {
    backend == Q3BackendKind::Qvm
}

/// QVM shared held weapons default (non-QVM backends report none).
pub fn q3_shared_held_weapons_count(backend: Q3BackendKind, qvm_count: usize) -> usize {
    match backend {
        Q3BackendKind::Qvm => qvm_count,
        _ => 0,
    }
}

/// `sharedEquipmentViewVisible` dispatch: the QVM leg reports the
/// guest value (`null` without a qualified profile, in TS), the TS
/// leg reports `null`.
pub fn q3_shared_equipment_view_visible(
    backend: Q3BackendKind,
    qvm_visible: Option<bool>,
) -> Option<bool> {
    match backend {
        Q3BackendKind::Qvm => qvm_visible,
        _ => None,
    }
}

/// `frame()` portal gate: portals exist and the camera has no clip.
pub fn q3_portal_gate(has_portals: bool, clip_is_none: bool) -> bool {
    has_portals && clip_is_none
}

/// `frame()` shadow mode: `cg_shadows` 2/3 installs model shadows.
pub fn q3_shadow_mode_is_model(shadow_mode: i32) -> bool {
    shadow_mode == 2 || shadow_mode == 3
}

/// Frame/status error aggregation (`"Cgame frame and status
/// restoration failed"` when both legs fail).
pub fn q3_prepare_status_error(
    frame_error: Option<String>,
    status_error: Option<String>,
) -> Option<String> {
    match (frame_error, status_error) {
        (None, None) => None,
        (Some(error), None) | (None, Some(error)) => Some(error),
        (Some(_), Some(_)) => Some("Cgame frame and status restoration failed".to_string()),
    }
}

/// `ApplicationQ3Client` state kernel: the seat-owned cgame client
/// lifecycle. Defaults mirror the constructor: default `baseq3`
/// product leg is chosen by [`q3_product`], `initializing` is true
/// until `initialize` completes, and the user-command selection
/// starts at `{ weapon: 2, sensitivity: 1 }`.
#[derive(Clone, Debug)]
pub struct ApplicationQ3ClientKernel {
    pub kind: ApplicationQ3ClientKind,
    pub backend: Q3BackendKind,
    pub has_services: bool,
    pub closed: bool,
    pub initializing: bool,
    pub frame_number: i64,
    pub key_catcher: i32,
    pub view_weapon_visible: bool,
    pub supplemental_view_weapon: bool,
    pub status_visible: bool,
    pub event_count: u64,
    pub selection: Q3UserCommandSelection,
    pub weapon_selection: Option<i32>,
    pub command_names: HashSet<String>,
    pub applied_system_info: Option<String>,
    pub applied_time_system_info: Option<String>,
    pub has_local_source: bool,
    pub has_round: bool,
    pub movement_timing: u32,
    pub has_time_cvars: bool,
    pub cvar_dialect: u32,
    pub cvar_session: u64,
    pub hidden_bodies: HashSet<u32>,
    pub selected_bodies: HashSet<u32>,
    pub pose_actors: HashSet<u32>,
    pub selected_held_actors: HashSet<u32>,
    pub primary_body_count: usize,
    pub submission_count: usize,
    pub audio_count: usize,
    pub body_pose_count: usize,
}

impl Default for ApplicationQ3ClientKernel {
    fn default() -> Self {
        Self {
            kind: ApplicationQ3ClientKind::Local,
            backend: Q3BackendKind::Uninitialized,
            has_services: false,
            closed: false,
            initializing: true,
            frame_number: 0,
            key_catcher: 0,
            view_weapon_visible: true,
            supplemental_view_weapon: false,
            status_visible: true,
            event_count: 0,
            selection: Q3UserCommandSelection {
                weapon: 2,
                sensitivity: 1,
            },
            weapon_selection: None,
            command_names: HashSet::new(),
            applied_system_info: None,
            applied_time_system_info: None,
            has_local_source: false,
            has_round: false,
            movement_timing: 0,
            has_time_cvars: false,
            cvar_dialect: 0,
            cvar_session: 0,
            hidden_bodies: HashSet::new(),
            selected_bodies: HashSet::new(),
            pose_actors: HashSet::new(),
            selected_held_actors: HashSet::new(),
            primary_body_count: 0,
            submission_count: 0,
            audio_count: 0,
            body_pose_count: 0,
        }
    }
}

impl ApplicationQ3ClientKernel {
    /// Construct for a client kind; a local client is born with its
    /// native round and source, a remote/QVM client is not.
    pub fn new(kind: ApplicationQ3ClientKind) -> Self {
        Self {
            kind,
            has_local_source: kind == ApplicationQ3ClientKind::Local,
            has_round: kind == ApplicationQ3ClientKind::Local,
            ..Self::default()
        }
    }

    /// Mark the backend ready (`backend` set after `initialize`).
    pub fn set_backend(&mut self, backend: Q3BackendKind) {
        self.backend = backend;
        if backend != Q3BackendKind::Uninitialized {
            self.has_services = true;
        }
    }

    /// Finish initialization (`initializing = false` after `initialize`).
    pub fn finish_initialize(&mut self) {
        self.initializing = false;
    }

    /// `adoptCvars`: the new owner must share the dialect and the
    /// session identity (`"Q3 client cvar owner changed identity"`),
    /// then the frame-time binding is refreshed.
    pub fn adopt_cvars(&mut self, dialect: u32, session: u64) -> Result<(), String> {
        if dialect != self.cvar_dialect || session != self.cvar_session {
            return Err("Q3 client cvar owner changed identity".to_string());
        }
        Ok(())
    }

    /// Seed the cvar-owner identity (constructor `cvarOwner`) and
    /// the time-cvar presence (`options.timeCvars`).
    pub fn set_cvar_owner(
        &mut self,
        dialect: u32,
        session: u64,
        has_time_cvars: bool,
        same_owner: bool,
    ) {
        self.cvar_dialect = dialect;
        self.cvar_session = session;
        self.has_time_cvars = has_time_cvars && !same_owner;
    }

    /// `assertCanRestartRound`: a native local cgame must be active.
    pub fn assert_can_restart_round(&self) -> Result<(), String> {
        if self.closed
            || !self.has_local_source
            || !self.has_round
            || self.backend != Q3BackendKind::Typescript
        {
            return Err("Q3 fast restart requires an active native local cgame".to_string());
        }
        Ok(())
    }

    /// `localRound()`: only a native local round satisfies this
    /// (`"Q3 client has no native local round"`).
    pub fn require_round(&self) -> Result<(), String> {
        if !self.has_round {
            return Err(Q3_LOCAL_ROUND_ERROR.to_string());
        }
        Ok(())
    }

    /// `beginRoundRestart`: superseded frame submissions and audio
    /// are dropped (`submissions.length = 0`, `audioOperations.reset()`).
    /// The trailing local-source check is unreachable in TS after
    /// `assertCanRestartRound` but kept for the message pair.
    pub fn begin_round_restart(&mut self) -> Result<(), String> {
        self.assert_can_restart_round()?;
        if !self.has_local_source {
            return Err(Q3_MISSING_LOCAL_SOURCE.to_string());
        }
        self.submission_count = 0;
        self.audio_count = 0;
        Ok(())
    }

    /// `rebindRound`: the movement timing must not change
    /// (`"Q3 restart changed movement timing"`); body poses and the
    /// weapon selection are reset on rebind.
    pub fn rebind_round(&mut self, movement_timing: u32) -> Result<(), String> {
        self.assert_can_restart_round()?;
        if movement_timing != self.movement_timing {
            return Err(Q3_REBIND_TIMING_ERROR.to_string());
        }
        self.body_pose_count = 0;
        self.pose_actors.clear();
        self.weapon_selection = None;
        Ok(())
    }

    /// Set the bound movement-timing identity (constructor `movement`).
    pub fn set_movement_timing(&mut self, movement_timing: u32) {
        self.movement_timing = movement_timing;
    }

    /// `refreshSystemInfo`: applies a changed `systemInfo` once (not
    /// rewritten every frame) and reports whether it applied.
    pub fn refresh_system_info(&mut self, info: Option<String>) -> Result<bool, String> {
        if self.closed {
            return Err(Q3_PRESENTATION_CLOSED.to_string());
        }
        let due = q3_system_info_due(
            self.initializing,
            info.as_deref(),
            self.applied_system_info.as_deref(),
        );
        if due {
            if let Some(info) = info {
                self.applied_time_system_info = Some(info.clone());
                self.applied_system_info = Some(info);
            }
        }
        Ok(due)
    }

    /// `bindFrameTime` decision (whether a `SharedCvarMirror` is built).
    pub fn needs_time_mirror(&self, same_owner: bool) -> bool {
        q3_needs_time_mirror(self.has_time_cvars, same_owner)
    }

    /// `requireServices` gate.
    pub fn require_services(&self) -> Result<(), String> {
        if self.closed || !self.has_services {
            return Err(Q3_SERVICES_ERROR.to_string());
        }
        Ok(())
    }

    /// `requireBackend` gate.
    pub fn require_backend(&self) -> Result<Q3BackendKind, String> {
        if self.closed || self.backend == Q3BackendKind::Uninitialized {
            return Err(Q3_BACKEND_ERROR.to_string());
        }
        Ok(self.backend)
    }

    /// `requireGame` gate: only the TS backend has a console game.
    pub fn require_game(&self) -> Result<Q3BackendKind, String> {
        let backend = self.require_backend()?;
        if backend != Q3BackendKind::Typescript {
            return Err(Q3_NATIVE_GUEST_ERROR.to_string());
        }
        Ok(backend)
    }

    /// `registerCgameCommand` (`commandNames.add` leg).
    pub fn register_cgame_command(&mut self, name: String) {
        self.command_names.insert(name);
    }

    /// `removeCommand` (`commandNames.delete` leg).
    pub fn remove_command(&mut self, name: &str) {
        self.command_names.remove(name);
    }

    /// `command()` / `handlesCommand()` dispatch route.
    pub fn command_route(&self) -> Q3CommandRoute {
        q3_command_route(self.backend)
    }

    /// `handlesCommand` name gate (console vs command-name table).
    pub fn handles_command(&self, name: &str) -> bool {
        match self.backend {
            Q3BackendKind::Typescript => true,
            Q3BackendKind::Qvm => self.command_names.contains(name),
            Q3BackendKind::Uninitialized => false,
        }
    }

    /// Record the cgame weapon selection (`weaponSelection` callback).
    pub fn set_weapon_selection(&mut self, weapon: i32) {
        self.weapon_selection = Some(weapon);
    }

    /// `consumeWeaponSelection`: take the pending selection once.
    pub fn consume_weapon_selection(&mut self) -> Option<i32> {
        self.weapon_selection.take()
    }

    /// `setUserCommandValue` (scalar trap leg).
    pub fn set_user_command_value(&mut self, weapon: i32, sensitivity: i32) {
        self.selection = Q3UserCommandSelection {
            weapon,
            sensitivity,
        };
    }

    /// `userCommandSelection` with the QVM equipment override.
    pub fn user_command_selection(&self, equipment_weapon: Option<i32>) -> Q3UserCommandSelection {
        q3_user_command_selection(self.selection, equipment_weapon)
    }

    /// `weaponHudView` (player-state leg; `qvm_shared_hud` selects the
    /// QVM leg).
    pub fn weapon_hud_view(
        &self,
        qvm_shared_hud: Option<bool>,
        has_player_state: bool,
        level_shot: bool,
        show_scores: bool,
        health: i32,
        pm_type: i32,
        team: i32,
        draw_2d: i32,
        draw_status: i32,
        draw_ammo_warning: i32,
    ) -> Q3WeaponHudView {
        q3_weapon_hud_view(
            qvm_shared_hud,
            has_player_state,
            level_shot,
            show_scores,
            health,
            pm_type,
            team,
            draw_2d,
            draw_status,
            draw_ammo_warning,
        )
    }

    /// `receiveEvents`: remote seats receive events through the
    /// network connection, not through this call.
    pub fn receive_events(&self) -> Result<(), String> {
        self.require_game()?;
        if !self.has_local_source {
            return Err(
                "Remote Q3 cgame receives events through its network connection".to_string(),
            );
        }
        Ok(())
    }

    /// `receive`: remote seats receive snapshots through the network
    /// connection, not through this call.
    pub fn receive_snapshots(&self) -> Result<(), String> {
        self.require_game()?;
        if !self.has_local_source {
            return Err(
                "Remote Q3 cgame receives snapshots through its network connection".to_string(),
            );
        }
        Ok(())
    }

    /// `prepare()` body classification plus the camera-controlled
    /// local-player hide. `selected_body_slots` are the
    /// `ComponentBody` actors carried into the frame.
    pub fn prepare_bodies(
        &mut self,
        rows: &[Q3PresentationRow],
        selected_body_slots: &[u32],
        camera_controlled: bool,
        local_player_slot: u32,
    ) {
        self.hidden_bodies.clear();
        if camera_controlled {
            self.hidden_bodies.insert(local_player_slot);
        }
        self.selected_bodies.clear();
        for slot in selected_body_slots {
            self.selected_bodies.insert(*slot);
        }
        self.selected_held_actors.clear();
        self.body_pose_count = 0;
        self.primary_body_count = 0;
        let (held, hidden, pose) = q3_prepare_visibility(rows);
        self.selected_held_actors = held;
        self.hidden_bodies.extend(hidden);
        self.pose_actors = pose;
        self.supplemental_view_weapon = q3_supplemental_view_weapon(rows, local_player_slot);
        self.submission_count = 0;
    }

    /// `bodyHidden` for one entity number.
    pub fn body_hidden(&self, slot: u32) -> bool {
        q3_body_hidden(&self.hidden_bodies, slot)
    }

    /// `bodySelected` for one entity number.
    pub fn body_selected(&self, slot: u32) -> bool {
        q3_body_selected(&self.selected_bodies, &self.hidden_bodies, slot)
    }

    /// `submitBody` admission for one entity number.
    pub fn submit_body(
        &mut self,
        slot: u32,
        is_model: bool,
        prepared_ok: bool,
        content_ok: bool,
    ) -> Result<bool, String> {
        let selected = self.body_selected(slot);
        let submitted = q3_submit_body_gate(selected, is_model, prepared_ok, content_ok)?;
        if submitted {
            self.primary_body_count += 1;
        }
        Ok(submitted)
    }

    /// `input()`: seat check plus effect expansion.
    pub fn input(
        &self,
        event: &SeatInputEvent,
        seat: &quake_contracts::identity::SeatId,
    ) -> Result<Vec<Q3InputEffect>, String> {
        self.require_backend()?;
        q3_input_seat_ok(event, seat)?;
        Ok(q3_input_effects(event))
    }

    /// `eventHandling(type)` mode dispatch.
    pub fn event_handling(&self, ty: i32) -> Result<Q3CgameEventHandling, String> {
        self.require_backend()?;
        q3_event_handling_mode(ty)
    }

    /// `capturesInput` (QVM leg reports the guest state).
    pub fn captures_input(&self, qvm_captures: bool) -> bool {
        q3_captures_input(self.backend, qvm_captures, self.key_catcher)
    }

    /// Frame setup (`prepare()` head): frame number, viewport-carry,
    /// and status visibility save/restore entry.
    pub fn begin_frame(&mut self, frame_number: i64, status_visible: bool) {
        self.frame_number = frame_number;
        self.status_visible = status_visible;
    }

    /// Count one presented cgame event (`presentedEvents`).
    pub fn count_event(&mut self) {
        self.event_count += 1;
    }

    /// Presented cgame event count (`presentedEvents`).
    pub fn presented_events(&self) -> u64 {
        self.event_count
    }

    /// `setKeyCatcher` (missionpack menus leg): install the key
    /// catcher mask.
    pub fn set_key_catcher(&mut self, mask: i32) {
        self.key_catcher = mask;
    }

    /// `prepare()` head: the view-weapon visibility for the frame.
    pub fn set_view_weapon_visible(&mut self, visible: bool) {
        self.view_weapon_visible = visible;
    }

    /// Record one submission of the current frame.
    pub fn record_submission(&mut self, count: usize) {
        self.submission_count += count;
    }

    /// Record taken audio operations for the frame.
    pub fn record_audio(&mut self, count: usize) {
        self.audio_count += count;
    }

    /// `close()`: idempotent; command registration, mirror, backend,
    /// bodies, and submissions are retired.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.command_names.clear();
        self.has_services = false;
        self.audio_count = 0;
        self.body_pose_count = 0;
        self.pose_actors.clear();
        self.selected_bodies.clear();
        self.hidden_bodies.clear();
        self.selected_held_actors.clear();
        self.primary_body_count = 0;
        self.submission_count = 0;
        self.closed = true;
    }

    /// Whether the client is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// Build a command-context token for the seat (`{ session, origin:
/// { kind: "local-seat", seat, client } }`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3CommandContext {
    pub session: u64,
    pub seat: u32,
    pub client: u32,
}

/// `commandContext()` shape.
pub fn q3_command_context(session: u64, seat: u32, client: u32) -> Q3CommandContext {
    Q3CommandContext {
        session,
        seat,
        client,
    }
}

/// Fallback remote receive error when the seat has no local source.
pub fn q3_local_source_required(has_local_source: bool) -> Result<(), String> {
    if has_local_source {
        Ok(())
    } else {
        Err("Remote Q3 cgame receives events through its network connection".to_string())
    }
}

/// Pending body poses keyed by actor slot (`bodyPoses` stand-in).
#[derive(Clone, Debug, Default)]
pub struct Q3BodyPoseTable {
    pub poses: HashMap<u32, (f64, f64, f64, f64, f64, f64)>,
}

impl Q3BodyPoseTable {
    /// Store one posited origin/angles (`bodyPose` callback).
    pub fn pose(&mut self, slot: u32, origin: (f64, f64, f64), angles: (f64, f64, f64)) {
        self.poses.insert(
            slot,
            (origin.0, origin.1, origin.2, angles.0, angles.1, angles.2),
        );
    }

    /// Retrieve one pose (`bodyPose(actor)`), if present.
    pub fn lookup(&self, slot: u32) -> Option<(f64, f64, f64, f64, f64, f64)> {
        self.poses.get(&slot).copied()
    }

    /// Drop all poses (`close()` / rebind reset).
    pub fn clear(&mut self) {
        self.poses.clear();
    }
}
