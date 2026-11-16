// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat routing over the platform event loop. The seat/controller route
//! should own the host's physical inputs: today it borrows platform event
//! ownership and a seat may delegate.
//! Port of `src/input/router.ts` (routing core + controller dispatch +
//! SDL platform `handlePlatform` over the platform event seam).

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::SeatId;

use crate::gamepad::{GamepadInput, GyroCalibrationState};
use crate::sdl_keys::{sdl_event_time, sdl_game_key};
use crate::seat::{SeatInput, SeatInputEvent, SeatInputFocus};

/// `SdlEvent` slice handled by `handlePlatform` (`platform/sdl.ts` subset).
/// Joystick events are handled as `ControllerEvent` instead; the host
/// decodes `SdlEvent` bytes into this enum once.
#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    Quit { timestamp: u32 },
    Window { timestamp: u32, event: u8 },
    Key { timestamp: u32, down: bool, repeat: bool, scancode: i32, keycode: i32, modifiers: u16 },
    Text { timestamp: u32, text: String },
    MouseMotion { timestamp: u32, x: i32, y: i32, dx: i32, dy: i32 },
    MouseButton { timestamp: u32, down: bool, button: u8, x: i32, y: i32 },
    MouseWheel { timestamp: u32, x: i32, y: i32, precise_x: f32, precise_y: f32, flipped: bool },
    Unsupported { timestamp: u32, event_type: u32 },
}

/// Window size for `pointerPosition` (`InputWindow`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSize {
    pub logical_width: f64,
    pub logical_height: f64,
    pub drawable_width: f64,
    pub drawable_height: f64,
}

#[path = "router_goldens.rs"]
mod router_goldens;

#[derive(Clone, Debug, PartialEq)]
pub enum ControllerSelection {
    Automatic,
    None,
    Device { guid: String, ordinal: u32 },
    Serial { guid: String, serial: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerSensor {
    Accelerometer,
    Gyro,
    AccelerometerLeft,
    GyroLeft,
    AccelerometerRight,
    GyroRight,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControllerOperationResult {
    Accepted,
    Unsupported { reason: String },
    Disconnected { reason: String },
    Failed { reason: String },
}

impl ControllerOperationResult {
    pub fn kind(&self) -> &'static str {
        match self {
            ControllerOperationResult::Accepted => "accepted",
            ControllerOperationResult::Unsupported { .. } => "unsupported",
            ControllerOperationResult::Disconnected { .. } => "disconnected",
            ControllerOperationResult::Failed { .. } => "failed",
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            ControllerOperationResult::Accepted => "",
            ControllerOperationResult::Unsupported { reason } => reason,
            ControllerOperationResult::Disconnected { reason } => reason,
            ControllerOperationResult::Failed { reason } => reason,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ControllerDevice {
    pub name: String,
}

#[derive(Clone, Debug)]
pub enum ControllerEvent {
    Connected {
        timestamp: i64,
        device: ControllerDevice,
    },
    Remapped {
        timestamp: i64,
        device: ControllerDevice,
    },
    Assignment {
        timestamp: i64,
        slot: usize,
        previous: Option<u32>,
        instance: Option<u32>,
    },
    Disconnected {
        timestamp: i64,
        instance: u32,
    },
    Axis {
        timestamp: i64,
        instance: u32,
        axis: i32,
        value: i64,
    },
    Button {
        timestamp: i64,
        instance: u32,
        button: u32,
        down: bool,
    },
    Sensor {
        timestamp: i64,
        instance: u32,
        sensor: ControllerSensor,
        x: f64,
        y: f64,
        z: f64,
        timestamp_us: u64,
    },
    Unrecognized {
        timestamp: i64,
        instance: u32,
        event_type: u32,
        bytes: Vec<u8>,
    },
}

pub trait SdlControllers {
    fn set_assignments(&mut self, selections: &[ControllerSelection]);
    fn set_sensor_enabled(
        &mut self,
        instance: u32,
        sensor: ControllerSensor,
        enabled: bool,
    ) -> ControllerOperationResult;
    fn poll_events(&mut self) -> Vec<ControllerEvent>;
    fn snapshot(&self, instance: u32) -> Option<Vec<i64>>;
    fn assignments(&self) -> Vec<Option<u32>>;
}

pub struct InputSeatRoute {
    pub input: SeatInput,
    pub controller: ControllerSelection,
}

pub struct InputRouter {
    routes: Vec<InputSeatRoute>,
    controller_seats: Vec<Option<usize>>,
    keyboard: Option<usize>,
    keyboard_seat: Option<SeatId>,
    keyboard_keys: HashMap<i64, u16>,
    source_joystick: Option<u32>,
    source_joystick_seat: Option<SeatId>,
    device_seats: HashMap<u32, usize>,
    calibration_sensors: HashSet<u32>,
    closed: bool,
    platform_active: bool,
    controllers: Box<dyn SdlControllers>,
    now: Box<dyn Fn() -> f64>,
    ticks: Box<dyn Fn() -> i64>,
    subframe: bool,
    window_size: Option<WindowSize>,
    unhandled: Vec<String>,
    operations: Vec<(SeatId, ControllerOperationResult)>,
}

impl InputRouter {
    pub fn new(
        seats: Vec<InputSeatRoute>,
        keyboard_seat: Option<SeatId>,
        controllers: Box<dyn SdlControllers>,
        now: Box<dyn Fn() -> f64>,
        ticks: Box<dyn Fn() -> i64>,
        subframe: bool,
        defer_platform: bool,
    ) -> Result<Self, RouterError> {
        for (index, route) in seats.iter().enumerate() {
            if seats[..index]
                .iter()
                .any(|previous| previous.input.seat_id().equals(&route.input.seat_id()))
            {
                return Err(RouterError::DuplicateSeat);
            }
        }
        let platform_active = !defer_platform;
        let mut router = Self {
            routes: seats,
            controller_seats: Vec::new(),
            keyboard: None,
            keyboard_seat: None,
            keyboard_keys: HashMap::new(),
            source_joystick: None,
            source_joystick_seat: None,
            device_seats: HashMap::new(),
            calibration_sensors: HashSet::new(),
            closed: false,
            platform_active,
            controllers,
            now,
            ticks,
            subframe,
            window_size: None,
            unhandled: Vec::new(),
            operations: Vec::new(),
        };
        router.controller_seats = (0..router.routes.len()).map(Some).collect();
        router.set_keyboard_seat(keyboard_seat)?;
        if platform_active {
            let selections: Vec<ControllerSelection> = router
                .routes
                .iter()
                .map(|route| route.controller.clone())
                .collect();
            router.controllers.set_assignments(&selections);
        }
        Ok(router)
    }

    pub fn inputs_len(&self) -> usize {
        self.routes.len()
    }

    pub fn unhandled(&self) -> &[String] {
        &self.unhandled
    }

    pub fn operations(&self) -> &[(SeatId, ControllerOperationResult)] {
        &self.operations
    }

    pub fn set_source_joystick(
        &mut self,
        instance: Option<u32>,
        seat: Option<SeatId>,
    ) -> Result<(), RouterError> {
        if let Some(seat) = &seat {
            if self.seat_index(seat).is_none() {
                return Err(RouterError::InactiveJoystickSeat);
            }
        }
        if instance == self.source_joystick {
            let same = match (&seat, &self.source_joystick_seat) {
                (None, None) => true,
                (Some(next), Some(previous)) => previous.equals(next),
                _ => false,
            };
            if same {
                return Ok(());
            }
        }
        let now = (self.now)();
        for selected in [self.source_joystick, instance] {
            if let Some(selected) = selected {
                if let Some(&index) = self.device_seats.get(&selected) {
                    self.routes[index]
                        .input
                        .release_device(selected, now, &mut |_, _| false);
                }
            }
        }
        self.source_joystick = instance;
        self.source_joystick_seat = if instance.is_none() { None } else { seat };
        Ok(())
    }

    pub fn publish_seats(
        &mut self,
        routes: Vec<InputSeatRoute>,
        keyboard: Option<SeatId>,
    ) -> Result<(), RouterError> {
        for (index, route) in routes.iter().enumerate() {
            if routes[..index]
                .iter()
                .any(|previous| previous.input.seat_id().equals(&route.input.seat_id()))
            {
                return Err(RouterError::DuplicateSeat);
            }
        }
        if let Some(keyboard) = &keyboard {
            if !routes
                .iter()
                .any(|route| route.input.seat_id().equals(keyboard))
            {
                return Err(RouterError::KeyboardSeat);
            }
        }
        let now = (self.now)();
        for route in &mut self.routes {
            route.input.release(now);
        }
        self.routes = routes;
        self.source_joystick = None;
        self.source_joystick_seat = None;
        self.set_keyboard_seat(keyboard)?;
        self.restart();
        Ok(())
    }

    /// Remove client owners without rebinding their held devices to another
    /// player.
    pub fn retain_seats(
        &mut self,
        seats: &[SeatId],
        keyboard: Option<SeatId>,
    ) -> Result<(), RouterError> {
        let mut duplicate = false;
        for (index, seat) in seats.iter().enumerate() {
            if seats[..index].iter().any(|previous| previous.equals(seat))
                || self.seat_index(seat).is_none()
            {
                return Err(RouterError::RetainedSeats);
            }
        }
        if let Some(keyboard) = &keyboard {
            if !seats.iter().any(|seat| seat.equals(keyboard)) {
                return Err(RouterError::KeyboardSeat);
            }
        }
        let keep: Vec<bool> = self
            .routes
            .iter()
            .map(|route| seats.iter().any(|seat| seat.equals(&route.input.seat_id())))
            .collect();
        let now = (self.now)();
        for (index, keep) in keep.iter().enumerate() {
            if !keep {
                self.routes[index].input.release(now);
            }
        }
        self.finish_gyro_calibration();
        // SDL assignment slots stay stable until an explicit routing change:
        // remap controller slots by seat before the route list shrinks.
        self.controller_seats = self
            .controller_seats
            .iter()
            .map(|slot| match slot {
                Some(index) => {
                    let seat = self.routes[*index].input.seat_id();
                    if seats.iter().any(|retained| retained.equals(&seat)) {
                        Some(*index)
                    } else {
                        None
                    }
                }
                None => None,
            })
            .collect();
        self.routes
            .retain(|route| seats.iter().any(|seat| seat.equals(&route.input.seat_id())));
        let retained_seats: Vec<SeatId> = self
            .routes
            .iter()
            .map(|route| route.input.seat_id())
            .collect();
        self.device_seats.retain(|_, index| {
            seats
                .iter()
                .any(|seat| seat.equals(&retained_seats[*index]))
        });
        if let Some(instance) = self.source_joystick {
            if !self.device_seats.contains_key(&instance) && self.source_joystick_seat.is_some() {
                self.source_joystick = None;
                self.source_joystick_seat = None;
            }
        }
        if self.source_joystick_seat.is_some() {
            let current = self.source_joystick_seat.clone().unwrap();
            if !seats.iter().any(|seat| seat.equals(&current)) {
                self.source_joystick = None;
                self.source_joystick_seat = None;
            }
        }
        if !matches!(self.keyboard, None) {
            let keyboard_index = self.keyboard.unwrap();
            let seat = &self.routes[keyboard_index].input.seat_id();
            if !seats.iter().any(|retained| retained.equals(seat)) {
                self.keyboard = None;
                self.keyboard_keys.clear();
            }
        }
        let next = match &keyboard {
            None => None,
            Some(keyboard) => self.seat_index(keyboard),
        };
        if self.keyboard != next {
            self.set_keyboard_seat(keyboard)?;
        }
        Ok(())
    }

    pub fn keyboard_seat(&self) -> Option<SeatId> {
        self.keyboard_seat.clone()
    }

    pub fn controller_selection(&self, id: &SeatId) -> Result<ControllerSelection, RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::UnknownSeat)?;
        Ok(self.routes[index].controller.clone())
    }

    pub fn set_controller_selection(
        &mut self,
        id: &SeatId,
        selection: ControllerSelection,
    ) -> Result<(), RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::UnknownSeat)?;
        self.routes[index].controller = selection;
        self.restart();
        Ok(())
    }

    pub fn seat_index(&self, id: &SeatId) -> Option<usize> {
        self.routes
            .iter()
            .position(|route| route.input.seat_id().equals(id))
    }

    pub fn controller_for(&self, id: &SeatId) -> Option<u32> {
        if let Some(instance) = self.source_joystick {
            if self
                .source_joystick_seat
                .as_ref()
                .map(|seat| seat.equals(id))
                .unwrap_or(false)
            {
                return Some(instance);
            }
        }
        for (instance, index) in &self.device_seats {
            if *instance != self.source_joystick.unwrap_or(u32::MAX)
                && self.routes[*index].input.seat_id().equals(id)
            {
                return Some(*instance);
            }
        }
        None
    }

    pub fn set_gyro_enabled(
        &mut self,
        id: &SeatId,
        enabled: bool,
    ) -> Result<ControllerOperationResult, RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::GyroSeat)?;
        let Some(instance) = self.controller_for(id) else {
            return Ok(ControllerOperationResult::Disconnected {
                reason: "Seat has no assigned controller".to_string(),
            });
        };
        if !self.platform_active {
            return Ok(ControllerOperationResult::Disconnected {
                reason: "Seat has no assigned controller".to_string(),
            });
        }
        let result = self
            .controllers
            .set_sensor_enabled(instance, ControllerSensor::Gyro, enabled);
        if result == ControllerOperationResult::Accepted {
            self.routes[index].input.gamepad_clear_calibration();
            self.calibration_sensors.remove(&instance);
            self.routes[index].input.set_gyro_tuning(enabled);
        }
        Ok(result)
    }

    pub fn gyro_calibration(&self, id: &SeatId) -> Result<GyroCalibrationState, RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::GyroSeat)?;
        Ok(self.routes[index].input.gamepad_calibration())
    }

    pub fn begin_gyro_calibration(
        &mut self,
        id: &SeatId,
    ) -> Result<ControllerOperationResult, RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::GyroSeat)?;
        let Some(instance) = self.controller_for(id) else {
            return Ok(ControllerOperationResult::Disconnected {
                reason: "Seat has no assigned controller".to_string(),
            });
        };
        if !self.platform_active {
            return Ok(ControllerOperationResult::Disconnected {
                reason: "Seat has no assigned controller".to_string(),
            });
        }
        if !self.routes[index].input.focused() {
            return Ok(ControllerOperationResult::Failed {
                reason: "Focus the game window before calibrating".to_string(),
            });
        }
        let gyro_enabled = self.routes[index].input.gamepad_gyro_enabled();
        let result = self
            .controllers
            .set_sensor_enabled(instance, ControllerSensor::Gyro, true);
        if result == ControllerOperationResult::Accepted {
            if !gyro_enabled {
                self.calibration_sensors.insert(instance);
            }
            self.routes[index].input.begin_gyro_calibration();
        }
        Ok(result)
    }

    pub fn cancel_gyro_calibration(&mut self, id: &SeatId) -> Result<(), RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::GyroSeat)?;
        self.routes[index].input.gamepad_cancel_calibration();
        self.finish_gyro_calibration();
        Ok(())
    }

    pub fn reset_gyro_calibration(&mut self, id: &SeatId) -> Result<(), RouterError> {
        let index = self.seat_index(id).ok_or(RouterError::GyroSeat)?;
        self.routes[index].input.gamepad_reset_calibration();
        self.finish_gyro_calibration();
        Ok(())
    }

    fn finish_gyro_calibration(&mut self) {
        if !self.platform_active {
            return;
        }
        let sensors: Vec<u32> = self.calibration_sensors.iter().copied().collect();
        for instance in sensors {
            let Some(&index) = self.device_seats.get(&instance) else {
                self.calibration_sensors.remove(&instance);
                continue;
            };
            if matches!(
                self.routes[index].input.gamepad_calibration(),
                GyroCalibrationState::Calibrating { .. }
            ) {
                continue;
            }
            self.calibration_sensors.remove(&instance);
            if self.routes[index].input.gamepad_gyro_enabled() {
                continue;
            }
            let seat = self.routes[index].input.seat_id();
            let result =
                self.controllers
                    .set_sensor_enabled(instance, ControllerSensor::Gyro, false);
            self.operations.push((seat, result));
        }
    }

    pub fn set_keyboard_seat(&mut self, id: Option<SeatId>) -> Result<(), RouterError> {
        if self.platform_active {
            let now = (self.now)();
            if let Some(index) = self.keyboard {
                self.routes[index].input.release(now);
            }
        }
        self.keyboard_keys.clear();
        self.keyboard_seat = id.clone();
        self.keyboard = match &id {
            None => None,
            Some(id) => self.seat_index(id),
        };
        if id.is_some() && self.keyboard.is_none() {
            return Err(RouterError::KeyboardSeat);
        }
        Ok(())
    }

    pub fn set_window_size(&mut self, size: Option<WindowSize>) {
        self.window_size = size;
    }

    fn pointer_position(&self, x: i32, y: i32) -> (f64, f64) {
        let Some(size) = self.window_size else {
            return (x as f64, y as f64);
        };
        if size.logical_width == 0.0 || size.logical_height == 0.0 {
            return (x as f64, y as f64);
        }
        (
            x as f64 * size.drawable_width / size.logical_width,
            y as f64 * size.drawable_height / size.logical_height,
        )
    }

    /// `handlePlatform` in `input/router.ts` over the platform event seam.
    pub fn handle_platform(&mut self, event: &PlatformEvent) -> Result<(), RouterError> {
        if self.closed {
            return Err(RouterError::Closed);
        }
        let timestamp: u32 = match event {
            PlatformEvent::Quit { timestamp } => *timestamp,
            PlatformEvent::Window { timestamp, .. } => *timestamp,
            PlatformEvent::Key { timestamp, .. } => *timestamp,
            PlatformEvent::Text { timestamp, .. } => *timestamp,
            PlatformEvent::MouseMotion { timestamp, .. } => *timestamp,
            PlatformEvent::MouseButton { timestamp, .. } => *timestamp,
            PlatformEvent::MouseWheel { timestamp, .. } => *timestamp,
            PlatformEvent::Unsupported { timestamp, .. } => *timestamp,
        };
        let time_ms = sdl_event_time(timestamp as i64, (self.ticks)(), (self.now)() as i64, self.subframe) as f64;
        if let PlatformEvent::Window { event, .. } = event {
            if *event == 12 || *event == 13 {
                let focused = *event == 12;
                for route in &mut self.routes {
                    let seat = route.input.seat_id();
                    let _ = route.input.input(&SeatInputEvent::Focus { seat, time_ms, focused }, &mut |_, _| false);
                }
                if *event == 13 {
                    self.keyboard_keys.clear();
                }
                self.finish_gyro_calibration();
                return Ok(());
            }
        }
        let Some(keyboard_index) = self.keyboard else {
            self.unhandled.push(format!("platform:{:?}", event));
            return Ok(());
        };
        let seat_id = self.routes[keyboard_index].input.seat_id();
        match event {
            PlatformEvent::Key { scancode, keycode, modifiers, down, repeat, .. } => {
                let code = self.keyboard_keys.get(&(*scancode as i64)).copied().unwrap_or_else(|| sdl_game_key(*keycode as i64, *modifiers as i64));
                if code == 0 {
                    return Ok(());
                }
                if *down {
                    self.keyboard_keys.insert(*scancode as i64, code);
                } else {
                    self.keyboard_keys.remove(&((*scancode as i64)));
                }
                let _ = self.routes[keyboard_index].input.input(&SeatInputEvent::Key { seat: seat_id.clone(), time_ms, code: code as u32, down: *down }, &mut |_, _| false);
                // `repeat` is part of `SeatInputEvent::Key` in TS but the Rust
                // `SeatInputEvent::Key` carries only code/down; repeat is host
                // telemetry and ignored here like the original decoder.
                let _ = repeat;
            }
            PlatformEvent::Text { text, .. } => {
                let _ = self.routes[keyboard_index].input.input(&SeatInputEvent::Text { seat: seat_id.clone(), time_ms, text: text.clone() }, &mut |_, _| false);
            }
            PlatformEvent::MouseMotion { x, y, dx, dy, .. } => {
                let focus = self.routes[keyboard_index].input.focus();
                let (px, py) = if focus == SeatInputFocus::Game { (*x as f64, *y as f64) } else { self.pointer_position(*x, *y) };
                let _ = self.routes[keyboard_index].input.input(&SeatInputEvent::MouseMotion { seat: seat_id.clone(), time_ms, position: (px, py), delta: (*dx as f64, *dy as f64) }, &mut |_, _| false);
                return Ok(());
            }
            PlatformEvent::MouseButton { down, button, x, y, .. } => {
                if self.routes[keyboard_index].input.focus() != SeatInputFocus::Game {
                    let (px, py) = self.pointer_position(*x, *y);
                    let _ = self.routes[keyboard_index].input.input(&SeatInputEvent::MouseMotion { seat: seat_id.clone(), time_ms, position: (px, py), delta: (0.0, 0.0) }, &mut |_, _| false);
                }
                let _ = self.routes[keyboard_index].input.input(&SeatInputEvent::MouseButton { seat: seat_id.clone(), time_ms, button: *button as u32, down: *down }, &mut |_, _| false);
            }
            PlatformEvent::MouseWheel { precise_x, precise_y, flipped, .. } => {
                let sign = if *flipped { -1.0 } else { 1.0 };
                let _ = self.routes[keyboard_index].input.input(&SeatInputEvent::MouseWheel { seat: seat_id.clone(), time_ms, delta: (*precise_x as f64 * sign, *precise_y as f64 * sign) }, &mut |_, _| false);
            }
            _ => {
                self.unhandled.push(format!("platform:{:?}", event));
                return Ok(());
            }
        }
        self.finish_gyro_calibration();
        Ok(())
    }

    pub fn handle_controller(&mut self, event: &ControllerEvent) -> Result<(), RouterError> {
        if self.closed {
            return Err(RouterError::Closed);
        }
        match event {
            ControllerEvent::Assignment {
                timestamp,
                slot,
                previous,
                instance,
            } => {
                let time = sdl_event_time(
                    *timestamp,
                    (self.ticks)(),
                    (self.now)() as i64,
                    self.subframe,
                ) as f64;
                if let Some(previous) = previous {
                    if let Some(&index) = self.device_seats.get(previous) {
                        self.routes[index]
                            .input
                            .release_device(*previous, time, &mut |_, _| false);
                        self.finish_gyro_calibration();
                    }
                    self.device_seats.remove(previous);
                }
                if let (Some(instance), Some(index)) = (
                    instance,
                    self.controller_seats.get(*slot).and_then(|index| *index),
                ) {
                    self.routes[index].input.gamepad_reset_calibration();
                    self.routes[index]
                        .input
                        .remap_controller_bindings(*instance);
                    self.device_seats.insert(*instance, index);
                    if self.routes[index].input.gamepad_gyro_enabled() {
                        let seat = self.routes[index].input.seat_id();
                        let result = self.set_gyro_enabled(&seat, true)?;
                        self.operations.push((seat, result));
                    }
                }
                self.unhandled
                    .push(format!("assignment:{slot}:{instance:?}"));
                Ok(())
            }
            ControllerEvent::Disconnected {
                timestamp,
                instance,
            } => {
                let time = sdl_event_time(
                    *timestamp,
                    (self.ticks)(),
                    (self.now)() as i64,
                    self.subframe,
                ) as f64;
                if let Some(&index) = self.device_seats.get(instance) {
                    self.routes[index]
                        .input
                        .release_device(*instance, time, &mut |_, _| false);
                }
                self.calibration_sensors.remove(instance);
                self.device_seats.remove(instance);
                Ok(())
            }
            ControllerEvent::Button {
                timestamp,
                instance,
                button,
                down,
            } => {
                let time = sdl_event_time(
                    *timestamp,
                    (self.ticks)(),
                    (self.now)() as i64,
                    self.subframe,
                ) as f64;
                if *instance == self.source_joystick.unwrap_or(u32::MAX) {
                    return Ok(());
                }
                let Some(&index) = self.device_seats.get(instance) else {
                    self.unhandled.push(format!("button:{instance}"));
                    return Ok(());
                };
                let seat = self.routes[index].input.seat_id();
                self.routes[index].input.input(
                    &SeatInputEvent::ControllerButton {
                        seat,
                        time_ms: time,
                        device: *instance,
                        button: *button,
                        down: *down,
                    },
                    &mut |_, _| false,
                )?;
                Ok(())
            }
            ControllerEvent::Axis {
                timestamp,
                instance,
                axis,
                value,
            } => {
                let time = sdl_event_time(
                    *timestamp,
                    (self.ticks)(),
                    (self.now)() as i64,
                    self.subframe,
                ) as f64;
                if *instance == self.source_joystick.unwrap_or(u32::MAX) {
                    return Ok(());
                }
                let Some(&index) = self.device_seats.get(instance) else {
                    self.unhandled.push(format!("axis:{instance}"));
                    return Ok(());
                };
                if let Some(axis) = crate::gamepad::controller_axis_name(*axis) {
                    let seat = self.routes[index].input.seat_id();
                    let normalized =
                        crate::gamepad::normalized_controller_axis(axis, *value as f64);
                    self.routes[index].input.input(
                        &SeatInputEvent::ControllerAxis {
                            seat,
                            time_ms: time,
                            device: *instance,
                            axis,
                            value: normalized,
                        },
                        &mut |_, _| false,
                    )?;
                }
                Ok(())
            }
            ControllerEvent::Sensor {
                timestamp,
                instance,
                sensor,
                x,
                y,
                z,
                timestamp_us,
            } => {
                let time = sdl_event_time(
                    *timestamp,
                    (self.ticks)(),
                    (self.now)() as i64,
                    self.subframe,
                ) as f64;
                if *sensor != ControllerSensor::Gyro {
                    self.unhandled.push(format!("sensor:{instance}"));
                    return Ok(());
                }
                if let Some(&index) = self.device_seats.get(instance) {
                    let gyro_time = if *timestamp_us == 0 {
                        *timestamp as f64
                    } else {
                        *timestamp_us as f64 / 1000.0
                    };
                    let _ = time;
                    self.routes[index].input.gyro([*x, *y, *z], gyro_time);
                    self.finish_gyro_calibration();
                }
                Ok(())
            }
            other => {
                self.unhandled.push(event_kind(other).to_string());
                Ok(())
            }
        }
    }
}

fn event_kind(event: &ControllerEvent) -> &'static str {
    match event {
        ControllerEvent::Connected { .. } => "connected",
        ControllerEvent::Remapped { .. } => "remapped",
        ControllerEvent::Assignment { .. } => "assignment",
        ControllerEvent::Disconnected { .. } => "disconnected",
        ControllerEvent::Axis { .. } => "axis",
        ControllerEvent::Button { .. } => "button",
        ControllerEvent::Sensor { .. } => "sensor",
        ControllerEvent::Unrecognized { .. } => "unrecognized",
    }
}

impl InputRouter {
    pub fn pump(&mut self) {
        let events = self.controllers.poll_events();
        for event in events {
            let _ = self.handle_controller(&event);
        }
        let assignments = self.controllers.assignments();
        let pairs: Vec<(u32, usize)> = self
            .device_seats
            .iter()
            .map(|(instance, index)| (*instance, *index))
            .collect();
        for (instance, index) in pairs {
            if instance == self.source_joystick.unwrap_or(u32::MAX) {
                continue;
            }
            if !(self.routes[index].input.focused()
                && self.routes[index].input.focus() == SeatInputFocus::Game)
            {
                continue;
            }
            if let Some(snapshot) = self.controllers.snapshot(instance) {
                for (axis_number, value) in snapshot.into_iter().enumerate() {
                    if let Some(axis) = crate::gamepad::controller_axis_name(axis_number as i32) {
                        self.routes[index].input.gamepad_axis(
                            axis,
                            crate::gamepad::normalized_controller_axis(axis, value as f64),
                        );
                    }
                }
            }
        }
        let _ = assignments;
    }

    pub fn restart(&mut self) {
        if self.platform_active {
            let now = (self.now)();
            for route in &mut self.routes {
                route.input.release(now);
                route.input.gamepad_reset_calibration();
            }
        }
        self.finish_gyro_calibration();
        self.device_seats.clear();
        self.keyboard_keys.clear();
        self.controller_seats = (0..self.routes.len()).map(Some).collect();
        if self.platform_active {
            let selections: Vec<ControllerSelection> = self
                .routes
                .iter()
                .map(|route| route.controller.clone())
                .collect();
            self.controllers.set_assignments(&selections);
        }
        let assignments = self.controllers.assignments();
        for (slot, instance) in assignments.into_iter().enumerate() {
            if let (Some(instance), Some(index)) = (instance, self.routes.get(slot).map(|_| slot)) {
                if self.platform_active {
                    self.routes[index].input.remap_controller_bindings(instance);
                }
                self.device_seats.insert(instance, index);
            }
        }
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        if self.platform_active {
            let now = (self.now)();
            for route in &mut self.routes {
                route.input.release(now);
                route.input.gamepad_reset_calibration();
            }
        }
        self.finish_gyro_calibration();
        self.device_seats.clear();
        self.keyboard_keys.clear();
        self.closed = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouterError {
    DuplicateSeat,
    InactiveJoystickSeat,
    KeyboardSeat,
    RetainedSeats,
    UnknownSeat,
    GyroSeat,
    Closed,
    Seat(crate::seat::SeatError),
}

impl From<crate::seat::SeatError> for RouterError {
    fn from(error: crate::seat::SeatError) -> Self {
        RouterError::Seat(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    struct NullControllers {
        sensors: Vec<(u32, ControllerSensor, bool)>,
    }

    impl SdlControllers for NullControllers {
        fn set_assignments(&mut self, _selections: &[ControllerSelection]) {}
        fn set_sensor_enabled(
            &mut self,
            instance: u32,
            sensor: ControllerSensor,
            enabled: bool,
        ) -> ControllerOperationResult {
            self.sensors.push((instance, sensor, enabled));
            ControllerOperationResult::Accepted
        }
        fn poll_events(&mut self) -> Vec<ControllerEvent> {
            Vec::new()
        }
        fn snapshot(&self, _instance: u32) -> Option<Vec<i64>> {
            None
        }
        fn assignments(&self) -> Vec<Option<u32>> {
            Vec::new()
        }
    }

    fn make_route(owner: &quake_contracts::identity::IdentityOwner, index: u32) -> InputSeatRoute {
        let seat = owner.seat(index);
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalSeat {
                seat: seat.clone(),
                client: owner.client(index, 0),
            },
            producer: None,
        };
        InputSeatRoute {
            input: SeatInput::new(CommandDialect::Q3, seat, &ctx).unwrap(),
            controller: ControllerSelection::Automatic,
        }
    }

    use quake_contracts::common::CommandDialect;

    fn router(routes: Vec<InputSeatRoute>, keyboard: Option<SeatId>) -> InputRouter {
        InputRouter::new(
            routes,
            keyboard,
            Box::new(NullControllers {
                sensors: Vec::new(),
            }),
            Box::new(|| 1000.0),
            Box::new(|| 1000),
            true,
            true,
        )
        .unwrap()
    }

    fn run_case(case: &router_goldens::RouterCase) -> Vec<(String, String)> {
        let owner = create_identity_owner("router-test");
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "construct" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let keyboard = routes[0].input.seat_id();
                let router = router(routes, Some(keyboard));
                obs.push((
                    "keyboard".to_string(),
                    if router.keyboard_seat().is_some() {
                        "ok"
                    } else {
                        "null"
                    }
                    .to_string(),
                ));
                obs.push(("inputs".to_string(), router.inputs_len().to_string()));
            }
            "duplicate-seat" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 0)];
                let error = InputRouter::new(
                    routes,
                    None,
                    Box::new(NullControllers {
                        sensors: Vec::new(),
                    }),
                    Box::new(|| 1000.0),
                    Box::new(|| 1000),
                    true,
                    true,
                );
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(_) => "ok",
                        Err(RouterError::DuplicateSeat) => "Duplicate input seat",
                        Err(_) => "other",
                    }
                    .to_string(),
                ));
            }
            "source-joystick" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let seats = (routes[0].input.seat_id(), routes[1].input.seat_id());
                let mut router = router(routes, None);
                router
                    .set_source_joystick(Some(5), Some(seats.1.clone()))
                    .unwrap();
                obs.push((
                    "keyboard".to_string(),
                    router
                        .controller_for(&seats.0)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "null".to_string()),
                ));
                obs.push((
                    "pad".to_string(),
                    router
                        .controller_for(&seats.1)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "null".to_string()),
                ));
                router.set_source_joystick(None, None).unwrap();
                obs.push((
                    "after".to_string(),
                    router
                        .controller_for(&seats.1)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "null".to_string()),
                ));
            }
            "source-joystick-bad-seat" => {
                let routes = vec![make_route(&owner, 0)];
                let mut router = router(routes, None);
                let error = router.set_source_joystick(Some(1), Some(owner.seat(9)));
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(()) => "ok",
                        Err(RouterError::InactiveJoystickSeat) => {
                            "Source joystick seat is not active"
                        }
                        Err(_) => "other",
                    }
                    .to_string(),
                ));
            }
            "retain" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let retained = routes[0].input.seat_id();
                let mut router = router(routes, None);
                let error = router.retain_seats(&[retained.clone()], None);
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(()) => String::new(),
                        Err(_) => "error".to_string(),
                    },
                ));
                obs.push(("inputs".to_string(), router.inputs_len().to_string()));
            }
            "retain-duplicate" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let seat = routes[0].input.seat_id();
                let mut router = router(routes, None);
                let error = router.retain_seats(&[seat.clone(), seat], None);
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(()) => "ok",
                        Err(RouterError::RetainedSeats) => {
                            "Retained input seats must be distinct current owners"
                        }
                        Err(_) => "other",
                    }
                    .to_string(),
                ));
            }
            "controller-selection" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let id = routes[1].input.seat_id();
                let mut router = router(routes, None);
                router
                    .set_controller_selection(&id, ControllerSelection::None)
                    .unwrap();
                obs.push((
                    "selection".to_string(),
                    match router.controller_selection(&id).unwrap() {
                        ControllerSelection::None => "none",
                        _ => "other",
                    }
                    .to_string(),
                ));
            }
            "controller-selection-missing" => {
                let routes = vec![make_route(&owner, 0)];
                let router = router(routes, None);
                let error = router.controller_selection(&owner.seat(7));
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(_) => "ok",
                        Err(RouterError::UnknownSeat) => "Unknown input seat",
                        Err(_) => "other",
                    }
                    .to_string(),
                ));
            }
            "publish" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let mut router = router(routes, None);
                let generated = vec![make_route(&owner, 2), make_route(&owner, 3)];
                let keyboard = generated[1].input.seat_id();
                router
                    .publish_seats(generated, Some(keyboard.clone()))
                    .unwrap();
                obs.push(("inputs".to_string(), router.inputs_len().to_string()));
                obs.push((
                    "keyboard".to_string(),
                    if router
                        .keyboard_seat()
                        .as_ref()
                        .map(|id| id.equals(&keyboard))
                        .unwrap_or(false)
                    {
                        "ok"
                    } else {
                        "null"
                    }
                    .to_string(),
                ));
            }
            "gyro-no-platform" => {
                let routes = vec![make_route(&owner, 0), make_route(&owner, 1)];
                let seats = (routes[0].input.seat_id(), routes[1].input.seat_id());
                let mut router = router(routes, None);
                router
                    .set_source_joystick(Some(3), Some(seats.0.clone()))
                    .unwrap();
                let gyro = router.set_gyro_enabled(&seats.0, true).unwrap();
                let calibration = router.begin_gyro_calibration(&seats.1).unwrap();
                obs.push((
                    "gyro".to_string(),
                    format!("{}:{}", gyro.kind(), gyro.reason()),
                ));
                obs.push((
                    "calibration".to_string(),
                    format!("{}:{}", calibration.kind(), calibration.reason()),
                ));
            }
            "gyro-missing-seat" => {
                let routes = vec![make_route(&owner, 0)];
                let mut router = router(routes, None);
                let error = router.set_gyro_enabled(&owner.seat(4), true);
                obs.push((
                    "error".to_string(),
                    match error {
                        Ok(_) => "ok",
                        Err(RouterError::GyroSeat) => "Gyro route refers to an unregistered seat",
                        Err(_) => "other",
                    }
                    .to_string(),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn input_router_goldens() {
        for &case in router_goldens::ROUTER_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "router case {}", case.name);
        }
    }
}
