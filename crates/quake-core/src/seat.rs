// SPDX-License-Identifier: GPL-2.0-or-later
//! Per-seat binding and CL_KeyState flow derived from Quake I/II/III
//! cl_input.c.
//! Port of `src/input/seat.ts` (state machine + sampling + command execution).
//! Action targets drive `InputButton`; command targets split via
//! `command_separator_offset` and dispatch `+`/`-` lines plus plain lines
//! through the injected `CommandBuffer` sink (host seam `CommandAppender`).

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::SeatId;
use quake_contracts::ui::{
    AxisDirection, ControllerAxis, InputBinding, InputBindingTarget, PhysicalInput,
};

use crate::binding_store::physical_input_key;
use crate::command_buffer::CommandBuffer;
use crate::command_text::{command_separator_offset, source_command_text};
use crate::gamepad::GamepadInput;
use crate::input_buttons::{ButtonTiming, InputButton};
use crate::key_codes::KeyCode;
use crate::mouse_buttons::quake_mouse_button;
use crate::user_command::{ButtonSample, SeatInputSample, SourceAction};

/// Host seam for `CommandBuffer::append` (`Pick<CommandBuffer,"append">`).
/// `None` means no command sink (action-only seats).
pub trait CommandAppender {
    fn append(&mut self, text: &str);
}

impl CommandAppender for CommandBuffer {
    fn append(&mut self, text: &str) {
        CommandBuffer::append(self, text);
    }
}

/// Adapter for closures.
pub struct ClosureAppender<F: FnMut(&str)>(pub F);
impl<F: FnMut(&str)> CommandAppender for ClosureAppender<F> {
    fn append(&mut self, text: &str) {
        (self.0)(text);
    }
}

#[path = "seat_goldens.rs"]
mod seat_goldens;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeatInputFocus {
    Game,
    Menu,
    Console,
    Chat { team: bool },
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SeatInputEvent {
    Key {
        seat: SeatId,
        time_ms: f64,
        code: u32,
        down: bool,
    },
    Text {
        seat: SeatId,
        time_ms: f64,
        text: String,
    },
    MouseMotion {
        seat: SeatId,
        time_ms: f64,
        position: (f64, f64),
        delta: (f64, f64),
    },
    MouseButton {
        seat: SeatId,
        time_ms: f64,
        button: u32,
        down: bool,
    },
    MouseWheel {
        seat: SeatId,
        time_ms: f64,
        delta: (f64, f64),
    },
    ControllerButton {
        seat: SeatId,
        time_ms: f64,
        device: u32,
        button: u32,
        down: bool,
    },
    ControllerAxis {
        seat: SeatId,
        time_ms: f64,
        device: u32,
        axis: ControllerAxis,
        value: f64,
    },
    Focus {
        seat: SeatId,
        time_ms: f64,
        focused: bool,
    },
}

impl SeatInputEvent {
    pub fn seat(&self) -> &SeatId {
        match self {
            SeatInputEvent::Key { seat, .. } => seat,
            SeatInputEvent::Text { seat, .. } => seat,
            SeatInputEvent::MouseMotion { seat, .. } => seat,
            SeatInputEvent::MouseButton { seat, .. } => seat,
            SeatInputEvent::MouseWheel { seat, .. } => seat,
            SeatInputEvent::ControllerButton { seat, .. } => seat,
            SeatInputEvent::ControllerAxis { seat, .. } => seat,
            SeatInputEvent::Focus { seat, .. } => seat,
        }
    }

    pub fn time_ms(&self) -> f64 {
        match self {
            SeatInputEvent::Key { time_ms, .. } => *time_ms,
            SeatInputEvent::Text { time_ms, .. } => *time_ms,
            SeatInputEvent::MouseMotion { time_ms, .. } => *time_ms,
            SeatInputEvent::MouseButton { time_ms, .. } => *time_ms,
            SeatInputEvent::MouseWheel { time_ms, .. } => *time_ms,
            SeatInputEvent::ControllerButton { time_ms, .. } => *time_ms,
            SeatInputEvent::ControllerAxis { time_ms, .. } => *time_ms,
            SeatInputEvent::Focus { time_ms, .. } => *time_ms,
        }
    }
}

fn command_key(input: &PhysicalInput) -> u32 {
    match *input {
        PhysicalInput::Key { code } => code,
        PhysicalInput::MouseButton { button } => {
            KeyCode::Mouse1 as u32 + quake_mouse_button(button as i64) as u32 - 1
        }
        PhysicalInput::ControllerButton { device, button } => 65536 + device * 64 + button,
        PhysicalInput::ControllerAxis {
            device,
            axis,
            direction,
        } => {
            const AXES: [ControllerAxis; 6] = [
                ControllerAxis::LeftX,
                ControllerAxis::LeftY,
                ControllerAxis::RightX,
                ControllerAxis::RightY,
                ControllerAxis::LeftTrigger,
                ControllerAxis::RightTrigger,
            ];
            let index = AXES
                .iter()
                .position(|name| *name == axis)
                .unwrap_or(usize::MAX);
            65536
                + device * 64
                + 32
                + index as u32 * 2
                + if direction == AxisDirection::Positive {
                    1
                } else {
                    0
                }
        }
    }
}

struct UiBinding {
    focus: SeatInputFocus,
    active: bool,
    previous: Option<usize>,
}

pub struct SeatInput {
    dialect: CommandDialect,
    seat: SeatId,
    gamepad: GamepadInput,
    focus: SeatInputFocus,
    window_focused: bool,
    table: Vec<InputBinding>,
    held: HashMap<String, (PhysicalInput, Option<InputBindingTarget>)>,
    buttons: HashMap<SourceAction, InputButton>,
    mouse: (f64, f64),
    wheel_remainder: f64,
    pending_impulse: u32,
    ui_bindings: Vec<UiBinding>,
    ui_top: Option<usize>,
    commands: Option<Rc<std::cell::RefCell<dyn CommandAppender>>>,
    session: quake_contracts::identity::SessionId,
}

impl SeatInput {
    pub fn new(
        dialect: CommandDialect,
        seat: SeatId,
        context: &CommandContext,
    ) -> Result<Self, SeatError> {
        match &context.origin {
            CommandOrigin::LocalSeat {
                seat: origin_seat, ..
            } if origin_seat.equals(&seat) && context.session.belongs_to(seat.token()) => {}
            _ => return Err(SeatError::ContextMismatch),
        }
        Ok(Self {
            dialect,
            seat,
            gamepad: GamepadInput::new().map_err(|_| SeatError::GamepadTuning)?,
            focus: SeatInputFocus::Game,
            window_focused: true,
            table: Vec::new(),
            held: HashMap::new(),
            buttons: HashMap::new(),
            mouse: (0.0, 0.0),
            wheel_remainder: 0.0,
            pending_impulse: 0,
            ui_bindings: Vec::new(),
            ui_top: None,
            commands: None,
            session: context.session.clone(),
        })
    }

    pub fn dialect(&self) -> CommandDialect {
        self.dialect
    }

    pub fn seat_id(&self) -> SeatId {
        self.seat.clone()
    }

    pub fn set_commands(&mut self, commands: Option<Rc<std::cell::RefCell<dyn CommandAppender>>>) {
        self.commands = commands;
    }

    pub fn set_command_buffer(&mut self, commands: Rc<CommandBuffer>) {
        self.commands = Some(Rc::new(std::cell::RefCell::new(ClosureAppender(move |text: &str| {
            commands.append(text);
        }))));
    }

    pub fn gamepad_clear_calibration(&mut self) {
        self.gamepad.cancel_gyro_calibration();
    }

    pub fn gamepad_calibration(&self) -> crate::gamepad::GyroCalibrationState {
        self.gamepad.gyro_calibration()
    }

    pub fn gamepad_gyro_enabled(&self) -> bool {
        self.gamepad.gyro_enabled()
    }

    pub fn set_gyro_tuning(&mut self, enabled: bool) {
        self.gamepad.set_gyro_enabled(enabled);
    }

    pub fn begin_gyro_calibration(&mut self) {
        self.gamepad.begin_gyro_calibration();
    }

    pub fn gamepad_cancel_calibration(&mut self) {
        self.gamepad.cancel_gyro_calibration();
    }

    pub fn gamepad_reset_calibration(&mut self) {
        self.gamepad.reset_gyro_calibration();
    }

    pub fn gamepad_axis(&mut self, axis: ControllerAxis, value: f64) {
        self.gamepad.axis(axis, value);
    }

    pub fn focus(&self) -> SeatInputFocus {
        self.focus
    }

    pub fn focused(&self) -> bool {
        self.window_focused
    }

    pub fn bindings(&self) -> &[InputBinding] {
        &self.table
    }

    pub fn is_down(&self, input: &PhysicalInput) -> bool {
        self.held.contains_key(&physical_input_key(input))
    }

    pub fn bind(&mut self, binding: InputBinding) {
        let key = physical_input_key(&binding.input);
        if let Some(existing) = self
            .table
            .iter_mut()
            .find(|entry| physical_input_key(&entry.input) == key)
        {
            existing.target = binding.target;
        } else {
            self.table.push(binding);
        }
    }

    pub fn unbind(&mut self, input: &PhysicalInput) {
        let key = physical_input_key(input);
        self.table
            .retain(|entry| physical_input_key(&entry.input) != key);
    }

    pub fn unbind_all(&mut self) {
        self.table.clear();
    }

    pub fn binding(&self, input: &PhysicalInput) -> Option<&InputBindingTarget> {
        let key = physical_input_key(input);
        self.table
            .iter()
            .find(|entry| physical_input_key(&entry.input) == key)
            .map(|entry| &entry.target)
    }

    pub fn remap_controller_bindings(&mut self, device: u32) {
        let bindings = self.table.clone();
        for binding in bindings {
            let updated = match binding.input {
                PhysicalInput::ControllerButton { button, .. } => {
                    PhysicalInput::ControllerButton { device, button }
                }
                PhysicalInput::ControllerAxis {
                    axis, direction, ..
                } => PhysicalInput::ControllerAxis {
                    device,
                    axis,
                    direction,
                },
                _ => continue,
            };
            self.unbind(&binding.input);
            self.bind(InputBinding {
                input: updated,
                target: binding.target,
            });
        }
    }

    pub fn set_focus(&mut self, focus: SeatInputFocus, now_milliseconds: f64) {
        self.release(now_milliseconds);
        self.focus = focus;
    }

    pub fn has_held_input(&self) -> bool {
        !self.held.is_empty() || self.buttons.values().any(|button| button.active())
    }

    pub fn set_profile(&mut self, dialect: CommandDialect) -> Result<(), SeatError> {
        if self.dialect == dialect {
            return Ok(());
        }
        if self.has_held_input() {
            return Err(SeatError::HeldInput);
        }
        self.dialect = dialect;
        Ok(())
    }

    pub fn set_impulse(&mut self, value: i64) -> Result<(), SeatError> {
        if !(0..=255).contains(&value) {
            return Err(SeatError::ImpulseRange);
        }
        self.pending_impulse = value as u32;
        Ok(())
    }

    pub fn button(&mut self, action: SourceAction) -> &mut InputButton {
        self.buttons.entry(action).or_insert_with(InputButton::new)
    }

    pub fn command_button(
        &mut self,
        action: SourceAction,
        key: &str,
        down: bool,
        time_milliseconds: f64,
    ) {
        let button = self.button(action);
        if down {
            button.down(key, time_milliseconds);
        } else {
            button.up(key, time_milliseconds);
        }
    }

    pub fn input(
        &mut self,
        event: &SeatInputEvent,
        ui_event: &mut impl FnMut(&SeatInputEvent, SeatInputFocus) -> bool,
    ) -> Result<bool, SeatError> {
        if event.seat() != &self.seat {
            return Err(SeatError::WrongSeat);
        }
        let time = event.time_ms();
        if !time.is_finite() || time < 0.0 {
            return Err(SeatError::Timestamp);
        }
        if let SeatInputEvent::Focus { focused, .. } = event {
            self.window_focused = *focused;
            if !focused {
                self.release(time);
            }
            return Ok(ui_event(event, self.focus));
        }
        if !self.window_focused {
            return Ok(false);
        }
        let consumed = ui_event(event, self.focus);
        match event {
            SeatInputEvent::Key { code, down, .. } => {
                self.digital(&PhysicalInput::Key { code: *code }, *down, time, consumed);
            }
            SeatInputEvent::MouseButton { button, down, .. } => {
                self.digital(
                    &PhysicalInput::MouseButton { button: *button },
                    *down,
                    time,
                    consumed,
                );
            }
            SeatInputEvent::ControllerButton {
                device,
                button,
                down,
                ..
            } => {
                self.digital(
                    &PhysicalInput::ControllerButton {
                        device: *device,
                        button: *button,
                    },
                    *down,
                    time,
                    consumed,
                );
            }
            SeatInputEvent::ControllerAxis {
                device,
                axis,
                value,
                ..
            } => {
                self.gamepad.preview_axis(*axis, *value);
                if !consumed && self.focus == SeatInputFocus::Game {
                    self.gamepad.axis(*axis, *value);
                }
                for direction in [AxisDirection::Negative, AxisDirection::Positive] {
                    let dir_value = if direction == AxisDirection::Positive {
                        *value
                    } else {
                        -*value
                    };
                    let threshold = self.gamepad_trigger_threshold();
                    self.digital(
                        &PhysicalInput::ControllerAxis {
                            device: *device,
                            axis: *axis,
                            direction,
                        },
                        dir_value > threshold,
                        time,
                        consumed,
                    );
                }
            }
            SeatInputEvent::MouseMotion { delta, .. } => {
                if !consumed && self.focus == SeatInputFocus::Game {
                    self.mouse.0 += delta.0;
                    self.mouse.1 += delta.1;
                }
            }
            SeatInputEvent::MouseWheel { delta, .. } => {
                if delta.1 != 0.0 && delta.1.signum() != self.wheel_remainder.signum() {
                    self.wheel_remainder = 0.0;
                }
                let total = self.wheel_remainder + delta.1;
                let notches = total.abs().trunc();
                self.wheel_remainder = total - total.signum() * notches;
                let code = if total > 0.0 {
                    KeyCode::MouseWheelUp as u32
                } else {
                    KeyCode::MouseWheelDown as u32
                };
                for _ in 0..notches as u64 {
                    self.digital(&PhysicalInput::Key { code }, true, time, consumed);
                    self.digital(&PhysicalInput::Key { code }, false, time, false);
                }
            }
            SeatInputEvent::Text { .. } | SeatInputEvent::Focus { .. } => {}
        }
        Ok(consumed || self.focus == SeatInputFocus::Game)
    }

    fn gamepad_trigger_threshold(&self) -> f64 {
        crate::gamepad::DEFAULT_GAMEPAD_TUNING.trigger_threshold
    }

    fn run_binding(
        &mut self,
        input: &PhysicalInput,
        target: &InputBindingTarget,
        down: bool,
        time: f64,
    ) {
        match target {
            InputBindingTarget::Action { action } => {
                let key = physical_input_key(input);
                self.command_button(SourceAction::Input(*action), &key, down, time);
            }
            InputBindingTarget::Command { text } => {
                let key = command_key(input);
                let mut had_button = false;
                let mut remaining = source_command_text(text);
                while !remaining.is_empty() {
                    let offset = command_separator_offset(&remaining, self.dialect);
                    let segment_raw = remaining[..offset.min(remaining.len())].to_string();
                    remaining = if offset < remaining.len() {
                        remaining[offset + 1..].to_string()
                    } else {
                        String::new()
                    };
                    let segment = segment_raw.trim().to_string();
                    if segment.is_empty() {
                        continue;
                    }
                    if let Some(stripped) = segment.strip_prefix('+') {
                        if let Some(commands) = &self.commands {
                            let sign = if down { "+" } else { "-" };
                            let line = format!("{}{} {} {}\n", sign, stripped, key, time.trunc() as i64);
                            commands.borrow_mut().append(&line);
                        }
                        had_button = true;
                    } else if down || had_button {
                        if let Some(commands) = &self.commands {
                            let line = format!("{}\n", segment);
                            commands.borrow_mut().append(&line);
                        }
                    }
                }
            }
        }
    }

    fn digital(&mut self, input: &PhysicalInput, down: bool, time: f64, consumed: bool) {
        let key = physical_input_key(input);
        if down {
            if self.held.contains_key(&key) {
                return;
            }
            let target = if !consumed && self.focus == SeatInputFocus::Game && self.window_focused {
                self.binding(input).cloned()
            } else {
                None
            };
            self.held.insert(key.clone(), (*input, target.clone()));
            if let Some(target) = target {
                self.run_binding(input, &target, true, time);
            }
        } else if let Some((held_input, target)) = self.held.remove(&key) {
            if let Some(target) = target {
                self.run_binding(&held_input, &target, false, time);
            }
        }
    }

    pub fn gyro(&mut self, value: [f64; 3], time_milliseconds: f64) {
        if self.window_focused {
            let _ = self
                .gamepad
                .gyro(value, time_milliseconds, self.focus == SeatInputFocus::Game);
        }
    }

    pub fn release_device(
        &mut self,
        device: u32,
        time: f64,
        ui_event: &mut impl FnMut(&SeatInputEvent, SeatInputFocus) -> bool,
    ) {
        let keys: Vec<String> = self
            .held
            .iter()
            .filter(|(_, (input, _))| {
                matches!(input, PhysicalInput::ControllerButton { device: current, .. } | PhysicalInput::ControllerAxis { device: current, .. } if *current == device)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            if let Some((input, target)) = self.held.remove(&key) {
                if let Some(target) = target {
                    self.run_binding(&input, &target, false, time);
                }
            }
        }
        let zero = SeatInputEvent::ControllerAxis {
            seat: self.seat.clone(),
            time_ms: time,
            device,
            axis: ControllerAxis::LeftX,
            value: 0.0,
        };
        ui_event(&zero, self.focus);
        let zero = SeatInputEvent::ControllerAxis {
            seat: self.seat.clone(),
            time_ms: time,
            device,
            axis: ControllerAxis::LeftY,
            value: 0.0,
        };
        ui_event(&zero, self.focus);
        self.gamepad.clear();
        self.gamepad.reset_gyro_calibration();
    }

    pub fn release(&mut self, time: f64) {
        let held: Vec<(PhysicalInput, Option<InputBindingTarget>)> =
            self.held.values().cloned().collect();
        for (input, target) in held {
            if let Some(target) = target {
                self.run_binding(&input, &target, false, time);
            }
        }
        self.held.clear();
        let buttons: Vec<SourceAction> = self.buttons.keys().copied().collect();
        for action in buttons {
            let button = self.buttons.get_mut(&action).unwrap();
            button.release(time);
        }
        self.gamepad.clear();
        self.mouse = (0.0, 0.0);
        self.pending_impulse = 0;
    }

    pub fn sample(
        &mut self,
        now_milliseconds: f64,
        frame_milliseconds: f64,
    ) -> Result<SeatInputSample, SeatError> {
        if !now_milliseconds.is_finite()
            || !frame_milliseconds.is_finite()
            || frame_milliseconds <= 0.0
        {
            return Err(SeatError::FrameDuration);
        }
        let timing = match self.dialect {
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld => ButtonTiming::Q1,
            CommandDialect::Q3 => ButtonTiming::Q3,
            _ => ButtonTiming::Q2,
        };
        let mut buttons = Vec::new();
        for (action, button) in self.buttons.iter_mut() {
            let pressed = button.pressed();
            let active = button.active();
            let fraction = button.sample(timing, now_milliseconds, frame_milliseconds);
            buttons.push(ButtonSample {
                action: *action,
                fraction,
                active,
                pressed,
            });
        }
        let gamepad = self.gamepad.sample(frame_milliseconds);
        let mouse = self.mouse;
        let impulse = self.pending_impulse;
        self.mouse = (0.0, 0.0);
        self.pending_impulse = 0;
        Ok(SeatInputSample {
            focus_game: self.focus == SeatInputFocus::Game,
            buttons,
            mouse,
            gamepad_move: gamepad.move_,
            gamepad_look_degrees: gamepad.look_degrees,
            impulse: impulse as f64,
            any_key_down: self.held.len() as f64,
            frame_milliseconds,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeatError {
    ContextMismatch,
    GamepadTuning,
    WrongSeat,
    Timestamp,
    HeldInput,
    ImpulseRange,
    FrameDuration,
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::ui::InputAction;

    fn context(dialect: CommandDialect) -> (CommandContext, SeatId) {
        let owner = create_identity_owner("seat-test");
        let seat = owner.seat(0);
        let client = owner.client(0, 0);
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalSeat {
                seat: seat.clone(),
                client,
            },
            producer: None,
        };
        (ctx, seat)
    }

    fn action_name(action: SourceAction) -> String {
        match action {
            SourceAction::Input(action) => action.name().to_string(),
            SourceAction::TurnLeft => "turn-left".to_string(),
            SourceAction::TurnRight => "turn-right".to_string(),
            SourceAction::LookUp => "look-up".to_string(),
            SourceAction::LookDown => "look-down".to_string(),
            SourceAction::Strafe => "strafe".to_string(),
            SourceAction::Mlook => "mlook".to_string(),
            SourceAction::Klook => "klook".to_string(),
            SourceAction::Holster => "holster".to_string(),
            SourceAction::Button(index) => format!("button{index}"),
        }
    }

    fn num(value: f64) -> String {
        if value.is_nan() {
            return "NaN".to_string();
        }
        if value == f64::INFINITY {
            return "Infinity".to_string();
        }
        if value == f64::NEG_INFINITY {
            return "-Infinity".to_string();
        }
        if value == 0.0 {
            return "0".to_string();
        }
        let magnitude = value.abs();
        if magnitude >= 1e-6 && magnitude < 1e21 {
            format!("{value}")
        } else {
            let scientific = format!("{value:e}");
            if scientific.contains("e-") {
                scientific
            } else {
                scientific.replace('e', "e+")
            }
        }
    }

    fn run_case(case: &seat_goldens::SeatCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let mut ui = |_: &SeatInputEvent, _: SeatInputFocus| false;
        match case.name {
            "bind-key-sample" => {
                let (ctx, seat) = context(CommandDialect::Q3);
                let mut input = SeatInput::new(CommandDialect::Q3, seat.clone(), &ctx).unwrap();
                input.bind(InputBinding {
                    input: PhysicalInput::Key { code: 119 },
                    target: InputBindingTarget::Action {
                        action: InputAction::Forward,
                    },
                });
                let press = input
                    .input(
                        &SeatInputEvent::Key {
                            seat: seat.clone(),
                            time_ms: 100.0,
                            code: 119,
                            down: true,
                        },
                        &mut ui,
                    )
                    .unwrap();
                let sampled = input.sample(116.0, 16.0).unwrap();
                let release = input
                    .input(
                        &SeatInputEvent::Key {
                            seat: seat.clone(),
                            time_ms: 200.0,
                            code: 119,
                            down: false,
                        },
                        &mut ui,
                    )
                    .unwrap();
                obs.push(("press".to_string(), press.to_string()));
                obs.push((
                    "sample".to_string(),
                    format!(
                        "any={};buttons={}",
                        num(sampled.any_key_down),
                        sampled
                            .buttons
                            .iter()
                            .map(|b| format!(
                                "{}:{},{},{}",
                                action_name(b.action),
                                num(b.fraction),
                                b.active,
                                b.pressed
                            ))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                ));
                obs.push(("release".to_string(), release.to_string()));
                obs.push((
                    "held".to_string(),
                    input.is_down(&PhysicalInput::Key { code: 119 }).to_string(),
                ));
            }
            "mouse-motion-wheel" => {
                let (ctx, seat) = context(CommandDialect::Q3);
                let mut input = SeatInput::new(CommandDialect::Q3, seat.clone(), &ctx).unwrap();
                input
                    .input(
                        &SeatInputEvent::MouseMotion {
                            seat: seat.clone(),
                            time_ms: 100.0,
                            position: (5.0, 5.0),
                            delta: (3.0, 4.0),
                        },
                        &mut ui,
                    )
                    .unwrap();
                input
                    .input(
                        &SeatInputEvent::MouseWheel {
                            seat: seat.clone(),
                            time_ms: 110.0,
                            delta: (0.0, 2.5),
                        },
                        &mut ui,
                    )
                    .unwrap();
                let sampled = input.sample(116.0, 16.0).unwrap();
                obs.push((
                    "mouse".to_string(),
                    format!("{},{}", num(sampled.mouse.0), num(sampled.mouse.1)),
                ));
                obs.push(("any".to_string(), num(sampled.any_key_down)));
            }
            "impulse" => {
                let (ctx, seat) = context(CommandDialect::Q1Quakeworld);
                let mut input =
                    SeatInput::new(CommandDialect::Q1Quakeworld, seat.clone(), &ctx).unwrap();
                input.set_impulse(7).unwrap();
                let sampled = input.sample(116.0, 16.0).unwrap();
                obs.push(("impulse".to_string(), num(sampled.impulse)));
                obs.push((
                    "after".to_string(),
                    num(input.sample(132.0, 16.0).unwrap().impulse),
                ));
                obs.push((
                    "range".to_string(),
                    match input.set_impulse(-1) {
                        Ok(()) => "ok",
                        Err(_) => "RangeError",
                    }
                    .to_string(),
                ));
            }
            "wrong-seat" => {
                let (ctx, _) = context(CommandDialect::Q3);
                let other_owner = create_identity_owner("seat-test-other");
                let mut input = SeatInput::new(CommandDialect::Q3, other_owner.seat(0), &ctx);
                let (_, seat) = context(CommandDialect::Q3);
                let error = match input {
                    Err(_) => "Input command context must belong to its local seat".to_string(),
                    Ok(_) => "ok".to_string(),
                };
                obs.push(("context".to_string(), error));
                let _ = seat;
            }
            "timestamp-error" => {
                let (ctx, seat) = context(CommandDialect::Q3);
                let mut input = SeatInput::new(CommandDialect::Q3, seat.clone(), &ctx).unwrap();
                let error = input.input(
                    &SeatInputEvent::Key {
                        seat: seat.clone(),
                        time_ms: f64::NAN,
                        code: 119,
                        down: true,
                    },
                    &mut ui,
                );
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(_) => "ok",
                        Err(SeatError::Timestamp) => "RangeError",
                        Err(_) => "other",
                    }
                    .to_string(),
                ));
            }
            "profile-held" => {
                let (ctx, seat) = context(CommandDialect::Q3);
                let mut input = SeatInput::new(CommandDialect::Q3, seat.clone(), &ctx).unwrap();
                input
                    .input(
                        &SeatInputEvent::Key {
                            seat: seat.clone(),
                            time_ms: 100.0,
                            code: 119,
                            down: true,
                        },
                        &mut ui,
                    )
                    .unwrap();
                let error = input.set_profile(CommandDialect::Q1Netquake);
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(()) => "ok",
                        Err(_) => "Input profile requires released keys",
                    }
                    .to_string(),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn seat_input_goldens() {
        for &case in seat_goldens::SEAT_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "seat case {}", case.name);
        }
    }
}
