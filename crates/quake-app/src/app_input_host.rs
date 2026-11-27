// NEEDS-LIB-REGISTRATION: add `pub mod app_input_host;` to crates/quake-app/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application input host state machine.
//! Port of `src/app/bootstrap/input.ts` (`ApplicationInput`,
//! `LocalPlayer`, `LocalInput`, `ApplicationInputCommands`,
//! `ApplicationInputUi`, `movementDialect`) and
//! `src/app/bootstrap/configuration.ts` (`PreparedProfileConfiguration`,
//! `ConfigurationCommandRequest`, the forwarded-command table,
//! `selectionComponents`, retained configurations): the local-seat
//! input lifecycle (candidate adoption, validation, publication,
//! release) and the profile-configuration owner it consumes.
//!
//! The host drives the kernels it does not reimplement:
//! `input_profile::movement_dialect` for the command dialect and
//! `input_profile::StartupInputProfile` for binding baselines,
//! `mod_input_scopes::ScopeManager` for input-scope lifetimes,
//! and `quake_core::cvars::CvarRegistry` for source/movement/fallback
//! configuration. Platform staging (`SdlControllers`, `MouseInput`
//! sampling, `InputCommandBuilder` wire encoding), QVM guest cvars and
//! console routing (`ApplicationConsoleRouting`) stay host-bound.

use std::path::{Path, PathBuf};

use quake_content::catalog_index::SyncInstalledCatalog;
use quake_content::catalog_timing::{ClockProfile, ProviderTiming};
use quake_content::user_data::{default_user_content_root, user_product_directory};
use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::create_identity_owner;
use quake_core::cvars::CvarRegistry;
use quake_core::mouse::MouseTuning;
use quake_core::settings_store::{ConfigStore, GameLayers};
use quake_persistence::native_config_layout::{NativeConfig, NativeConfigProduct};

use crate::app_config_scripts::{console_config_root_with_home, LegacyConsoleConfigSources};
use crate::app_hosts_a::ApplicationConfigurationSelection;
use crate::app_settings_io;
use crate::binding_baseline::{self, InputBinding};
use crate::input_profile;
use crate::mod_input_scopes::ScopeManager;
use crate::scores;

/// `LocalPlayer` (`input.ts`): a local seat plus its simulation actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPlayer {
    /// Seat index on this input host.
    pub seat_index: usize,
    /// Client slot the seat is bound to.
    pub client_slot: usize,
    /// Actor slot the seat controls in the simulation.
    pub actor_slot: u32,
}

/// One local seat's input slot (`LocalInput` in `input.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LocalInputSlot {
    /// Owning player.
    pub player: LocalPlayer,
    /// Bound physical keys (oldest first).
    pub bindings: Vec<String>,
    /// Baseline bindings (from `StartupInputProfile`).
    pub baseline: Vec<String>,
    /// Gamepad tuning string.
    pub tuning: String,
    /// Whether the seat console owns input focus.
    pub console_focus: bool,
    /// Whether client captures input for this seat.
    pub client_captures: bool,
    /// Held button states.
    pub buttons: Vec<String>,
}

impl LocalInputSlot {
    fn new(player: LocalPlayer, baseline: Vec<String>) -> Self {
        Self {
            player,
            bindings: baseline.clone(),
            baseline,
            tuning: String::new(),
            console_focus: false,
            client_captures: false,
            buttons: Vec::new(),
        }
    }
}

/// Binding capabilities (`ApplicationInput.bindingCapabilities` in
/// `input.ts`): chat opens on `-client` networks and the scoreboard
/// command defaults to `score` for `q2-client`, `+scores` otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingCapabilities {
    /// Whether chat opens.
    pub chat: bool,
    /// Scoreboard command name.
    pub score_command: String,
    /// Whether the offhand grapple is available.
    pub offhand_grapple: bool,
    /// Whether offhand grenades are available.
    pub offhand_grenades: bool,
}

/// `ConfigurationCommandRequest` (`configuration.ts`): a client command
/// forwarded to the application target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurationCommandRequest {
    /// Always `application`.
    pub target: String,
    /// Command name.
    pub name: String,
    /// Command arguments.
    pub args: Vec<String>,
    /// Seat the command originated from, when any.
    pub seat_index: Option<usize>,
}

/// Client input source mode (`prepareProfileConfiguration`
/// `clientSource`): the retained/fresh `inputState` leg. The TS
/// source registries, archives, seat archives and routing merge ride
/// with the host's `scores::PreparedStartup` kernel; they are not
/// carried here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClientInputSource {
    /// Fresh configuration: source cvars, archives and seat profiles are
    /// loaded for this preparation.
    #[default]
    Fresh,
    /// Retained configuration: the client's registries are reused as-is.
    Retained,
}

/// One seat's binding choices (`PreparedProfileConfiguration.bindingChoices`
/// in `configuration.ts`): authored by profile loads, the saved
/// profile, and client command collection (`noteBindingCommand` in
/// `startup-commands.ts`, via the `binding_baseline` kernel). Binding
/// spellings here are physical-key strings, the headless reduction of
/// `InputBinding.input`; targets ride with the input owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingChoices {
    /// Seat index.
    pub seat_index: usize,
    /// Physical keys the seat overrode.
    pub overridden_keys: Vec<String>,
    /// Whether every binding was chosen (`unbindall` state).
    pub all_bindings_chosen: bool,
    /// Editor-chosen bindings (`selectedBindings`).
    pub selected_bindings: Vec<String>,
    /// Authored bindings (`authoredBindings`), when the profile load
    /// fixed them.
    pub authored_bindings: Option<Vec<String>>,
}

/// Recorded binding choices for one seat (the TS `bindingChoices`
/// map entry; seats without a record read as default choices).
#[derive(Clone, Debug, Default)]
struct BindingChoiceRecord {
    seat_index: usize,
    authored: Option<Vec<String>>,
    overridden: Vec<String>,
    all: bool,
    selected: Vec<String>,
    applied: bool,
}

/// One seat's prepared configuration (`PreparedProfileConfiguration.seats`).
pub struct SeatConfiguration {
    /// Seat index.
    pub seat_index: usize,
    /// Seat client slot.
    pub client_slot: usize,
    /// Mouse cvars for the seat.
    pub mouse_cvars: CvarRegistry,
    /// Seat cvar dialect.
    pub dialect: CommandDialect,
}

/// Prepared profile configuration (`PreparedProfileConfiguration` in
/// `configuration.ts`): the shared/movement/fallback registries, the seat
/// configurations, the script reader handle and the forwarded commands.
/// Profile `publishContinuation`, `applyBindingDefaults` and
/// `forwardCommands` are methods here: they validate against the
/// prepared state and record the TS effects the host consumes
/// (continuation publication, binding-choice snapshots, forwarded
/// command routing).
pub struct PreparedProfileConfiguration {
    /// Source registry (`createStartupSource` equivalent).
    pub source: CvarRegistry,
    /// Movement registry (movement dialect).
    pub movement: CvarRegistry,
    /// Fallback registry (configuration dialect).
    pub fallback: CvarRegistry,
    /// Seat configurations.
    pub seats: Vec<SeatConfiguration>,
    /// Product dialect.
    pub dialect: CommandDialect,
    /// Movement dialect.
    pub movement_dialect: CommandDialect,
    /// Maximum clients the configuration serves.
    pub max_clients: usize,
    /// Commands forwarded by the configuration program.
    requests: Vec<ConfigurationCommandRequest>,
    /// Recorded binding choices per seat.
    binding_choices: Vec<BindingChoiceRecord>,
    /// Opaque owner token for `publish_continuation` (`PreparedStartup`
    /// identity in TS: this configuration's session token).
    owner_token: u64,
    /// Whether a profile continuation was published.
    continuation_published: bool,
    /// Whether publication adopted a live continuation (`!complete`).
    continuation_adopted: bool,
    /// Forward-command handler (`forwardCommands` in `configuration.ts`);
    /// `None` collects into `requests`, as before.
    forward_handler: Option<Box<dyn FnMut(ConfigurationCommandRequest)>>,
}

impl PreparedProfileConfiguration {
    /// Open a configuration over fresh registries for `dialect` /
    /// `movement_dialect` with one seat per `(seat, client)` pair.
    /// Registering the GTV cvars mirrors `registerGtvCvars` and the
    /// Q3/Q1 client registrations mirror `initializeQ3ClientCvars` /
    /// `registerPlayerUserinfo` validation for the seat owners.
    pub fn open(
        dialect: CommandDialect,
        movement_dialect: CommandDialect,
        seats: &[(usize, usize)],
        max_clients: usize,
    ) -> Self {
        let owner = create_identity_owner("application-input");
        let session = owner.session().clone();
        let owner_token = session.token();
        let context = || CommandContext {
            session: session.clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut source = CvarRegistry::new(dialect, context());
        source.register("sv_gametype", "0", 0);
        source.register("sv_cheats", "0", 0);
        let mut movement = CvarRegistry::new(movement_dialect, context());
        movement.register("sv_gametype", "0", 0);
        movement.register("cl_run", "1", 0);
        let mut fallback = CvarRegistry::new(dialect, context());
        fallback.register("sv_gametype", "0", 0);
        let configurations: Vec<SeatConfiguration> = seats
            .iter()
            .map(|(seat_index, client_slot)| {
                let mut mouse = CvarRegistry::new(dialect, context());
                mouse.register("sensitivity", "1", 0);
                SeatConfiguration {
                    seat_index: *seat_index,
                    client_slot: *client_slot,
                    mouse_cvars: mouse,
                    dialect,
                }
            })
            .collect();
        Self {
            source,
            movement,
            fallback,
            seats: configurations,
            dialect,
            movement_dialect,
            max_clients,
            requests: Vec::new(),
            binding_choices: Vec::new(),
            owner_token,
            continuation_published: false,
            continuation_adopted: false,
            forward_handler: None,
        }
    }

    /// Forwarded commands in request order.
    pub fn requests(&self) -> &[ConfigurationCommandRequest] {
        &self.requests
    }

    /// Validate one seat's configuration (`prepareProfileConfiguration`
    /// seat checks): the seat input must belong to the seat it configures
    /// and a retained client source must keep its actual primary seat
    /// cvar owner.
    pub fn validate_seat(
        &self,
        seat_index: usize,
        client_slot: usize,
        expected_client_slot: usize,
    ) -> Result<(), String> {
        let Some(seat) = self.seats.iter().find(|seat| seat.seat_index == seat_index) else {
            return Err("Configuration input belongs to another seat".to_string());
        };
        if seat.client_slot != client_slot || seat.client_slot != expected_client_slot {
            return Err(
                "Client configuration requires its actual primary seat cvar owner".to_string(),
            );
        }
        Ok(())
    }

    /// Forward one client command (`dispatch` in `configuration.ts`,
    /// through the `forwardCommands` handler): with a handler
    /// installed the request goes there; otherwise it is collected
    /// into the request queue.
    pub fn forward_command(
        &mut self,
        name: impl Into<String>,
        args: Vec<String>,
        seat_index: Option<usize>,
    ) {
        let request = ConfigurationCommandRequest {
            target: "application".to_string(),
            name: name.into(),
            args,
            seat_index,
        };
        if let Some(handler) = self.forward_handler.as_mut() {
            handler(request);
        } else {
            self.requests.push(request);
        }
    }

    /// Install the forward-command handler (`forwardCommands` in
    /// `configuration.ts`): later forwards route to `handler` instead
    /// of collecting into the request queue.
    pub fn forward_commands(&mut self, handler: Box<dyn FnMut(ConfigurationCommandRequest)>) {
        self.forward_handler = Some(handler);
    }

    /// Adopt editor-chosen binding defaults for a seat
    /// (`applyBindingDefaults` in `configuration.ts`): replaces the
    /// seat's selected bindings and records the choice for the
    /// snapshot. Binding the defaults on the live input owner stays
    /// host-bound.
    pub fn apply_binding_defaults(
        &mut self,
        seat_index: usize,
        bindings: Vec<String>,
    ) -> Result<(), String> {
        if !self.seats.iter().any(|seat| seat.seat_index == seat_index) {
            return Err("Configuration input belongs to another seat".to_string());
        }
        if let Some(record) = self
            .binding_choices
            .iter_mut()
            .find(|record| record.seat_index == seat_index)
        {
            record.selected = bindings;
            record.applied = true;
        } else {
            self.binding_choices.push(BindingChoiceRecord {
                seat_index,
                authored: None,
                overridden: Vec::new(),
                all: false,
                selected: bindings,
                applied: true,
            });
        }
        Ok(())
    }

    /// Whether the seat overrode its binding defaults.
    pub fn binding_overridden(&self, seat_index: usize) -> bool {
        self.binding_choices
            .iter()
            .any(|record| record.seat_index == seat_index && record.applied)
    }

    /// Binding-choice snapshot (`get bindingChoices()` in
    /// `configuration.ts`), one entry per seat in seat order; seats
    /// with no recorded choice read as default choices.
    pub fn binding_choices(&self) -> Vec<BindingChoices> {
        self.seats
            .iter()
            .map(|seat| {
                let record = self
                    .binding_choices
                    .iter()
                    .find(|record| record.seat_index == seat.seat_index);
                match record {
                    Some(record) => BindingChoices {
                        seat_index: record.seat_index,
                        overridden_keys: record.overridden.clone(),
                        all_bindings_chosen: record.all,
                        selected_bindings: record.selected.clone(),
                        authored_bindings: record.authored.clone(),
                    },
                    None => BindingChoices {
                        seat_index: seat.seat_index,
                        overridden_keys: Vec::new(),
                        all_bindings_chosen: false,
                        selected_bindings: Vec::new(),
                        authored_bindings: None,
                    },
                }
            })
            .collect()
    }

    /// Publish a profile continuation (`publishContinuation` in
    /// `configuration.ts`): the owner must be this configuration's
    /// token ([`Self::owner_token`]), and a configuration publishes
    /// once. `complete` mirrors TS `complete`: an incomplete
    /// continuation is adopted by the prepared startup (the
    /// `scores::PreparedStartup::adopt_configuration_continuation`
    /// kernel), a completed one is not.
    pub fn publish_continuation(&mut self, owner_token: u64, complete: bool) -> Result<(), String> {
        if owner_token != self.owner_token {
            return Err("Configuration continuation belongs to another client".to_string());
        }
        if self.continuation_published {
            return Err("Configuration continuation already published".to_string());
        }
        self.continuation_published = true;
        self.continuation_adopted = !complete;
        Ok(())
    }

    /// Owner token `publish_continuation` validates against.
    pub fn owner_token(&self) -> u64 {
        self.owner_token
    }

    /// Whether a profile continuation was published.
    pub fn continuation_published(&self) -> bool {
        self.continuation_published
    }

    /// Whether publication adopted a live continuation.
    pub fn continuation_adopted(&self) -> bool {
        self.continuation_adopted
    }
}

/// Candidate program state (`ApplicationInput` candidate adoption in
/// `input.ts`): binding defaults and gamepad tuning staged by the
/// candidate, published in one step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CandidateProgram {
    /// Binding defaults staged per seat.
    pub binding_defaults: Vec<(usize, Vec<String>)>,
    /// Gamepad tuning staged per seat.
    pub gamepads: Vec<(usize, String)>,
}

/// Input host phase mirroring the adoption/publication cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputPhase {
    /// Published state: candidate commands dispatch against the live host.
    #[default]
    Published,
    /// Candidate staged: validation must precede publication.
    Candidate,
}

/// Application input host (`ApplicationInput` in `input.ts`, headless):
/// the local-seat input lifecycle. The platform layer (SDL staging, mouse
/// sampling, wire encoding, QVM guest input) stays host-bound.
pub struct ApplicationInputHost {
    /// Product movement family (`q1`/`q2`/`q3`/`qw`).
    movement: String,
    /// Network kind (`offline`, `q2-client`, ...).
    network_kind: String,
    /// Local seat slots.
    seats: Vec<LocalInputSlot>,
    /// Candidate program, when staged.
    candidate: Option<CandidateProgram>,
    /// Whether candidate input is retired input (`releaseForProfileChange`
    /// equivalent): released when the profile changed.
    candidate_released: bool,
    /// Profile-changed flag (`profileChanged` in `input.ts`).
    profile_changed: bool,
    /// Published registry aliases (candidate -> retained).
    published_registries: Vec<(String, String)>,
    /// Shared cvar owner, when published.
    shared_owner: Option<String>,
    /// Input scope lifetimes (`ScopeManager` kernel).
    scopes: ScopeManager,
    /// Open input-scope ids in open order (retired newest-first on close).
    scope_ids: Vec<usize>,
    /// Drain counter (`releaseForProfileChange` drain evidence).
    release_drains: usize,
    closed: bool,
}

impl ApplicationInputHost {
    /// Open an input host for a movement family and network kind.
    pub fn open(movement: &str, network_kind: &str) -> Self {
        Self {
            movement: movement.to_string(),
            network_kind: network_kind.to_string(),
            seats: Vec::new(),
            candidate: None,
            candidate_released: false,
            profile_changed: false,
            published_registries: Vec::new(),
            shared_owner: None,
            scopes: ScopeManager::new(),
            scope_ids: Vec::new(),
            release_drains: 0,
            closed: false,
        }
    }

    /// Command dialect (`movementDialect` in `input.ts`, via the
    /// `input_profile` kernel; execution overrides for native Q2 APIs are
    /// resolved through `movement_dialect_for_api` by the caller).
    pub fn dialect(&self) -> &'static str {
        input_profile::movement_dialect(&self.movement, Some(self.network_kind.as_str()))
    }

    /// Binding capabilities (`bindingCapabilities` in `input.ts`).
    pub fn binding_capabilities(&self) -> BindingCapabilities {
        let chat = self.network_kind.ends_with("-client");
        let score_command = if self.network_kind == "q2-client" {
            "score".to_string()
        } else {
            "+scores".to_string()
        };
        BindingCapabilities {
            chat,
            score_command,
            offhand_grapple: false,
            offhand_grenades: false,
        }
    }

    /// Register a local seat with its baseline bindings
    /// (`StartupInputProfile.retained`).
    pub fn register_seat(
        &mut self,
        seat_index: usize,
        client_slot: usize,
        baseline: Vec<String>,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Application input has retired".to_string());
        }
        if self
            .seats
            .iter()
            .any(|seat| seat.player.seat_index == seat_index)
        {
            return Err("Input seat is already registered".to_string());
        }
        let profile = input_profile::StartupInputProfile::retained(&baseline, &[], false);
        profile.check_bindings(&baseline)?;
        let player = LocalPlayer {
            seat_index,
            client_slot,
            actor_slot: (client_slot as u32),
        };
        self.seats.push(LocalInputSlot::new(player, baseline));
        self.seats.sort_by_key(|seat| seat.player.seat_index);
        Ok(())
    }

    /// Drop the seat with `seat_index` (`canRemoveLocalPlayer` gate:
    /// unknown seats fail closed).
    pub fn remove_seat(&mut self, seat_index: usize) -> Result<(), String> {
        let before = self.seats.len();
        self.seats
            .retain(|seat| seat.player.seat_index != seat_index);
        if self.seats.len() == before {
            return Err("Local player is no longer active".to_string());
        }
        Ok(())
    }

    /// Local seats in seat order.
    pub fn seats(&self) -> &[LocalInputSlot] {
        &self.seats
    }

    /// Stage a candidate program (`candidateProgram` adoption in
    /// `input.ts`).
    pub fn stage_candidate(&mut self, candidate: CandidateProgram) -> Result<(), String> {
        if self.closed {
            return Err("Application input has retired".to_string());
        }
        if self.candidate.is_some() {
            return Err("Input candidate is already staged".to_string());
        }
        for (seat_index, _) in &candidate.binding_defaults {
            if !self
                .seats
                .iter()
                .any(|seat| seat.player.seat_index == *seat_index)
            {
                return Err("Candidate binding belongs to another seat".to_string());
            }
        }
        self.candidate = Some(candidate);
        Ok(())
    }

    /// Current phase.
    pub fn phase(&self) -> InputPhase {
        if self.candidate.is_some() {
            InputPhase::Candidate
        } else {
            InputPhase::Published
        }
    }

    /// `validateCandidateCommands` in `input.ts`: a staged candidate must
    /// publish or release; there is nothing to publish without one.
    pub fn validate_candidate(&self) -> Result<(), String> {
        if self.candidate.is_some() {
            Ok(())
        } else {
            Err("Input candidate has no staged program".to_string())
        }
    }

    /// `publishCandidateCommands` in `input.ts`: adopt staged binding
    /// defaults and gamepad tuning, then clear the candidate.
    pub fn publish_candidate(&mut self) -> Result<(), String> {
        let Some(candidate) = self.candidate.take() else {
            return Err("Input candidate has no staged program".to_string());
        };
        for (seat_index, bindings) in &candidate.binding_defaults {
            if let Some(seat) = self
                .seats
                .iter_mut()
                .find(|seat| seat.player.seat_index == *seat_index)
            {
                seat.baseline = bindings.clone();
                seat.bindings = bindings.clone();
            }
        }
        for (seat_index, tuning) in &candidate.gamepads {
            if let Some(seat) = self
                .seats
                .iter_mut()
                .find(|seat| seat.player.seat_index == *seat_index)
            {
                seat.tuning = tuning.clone();
            }
        }
        self.candidate_released = false;
        Ok(())
    }

    /// Mark the next release as a profile change (`profileChanged` in
    /// `input.ts`).
    pub fn mark_profile_changed(&mut self) {
        self.profile_changed = true;
    }

    /// `releaseForProfileChange` / candidate input release (`input.ts`):
    /// a profile change releases the candidate commands; otherwise the
    /// candidate inputs drain. Drains are counted for verification.
    pub fn release_into_candidate(&mut self, world_changed: bool) {
        self.release_drains += 1;
        if world_changed || self.profile_changed {
            self.candidate_released = true;
            self.profile_changed = false;
        }
    }

    /// Whether the candidate was released for a profile change.
    pub fn candidate_released(&self) -> bool {
        self.candidate_released
    }

    /// Candidate release drain count.
    pub fn release_drains(&self) -> usize {
        self.release_drains
    }

    /// Adopt a candidate cvar owner into a retained registry
    /// (`adoptCvarOwner` in `input.ts`): the alias is recorded and any
    /// pending scope on the candidate retires.
    pub fn adopt_cvar_owner(
        &mut self,
        candidate: impl Into<String>,
        retained: impl Into<String>,
    ) -> Result<(), String> {
        let predicate = candidate.into();
        let retained = retained.into();
        self.published_registries
            .retain(|(alias, _)| *alias != predicate);
        self.published_registries.push((predicate, retained));
        Ok(())
    }

    /// Published registry aliases (candidate -> retained).
    pub fn published_registries(&self) -> &[(String, String)] {
        &self.published_registries
    }

    /// Publish shared cvars (`publishSharedCvars` in `input.ts`).
    pub fn publish_shared_cvars(&mut self, owner: impl Into<String>) {
        self.shared_owner = Some(owner.into());
    }

    /// Shared cvar owner, when published.
    pub fn shared_owner(&self) -> Option<&str> {
        self.shared_owner.as_deref()
    }

    /// Fold a wheel event (`ApplicationInputUi.wheel` in `input.ts`):
    /// the mode must be `weapons` or `powerups`, the seat must exist.
    pub fn wheel(&mut self, seat_index: usize, mode: &str, down: bool) -> Result<String, String> {
        if self.closed {
            return Err("Application input has retired".to_string());
        }
        if mode != "weapons" && mode != "powerups" {
            return Err("Unknown wheel mode".to_string());
        }
        if !self
            .seats
            .iter()
            .any(|seat| seat.player.seat_index == seat_index)
        {
            return Err("Wheel input requires a local seat".to_string());
        }
        Ok(if down {
            format!("{mode}-down")
        } else {
            format!("{mode}-up")
        })
    }

    /// Cycle a weapon selection (`cycleWeapon`): direction is exactly ±1.
    pub fn cycle_weapon(&self, seat_index: usize, direction: i32) -> Result<bool, String> {
        if direction != -1 && direction != 1 {
            return Err("Weapon cycle direction must be -1 or 1".to_string());
        }
        if !self
            .seats
            .iter()
            .any(|seat| seat.player.seat_index == seat_index)
        {
            return Err("Weapon cycle requires a local seat".to_string());
        }
        Ok(true)
    }

    /// Switch between two weapons (`switchWeapon`): slots must differ and
    /// be non-negative.
    pub fn switch_weapon(
        &self,
        seat_index: usize,
        first: usize,
        second: usize,
    ) -> Result<bool, String> {
        if !self
            .seats
            .iter()
            .any(|seat| seat.player.seat_index == seat_index)
        {
            return Err("Weapon switch requires a local seat".to_string());
        }
        if first == second {
            return Err("Weapon switch requires two distinct slots".to_string());
        }
        Ok(true)
    }

    /// Client-captures gate (`clientCapturesInput` in `input.ts`).
    pub fn client_captures_input(&self, seat_index: usize) -> bool {
        self.seats
            .iter()
            .find(|seat| seat.player.seat_index == seat_index)
            .map(|seat| seat.client_captures)
            .unwrap_or(false)
    }

    /// Set whether the seat console owns input focus.
    pub fn set_console_focus(&mut self, seat_index: usize, focus: bool) -> Result<(), String> {
        let Some(seat) = self
            .seats
            .iter_mut()
            .find(|seat| seat.player.seat_index == seat_index)
        else {
            return Err("Input seat is not registered".to_string());
        };
        seat.console_focus = focus;
        Ok(())
    }

    /// Open one input scope (`ScopeManager::open` + `finish_open`).
    pub fn open_scope(&mut self) -> Result<usize, String> {
        if self.closed {
            return Err("Application input has retired".to_string());
        }
        let scope = self.scopes.open();
        self.scopes.finish_open(scope.id);
        self.scope_ids.push(scope.id);
        Ok(scope.id)
    }

    /// Scopes still pending.
    pub fn pending_scopes(&self) -> usize {
        self.scopes.pending()
    }

    /// `close` (`ApplicationInput` retirement): clears the candidate and
    /// retires every staged input scope newest-first so `ScopeManager`
    /// drains LIFO. Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.candidate = None;
        self.seats.clear();
        let staged: Vec<usize> = self.scope_ids.drain(..).rev().collect();
        for id in staged {
            self.scopes.retire_and_drain(id);
        }
    }
}

// ---------------------------------------------------------------------------
// Configuration helpers (`configuration.ts`): dialect, stores, legacy/native
// options, and the headless initial-content / initial-configuration plans.
// Catalog discovery, mount opening, image/view settings, script execution
// and `PreparedStartup::execute` stay host-bound; the pure resolution the
// TS functions share (dialect, store roots, native-vs-mixed choice, Q1
// legacy roots, ctf/mode defaults) lives here.

/// `configurationDialect` (`configuration.ts`, via the `scores` kernel):
/// the engine-behavior product's family/edition chooses the command
/// dialect. Unknown families fall back to `q3`, as in TS.
pub fn configuration_dialect(family: &str, edition: &str) -> CommandDialect {
    app_settings_io::dialect_from_name(scores::configuration_dialect(family, edition))
        .unwrap_or(CommandDialect::Q3)
}

/// `configurationMovementDialect` (`configuration.ts`, non-exported in TS):
/// the timing profile for the movement provider chooses the movement
/// dialect. A provider with no timing is the TS throw.
fn configuration_movement_dialect(
    timings: &[ProviderTiming],
    movement_provider: &str,
) -> Result<CommandDialect, String> {
    let timing = timings
        .iter()
        .find(|entry| entry.provider == movement_provider)
        .ok_or_else(|| format!("Configuration has no timing for {movement_provider}"))?;
    Ok(match timing.clock {
        ClockProfile::Q1Netquake { .. } => CommandDialect::Q1Netquake,
        ClockProfile::Q2Classic { .. } => CommandDialect::Q2Classic,
        ClockProfile::Q2Rerelease { .. } => CommandDialect::Q2Rerelease,
        ClockProfile::Q3 { .. } => CommandDialect::Q3,
    })
}

/// Shared writable root (`options.userContentRoot ?? defaultUserContentRoot()`).
fn shared_user_root(home: &str, user_content_root: Option<&str>) -> PathBuf {
    match user_content_root {
        Some(root) => PathBuf::from(root),
        None => default_user_content_root(home),
    }
}

/// Product write root (`product.userContent?.root ??
/// userProductDirectory(sharedRoot, contentDirectory)`).
fn product_store_root(
    product: &quake_content::catalog_index::SyncCatalogProduct,
    shared: &Path,
) -> PathBuf {
    match &product.user_root {
        Some(root) => PathBuf::from(root),
        None => user_product_directory(&shared.to_string_lossy(), &product.content_directory),
    }
}

/// `configurationStore` (`configuration.ts`): a store rooted at the
/// reference product's user-content root.
pub fn configuration_store(
    home: &str,
    user_content_root: Option<&str>,
    catalog: &SyncInstalledCatalog,
    reference: &str,
) -> Result<ConfigStore, String> {
    let product = catalog.product(reference)?;
    let shared = shared_user_root(home, user_content_root);
    Ok(ConfigStore::new(product_store_root(product, &shared)))
}

/// `movementConfigurationStore` (`configuration.ts`): movement/input/
/// fallback settings belong to the movement provider's product, so a mixed
/// combination shares them with that product played stock. The incoming
/// `settings` becomes the legacy fallback; when the movement product is
/// the engine-behavior product the store is reused as-is.
pub fn movement_configuration_store(
    home: &str,
    user_content_root: Option<&str>,
    catalog: &SyncInstalledCatalog,
    movement_content: &str,
    engine_behavior_content: &str,
    settings: &ConfigStore,
) -> Result<ConfigStore, String> {
    if movement_content == engine_behavior_content {
        return Ok(settings.clone());
    }
    let product = catalog.product(movement_content)?;
    let shared = shared_user_root(home, user_content_root);
    Ok(ConfigStore::with_legacy(
        product_store_root(product, &shared),
        settings.root().to_path_buf(),
    ))
}

/// `legacyConfigurationOptions` result (`configuration.ts`): one of
/// `native` / `mixed_layers` plus the Q1 `legacy_config` leg.
pub struct LegacyConfigurationOptions {
    pub legacy_config: Option<LegacyConsoleConfigSources>,
    pub native: Option<NativeConfig>,
    pub mixed_layers: Option<GameLayers>,
}

/// Q1-only legacy leg (`legacyOnly` in `configuration.ts`): the shared
/// root plus every Q1 non-QuakeWorld product's store root, deduplicated
/// in catalog order.
fn legacy_config_only(
    catalog: &SyncInstalledCatalog,
    reference: &str,
    shared: &Path,
) -> Result<Option<LegacyConsoleConfigSources>, String> {
    let selected = catalog.product(reference)?;
    if selected.family != "q1" || selected.edition == "quakeworld" {
        return Ok(None);
    }
    let mut game_roots: Vec<String> = Vec::new();
    let mut push_root = |root: String| {
        if !game_roots.contains(&root) {
            game_roots.push(root);
        }
    };
    push_root(selected.user_root.clone().unwrap_or_else(|| {
        user_product_directory(&shared.to_string_lossy(), &selected.content_directory)
            .to_string_lossy()
            .into_owned()
    }));
    for product in &catalog.products {
        if product.family == "q1" && product.edition != "quakeworld" {
            push_root(product.user_root.clone().unwrap_or_else(|| {
                user_product_directory(&shared.to_string_lossy(), &product.content_directory)
                    .to_string_lossy()
                    .into_owned()
            }));
        }
    }
    Ok(Some(LegacyConsoleConfigSources {
        shared_root: shared.to_string_lossy().into_owned(),
        game_roots,
    }))
}

/// `stockNativeConfig` legs (`native-settings.ts`): the engine-behavior
/// product and every component must sit on one base-product chain (a
/// cycle or a missing component is the TS `null`), and the product must
/// resolve to a native layout. Unknown products propagate the catalog
/// error as in TS.
fn stock_native(
    home: &str,
    user_content_root: Option<&str>,
    native_config_root: Option<&str>,
    catalog: &SyncInstalledCatalog,
    reference: &str,
    components: &[&str],
) -> Result<Option<NativeConfig>, String> {
    let mut chain: Vec<String> = Vec::new();
    let mut current = reference.to_string();
    loop {
        if chain.contains(&current) {
            return Ok(None);
        }
        chain.push(current.clone());
        // Sync products store the base as its catalog id (`base_product`).
        let base = catalog.product(&current)?.base_product.clone();
        match base {
            Some(next) => current = next,
            None => break,
        }
    }
    if !components
        .iter()
        .all(|component| chain.contains(&(*component).to_string()))
    {
        return Ok(None);
    }
    let selected = catalog.product(reference)?;
    let redirect =
        quake_content::catalog_index::game_write_redirect(native_config_root, &catalog.corpus_root);
    let layout = quake_persistence::native_config_layout::native_config_layout(
        &NativeConfigProduct {
            family: selected.family.clone(),
            edition: selected.edition.clone(),
            content_directory: selected.content_directory.clone(),
            loose_root: selected.loose_root.clone(),
        },
        home,
        redirect.as_deref(),
        native_config_root.is_some(),
    );
    let Some(layout) = layout else {
        return Ok(None);
    };
    let layers = GameLayers::new(
        console_config_root_with_home(home, user_content_root),
        app_settings_io::native_layer_format(&selected.family, &selected.edition),
        format!(
            "{}/{}/{}",
            selected.family, selected.edition, selected.content_directory
        ),
    );
    Ok(Some(NativeConfig::new(layout, Some(layers))))
}

/// `legacyConfigurationOptions` (`configuration.ts`): a stock game carries
/// its native config; any mixed combination carries the mixed layers.
/// The Q1 legacy leg is orthogonal, as in TS.
pub fn legacy_configuration_options(
    home: &str,
    user_content_root: Option<&str>,
    native_config_root: Option<&str>,
    catalog: &SyncInstalledCatalog,
    reference: &str,
    components: Option<&[&str]>,
) -> Result<LegacyConfigurationOptions, String> {
    // `components` defaults to `[reference]` in TS.
    let single = [reference];
    let components: &[&str] = components.unwrap_or(&single);
    let native = stock_native(
        home,
        user_content_root,
        native_config_root,
        catalog,
        reference,
        components,
    )?;
    let mixed_layers = if native.is_none() {
        let product = catalog.product(reference)?;
        let shared = shared_user_root(home, user_content_root);
        Some(app_settings_io::mixed_game_layers(
            Some(shared.as_path()),
            &product.family,
            &product.edition,
            reference,
        ))
    } else {
        None
    };
    let shared = shared_user_root(home, user_content_root);
    let legacy_config = legacy_config_only(catalog, reference, &shared)?;
    Ok(LegacyConfigurationOptions {
        legacy_config,
        native,
        mixed_layers,
    })
}

/// Client commands forwarded to the application target
/// (`prepareProfileConfiguration` in `configuration.ts`): the Q3
/// product map commands on `q3`, plain `map` elsewhere, then the
/// save/load/weapon/chat/connection/GTV/local/download/demo/cinematic
/// families in TS order, then `timedemo` on Q1 dialects only. The Q1 /
/// Q2 client-command registrations that accompany this table stay
/// with `q1_client_commands` / `q2_client_commands`.
pub fn configuration_forwarded_commands(
    dialect: CommandDialect,
    q3_map_commands: &[String],
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if dialect == CommandDialect::Q3 {
        names.extend(q3_map_commands.iter().cloned());
    } else {
        names.push("map".to_string());
    }
    for name in [
        "save",
        "load",
        "weapnext",
        "weapprev",
        "use",
        "weapon",
        "say",
        "say_team",
        "connect",
        "disconnect",
        "quit",
        "mvdconnect",
        "mvdisconnect",
        "in_restart",
        "midiinfo",
        "local_join",
        "local_drop",
        "downloadstatus",
        "stopdownload",
        "retrydownload",
        "demopause",
        "cinematic",
        "cinematicpause",
        "stopcinematic",
        "record",
        "rerecord",
        "stop",
        "stoprecord",
        "mvdrecord",
        "mvdstop",
        "serverrecord",
        "serverstop",
        "playdemo",
        "demo",
        "demomap",
        "startdemos",
        "demos",
        "stopdemo",
    ] {
        names.push(name.to_string());
    }
    if matches!(
        dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    ) {
        names.push("timedemo".to_string());
    }
    names
}

/// `selectionComponents` (`configuration.ts`): the five selection
/// contents (`source`, `engineBehavior`, `match`, `combat`,
/// `movement`) the configuration store legs key on.
pub fn selection_components(selection: &ApplicationConfigurationSelection) -> Vec<String> {
    vec![
        selection.source.content.clone(),
        selection.engine_behavior.content.clone(),
        selection.match_.content.clone(),
        selection.combat.content.clone(),
        selection.movement.content.clone(),
    ]
}

/// One retained seat configuration (`retainedConfigurations` in
/// `configuration.ts`): the prior prepared seat's binding authoring,
/// mouse tuning and always-run cvar value, replayed through the
/// archive stage when the new configuration keeps the seat's input.
/// Binding spellings are the `binding_baseline` staged reduction of
/// `InputBinding`; the registry writes, input-owner binds and mouse
/// write stay host-bound.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedSeatConfiguration {
    /// Seat index.
    pub seat_index: usize,
    /// Prior live bindings (`prior.input.bindings`).
    pub bindings: Vec<InputBinding>,
    /// Prior mouse tuning (`prior.mouse.read()`).
    pub mouse: MouseTuning,
    /// Prior `cl_run` value, when the cvar existed.
    pub run_value: Option<String>,
    /// Prior all-bindings-chosen flag.
    pub all_bindings_chosen: bool,
    /// Prior overridden physical keys.
    pub overridden_keys: Vec<String>,
    /// Prior selected bindings.
    pub selected_bindings: Vec<InputBinding>,
}

/// One `scores::StartupBinding` in staged form: the physical key plus
/// the command text headless; non-command targets keep their kind.
fn binding_text(binding: &scores::StartupBinding) -> InputBinding {
    InputBinding {
        input: binding.physical.clone(),
        target: if binding.target_kind == "command" {
            binding.target_text.clone()
        } else {
            format!("{}:{}", binding.target_kind, binding.target_text)
        },
    }
}

/// Snapshot one seat's retained configuration from its prepared
/// seat (`retainedConfigurations` in `configuration.ts`): the prior
/// live input bindings, selected bindings and override facts. The
/// mouse tuning and `cl_run` value are host registry facts passed in.
pub fn retained_from_prepared_seat(
    seat_index: usize,
    seat: &scores::PreparedSeat,
    mouse: MouseTuning,
    run_value: Option<String>,
) -> RetainedSeatConfiguration {
    RetainedSeatConfiguration {
        seat_index,
        bindings: seat.input_bindings.iter().map(binding_text).collect(),
        mouse,
        run_value,
        all_bindings_chosen: seat.all_bindings_chosen,
        overridden_keys: seat.overridden_keys.iter().cloned().collect(),
        selected_bindings: seat.selected_bindings.iter().map(binding_text).collect(),
    }
}

/// Target of the binding on `key` in one list, when present.
fn binding_target<'a>(bindings: &'a [InputBinding], key: &str) -> Option<&'a str> {
    bindings
        .iter()
        .find(|binding| binding_baseline::physical_input_key(&binding.input) == key)
        .map(|binding| binding.target.as_str())
}

/// Retained override delta (`applyArchive` retained leg in
/// `configuration.ts`): physical keys whose selected-vs-current
/// binding targets differ count as overridden. Keys union selected
/// then current, as in TS; target comparison is structural (TS
/// `JSON.stringify` over the target object).
pub fn retained_override_delta(selected: &[InputBinding], current: &[InputBinding]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for binding in selected.iter().chain(current.iter()) {
        let key = binding_baseline::physical_input_key(&binding.input);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.into_iter()
        .filter(|key| binding_target(selected, key) != binding_target(current, key))
        .collect()
}

/// `openInitialConfigurationContent` descriptor (`configuration.ts`,
/// headless): the dialect/movement pair, the selection contents, whether
/// the engine-behavior product extends a base (the TS `hasMod` check),
/// and which TS branch produced the content. Catalog discovery, Q3
/// product preparation, preset selection and mount opening stay
/// host-bound; `uses_recipe` is the host's record of the TS
/// recipe-vs-launch-preset branch and `has_q3_product` of the `q3Product`
/// merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialConfigurationContent {
    pub dialect: CommandDialect,
    pub movement_dialect: CommandDialect,
    pub engine_behavior: String,
    pub movement_content: String,
    pub source_content: String,
    pub has_mod: bool,
    pub uses_recipe: bool,
    pub has_q3_product: bool,
}

/// Open the initial configuration content descriptor
/// (`openInitialConfigurationContent` in `configuration.ts`).
pub fn open_initial_configuration_content(
    catalog: &SyncInstalledCatalog,
    engine_behavior: &str,
    movement_content: &str,
    source_content: &str,
    movement_provider: &str,
    timings: &[ProviderTiming],
    uses_recipe: bool,
    has_q3_product: bool,
) -> Result<InitialConfigurationContent, String> {
    let product = catalog.product(engine_behavior)?;
    let dialect = configuration_dialect(&product.family, &product.edition);
    let movement_dialect = configuration_movement_dialect(timings, movement_provider)?;
    let base = match &product.base_product {
        Some(base) => catalog.product(base)?.content_directory.clone(),
        None => product.content_directory.clone(),
    };
    Ok(InitialConfigurationContent {
        dialect,
        movement_dialect,
        engine_behavior: engine_behavior.to_string(),
        movement_content: movement_content.to_string(),
        source_content: source_content.to_string(),
        has_mod: product.content_directory != base,
        uses_recipe,
        has_q3_product,
    })
}

/// `prepareInitialConfiguration` result (`configuration.ts`, headless):
/// the prepared profile configuration plus the resolved rules and
/// capacity. Image/view settings, script execution, seat profiles and
/// `PreparedStartup::execute` stay host-bound.
pub struct InitialConfigurationResult {
    pub configuration: PreparedProfileConfiguration,
    pub has_mod: bool,
    pub rules: String,
    pub max_clients: usize,
}

/// Prepare the initial configuration (`prepareInitialConfiguration` in
/// `configuration.ts`, headless): resolves the rules default
/// (`options.rules ?? ctf/lrctf -> ctf, else standard`) and the capacity
/// (`q3MapLaunch ?? teamArenaSkirmish ?? defaultCapacity`), then opens
/// the profile configuration. The TS `onPrepared` callback, image,
/// view, shared-archive and launch-override steps stay host-bound.
pub fn prepare_initial_configuration(
    content: &InitialConfigurationContent,
    seats: &[(usize, usize)],
    default_capacity: usize,
    q3_map_max_clients: Option<usize>,
    team_arena_max_clients: Option<usize>,
    campaign: &str,
    explicit_rules: Option<&str>,
) -> InitialConfigurationResult {
    let rules = match explicit_rules {
        Some(rules) => rules.to_string(),
        None if campaign == "ctf" || campaign == "lrctf" => "ctf".to_string(),
        None => "standard".to_string(),
    };
    let max_clients = q3_map_max_clients
        .or(team_arena_max_clients)
        .unwrap_or(default_capacity);
    InitialConfigurationResult {
        configuration: PreparedProfileConfiguration::open(
            content.dialect,
            content.movement_dialect,
            seats,
            max_clients,
        ),
        has_mod: content.has_mod,
        rules,
        max_clients,
    }
}
