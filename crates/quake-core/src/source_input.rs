// SPDX-License-Identifier: GPL-2.0-or-later
//! Source input lifecycle.
//! Port of `src/input/source-input.ts` (`SourceInputState`) over the
//! existing `CvarRegistry` and `SourceJoystickState` kernels.
//!
//! The SDL joystick handle itself is a host seam (the TS `SdlJoystick`):
//! [`SourceJoystickDevice`] plus [`JoystickFactory`] are expressed as traits
//! because `quake-core` has no platform dependency the factory could use.
//! `applyLatched` is carried on top of the public `get`/`set`/`stage` APIs
//! (the registry subset has no dedicated apply call).

use crate::cvars::CvarRegistry;
use crate::device_settings::register_source_input_settings;
use crate::source_joystick::{windows_joystick_debug, SourceJoystickState};

/// One SDL joystick event as consumed by `IN_JoyMove`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickDeviceEvent {
    /// A button transition.
    Button { button: u32, down: bool },
    /// An axis sample.
    Axis { axis: usize, value: i16 },
    /// A hat sample.
    Hat { hat: usize, value: i32 },
    /// The device went away.
    Removed,
}

impl JoystickDeviceEvent {
    /// Converts to the joystick-state event (button/axis/hat only).
    pub fn to_state(self) -> Option<crate::source_joystick::JoystickEvent> {
        match self {
            Self::Button { button, down } => {
                Some(crate::source_joystick::JoystickEvent::Button { button, down })
            }
            Self::Axis { axis, value } => {
                Some(crate::source_joystick::JoystickEvent::Axis { axis, value })
            }
            Self::Hat { hat, value } => {
                Some(crate::source_joystick::JoystickEvent::Hat { hat, value })
            }
            Self::Removed => None,
        }
    }
}

/// One open joystick device (the TS `SdlJoystick`).
pub trait SourceJoystickDevice {
    /// SDL instance id.
    fn instance(&self) -> u32;
    /// Device name.
    fn name(&self) -> &str;
    /// Axis count.
    fn axes(&self) -> usize;
    /// Button count.
    fn buttons(&self) -> usize;
    /// Drains the pending events (`pollEvents`).
    fn poll_events(&mut self) -> Vec<JoystickDeviceEvent>;
    /// Closes the device.
    fn close(&mut self);
}

/// Opens the first joystick (`SdlJoystick.openFirst`).
pub trait JoystickFactory {
    /// Returns the first device, or `None` when no joystick was found.
    fn open_first(
        &mut self,
        profile: &str,
        print: &mut dyn FnMut(&str),
    ) -> Option<Box<dyn SourceJoystickDevice>>;
}

/// Mouse availability (`SourceInputState.mouse`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceMouseState {
    /// Whether mouse input is available.
    pub available: bool,
    /// Whether the mouse is active.
    pub active: bool,
    /// Last reset time.
    pub reset_time: i64,
}

impl Default for SourceMouseState {
    fn default() -> Self {
        Self {
            available: false,
            active: false,
            reset_time: 0,
        }
    }
}

/// Joystick profile selection (`in_joystickProfile`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickProfile {
    /// Linux profile.
    Linux,
    /// Windows profile.
    Windows,
}

impl JoystickProfile {
    /// Parses `linux` / `windows` (errors like the TS guard).
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "linux" => Ok(Self::Linux),
            "windows" => Ok(Self::Windows),
            _ => Err("in_joystickProfile must be linux or windows".to_string()),
        }
    }

    /// The cvar spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }
}

/// Applies one latched cvar (`CvarRegistry.applyLatched(name)`).
///
/// The registry subset exposes `stage`/`get`/`set` only, so applying means:
/// publish the latched value with `set`, then re-stage the now-current value
/// to clear the pending latch (the TS `latchedValue = undefined` step).
pub fn apply_latched(cvars: &mut CvarRegistry, name: &str) {
    let latched = cvars.get(name).and_then(|read| read.latched_value.clone());
    if let Some(value) = latched {
        cvars.set(name, &value);
        cvars.stage(name, &value);
    }
}

/// Client-build input state (`SourceInputState`).
///
/// Construction is inert so the common owner can publish input before the
/// initialization prints; [`SourceInputState::initialize`] is `IN_Init`.
pub struct SourceInputState {
    /// Mouse state.
    pub mouse: SourceMouseState,
    /// Static axis state shared across restarts (`IN_JoyMove`).
    pub joystick_state: SourceJoystickState,
    closed: bool,
    joystick: Option<Box<dyn SourceJoystickDevice>>,
    joystick_events: Vec<JoystickDeviceEvent>,
    profile: JoystickProfile,
    factory: Box<dyn JoystickFactory>,
    print: Box<dyn FnMut(&str)>,
}

impl SourceInputState {
    /// Inert construction (no cvars are touched).
    pub fn new(factory: Box<dyn JoystickFactory>, print: impl FnMut(&str) + 'static) -> Self {
        Self {
            mouse: SourceMouseState::default(),
            joystick_state: SourceJoystickState::new(),
            closed: false,
            joystick: None,
            joystick_events: Vec::new(),
            profile: JoystickProfile::Linux,
            factory,
            print: Box::new(print),
        }
    }

    /// The attached joystick instance, if any.
    pub fn instance(&self) -> Option<u32> {
        self.joystick.as_ref().map(|device| device.instance())
    }

    /// The selected profile.
    pub fn profile(&self) -> JoystickProfile {
        self.profile
    }

    fn require_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Source input is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn print(&mut self, text: &str) {
        (self.print)(text);
    }

    /// `IN_Init`: registers source cvars, applies the joystick latch, and
    /// discovers the actual device.
    pub fn initialize(&mut self, cvars: &mut CvarRegistry) -> Result<(), String> {
        self.require_open()?;
        self.print("\n------- Input Initialization -------\n");
        register_source_input_settings(cvars);
        apply_latched(cvars, "in_joystick");
        apply_latched(cvars, "in_joystickProfile");
        let profile = Self::cvar(cvars, "in_joystickProfile")?.value;
        self.profile = JoystickProfile::parse(&profile)?;
        self.mouse.available = Self::cvar(cvars, "in_mouse")?.numeric_value != 0.0;

        // The source abandons the old descriptor but retains the static
        // axis state.
        let previous = self.joystick.take();
        self.joystick_events.clear();
        if let Some(mut device) = previous {
            device.close();
        }
        if Self::cvar(cvars, "in_joystick")?.integer_value != 0 {
            if self.profile == JoystickProfile::Windows {
                self.joystick_state.clear();
            }
            let profile = self.profile.as_str().to_string();
            let mut factory = std::mem::replace(&mut self.factory, Box::new(NoJoystickFactory));
            let device = factory.open_first(&profile, &mut *self.print);
            self.factory = factory;
            match device {
                Some(mut device) => {
                    self.print(&format!(
                        "Joystick SDL instance {} found\nName:    {}\nAxes:    {}\nButtons: {}\n",
                        device.instance(),
                        device.name(),
                        device.axes(),
                        device.buttons(),
                    ));
                    device.poll_events();
                    self.joystick = Some(device);
                }
                None => self.print("No joystick found.\n"),
            }
        } else {
            self.print("Joystick is not active.\n");
        }
        self.print("------------------------------------\n");
        Ok(())
    }

    /// `Sys_In_Restart_f`: changes availability and device selection
    /// without retiring the window.
    pub fn restart(&mut self, cvars: &mut CvarRegistry) -> Result<(), String> {
        self.require_open()?;
        self.mouse.available = false;
        self.initialize(cvars)
    }

    /// Queues one joystick event for the current device.
    pub fn queue_joystick_event(&mut self, event: JoystickDeviceEvent) -> Result<(), String> {
        self.require_open()?;
        let instance_ok = self.joystick.as_ref().map(|d| d.instance()).is_some();
        if instance_ok {
            self.joystick_events.push(event);
        }
        Ok(())
    }

    /// `IN_JoyMove`: runs after console polling, with or without an
    /// attached SDL window.
    pub fn joystick_frame(
        &mut self,
        cvars: &CvarRegistry,
        queue_key: &mut dyn FnMut(u32, bool, i32),
        queue_mouse: Option<&mut dyn FnMut(i32, i32, i32)>,
    ) -> Result<(), String> {
        self.require_open()?;
        if self.joystick.is_none() {
            return Ok(());
        }
        let mut events = std::mem::take(&mut self.joystick_events);
        if let Some(device) = self.joystick.as_mut() {
            events.extend(device.poll_events());
        }
        if self.profile == JoystickProfile::Windows
            && Self::cvar_read(cvars, "in_debugjoystick")?.integer_value != 0
            && !events.iter().any(|e| *e == JoystickDeviceEvent::Removed)
        {
            let state_events: Vec<crate::source_joystick::JoystickEvent> =
                events.iter().filter_map(|e| e.to_state()).collect();
            let text = windows_joystick_debug(&state_events);
            self.print(&text);
        }
        for event in events {
            if self.joystick.is_none() {
                break;
            }
            match event {
                JoystickDeviceEvent::Button { button, down } => {
                    self.joystick_state.button(
                        button,
                        down,
                        queue_key,
                        self.profile == JoystickProfile::Windows,
                    )?;
                }
                JoystickDeviceEvent::Axis { axis, value } => {
                    self.joystick_state.axis(axis, value);
                }
                JoystickDeviceEvent::Hat { hat, value } => {
                    self.joystick_state.pov(hat, value);
                }
                JoystickDeviceEvent::Removed => {
                    self.print("SDL joystick disconnected.\n");
                    if let Some(mut device) = self.joystick.take() {
                        device.close();
                    }
                    self.joystick_state.remove_device(queue_key);
                }
            }
        }
        let threshold = if self.joystick.is_some() {
            Some(Self::cvar_read(cvars, "joy_threshold")?.numeric_value as f64)
        } else {
            None
        };
        if self.profile == JoystickProfile::Windows {
            let mut mouse = queue_mouse.ok_or_else(|| {
                "Windows joystick input requires a mouse event consumer".to_string()
            })?;
            let axes = self.joystick.as_ref().map(|d| d.axes()).unwrap_or(0);
            let ball = Self::cvar_read(cvars, "in_joyBallScale")?.numeric_value as f64;
            self.joystick_state
                .windows_frame(threshold, axes, ball, queue_key, &mut *mouse);
        } else {
            self.joystick_state.frame(threshold, queue_key);
        }
        Ok(())
    }

    /// SDL focus loss releases shared keys before clearing them.
    pub fn release_joystick_state(
        &mut self,
        time: i32,
        queue_key: &mut dyn FnMut(u32, bool, i32),
    ) -> Result<(), String> {
        self.require_open()?;
        self.joystick_state.release(time, queue_key);
        Ok(())
    }

    /// Final disposal releases the joystick (window shutdown does not).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.mouse.available = false;
        let device = self.joystick.take();
        self.joystick_events.clear();
        self.joystick_state.clear();
        if let Some(mut device) = device {
            device.close();
        }
    }

    fn cvar(cvars: &CvarRegistry, name: &str) -> Result<crate::cvars::CvarRead, String> {
        Self::cvar_read(cvars, name)
    }

    fn cvar_read(cvars: &CvarRegistry, name: &str) -> Result<crate::cvars::CvarRead, String> {
        cvars
            .get(name)
            .ok_or_else(|| format!("Input cvar {name} no longer exists"))
    }
}

struct NoJoystickFactory;

impl JoystickFactory for NoJoystickFactory {
    fn open_first(
        &mut self,
        _profile: &str,
        _print: &mut dyn FnMut(&str),
    ) -> Option<Box<dyn SourceJoystickDevice>> {
        None
    }
}

impl Default for SourceInputState {
    fn default() -> Self {
        Self {
            mouse: SourceMouseState::default(),
            joystick_state: SourceJoystickState::new(),
            closed: false,
            joystick: None,
            joystick_events: Vec::new(),
            profile: JoystickProfile::Linux,
            factory: Box::new(NoJoystickFactory),
            print: Box::new(|_| {}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;
    use std::sync::{Arc, Mutex};

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("source-input-test");
        let context = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        CvarRegistry::new(CommandDialect::Q3, context)
    }

    struct FakeDevice {
        instance: u32,
        events: Vec<JoystickDeviceEvent>,
        closed: Arc<Mutex<bool>>,
    }

    impl SourceJoystickDevice for FakeDevice {
        fn instance(&self) -> u32 {
            self.instance
        }
        fn name(&self) -> &str {
            "Fake Stick"
        }
        fn axes(&self) -> usize {
            4
        }
        fn buttons(&self) -> usize {
            4
        }
        fn poll_events(&mut self) -> Vec<JoystickDeviceEvent> {
            std::mem::take(&mut self.events)
        }
        fn close(&mut self) {
            *self.closed.lock().unwrap() = true;
        }
    }

    struct FakeFactory {
        events: Vec<JoystickDeviceEvent>,
        closed: Arc<Mutex<bool>>,
    }

    impl JoystickFactory for FakeFactory {
        fn open_first(
            &mut self,
            _profile: &str,
            _print: &mut dyn FnMut(&str),
        ) -> Option<Box<dyn SourceJoystickDevice>> {
            Some(Box::new(FakeDevice {
                instance: 7,
                events: std::mem::take(&mut self.events),
                closed: Arc::clone(&self.closed),
            }))
        }
    }

    fn state_with(
        events: Vec<JoystickDeviceEvent>,
    ) -> (SourceInputState, Arc<Mutex<Vec<String>>>, Arc<Mutex<bool>>) {
        let printed: Vec<String> = Vec::new();
        let closed = Arc::new(Mutex::new(false));
        let factory = FakeFactory {
            events,
            closed: Arc::clone(&closed),
        };
        let printed_out = Arc::new(Mutex::new(printed));
        let capture = Arc::clone(&printed_out);
        let state = SourceInputState::new(Box::new(factory), move |text: &str| {
            capture.lock().unwrap().push(text.to_string())
        });
        (state, printed_out, closed)
    }

    #[test]
    fn initialize_joystick_disabled_prints_and_registers() {
        let (mut state, printed, _) = state_with(vec![]);
        let mut cvars = registry();
        state.initialize(&mut cvars).unwrap();
        assert_eq!(state.profile(), JoystickProfile::Linux);
        assert!(state.mouse.available);
        assert_eq!(state.instance(), None);
        let text = printed.lock().unwrap().join("");
        assert!(text.contains("------- Input Initialization -------"));
        assert!(text.contains("Joystick is not active."));
        // The ten source cvars are now registered.
        assert!(cvars.get("in_joystick").is_some());
        assert!(cvars.get("in_joyBallScale").is_some());
    }

    #[test]
    fn initialize_with_device_and_frame() {
        let button = JoystickDeviceEvent::Button {
            button: 1,
            down: true,
        };
        let axis = JoystickDeviceEvent::Axis {
            axis: 0,
            value: 20000,
        };
        let (mut state, printed, closed) = state_with(vec![button, axis]);
        let mut cvars = registry();
        cvars.register("in_joystick", "0", 0);
        cvars.set("in_joystick", "1");
        // initialize() re-registers (no-op) and applies the latch; the
        // staged value must already be visible, so stage it first.
        cvars.stage("in_joystick", "1");
        state.initialize(&mut cvars).unwrap();
        assert_eq!(state.instance(), Some(7));
        // Drained by initialize's poll; queue fresh events for the frame.
        state.queue_joystick_event(button).unwrap();
        state.queue_joystick_event(axis).unwrap();
        let mut keys: Vec<(u32, bool, i32)> = Vec::new();
        state
            .joystick_frame(
                &cvars,
                &mut |key, down, time| keys.push((key, down, time)),
                None,
            )
            .unwrap();
        assert!(keys.iter().any(|(key, down, _)| *key == 186 && *down));
        let text = printed.lock().unwrap().join("");
        assert!(text.contains("Fake Stick"));
        state.close();
        assert!(*closed.lock().unwrap());
    }

    #[test]
    fn removal_releases_device() {
        let (mut state, _, closed) = state_with(vec![]);
        let mut cvars = registry();
        cvars.register("in_joystick", "0", 0);
        cvars.set("in_joystick", "1");
        cvars.stage("in_joystick", "1");
        state.initialize(&mut cvars).unwrap();
        state
            .queue_joystick_event(JoystickDeviceEvent::Removed)
            .unwrap();
        let mut keys: Vec<(u32, bool, i32)> = Vec::new();
        state
            .joystick_frame(
                &cvars,
                &mut |key, down, time| keys.push((key, down, time)),
                None,
            )
            .unwrap();
        assert_eq!(state.instance(), None);
        assert!(*closed.lock().unwrap());
        let _ = keys;
    }

    #[test]
    fn profile_parse_and_latched() {
        assert_eq!(JoystickProfile::parse("linux"), Ok(JoystickProfile::Linux));
        assert_eq!(
            JoystickProfile::parse("windows"),
            Ok(JoystickProfile::Windows)
        );
        assert!(JoystickProfile::parse("mac").is_err());
        let mut cvars = registry();
        cvars.register("in_joystick", "0", 0);
        cvars.stage("in_joystick", "1");
        apply_latched(&mut cvars, "in_joystick");
        assert_eq!(cvars.get("in_joystick").unwrap().value, "1");
        assert_eq!(cvars.get("in_joystick").unwrap().latched_value, None);
    }
}
