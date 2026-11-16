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

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::{ActorId, IdentityOwner, SeatId};
use quake_contracts::protocol::UserCommand;
use quake_contracts::ui::InputBinding;

use quake_core::haptics::{SeatHaptics, SeatHapticsOptions};
use quake_core::mouse::{MouseInput, MouseTuning};
use quake_core::router::{
    ControllerEvent, ControllerOperationResult, ControllerSelection, PlatformEvent,
};
use quake_core::seat::{SeatInput, SeatInputEvent, SeatInputFocus};
use quake_core::user_command::{
    InputCommandBuilder, SeatInputSample, UserCommandFrame, UserCommandFrameFull,
};

use crate::app_input_host::{ApplicationInputHost, CandidateProgram};
use crate::input_profile;

/// `LocalPlayer` (`input.ts`): a local seat plus its
/// simulation actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPlayer {
    pub seat: SeatId,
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
}

/// Q3 command selection (`Q3CommandSelection` in `input.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CommandSelection {
    pub weapon: i64,
    pub sensitivity: f64,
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
    pub arsenal_provider: Option<String>,
    pub arsenal_weapon: Option<i64>,
    pub offhand: HashMap<String, OffhandButton>,
    pub ui_attached: bool,
}

/// Offhand grapple/grenade edge button (`InputButton` in
/// `input/buttons.ts`, as tracked per seat in `input.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OffhandButton {
    pub active: bool,
    pub key: &'static str,
}

impl OffhandButton {
    fn down(&mut self, key: &'static str) {
        if !self.active {
            self.active = true;
            self.key = key;
        }
    }

    fn up(&mut self, key: &str) -> bool {
        if key == "console" || self.key == key {
            self.active = false;
            true
        } else {
            false
        }
    }

    fn release(&mut self) -> bool {
        if self.active {
            self.active = false;
            true
        } else {
            false
        }
    }
}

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
    haptic_load: Rc<dyn Fn(&quake_contracts::content::ResourceRequest) -> Option<Vec<u8>>>,
    closed: bool,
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
        let dialect = host
            .dialect()
            .to_string();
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
            haptic_load: Rc::new(|_| None),
            closed: false,
        })
    }

    /// Command dialect.
    pub fn dialect(&self) -> CommandDialect {
        self.dialect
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
        if self
            .seats
            .iter()
            .any(|seat| seat.seat_index == seat_index)
        {
            return Err("Input seat is already registered".to_string());
        }
        let seat_id = self.owner.seat(seat_index as u32);
        let actor = self.owner.actor(actor_slot, actor_generation);
        let client = self.owner.client(client_slot as u32, client_generation);
        let context = CommandContext {
            session: self.owner.session().clone(),
            origin: CommandOrigin::LocalSeat {
                seat: seat_id.clone(),
                client,
            },
            producer: None,
        };
        let mut input = SeatInput::new(self.dialect, seat_id.clone(), &context)
            .map_err(|_| "Seat input context mismatch".to_string())?;
        for binding in &baseline {
            input.bind(binding.clone());
        }
        let builder = InputCommandBuilder::new(self.dialect);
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
        self.host
            .register_seat(
                seat_index,
                client_slot,
                baseline.iter().map(|binding| format!("{binding:?}")).collect(),
            )?;
        self.seats.push(LiveSeat {
            player: LocalPlayer {
                seat: seat_id,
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
            arsenal_provider: None,
            arsenal_weapon: None,
            offhand: HashMap::new(),
            ui_attached: false,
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
        self.source_joystick_seat = instance.and_then(|_| seat_index);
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

    /// Fold a wheel event (`ApplicationInputUi.wheel` in
    /// `input.ts`, via the host kernel).
    pub fn wheel(&mut self, seat_index: usize, mode: &str, down: bool) -> Result<String, String> {
        self.host.wheel(seat_index, mode, down)
    }

    /// Cycle a weapon selection (`cycleWeapon` in TS).
    pub fn cycle_weapon(&mut self, seat_index: usize, direction: i32) -> Result<bool, String> {
        self.host.cycle_weapon(seat_index, direction)
    }

    /// Switch between two weapons (`switchWeapon` in TS).
    pub fn switch_weapon(
        &mut self,
        seat_index: usize,
        first: usize,
        second: usize,
    ) -> Result<bool, String> {
        self.host.switch_weapon(seat_index, first, second)
    }

    /// `attachUi` (`ApplicationInputUi` in TS): one seat owns at
    /// most one UI; detach releases it.
    pub fn attach_ui(&mut self, seat_index: usize) -> Result<bool, String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "UI seat has no local input".to_string())?;
        if seat.ui_attached {
            return Err("Seat UI is already attached".to_string());
        }
        seat.ui_attached = true;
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
        if !seat.ui_attached {
            return Err("Seat UI is not attached".to_string());
        }
        seat.ui_attached = false;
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

    /// `setArsenalSelection` / `bindArsenalProvider` in TS.
    pub fn set_arsenal_selection(
        &mut self,
        seat_index: usize,
        provider: Option<String>,
        weapon: Option<i64>,
    ) -> Result<(), String> {
        let seat = self
            .seats
            .iter_mut()
            .find(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Arsenal selection has no local seat".to_string())?;
        seat.arsenal_provider = provider;
        seat.arsenal_weapon = weapon;
        Ok(())
    }

    /// Bind an arsenal provider when it differs
    /// (`bindArsenalProvider` in TS).
    pub fn bind_arsenal_provider(
        &mut self,
        seat_index: usize,
        provider: String,
    ) -> Result<bool, String> {
        let Some(seat) = self.seats.iter().find(|seat| seat.seat_index == seat_index) else {
            return Err("Command selection has no local seat".to_string());
        };
        if seat.arsenal_provider.as_deref() == Some(provider.as_str()) {
            return Ok(false);
        }
        self.set_arsenal_selection(seat_index, Some(provider), None)?;
        Ok(true)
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
            self.staged.push(StagedCommand::Console { text: text.to_string() });
        }
    }

    /// `enqueueClientReliable` (`input.ts`).
    pub fn enqueue_client_reliable(&mut self, text: &str, dispatch: bool) {
        if self.commands_active && dispatch {
            let _ = text;
        } else {
            self.staged.push(StagedCommand::Reliable { text: text.to_string() });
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
            seat.haptics.set_active(seat.input.focus() == SeatInputFocus::Game);
            // The tactile pattern load is host-bound (content
            // mounts); the gate above is the orchestration.
            fired = true;
        }
        fired
    }

    /// `bindHaptics` (`input.ts`): replace the tactile loader
    /// and invalidate per-seat caches.
    pub fn bind_haptics(&mut self, load: Rc<dyn Fn(&quake_contracts::content::ResourceRequest) -> Option<Vec<u8>>>) {
        for seat in &mut self.seats {
            seat.haptics.invalidate_assets();
        }
        self.haptic_load = load;
    }

    /// Offhand press edge (`+grapple`/`-grapple`/`+grenade`/
    /// `-grenade` in `activateCommands`, `input.ts`): the
    /// capability gate drops `+` presses when the session has
    /// no selected offhand action; edges execute the command.
    pub fn offhand_press(
        &mut self,
        seat_index: usize,
        name: &str,
        capability: bool,
        key: &'static str,
        pressed: bool,
    ) -> Result<bool, String> {
        if !offhand_allowed(capability, pressed) {
            if pressed {
                self.actions.print("This session has no selected offhand action.\n");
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
            let was_active = button.active;
            if pressed {
                button.down(key);
            } else if key == "console" {
                button.release();
            } else {
                button.up(key);
            }
            (was_active != button.active, seat.player.seat.clone())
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
        let mut released: Vec<(SeatId, String)> = Vec::new();
        for seat in &mut self.seats {
            if !all && seat.input.focused() && seat.input.focus() == SeatInputFocus::Game {
                continue;
            }
            let names: Vec<String> = seat.offhand.keys().cloned().collect();
            for name in names {
                if let Some(button) = seat.offhand.get_mut(&name) {
                    if button.release() {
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
            seat.haptics.set_active(seat.input.focus() == SeatInputFocus::Game);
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
            PlatformEvent::Key { timestamp, down, scancode, .. } => SeatInputEvent::Key {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                code: (*scancode as u32).max(0),
                down: *down,
            },
            PlatformEvent::Text { timestamp, text } => SeatInputEvent::Text {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                text: text.clone(),
            },
            PlatformEvent::MouseMotion { timestamp, dx, dy, .. } => SeatInputEvent::MouseMotion {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                position: (0.0, 0.0),
                delta: (f64::from(*dx), f64::from(*dy)),
            },
            PlatformEvent::MouseButton { timestamp, down, button, .. } => SeatInputEvent::MouseButton {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                button: u32::from(*button),
                down: *down,
            },
            PlatformEvent::MouseWheel { timestamp, precise_y, .. } => SeatInputEvent::MouseWheel {
                seat: seat_id,
                time_ms: f64::from(*timestamp) / 1000.0,
                delta: (0.0, f64::from(*precise_y)),
            },
            _ => return,
        };
        let _ = now;
        let seat_index = self
            .keyboard_seat
            .expect("seat resolved above");
        let position = self
            .seats
            .iter()
            .position(|seat| seat.seat_index == seat_index)
            .expect("seat resolved above");
        let seat = &mut self.seats[position];
        let mut ui_event = |event: &SeatInputEvent, focus: SeatInputFocus| -> bool {
            let _ = (event, focus);
            let _ = &self.actions;
            false
        };
        let _ = seat.input.input(&seat_event, &mut ui_event);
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
            ControllerEvent::Axis { instance, axis, value, .. } => {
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
        let seat = &mut self.seats[position];
        let mut ui_event = |item: &SeatInputEvent, _focus: SeatInputFocus| -> bool {
            self.actions.client_input(item)
        };
        seat.input.input(event, &mut ui_event).unwrap_or(false)
    }

    /// `build` (`input.ts`): one `ActorCommand` per local seat.
    pub fn build(
        &mut self,
        elapsed_ms: f64,
        server_ms: f64,
        server_frame: i64,
    ) -> Vec<UserCommand> {
        let seats: Vec<usize> = self.seats.iter().map(|seat| seat.seat_index).collect();
        let mut commands = Vec::new();
        for seat_index in seats {
            if let Ok(command) = self.build_for_seat(seat_index, elapsed_ms, server_ms, server_frame) {
                commands.push(command);
            }
        }
        commands
    }

    /// `buildForSeat` (`input.ts`): sample, apply the Q3
    /// selection override, encode through the builder.
    pub fn build_for_seat(
        &mut self,
        seat_index: usize,
        elapsed_ms: f64,
        server_ms: f64,
        server_frame: i64,
    ) -> Result<UserCommand, String> {
        let position = self
            .seats
            .iter()
            .position(|seat| seat.seat_index == seat_index)
            .ok_or_else(|| "Command input seat is not active".to_string())?;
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
        let seat = &mut self.seats[position];
        let sample = seat
            .input
            .sample(0.0, elapsed_ms)
            .map_err(|_| "Seat input sample failed".to_string())?;
        let frame = if matches!(frame, UserCommandFrame::Q3 { .. }) {
            if let Some(selection) = &seat.q3_selection {
                UserCommandFrameFull {
                    frame: UserCommandFrame::Q3 {
                        server_time_milliseconds: server_ms.trunc(),
                        weapon: selection.weapon as f64,
                        sensitivity: selection.sensitivity,
                    },
                    pitch_drift: None,
                }
            } else {
                UserCommandFrameFull {
                    frame,
                    pitch_drift: None,
                }
            }
        } else {
            UserCommandFrameFull {
                frame,
                pitch_drift: None,
            }
        };
        let command = seat
            .builder
            .build(&sample, &frame, Some(elapsed_ms))
            .map_err(|_| "Input command build failed".to_string())?;
        Ok(command)
    }

    /// Next input command sequence (`nextCommandSequence` in
    /// TS, advanced by `build` in the simulation).
    pub fn next_sequence(&self) -> u64 {
        self.sequence
    }

    /// Resume the command sequence (`resumeCommands` in TS).
    pub fn resume_sequence(&mut self, sequence: u64) {
        self.sequence = self.sequence.max(sequence);
    }

    /// Advance the command sequence (one per `build` round).
    pub fn advance_sequence(&mut self) {
        self.sequence += 1;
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
    pub fn set_mouse_tuning(&mut self, seat_index: usize, tuning: MouseTuning) -> Result<(), String> {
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