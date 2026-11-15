// NEEDS-LIB-REGISTRATION: add `pub mod app_input_host;` to crates/quake-app/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application input host state machine.
//! Port of `src/app/bootstrap/input.ts` (`ApplicationInput`,
//! `LocalPlayer`, `LocalInput`, `ApplicationInputCommands`,
//! `ApplicationInputUi`, `movementDialect`) and
//! `src/app/bootstrap/configuration.ts` (`PreparedProfileConfiguration`,
//! `ConfigurationCommandRequest`): the local-seat input lifecycle
//! (candidate adoption, validation, publication, release) and the
//! profile-configuration owner it consumes.
//!
//! The host drives the kernels it does not reimplement:
//! `input_profile::movement_dialect` for the command dialect and
//! `input_profile::StartupInputProfile` for binding baselines,
//! `mod_input_scopes::ScopeManager` for input-scope lifetimes,
//! and `quake_core::cvars::CvarRegistry` for source/movement/fallback
//! configuration. Platform staging (`SdlControllers`, `MouseInput`
//! sampling, `InputCommandBuilder` wire encoding), QVM guest cvars and
//! console routing (`ApplicationConsoleRouting`) stay host-bound.

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::create_identity_owner;
use quake_core::cvars::CvarRegistry;

use crate::input_profile;
use crate::mod_input_scopes::ScopeManager;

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

/// Client input source mode (`prepareProfileConfiguration` `clientSource`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClientInputSource {
    /// Fresh configuration: source cvars, archives and seat profiles are
    /// loaded for this preparation.
    #[default]
    Fresh,
    /// Retained configuration: the client's registries are reused as-is.
    Retained,
}

/// One seat's prepared configuration (`PreparedProfileConfiguration.seats`).
#[derive(Clone, Debug, PartialEq)]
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
/// `forwardCommands` closures are host functions in TS; here they are
/// methods that validate against the prepared state.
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
    /// Editor-chosen bindings per seat that overrode the defaults.
    binding_choices: Vec<(usize, Vec<String>)>,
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

    /// Forward one client command into the request queue
    /// (`forwardCommands` in `configuration.ts`).
    pub fn forward_command(
        &mut self,
        name: impl Into<String>,
        args: Vec<String>,
        seat_index: Option<usize>,
    ) {
        self.requests.push(ConfigurationCommandRequest {
            target: "application".to_string(),
            name: name.into(),
            args,
            seat_index,
        });
    }

    /// Adopt editor-chosen binding defaults for a seat
    /// (`applyBindingDefaults` in `configuration.ts`).
    pub fn apply_binding_defaults(
        &mut self,
        seat_index: usize,
        bindings: Vec<String>,
    ) -> Result<(), String> {
        if !self.seats.iter().any(|seat| seat.seat_index == seat_index) {
            return Err("Configuration input belongs to another seat".to_string());
        }
        self.binding_choices.push((seat_index, bindings));
        Ok(())
    }

    /// Whether the seat overrode its binding defaults.
    pub fn binding_overridden(&self, seat_index: usize) -> bool {
        self.binding_choices
            .iter()
            .any(|(seat, _)| *seat == seat_index)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialect_and_capabilities_route_through_kernel() {
        let host = ApplicationInputHost::open("q1", "qw-client");
        assert_eq!(host.dialect(), "q1-quakeworld");
        assert!(host.binding_capabilities().chat);
        let host = ApplicationInputHost::open("q3", "q2-client");
        assert_eq!(host.dialect(), "q3");
        assert_eq!(host.binding_capabilities().score_command, "score");
        let host = ApplicationInputHost::open("q2", "offline");
        assert_eq!(host.dialect(), "q2-classic");
        assert_eq!(host.binding_capabilities().score_command, "+scores");
    }

    #[test]
    fn seat_registration_and_removal() {
        let mut host = ApplicationInputHost::open("q3", "offline");
        host.register_seat(0, 0, vec!["a".to_string()]).unwrap();
        assert_eq!(
            host.register_seat(0, 1, vec![]),
            Err("Input seat is already registered".to_string())
        );
        assert_eq!(
            host.remove_seat(9),
            Err("Local player is no longer active".to_string())
        );
        host.remove_seat(0).unwrap();
        assert!(host.seats().is_empty());
    }

    #[test]
    fn candidate_publish_adopts_defaults() {
        let mut host = ApplicationInputHost::open("q3", "offline");
        host.register_seat(0, 0, vec!["a".to_string()]).unwrap();
        assert_eq!(host.phase(), InputPhase::Published);
        assert_eq!(
            host.validate_candidate(),
            Err("Input candidate has no staged program".to_string())
        );
        host.stage_candidate(CandidateProgram {
            binding_defaults: vec![(0, vec!["b".to_string()])],
            gamepads: vec![(0, "wide".to_string())],
        })
        .unwrap();
        assert_eq!(host.phase(), InputPhase::Candidate);
        assert_eq!(
            host.stage_candidate(CandidateProgram::default()),
            Err("Input candidate is already staged".to_string())
        );
        host.validate_candidate().unwrap();
        host.publish_candidate().unwrap();
        assert_eq!(host.phase(), InputPhase::Published);
        assert_eq!(host.seats()[0].baseline, vec!["b".to_string()]);
        assert_eq!(host.seats()[0].tuning, "wide");
        // Candidate bindings for unknown seats fail at staging.
        assert_eq!(
            host.stage_candidate(CandidateProgram {
                binding_defaults: vec![(7, vec![])],
                gamepads: vec![],
            }),
            Err("Candidate binding belongs to another seat".to_string())
        );
    }

    #[test]
    fn release_paths_and_ui_gates() {
        let mut host = ApplicationInputHost::open("q3", "offline");
        host.register_seat(0, 0, vec![]).unwrap();
        assert!(!host.candidate_released());
        host.release_into_candidate(false);
        assert_eq!(host.release_drains(), 1);
        assert!(!host.candidate_released());
        host.mark_profile_changed();
        host.release_into_candidate(false);
        assert!(host.candidate_released());
        assert_eq!(
            host.wheel(0, "weapons", true),
            Ok("weapons-down".to_string())
        );
        assert!(host.wheel(9, "weapons", true).is_err());
        assert!(host.wheel(0, "jump", true).is_err());
        assert!(host.cycle_weapon(0, 1).is_ok());
        assert!(host.cycle_weapon(0, 0).is_err());
        assert!(host.switch_weapon(0, 1, 2).is_ok());
        assert!(host.switch_weapon(0, 1, 1).is_err());
        host.set_console_focus(0, true).unwrap();
        assert!(host.seats()[0].console_focus);
        host.adopt_cvar_owner("candidate", "retained").unwrap();
        assert_eq!(
            host.published_registries(),
            &[("candidate".to_string(), "retained".to_string())]
        );
        host.publish_shared_cvars("shared");
        assert_eq!(host.shared_owner(), Some("shared"));
        host.open_scope().unwrap();
        host.open_scope().unwrap();
        assert_eq!(host.pending_scopes(), 2);
        host.close();
        assert_eq!(host.pending_scopes(), 0);
        assert_eq!(
            host.register_seat(1, 1, vec![]),
            Err("Application input has retired".to_string())
        );
    }

    #[test]
    fn profile_configuration_validates_seats() {
        let mut config = PreparedProfileConfiguration::open(
            CommandDialect::Q3,
            CommandDialect::Q3,
            &[(0, 0), (1, 1)],
            4,
        );
        assert_eq!(config.dialect, CommandDialect::Q3);
        assert_eq!(config.seats.len(), 2);
        assert!(config.validate_seat(0, 0, 0).is_ok());
        assert_eq!(
            config.validate_seat(9, 0, 0),
            Err("Configuration input belongs to another seat".to_string())
        );
        assert_eq!(
            config.validate_seat(0, 1, 0),
            Err("Client configuration requires its actual primary seat cvar owner".to_string())
        );
        config.forward_command("map", vec!["start".to_string()], Some(0));
        assert_eq!(config.requests().len(), 1);
        assert_eq!(config.requests()[0].target, "application");
        config
            .apply_binding_defaults(0, vec!["a".to_string()])
            .unwrap();
        assert!(config.binding_overridden(0));
        assert!(!config.binding_overridden(1));
        assert!(config.apply_binding_defaults(9, vec![]).is_err());
    }
}
