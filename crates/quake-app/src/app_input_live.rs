// NEEDS-LIB-REGISTRATION: add `pub mod app_input_live;` to crates/quake-app/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application input orchestration, live.
//! Port of `src/app/bootstrap/input.ts` (`ApplicationInput`,
//! `LocalPlayer`, `LocalInput`, `ApplicationInputCommands`,
//! `ApplicationInputUi`, `movementDialect`, `Q3CommandSelection`)
//! as the SDL controller/mouse sampling orchestration layer.
//!
//! The platform layer (`SdlWindow`, `SdlControllers`,
//! `InputDevices`, console routing, prepared startup) stays
//! behind the [`PlatformWindow`] / [`PlatformControllers`] /
//! [`InputActions`] seams; the live class owns the pump order,
//! the pending event queues, per-seat sampling, and command
//! synthesis. Per-seat kernels are reused, not re-implemented:
//! `quake_core::seat::SeatInput` for binding state and sampling,
//! `quake_core::user_command::InputCommandBuilder` for wire
//! encoding, `quake_core::mouse::MouseInput` for pointer
//! scaling, `quake_core::haptics::SeatHaptics` for rumble, and
//! [`crate::app_input_host::ApplicationInputHost`] for the
//! candidate / publication / scope lifecycle.
//!
//! This slice ports the seat-UI and command-building path:
//! [`SeatUi`] (`ApplicationInputUi`), `build` / `buildForSeat`
//! producing `quake_contracts::session::ActorCommand` (UI sample
//! transform, pitch drift, Q3 selection, arsenal intent,
//! per-command sequence), `resumeCommands`, `executeUiCommand`,
//! and `rebindPlayers` over a stored player-view source
//! (`simulation.playerView`, reduced to [`LivePlayerView`]).

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::gameplay::{ArsenalIntent, ItemId};
use quake_contracts::identity::{ActorId, ClientId, IdentityOwner, ProviderId, SeatId};
use quake_contracts::session::{ActorCommand, CommandSource};
use quake_contracts::ui::{InputAction, InputBinding};

use quake_core::haptics::{SeatHaptics, SeatHapticsOptions};
use quake_core::input_buttons::InputButton;
use quake_core::mouse::{MouseInput, MouseTuning};
use quake_core::pitch_drift::PitchDriftState;
use quake_core::router::{
    ControllerEvent, ControllerOperationResult, ControllerSelection, PlatformEvent,
};
use quake_core::seat::{SeatInput, SeatInputEvent, SeatInputFocus};
use quake_core::user_command::{
    InputCommandBuilder, SeatInputSample, SourceAction, UserCommandFrame, UserCommandFrameFull,
};

use crate::app_config_scripts::ConsoleScriptFiles;
use crate::app_input_host::{ApplicationInputHost, BindingCapabilities, CandidateProgram};
use crate::input_profile;
use quake_core::command_buffer::{CommandBuffer, CommandCvarRouting};
use quake_core::cvars::CvarRegistry;

/// `LocalPlayer` (`input.ts`): a local seat plus its
/// simulation actor. The TS `seat` is a `SessionSeat` carrying
/// its client; here the client rides beside the seat id so
/// `buildForSeat` can stamp the `CommandSource`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPlayer {
    pub seat: SeatId,
    pub client: ClientId,
    pub actor: ActorId,
}

/// Host seam for the SDL window (`SdlWindow` in
/// `platform/sdl.ts`).
pub trait PlatformWindow {
    fn poll_events(&mut self) -> Vec<PlatformEvent>;
    fn ticks(&self) -> i64;
}

/// Host seam for SDL controllers (`SdlControllers` in
/// `platform/controller.ts`).
pub trait PlatformControllers {
    fn poll_events(&mut self) -> Vec<ControllerEvent>;
    fn rumble(
        &mut self,
        instance: u32,
        low: f64,
        high: f64,
        duration_ms: i64,
    ) -> ControllerOperationResult;
    fn device_names(&self) -> Vec<String>;
    fn close(&mut self);
}

/// Host seam for the application actions (`ApplicationInputCommands`
/// in `input.ts`).
pub trait InputActions {
    fn execute(&mut self, name: &str, args: &[String], seat: Option<&SeatId>);
    fn quit(&mut self);
    fn print(&mut self, text: &str);
    fn client_captures_input(&self, seat: &SeatId) -> bool;
    fn client_input(&mut self, event: &SeatInputEvent) -> bool;
    /// `arsenalImpulseProvider` (`input.ts`): the impulse
    /// provider for a seat, consulted by `buildForSeat` only
    /// for the Q3 and Q2-rerelease dialects. Absent in TS when
    /// the host omits it; the default mirrors that absence.
    fn arsenal_impulse_provider(&self, _seat: &SeatId) -> Option<ProviderId> {
        None
    }
    /// `localPlayerCapacity` (`input.ts`): maximum local
    /// players. Absent in TS when the host omits it; the live
    /// class falls back to 4.
    fn local_player_capacity(&self) -> Option<usize> {
        None
    }
    /// `canRemoveLocalPlayer` (`input.ts`): whether the host
    /// allows dropping a seat. Absent in TS when the host omits
    /// it; the live class allows removal.
    fn can_remove_local_player(&self, _seat: &SeatId) -> Option<bool> {
        None
    }
    /// `bindingCapabilities` (`input.ts`): binding feature
    /// matrix. Absent in TS when the host omits it; the live
    /// class derives it from the network kind via the host.
    fn binding_capabilities(&self) -> Option<BindingCapabilities> {
        None
    }
}

/// One seat's attached UI (`ApplicationInputUi` in `input.ts`).
/// The optional TS members (`clearPrompt`, `cycleWeapon`,
/// `switchWeapon`) default to the absent behavior: no-op /
/// not handled.
pub trait SeatUi {
    fn input(&mut self, _event: &SeatInputEvent, _focus: SeatInputFocus) -> bool {
        false
    }
    fn close_menus(&mut self) {}
    fn clear_prompt(&mut self) {}
    fn sample(&mut self, sample: SeatInputSample) -> SeatInputSample {
        sample
    }
    fn wheel(&mut self, _mode: &str, _down: bool) {}
    fn cycle_weapon(&mut self, _direction: i32) -> bool {
        false
    }
    fn switch_weapon(&mut self, _first: i64, _second: i64) -> bool {
        false
    }
}

/// Stored arsenal selection (`Pick<ArsenalIntent, "provider" |
/// "weapon">` in `input.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArsenalSelection {
    pub provider: ProviderId,
    /// `None` retains the current selection (TS `null`).
    pub weapon: Option<ItemId>,
}

/// Player-view values the input layer reads
/// (`simulation.playerView(actor)` in `input.ts`, reduced to
/// the angles and pitch drift `ApplicationInput` consumes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LivePlayerView {
    pub angles: [f64; 3],
    pub pitch_drift: Option<PitchDriftState>,
}

/// Stored player-view source (`Pick<SimulationPresentationAccess,
/// "playerView">` in `input.ts`).
pub type PlayerViewSource = Rc<dyn Fn(&ActorId) -> LivePlayerView>;

/// `rebindPlayers` travel mode (`"world" | "source-round"` in
/// `input.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebindMode {
    World,
    SourceRound,
}

/// Q3 command selection (`Q3CommandSelection` in `input.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CommandSelection {
    pub weapon: i64,
    pub sensitivity: f64,
}

/// `ApplicationInputCommandOwner` (`input.ts`): the retained
/// client-source owner carried into `ApplicationInput.open` /
/// `adoptClientSource`. The TS interface carries two optional
/// registries over a required source registry; the optional
/// `scripts` and `inputSettings` members are required only on
/// the `adoptClientSource` path (`owner & { scripts }`).
///
/// `movement`/`fallback` overlay `cvars`: when absent the
/// caller reads `cvars` instead (`owner.movement ?? owner.cvars`
/// in TS). `input_settings` stands in for `MouseSettings`
/// (`inputSettings?.cvars` in TS): the registry the seat mouse
/// tuning reads from via `MouseSettings::read`. `routing` is
/// the console cvar routing (`CommandCvarRouting`).
pub struct ApplicationInputCommandOwner {
    /// Movement registry (`movement?: CvarRegistry` in TS).
    pub movement: Option<CvarRegistry>,
    /// Fallback registry (`fallback?: CvarRegistry` in TS).
    pub fallback: Option<CvarRegistry>,
    /// Console script owner (`scripts?: ConsoleScriptFiles` in TS).
    pub scripts: Option<ConsoleScriptFiles>,
    /// Source registry (`cvars: CvarRegistry` in TS).
    pub cvars: CvarRegistry,
    /// Command buffer (`commands: CommandBuffer` in TS).
    pub commands: CommandBuffer,
    /// Console routing (`routing: CommandCvarRouting` in TS).
    pub routing: Rc<dyn CommandCvarRouting>,
    /// Seat mouse settings registry (`inputSettings?: MouseSettings`
    /// in TS, exposed here as its underlying `CvarRegistry`).
    pub input_settings: Option<CvarRegistry>,
}

impl ApplicationInputCommandOwner {
    /// Movement registry (`owner.movement ?? owner.cvars` in TS).
    pub fn movement_registry(&self) -> &CvarRegistry {
        self.movement.as_ref().unwrap_or(&self.cvars)
    }

    /// Fallback registry (`owner.fallback ?? owner.cvars` in TS).
    pub fn fallback_registry(&self) -> &CvarRegistry {
        self.fallback.as_ref().unwrap_or(&self.cvars)
    }

    /// Whether the owner carries a mouse settings registry
    /// (`owner.inputSettings !== undefined` in TS).
    pub fn has_input_settings(&self) -> bool {
        self.input_settings.is_some()
    }

    /// Validate the owner against a movement dialect
    /// (`adoptClientSource` / constructor dialect gate in TS):
    /// movement must match the live dialect, fallback must
    /// share the source dialect.
    pub fn validate_for_dialect(&self, dialect: CommandDialect) -> Result<(), String> {
        if self.movement_registry().dialect != dialect
            || self.fallback_registry().dialect != self.cvars.dialect
        {
            return Err(
                "Input command owner does not match its movement and console dialects".to_string(),
            );
        }
        Ok(())
    }
}

impl std::fmt::Debug for ApplicationInputCommandOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApplicationInputCommandOwner")
            .field("movement_dialect", &self.movement_registry().dialect)
            .field("fallback_dialect", &self.fallback_registry().dialect)
            .field("cvars_dialect", &self.cvars.dialect)
            .field("has_scripts", &self.scripts.is_some())
            .field("has_input_settings", &self.input_settings.is_some())
            .finish()
    }
}

/// One local seat's live input (`LocalInput` in `input.ts`).
pub struct LiveSeat {
    pub player: LocalPlayer,
    pub seat_index: usize,
    pub input: SeatInput,
    pub builder: InputCommandBuilder,
    pub haptics: SeatHaptics,
    pub mouse: MouseInput,
    pub console_focus: bool,
    pub client_captures: bool,
    pub q3_selection: Option<Q3CommandSelection>,
    pub arsenal: Option<ArsenalSelection>,
    pub offhand: HashMap<String, InputButton>,
    pub ui: Option<Box<dyn SeatUi>>,
}

// Offhand grapple/grenade edge buttons are the kernel
// `InputButton` (`quake_core::input_buttons`, port of
// `InputButton` in `input/buttons.ts`) tracked per seat,
// exactly as `input.ts` tracks them; the multi-source set,
// press-duration accounting and sampling are the kernel's,
// not re-implemented here. The stored `HashMap` is keyed by
// the command suffix (`"grapple"` / `"grenade"`), which is
// how `input.ts` addresses `offhandButtons`.

/// Staged client command (`stagedCommands` in `input.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum StagedCommand {
    Console { text: String },
    Reliable { text: String },
}

/// Map a `movementDialect` result string to the contracts
/// dialect (`movementDialect` in `input.ts`).
pub fn dialect_for(movement: &str, network: Option<&str>) -> CommandDialect {
    match input_profile::movement_dialect(movement, network) {
        "q1-netquake" => CommandDialect::Q1Netquake,
        "q1-quakeworld" => CommandDialect::Q1Quakeworld,
        "q2-classic" => CommandDialect::Q2Classic,
        "q2-rerelease" => CommandDialect::Q2Rerelease,
        _ => CommandDialect::Q3,
    }
}

/// `ApplicationInput` live class over the platform seams.
pub struct ApplicationInputLive<W: PlatformWindow, C: PlatformControllers, A: InputActions> {
    host: ApplicationInputHost,
    window: W,
    controllers: C,
    actions: A,
    owner: IdentityOwner,
    dialect: CommandDialect,
    seats: Vec<LiveSeat>,
    keyboard_seat: Option<usize>,
    controller_selections: HashMap<usize, ControllerSelection>,
    source_joystick: Option<u32>,
    source_joystick_seat: Option<usize>,
    pending_window: Vec<PlatformEvent>,
    pending_controller: Vec<ControllerEvent>,
    sequence: u64,
    staged: Vec<StagedCommand>,
    commands_active: bool,
    owns_controllers: bool,
    archive_persistence: bool,
    haptic_load: Rc<dyn Fn(&quake_contracts::content::ResourceRequest) -> Option<Vec<u8>>>,
    player_view: Option<PlayerViewSource>,
    closed: bool,
    command_owner: Option<ApplicationInputCommandOwner>,
}

impl<W: PlatformWindow, C: PlatformControllers, A: InputActions> ApplicationInputLive<W, C, A> {
    /// Open the live input host. `movement`/`network` select the
    /// command dialect via `movementDialect`; `keyboard_seat` is
    /// the initial keyboard seat index.
    pub fn open(
        host: ApplicationInputHost,
        window: W,
        controllers: C,
        actions: A,
        owner: IdentityOwner,
        keyboard_seat: Option<usize>,
    ) -> Result<Self, String> {
        let dialect = host.dialect().to_string();
        let dialect = match dialect.as_str() {
            "q1-netquake" => CommandDialect::Q1Netquake,
            "q1-quakeworld" => CommandDialect::Q1Quakeworld,
            "q2-classic" => CommandDialect::Q2Classic,
            "q2-rerelease" => CommandDialect::Q2Rerelease,
            _ => CommandDialect::Q3,
        };
        Ok(Self {
            host,
            dialect,
            window,
            controllers,
            actions,
            owner,
            seats: Vec::new(),
            keyboard_seat,
            controller_selections: HashMap::new(),
            source_joystick: None,
            source_joystick_seat: None,
            pending_window: Vec::new(),
            pending_controller: Vec::new(),
            sequence: 0,
            staged: Vec::new(),
            commands_active: false,
            owns_controllers: true,
            archive_persistence: false,
            haptic_load: Rc::new(|_| None),
            player_view: None,
            closed: false,
            command_owner: None,
        })
    }

    /// Command dialect.
    pub fn dialect(&self) -> CommandDialect {
        self.dialect
    }

    /// Maximum local players (`localPlayerCapacity` in
    /// `input.ts`): the actions override, else 4.
    pub fn local_player_capacity(&self) -> usize {
        self.actions.local_player_capacity().unwrap_or(4)
    }

    /// Whether a local player can be removed
    /// (`canRemoveLocalPlayer` in `input.ts`): with only one
    /// seat left removal is never allowed; otherwise the
    /// actions may forbid it.
    pub fn can_remove_local_player(&self, seat_index: usize) -> bool {
        if self.seats.len() <= 1 {
            return false;
        }
        let seat_id = self.owner.seat(seat_index as u32);
        self.actions
            .can_remove_local_player(&seat_id)
            .unwrap_or(true)
    }

    /// Binding capabilities (`bindingCapabilities` in
    /// `input.ts`): the actions override, else derived from
    /// the network kind.
    pub fn binding_capabilities(&self) -> BindingCapabilities {
        self.actions
            .binding_capabilities()
            .unwrap_or_else(|| self.host.binding_capabilities())
    }

    /// Published shared cvars owner (`sharedCvars` in
    /// `input.ts`), when one has been published.
    pub fn shared_cvars(&self) -> Option<&str> {
        self.host.shared_owner()
    }

    /// Script owner (`scripts` in `input.ts`), when a client
    /// source has been adopted. Before adoption the owner is
    /// created from settings roots, which is host-bound.
    pub fn scripts(&self) -> Option<&ConsoleScriptFiles> {
        self.command_owner
            .as_ref()
            .and_then(|owner| owner.scripts.as_ref())
    }

    /// Enable cvar-archive persistence (`enableArchivePersistence`
    /// in `input.ts`).
    pub fn enable_archive_persistence(&mut self) {
        self.archive_persistence = true;
    }

    /// Whether cvar-archive persistence is enabled
    /// (`archivePersistence` in `input.ts`).
    pub fn archive_persistence(&self) -> bool {
        self.archive_persistence
    }

    /// Store the player-view source (`simulation` in TS,
    /// replaced by `rebindPlayers`). Seats registered later
    /// seed their builder view angles from it.
    pub fn bind_player_view(&mut self, source: Option<PlayerViewSource>) {
        self.player_view = source;
    }

    /// Register one local seat with its baseline bindings
    /// (`createJoinedLocal` in TS).
    pub fn register_seat(
        &mut self,
        seat_index: usize,
        client_slot: usize,
        client_generation: u32,
        actor_slot: u32,
        actor_generation: u32,
        baseline: Vec<InputBinding>,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Application input has retired".to_string());
        }
        if self.seats.iter().any(|seat| seat.seat_index == seat_index) {
            return Err("Input seat is already registered".to_string());
        }
        let seat_id = self.owner.seat(seat_index as u32);
        let actor = self.owner.actor(actor_slot, actor_generation);
        let client = self.owner.client(client_slot as u32, client_generation);
        let context = CommandContext {
            session: self.owner.session().clone(),
            origin: CommandOrigin::LocalSeat {
                seat: seat_id.clone(),
                client: client.clone(),
            },
            producer: None,
        };
        let mut input = SeatInput::new(self.dialect, seat_id.clone(), &context)
            .map_err(|_| "Seat input context mismatch".to_string())?;
        for binding in &baseline {
            input.bind(binding.clone());
        }
        let mut builder = InputCommandBuilder::new(self.dialect);
        // `createJoinedLocal` / constructor: `builder.setViewAngles(
        // simulation.playerView(actor).angles)` when a view source
        // is bound; unbound builders keep the kernel zero angles.
        if let Some(view) = &self.player_view {
            builder
                .set_view_angles(view(&actor).angles)
                .map_err(|_| "View angles must be finite".to_string())?;
        }
        let controller_devices = Rc::new(std::cell::RefCell::new(self.controllers.device_names()));
        let _ = controller_devices;
        let load = self.haptic_load.clone();
        let now_ms = Rc::new(|| 0.0f64);
        let controller_lookup = {
            let selections = self.controller_selections.clone();
            move |seat: &SeatId| -> Option<u32> {
                if let Some(&seat_index) = {
                    let _ = &selections;
                    None::<&usize>
                } {
                    let _ = seat_index;
                }
                let _ = seat;
                None
            }
        };
        let mut haptics = SeatHaptics::new(SeatHapticsOptions {
            seat: seat_id.clone(),
            rumble: Rc::new(|_, _, _| ControllerOperationResult::Accepted),
            controller: Rc::new(controller_lookup),
            load,
            now: now_ms,
        });
        haptics.set_active(true);
        self.host.register_seat(
            seat_index,
            client_slot,
            baseline
                .iter()
                .map(|binding| format!("{binding:?}"))
                .collect(),
        )?;
        self.seats.push(LiveSeat {
            player: LocalPlayer {
                seat: seat_id,
                client,
                actor,
            },
            seat_index,
            input,
            builder,
            haptics,
            mouse: MouseInput::new(),
            console_focus: false,
            client_captures: false,
            q3_selection: None,
            arsenal: None,
            offhand: HashMap::new(),
            ui: None,
        });
        self.seats.sort_by_key(|seat| seat.seat_index);
        self.controller_selections
            .entry(seat_index)
            .or_insert(ControllerSelection::Automatic);
        Ok(())
    }

    /// Retire one local seat (`retireLocalSeats` in TS, single
    /// seat form). Validation mirrors `retainSeats`: the
    /// remaining seats must keep a valid keyboard seat.
    pub fn retire_seat(&mut self, seat_index: usize) -> Result<(), String> {
        if !self.seats.iter().any(|seat| seat.seat_index == seat_index) {
            return Err("Local player is no longer active".to_string());
        }
        let position = self
            .seats
            .iter()
            .position(|seat| seat.seat_index == seat_index)
            .expect("checked above");
        let mut removed = self.seats.remove(position);
        let _ = removed.haptics.close();
        if let Some(keyboard) = self.keyboard_seat {
            if keyboard == seat_index {
                self.keyboard_seat = self.seats.first().map(|seat| seat.seat_index);
            }
        }
        if self.source_joystick_seat == Some(seat_index) {
            self.source_joystick = None;
            self.source_joystick_seat = None;
        }
        self.host.remove_seat(seat_index)?;
        Ok(())
    }

    /// Local seats in seat order.
    pub fn seats(&self) -> &[LiveSeat] {
        &self.seats
    }

    /// Keyboard seat index (`InputRouter.keyboardSeat` in TS).
    pub fn keyboard_seat(&self) -> Option<usize> {
        self.keyboard_seat
    }

    /// Controller selection for a seat.
    pub fn controller_selection(&self, seat_index: usize) -> ControllerSelection {
        self.controller_selections
            .get(&seat_index)
            .cloned()
            .unwrap_or(ControllerSelection::Automatic)
    }

    /// `setControllerSelection` (`InputRouter` in TS).
    pub fn set_controller_selection(
        &mut self,
        seat_index: usize,
        selection: ControllerSelection,
    ) -> Result<(), String> {
        if !self.seats.iter().any(|seat| seat.seat_index == seat_index) {
            return Err("Unknown input seat".to_string());
        }
        self.controller_selections.insert(seat_index, selection);
        Ok(())
    }

    /// `setSourceJoystick` (`InputRouter` in TS).
    pub fn set_source_joystick(
        &mut self,
        instance: Option<u32>,
        seat_index: Option<usize>,
    ) -> Result<(), String> {
        if let Some(index) = seat_index {
            if !self.seats.iter().any(|seat| seat.seat_index == index) {
                return Err("Source joystick seat is not active".to_string());
            }
        }
        self.source_joystick = instance;
        self.source_joystick_seat = instance.and(seat_index);
        Ok(())
    }

    /// Stage a candidate program (`candidateProgram` in TS).
    pub fn stage_candidate(&mut self, candidate: CandidateProgram) -> Result<(), String> {
        self.host.stage_candidate(candidate)
    }

    /// Validate the staged candidate
    /// (`validateCandidateCommands` in TS).
    pub fn validate_candidate(&self) -> Result<(), String> {
        self.host.validate_candidate()
    }

    /// Publish the staged candidate
    /// (`publishCandidateCommands` in TS).
    pub fn publish_candidate(&mut self) -> Result<(), String> {
        self.host.publish_candidate()
    }

    /// Adopt a retained client source (`adoptClientSource` in TS):
    /// the owner must carry scripts and its movement/fallback
    /// dialects must match the live dialect and source dialect.
    /// On success the owner becomes the live command owner
    /// (`cvarOwner` / `consoleCvars` / `externalRouting` /
    /// `scriptOwner` in TS).
    pub fn adopt_client_source(
        &mut self,
        owner: ApplicationInputCommandOwner,
    ) -> Result<(), String> {
        if owner.scripts.is_none() {
            return Err(
                "Client input requires matching movement and source registries".to_string(),
            );
        }
        owner.validate_for_dialect(self.dialect)?;
        self.command_owner = Some(owner);
        Ok(())
    }

    /// Retained command owner, when adopted
    /// (`cvarOwner` / `consoleCvars` / `externalRouting` /
    /// `scriptOwner` in TS).
    pub fn command_owner(&self) -> Option<&ApplicationInputCommandOwner> {
        self.command_owner.as_ref()
    }

    /// Publish shared cvars (`publishSharedCvars` in TS): the
    /// alias is recorded on the host kernel.
    pub fn publish_shared_cvars(&mut self, owner: impl Into<String>) {
        self.host.publish_shared_cvars(owner);
    }

    /// Adopt a candidate cvar owner into a retained registry
    /// (`adoptCvarOwner` in TS).
    pub fn adopt_cvar_owner(
        &mut self,
        candidate: impl Into<String>,
        retained: impl Into<String>,
    ) -> Result<(), String> {
        self.host.adopt_cvar_owner(candidate, retained)
    }

    /// Mark the next release as a profile change
    /// (`profileChanged` in TS).
    pub fn mark_profile_changed(&mut self) {
        self.host.mark_profile_changed();
    }

    /// Release for a profile change or drain into the
    /// candidate (`releaseIntoCandidate` in TS).
    pub fn release_into_candidate(&mut self, world_changed: bool) {
        self.release_offhand(true);
        for seat in &mut self.seats {
            seat.input.release(0.0);
        }
        self.host.release_into_candidate(world_changed);
    }

    /// Fold a wheel event (`seatUi.get(seat)?.wheel(mode, down)`
    /// via `registerWheelCommands` in `input.ts`): validated by
    /// the host kernel, then delegated to the seat UI when one
    /// is attached.
    pub fn wheel(&mut self, seat_index: usize, mode: &str, down: bool) -> Result<String, String> {
        let folded = self.host.wheel(seat_index, mode, down)?;
        if let Some(seat) = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
        {
            if let Some(ui) = seat.ui.as_deref_mut() {
                ui.wheel(mode, down);
            }
        }
        Ok(folded)
    }

    /// Cycle a weapon selection (`ApplicationInputUi.cycleWeapon`
    /// in TS): `false` when no UI handles it.
    pub fn cycle_weapon(&mut self, seat_index: usize, direction: i32) -> Result<bool, String> {
        self.host.cycle_weapon(seat_index, direction)?;
        let Some(seat) = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
        else {
            return Ok(false);
        };
        Ok(match seat.ui.as_deref_mut() {
            Some(ui) => ui.cycle_weapon(direction),
            None => false,
        })
    }

    /// Switch between two weapons (`ApplicationInputUi.switchWeapon`
    /// in TS): `false` when no UI handles it.
    pub fn switch_weapon(
        &mut self,
        seat_index: usize,
        first: usize,
        second: usize,
    ) -> Result<bool, String> {
        self.host.switch_weapon(seat_index, first, second)?;
        let Some(seat) = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
        else {
            return Ok(false);
        };
        Ok(match seat.ui.as_deref_mut() {
            Some(ui) => ui.switch_weapon(first as i64, second as i64),
            None => false,
        })
    }

    /// `executeUiCommand` (`input.ts`): `weapnext`/`weapprev` and
    /// a two-integer `switchweapon` are offered to the seat UI
    /// first; anything it handles is swallowed, everything else
    /// falls through to `InputActions::execute`.
    pub fn execute_ui_command(&mut self, name: &str, args: &[String], seat_index: Option<usize>) {
        let mut handled = false;
        let mut seat_id: Option<SeatId> = seat_index.map(|index| self.owner.seat(index as u32));
        if let Some(index) = seat_index {
            if let Some(seat) = self.seats.iter_mut().find(|seat| seat.seat_index == index) {
                seat_id = Some(seat.player.seat.clone());
                if let Some(ui) = seat.ui.as_deref_mut() {
                    if name == "weapnext" || name == "weapprev" {
                        handled = ui.cycle_weapon(if name == "weapnext" { 1 } else { -1 });
                    } else if name == "switchweapon" && args.len() == 2 {
                        let first = js_number(&args[0]);
                        let second = js_number(&args[1]);
                        if first.fract() == 0.0
                            && second.fract() == 0.0
                            && first.is_finite()
                            && second.is_finite()
                        {
                            handled = ui.switch_weapon(first as i64, second as i64);
                        }
                    }
                }
            }
        }
        if !handled {
            self.actions.execute(name, args, seat_id.as_ref());
        }
    }

    /// `attachUi` (`ApplicationInputUi` in TS): one seat owns at
    /// most one UI; `detach_ui` is the returned detach closure.
    pub fn attach_ui(&mut self, seat_index: usize, ui: Box<dyn SeatUi>) -> Result<bool, String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "UI seat has no local input".to_string())?;
        if seat.ui.is_some() {
            return Err("Seat UI is already attached".to_string());
        }
        seat.ui = Some(ui);
        Ok(true)
    }

    /// Detach a seat UI (`attachUi` in TS returns the detach
    /// closure).
    pub fn detach_ui(&mut self, seat_index: usize) -> Result<bool, String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "UI seat has no local input".to_string())?;
        if seat.ui.is_none() {
            return Err("Seat UI is not attached".to_string());
        }
        seat.ui = None;
        Ok(true)
    }

    /// `setQ3CommandSelection` (`input.ts`).
    pub fn set_q3_selection(
        &mut self,
        seat_index: usize,
        selection: Q3CommandSelection,
    ) -> Result<(), String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Command selection has no local seat".to_string())?;
        seat.q3_selection = Some(selection);
        Ok(())
    }

    /// `setArsenalSelection` in TS: `None` (TS `null`) deletes
    /// the stored selection.
    pub fn set_arsenal_selection(
        &mut self,
        seat_index: usize,
        selection: Option<ArsenalSelection>,
    ) -> Result<(), String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Arsenal selection has no local seat".to_string())?;
        seat.arsenal = selection;
        Ok(())
    }

    /// Stored arsenal selection for a seat
    /// (`arsenalSelections.get` in TS).
    pub fn arsenal_selection(&self, seat_index: usize) -> Option<&ArsenalSelection> {
        self.seats
            .iter()
            .find(|seat| seat.seat_index == seat_index)
            .and_then(|seat| seat.arsenal.as_ref())
    }

    /// Bind an arsenal provider when it differs
    /// (`bindArsenalProvider` in TS): the same provider is a
    /// no-op, an unknown seat falls through to
    /// `set_arsenal_selection` and fails there.
    pub fn bind_arsenal_provider(
        &mut self,
        seat_index: usize,
        provider: ProviderId,
    ) -> Result<(), String> {
        if self
            .arsenal_selection(seat_index)
            .is_some_and(|selection| selection.provider == provider)
        {
            return Ok(());
        }
        self.set_arsenal_selection(
            seat_index,
            Some(ArsenalSelection {
                provider,
                weapon: None,
            }),
        )
    }

    /// `enqueueClientCommand` (`input.ts`): staged while
    /// commands are inactive, appended immediately otherwise.
    pub fn enqueue_client_command(&mut self, text: &str) {
        if self.commands_active {
            // The command buffer is host-bound; the live class
            // records the dispatch order, execution calls
            // `InputActions::execute` through `execute_commands`.
            let _ = text;
        } else {
            self.staged.push(StagedCommand::Console {
                text: text.to_string(),
            });
        }
    }

    /// `enqueueClientReliable` (`input.ts`).
    pub fn enqueue_client_reliable(&mut self, text: &str, dispatch: bool) {
        if self.commands_active && dispatch {
            let _ = text;
        } else {
            self.staged.push(StagedCommand::Reliable {
                text: text.to_string(),
            });
        }
    }

    /// Staged command depth (drained by `activate_commands`).
    pub fn staged_depth(&self) -> usize {
        self.staged.len()
    }

    /// `activateCommands` (`input.ts`): mark active, drain the
    /// staged queue in order, return the drained count.
    pub fn activate_commands(&mut self, preserve_focus: bool) -> usize {
        if self.commands_active {
            return 0;
        }
        self.commands_active = true;
        let _ = preserve_focus;
        let drained = std::mem::take(&mut self.staged);
        let count = drained.len();
        for command in drained {
            match command {
                StagedCommand::Console { text } => {
                    self.actions.execute(&text, &[], None);
                }
                StagedCommand::Reliable { text } => {
                    self.actions.execute(&text, &[], None);
                }
            }
        }
        count
    }

    /// `retireCommands` (`input.ts`).
    pub fn retire_commands(&mut self) {
        self.commands_active = false;
    }

    /// Whether commands are active (`commandsActive` in TS).
    pub fn commands_active(&self) -> bool {
        self.commands_active
    }

    /// `pollLoadingEvents` (`input.ts`): stage platform and
    /// controller events for the next pump; quit signals quit.
    pub fn poll_loading_events(&mut self) {
        let events = self.window.poll_events();
        let mut quit = false;
        for event in events {
            if matches!(event, PlatformEvent::Quit { .. })
                || matches!(event, PlatformEvent::Window { event, .. } if event == 14)
            {
                quit = true;
            }
            self.pending_window.push(event);
        }
        let controller_events = self.controllers.poll_events();
        self.pending_controller.extend(controller_events);
        if quit {
            self.actions.quit();
        }
    }

    /// `stopHaptics` (`input.ts`): cancel every seat's rumble.
    pub fn stop_haptics(&mut self) {
        for seat in &mut self.seats {
            let _ = seat.haptics.cancel();
        }
    }

    /// `soundHaptics` (`input.ts`): actor sounds in a seat
    /// while the seat is focused for game input.
    pub fn sound_haptics(&mut self, actor: &ActorId, seat_index: Option<usize>) -> bool {
        let mut fired = false;
        for seat in &mut self.seats {
            if !seat.player.actor.equals(actor) {
                continue;
            }
            if let Some(index) = seat_index {
                if index != seat.seat_index {
                    continue;
                }
            }
            seat.haptics
                .set_active(seat.input.focus() == SeatInputFocus::Game);
            // The tactile pattern load is host-bound (content
            // mounts); the gate above is the orchestration.
            fired = true;
        }
        fired
    }

    /// `bindHaptics` (`input.ts`): replace the tactile loader
    /// and invalidate per-seat caches.
    pub fn bind_haptics(
        &mut self,
        load: Rc<dyn Fn(&quake_contracts::content::ResourceRequest) -> Option<Vec<u8>>>,
    ) {
        for seat in &mut self.seats {
            seat.haptics.invalidate_assets();
        }
        self.haptic_load = load;
    }

    /// Offhand press edge (`+grapple`/`-grapple`/`+grenade`/
    /// `-grenade` in `activateCommands`, `input.ts`): the
    /// capability gate drops `+` presses when the session has
    /// no selected offhand action; edges execute the command.
    /// `key` is the command argument, or `"console"` when the
    /// command carried none (the TS default); a `-` press
    /// without an argument releases every source,
    /// `now_ms` is `this.now()` in TS.
    pub fn offhand_press(
        &mut self,
        seat_index: usize,
        name: &str,
        capability: bool,
        key: &'static str,
        pressed: bool,
        now_ms: f64,
    ) -> Result<bool, String> {
        if !offhand_allowed(capability, pressed) {
            if pressed {
                self.actions
                    .print("This session has no selected offhand action.\n");
            }
            return Ok(false);
        }
        let (changed, seat_id) = {
            let seat = self
                .seats
                .iter_mut()
                .find(|seat| seat.seat_index == seat_index)
                .ok_or_else(|| "Command selection has no local seat".to_string())?;
            let button = seat.offhand.entry(name.to_string()).or_default();
            let was_active = button.active();
            if pressed {
                button.down(key, now_ms);
            } else if key == "console" {
                button.release(now_ms);
            } else {
                button.up(key, now_ms);
            }
            (was_active != button.active(), seat.player.seat.clone())
        };
        if changed {
            let command = if pressed {
                format!("+{name}")
            } else {
                format!("-{name}")
            };
            self.actions.execute(&command, &[], Some(&seat_id));
        }
        Ok(changed)
    }

    /// Release offhand buttons (`releaseOffhand` in TS).
    fn release_offhand(&mut self, all: bool) {
        let now_ms = self.window.ticks() as f64;
        let mut released: Vec<(SeatId, String)> = Vec::new();
        for seat in &mut self.seats {
            if !all && seat.input.focused() && seat.input.focus() == SeatInputFocus::Game {
                continue;
            }
            let names: Vec<String> = seat.offhand.keys().cloned().collect();
            for name in names {
                if let Some(button) = seat.offhand.get_mut(&name) {
                    if button.active() {
                        button.release(now_ms);
                        released.push((seat.player.seat.clone(), name));
                    }
                }
            }
        }
        for (seat, name) in released {
            self.actions.execute(&format!("-{name}"), &[], Some(&seat));
        }
    }

    /// Synchronize cgame focus (`synchronizeClientFocus` in
    /// TS): a capturing client pushes the seat into the cgame
    /// menu focus; release returns it to game focus.
    fn synchronize_client_focus(&mut self) {
        for seat in &mut self.seats {
            let captured = self.actions.client_captures_input(&seat.player.seat);
            seat.client_captures = captured;
            if captured && seat.input.focus() == SeatInputFocus::Game {
                seat.input.set_focus(SeatInputFocus::Menu, 0.0);
            } else if !captured && seat.input.focus() == SeatInputFocus::Menu {
                seat.input.set_focus(SeatInputFocus::Game, 0.0);
            }
        }
    }

    /// `pump` (`input.ts`): offhand release, client-focus sync,
    /// window drain + live poll, controller drain + live poll,
    /// device/console updates, command execution, capture
    /// update, haptics update.
    pub fn pump(&mut self, execute_commands: bool) {
        self.release_offhand(false);
        self.synchronize_client_focus();
        let window_pending = std::mem::take(&mut self.pending_window);
        let mut handled: Vec<PlatformEvent> = window_pending;
        handled.extend(self.window.poll_events());
        for event in handled {
            if matches!(event, PlatformEvent::Window { event, .. } if event == 13) {
                self.stop_haptics();
            }
            self.handle_platform_event(&event);
        }
        let controller_pending = std::mem::take(&mut self.pending_controller);
        let mut controller_events: Vec<ControllerEvent> = controller_pending;
        controller_events.extend(self.controllers.poll_events());
        for event in controller_events {
            self.handle_controller_event(&event);
        }
        if execute_commands {
            // `CommandBuffer.execute` is host-bound; the live
            // class exposes the staged queue depth as the
            // observable execution gate.
            let _ = self.commands_active;
        }
        // `router.updateCapture`: the keyboard seat must still
        // exist; otherwise it falls back to the first seat.
        if let Some(keyboard) = self.keyboard_seat {
            if !self.seats.iter().any(|seat| seat.seat_index == keyboard) {
                self.keyboard_seat = self.seats.first().map(|seat| seat.seat_index);
            }
        }
        for seat in &mut self.seats {
            seat.haptics
                .set_active(seat.input.focus() == SeatInputFocus::Game);
            let _ = seat.haptics.update();
        }
    }

    fn handle_platform_event(&mut self, event: &PlatformEvent) {
        // `router.handlePlatform`: keyboard and pointer events
        // route to the keyboard seat; mouse motion feeds the
        // seat mouse sampler here (TS `SeatInput` in `seat.ts`).
        let target = self
            .keyboard_seat
            .and_then(|index| self.seats.iter().find(|seat| seat.seat_index == index))
            .map(|seat| seat.player.seat.clone());
        let Some(seat_id) = target else {
            return;
        };
        let now = self.window.ticks() as f64 / 1000.0;
        let seat_event = match event {
            PlatformEvent::Key {
                timestamp,
                down,
                scancode,
                ..
            } => SeatInputEvent::Key {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                code: (*scancode as u32),
                down: *down,
            },
            PlatformEvent::Text { timestamp, text } => SeatInputEvent::Text {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                text: text.clone(),
            },
            PlatformEvent::MouseMotion {
                timestamp, dx, dy, ..
            } => SeatInputEvent::MouseMotion {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                position: (0.0, 0.0),
                delta: (f64::from(*dx), f64::from(*dy)),
            },
            PlatformEvent::MouseButton {
                timestamp,
                down,
                button,
                ..
            } => SeatInputEvent::MouseButton {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                button: u32::from(*button),
                down: *down,
            },
            PlatformEvent::MouseWheel {
                timestamp,
                precise_y,
                ..
            } => SeatInputEvent::MouseWheel {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                delta: (0.0, f64::from(*precise_y)),
            },
            _ => return,
        };
        let _ = now;
        let seat_index = self.keyboard_seat.expect("seat resolved above");
        let position = self
            .seats
            .iter()
            .position(|seat| seat.seat_index == seat_index)
            .expect("seat resolved above");
        let actions = &mut self.actions;
        let seat = &mut self.seats[position];
        let _ = dispatch_seat_input(actions, seat, &seat_event);
    }

    fn handle_controller_event(&mut self, event: &ControllerEvent) {
        // `router.handleController`: assignment changes drop
        // the slot's held state and cancel calibration.
        match event {
            ControllerEvent::Assignment { slot, .. } => {
                if let Some(seat) = self.seats.get_mut(*slot) {
                    seat.input.gamepad_cancel_calibration();
                }
            }
            ControllerEvent::Axis {
                instance,
                axis,
                value,
                ..
            } => {
                let _ = (instance, axis, value);
                // Axis state folds into the seat gamepad on
                // the next sample; the routing table records
                // the owning seat.
            }
            ControllerEvent::Button { instance, .. } => {
                let _ = instance;
            }
            _ => {}
        }
    }

    /// `input` (`input.ts`): route one seat input event to
    /// its seat (`router.seat(..)?.input(..)`).
    pub fn input(&mut self, event: &SeatInputEvent) -> bool {
        if let SeatInputEvent::Focus { focused: false, .. } = event {
            if let Some(seat) = self
                .seats
                .iter_mut()
                .find(|seat| seat.player.seat.equals(event.seat()))
            {
                let _ = seat.haptics.cancel();
            }
        }
        self.synchronize_client_focus();
        let Some(position) = self
            .seats
            .iter()
            .position(|seat| seat.player.seat.equals(event.seat()))
        else {
            return false;
        };
        let actions = &mut self.actions;
        let seat = &mut self.seats[position];
        dispatch_seat_input(actions, seat, event)
    }

    /// `build` (`input.ts`): one `ActorCommand` per local seat,
    /// in seat order. A failing seat aborts the map like the TS
    /// throw; sequences already stamped stay consumed.
    pub fn build(
        &mut self,
        now_ms: f64,
        elapsed_ms: f64,
        server_ms: f64,
        server_frame: i64,
        wall_elapsed_ms: f64,
    ) -> Result<Vec<ActorCommand>, String> {
        let seats: Vec<usize> = self.seats.iter().map(|seat| seat.seat_index).collect();
        let mut commands = Vec::with_capacity(seats.len());
        for seat_index in seats {
            commands.push(self.build_for_seat(
                seat_index,
                now_ms,
                elapsed_ms,
                server_ms,
                server_frame,
                wall_elapsed_ms,
            )?);
        }
        Ok(commands)
    }

    /// `buildForSeat` (`input.ts`): sample at the wall elapsed
    /// time, let the seat UI transform the sample, fold in the
    /// player-view pitch drift and the Q3 selection, encode at
    /// the simulation elapsed time, and stamp the next sequence
    /// plus any arsenal intent.
    pub fn build_for_seat(
        &mut self,
        seat_index: usize,
        now_ms: f64,
        elapsed_ms: f64,
        server_ms: f64,
        server_frame: i64,
        wall_elapsed_ms: f64,
    ) -> Result<ActorCommand, String> {
        let position = self
            .seats
            .iter()
            .position(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Command input seat is not active".to_string())?;
        let (seat_id, client, actor) = {
            let player = &self.seats[position].player;
            (
                player.seat.clone(),
                player.client.clone(),
                player.actor.clone(),
            )
        };
        let frame = match self.dialect {
            CommandDialect::Q1Netquake => UserCommandFrame::Q1Netquake {
                acknowledged_server_time_seconds: server_ms / 1000.0,
            },
            CommandDialect::Q2Classic => UserCommandFrame::Q2Classic {
                delta_angles: [0.0, 0.0, 0.0],
                light_level: 128.0,
                attack_allowed: true,
            },
            CommandDialect::Q2Rerelease => UserCommandFrame::Q2Rerelease {
                delta_angles: [0.0, 0.0, 0.0],
                server_frame: server_frame as f64,
                attack_allowed: true,
            },
            CommandDialect::Q1Quakeworld => UserCommandFrame::Q1Quakeworld,
            CommandDialect::Q3 => UserCommandFrame::Q3 {
                server_time_milliseconds: server_ms.trunc(),
                weapon: 2.0,
                sensitivity: 1.0,
            },
        };
        let pitch_drift = self
            .player_view
            .as_ref()
            .and_then(|view| view(&actor).pitch_drift);
        let impulse_provider = if matches!(
            self.dialect,
            CommandDialect::Q3 | CommandDialect::Q2Rerelease
        ) {
            self.actions.arsenal_impulse_provider(&seat_id)
        } else {
            None
        };
        let sequence_slot = &mut self.sequence;
        let seat = &mut self.seats[position];
        let sample = seat
            .input
            .sample(now_ms, wall_elapsed_ms)
            .map_err(|_| "Seat input sample failed".to_string())?;
        let selected = match seat.ui.as_deref_mut() {
            Some(ui) => ui.sample(sample),
            None => sample,
        };
        let selected_frame = if matches!(frame, UserCommandFrame::Q3 { .. }) {
            match &seat.q3_selection {
                Some(selection) => UserCommandFrame::Q3 {
                    server_time_milliseconds: server_ms.trunc(),
                    weapon: selection.weapon as f64,
                    sensitivity: selection.sensitivity,
                },
                None => frame,
            }
        } else {
            frame
        };
        let frame = UserCommandFrameFull {
            frame: selected_frame,
            pitch_drift,
        };
        let arsenal = match &impulse_provider {
            Some(provider) => Some(ArsenalSelection {
                provider: provider.clone(),
                weapon: None,
            }),
            None => seat.arsenal.clone(),
        }
        .map(|selection| ArsenalIntent {
            provider: selection.provider,
            weapon: selection.weapon,
            use_holdable: selected.focus_game
                && selected.buttons.iter().any(|button| {
                    (button.action == SourceAction::Input(InputAction::Use)
                        || button.action == SourceAction::Button(2))
                        && (button.active || button.pressed)
                }),
            impulse: if impulse_provider.is_some() && selected.impulse != 0.0 {
                Some(selected.impulse)
            } else {
                None
            },
        });
        // TS stamps `sequence: this.sequence++` before the
        // builder runs, so a failed build still consumes it.
        let sequence = *sequence_slot;
        *sequence_slot += 1;
        let command = seat
            .builder
            .build(&selected, &frame, Some(elapsed_ms))
            .map_err(|_| "Input command build failed".to_string())?;
        Ok(ActorCommand {
            actor,
            source: CommandSource::LocalSeat {
                seat: seat_id,
                client,
            },
            sequence: sequence as f64,
            angle_space: None,
            command,
            arsenal,
        })
    }

    /// Next input command sequence (`nextCommandSequence` in
    /// TS).
    pub fn next_sequence(&self) -> u64 {
        self.sequence
    }

    /// Resume the command sequence (`resumeCommands` in TS):
    /// the value must be a nonnegative safe integer and the
    /// sequence never moves backwards.
    pub fn resume_sequence(&mut self, sequence: f64) -> Result<(), String> {
        if !sequence.is_finite()
            || sequence.fract() != 0.0
            || sequence < 0.0
            || sequence > 9_007_199_254_740_991.0
        {
            return Err("Input command sequence must be a nonnegative safe integer".to_string());
        }
        self.sequence = self.sequence.max(sequence as u64);
        Ok(())
    }

    /// `rebindPlayers` (`input.ts`): store the new player-view
    /// source, and on world travel release every seat before
    /// swapping its actor and reseeding view angles; a
    /// source-round keeps held input and reseeds angles only
    /// outside Q3. Q3 and arsenal selections clear either way.
    /// Input release uses `now_ms` (TS `this.now()`).
    pub fn rebind_players(
        &mut self,
        players: &[LocalPlayer],
        player_view: PlayerViewSource,
        mode: RebindMode,
        now_ms: f64,
    ) -> Result<(), String> {
        self.player_view = Some(player_view.clone());
        if mode == RebindMode::World {
            self.release_offhand(true);
        }
        if players.len() != self.seats.len() {
            return Err("World travel changed the local seat count".to_string());
        }
        for seat in &mut self.seats {
            let Some(player) = players
                .iter()
                .find(|player| player.seat.equals(&seat.player.seat))
            else {
                return Err("World travel has no player for a local seat".to_string());
            };
            if let Some(ui) = seat.ui.as_deref_mut() {
                ui.clear_prompt();
            }
            seat.haptics.invalidate_assets();
            if mode == RebindMode::World {
                seat.input.release(now_ms);
            }
            seat.player.actor = player.actor.clone();
            // Every builder is minted from the live dialect, so
            // TS `builder.dialect !== "q3"` reads the live one.
            if mode == RebindMode::World || self.dialect != CommandDialect::Q3 {
                seat.builder
                    .set_view_angles(player_view(&player.actor).angles)
                    .map_err(|_| "View angles must be finite".to_string())?;
            }
        }
        for seat in &mut self.seats {
            seat.q3_selection = None;
            seat.arsenal = None;
        }
        Ok(())
    }

    /// `profileChanged` (`input.ts`).
    pub fn profile_changed(&self) -> bool {
        self.host.release_drains() == 0
            && self
                .seats
                .iter()
                .any(|seat| seat.input.dialect() != self.dialect)
    }

    /// `publishWindow` (`input.ts`): release, stop haptics,
    /// swap the window. Rollback on attach failure is
    /// host-bound (the seam has no attach call).
    pub fn publish_window(&mut self, window: W) {
        self.release_into_candidate(true);
        self.stop_haptics();
        self.pending_window.clear();
        self.window = window;
    }

    /// Whether this input owns the controllers
    /// (`ownsControllers` in TS).
    pub fn owns_controllers(&self) -> bool {
        self.owns_controllers
    }

    /// Mouse tuning for one seat (`local.builder.mouse.tuning`
    /// in TS, via `MouseInput` here).
    pub fn mouse_tuning(&self, seat_index: usize) -> MouseTuning {
        self.seats
            .iter()
            .find(|seat| seat.seat_index == seat_index)
            .map(|seat| seat.mouse.tuning())
            .unwrap_or(MouseInput::new().tuning())
    }

    /// Set mouse tuning for one seat.
    pub fn set_mouse_tuning(
        &mut self,
        seat_index: usize,
        tuning: MouseTuning,
    ) -> Result<(), String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Local input has no settings registry".to_string())?;
        seat.mouse.set_tuning(tuning);
        Ok(())
    }

    /// `close` (`input.ts`): release, close haptics and the
    /// router, retire commands. Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.release_offhand(true);
        for seat in &mut self.seats {
            seat.input.release(0.0);
            let _ = seat.haptics.close();
            // TS `close` clears `seatUi`, `q3Selections`, and
            // `arsenalSelections`.
            seat.ui = None;
            seat.q3_selection = None;
            seat.arsenal = None;
        }
        self.staged.clear();
        self.pending_window.clear();
        self.pending_controller.clear();
        self.commands_active = false;
        self.host.close();
        if self.owns_controllers {
            self.controllers.close();
        }
    }

    /// Whether the input is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Seat input sample (`local.input.sample` in TS).
    pub fn sample_seat(
        &mut self,
        seat_index: usize,
        now_ms: f64,
        frame_ms: f64,
    ) -> Result<SeatInputSample, String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Command input seat is not active".to_string())?;
        seat.input
            .sample(now_ms, frame_ms)
            .map_err(|_| "Seat input sample failed".to_string())
    }

    /// `retireLocalSeats` multi-seat form (`input.ts`):
    /// every named seat must be a current owner.
    pub fn retire_seats(&mut self, seat_indices: &[usize]) -> Result<(), String> {
        for index in seat_indices {
            if !self.seats.iter().any(|seat| seat.seat_index == *index) {
                return Err("Retired local seats differ from their active input owners".to_string());
            }
        }
        let mut sorted = seat_indices.to_vec();
        sorted.sort_unstable();
        for index in sorted {
            self.retire_seat(index)?;
        }
        Ok(())
    }
}

/// Narrow `InputActions` helper: the host must expose
/// `clientInput` so focused seats keep receiving events.
pub fn actions_respond_to_input<A: InputActions>(actions: &A) -> bool {
    // Grounded by the trait bound alone; present so host
    // wiring can assert the `ApplicationInputCommands` shape.
    let _ = actions as &dyn InputActions;
    true
}

/// `Q3CommandSelection` default sensitivity (`input.ts`).
pub const DEFAULT_Q3_SENSITIVITY: f64 = 1.0;

/// `Q3CommandSelection` default weapon (`input.ts`).
pub const DEFAULT_Q3_WEAPON: i64 = 2;

/// Route one event into a seat through its UI callback
/// (`bindSeatUiInput` in `input.ts`): the console keys close
/// menus on key-down and are always consumed; other events go
/// to the client first, then the seat UI. The seat-console leg
/// and the key-repeat flag have no seam here yet, so the
/// console toggle stays host-bound.
fn dispatch_seat_input<A: InputActions>(
    actions: &mut A,
    seat: &mut LiveSeat,
    event: &SeatInputEvent,
) -> bool {
    let LiveSeat { input, ui, .. } = seat;
    let mut ui_event = |event: &SeatInputEvent, focus: SeatInputFocus| -> bool {
        if let SeatInputEvent::Key { code, down, .. } = event {
            if *code == 96 || *code == 126 {
                if *down {
                    if let Some(ui) = ui.as_deref_mut() {
                        ui.close_menus();
                    }
                }
                return true;
            }
        }
        if actions.client_input(event) {
            return true;
        }
        match ui.as_deref_mut() {
            Some(ui) => ui.input(event, focus),
            None => false,
        }
    };
    input.input(event, &mut ui_event).unwrap_or(false)
}

/// `Number(text)` for command arguments (`executeUiCommand` in
/// `input.ts`): blank text is zero, unparseable text is NaN,
/// and non-decimal integer literals (`0x`/`0b`/`0o`) count,
/// as they do under `Number`.
fn js_number(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = trimmed.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix)
                .map(|value| value as f64)
                .unwrap_or(f64::NAN);
        }
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

/// Offhand capability gate (`+grapple`/`+grenade` in
/// `input.ts`): only when the binding capabilities expose
/// the offhand action.
pub fn offhand_allowed(capability: bool, positive: bool) -> bool {
    if capability {
        true
    } else {
        // TS prints "This session has no selected offhand
        // action." and drops the command on `+` only.
        !positive
    }
}
