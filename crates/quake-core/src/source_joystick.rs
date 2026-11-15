// SPDX-License-Identifier: GPL-2.0-or-later
//! Source joystick diagnostics and state.
//! Pure core of `src/input/source-joystick.ts`:
//! `windowsJoystickDebug`, `sdlJoystickAxes`, and the
//! `SourceJoystickState` state machine.

use std::collections::HashSet;

/// One joystick event (button/axis/hat).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JoystickEvent {
    Button { button: u32, down: bool },
    Axis { axis: usize, value: i16 },
    Hat { hat: usize, value: i32 },
}

/// Key codes for the publish table (Up 132, Down 133, Left 134,
/// Right 135, Joy1 185 .. Joy27 211).
pub const JOYSTICK_KEYS: [u32; 16] = [
    134, 135, 132, 133, 200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211,
];

/// POV angles by hat value (hat 0 only).
pub fn pov_angle(hat_value: i32) -> i32 {
    match hat_value {
        1 => 0,
        3 => 4500,
        2 => 9000,
        6 => 13500,
        4 => 18000,
        12 => 22500,
        8 => 27000,
        9 => 31500,
        _ => 65535,
    }
}

/// `windowsJoystickDebug`: one diagnostic row from the samples.
pub fn windows_joystick_debug(events: &[JoystickEvent]) -> String {
    let mut buttons: u32 = 0;
    let mut pov: i32 = 65535;
    let mut axes: [i16; 6] = [0; 6];
    for event in events {
        match *event {
            JoystickEvent::Button { button, down } if button < 32 => {
                if down {
                    buttons |= 1 << button;
                } else {
                    buttons &= !(1 << button);
                }
            }
            JoystickEvent::Axis { axis, value } if axis < 6 => {
                axes[axis] = value;
            }
            JoystickEvent::Hat { hat, value } if hat == 0 => {
                pov = pov_angle(value);
            }
            _ => {}
        }
    }
    let mut fields = vec![format!("{:8x}", buttons), format!("{:5}", pov)];
    for (axis, value) in axes.iter().enumerate() {
        if axis < 4 {
            fields.push(format!("{:>5}", format!("{:.2}", *value as f32 / 32768.0)));
        } else {
            fields.push(format!("{:6}", value));
        }
    }
    format!("{}\n", fields.join(" "))
}

/// `sdlJoystickAxes`: thresholded axis bits (first 16 axes).
pub fn sdl_joystick_axes(values: &[i16], threshold: f64) -> i32 {
    let mut axes: i32 = 0;
    for (index, value) in values.iter().enumerate().take(16) {
        let fraction = (*value as f32 / 32767.0) as f64;
        if fraction < -threshold {
            axes |= 1 << (index * 2);
        } else if fraction > threshold {
            axes |= 1 << (index * 2 + 1);
        }
    }
    axes
}

/// Joystick profile validation.
pub fn valid_profile(profile: &str) -> bool {
    profile == "linux" || profile == "windows"
}

/// `SourceJoystickState` port: held buttons, axis latches, hat, and
/// the old-axes publish cache.
#[derive(Clone, Debug, Default)]
pub struct SourceJoystickState {
    held_buttons: HashSet<u32>,
    axes: [i16; 16],
    old_axes: i32,
    hat: i32,
}

impl SourceJoystickState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn button(
        &mut self,
        button: u32,
        down: bool,
        queue_key: &mut dyn FnMut(u32, bool, i32),
        transitions_only: bool,
    ) -> Result<(), String> {
        if button > 255 {
            return Err("Joystick button requires an unsigned byte".to_string());
        }
        let key = 185 + button;
        if transitions_only && self.held_buttons.contains(&key) == down {
            return Ok(());
        }
        queue_key(key, down, 0);
        if down {
            self.held_buttons.insert(key);
        } else {
            self.held_buttons.remove(&key);
        }
        Ok(())
    }

    pub fn axis(&mut self, axis: usize, value: i16) {
        if axis < 16 {
            self.axes[axis] = value;
        }
    }

    pub fn pov(&mut self, hat: usize, value: i32) {
        if hat == 0 {
            self.hat = value;
        }
    }

    pub fn frame(&mut self, threshold: Option<f64>, queue_key: &mut dyn FnMut(u32, bool, i32)) {
        let axes = threshold.map(|t| sdl_joystick_axes(&self.axes, t)).unwrap_or(0);
        self.publish_axes(axes, queue_key);
    }

    pub fn windows_frame(
        &mut self,
        threshold: Option<f64>,
        axis_count: usize,
        ball_scale: f64,
        queue_key: &mut dyn FnMut(u32, bool, i32),
        queue_mouse: &mut dyn FnMut(i32, i32, i32),
    ) {
        let mut axes: i32 = 0;
        if let Some(threshold) = threshold {
            for index in 0..axis_count.min(4) {
                let fraction = self.axes[index] as f32 / 32768.0;
                if (fraction as f64) < -threshold {
                    axes |= 1 << (index * 2);
                } else if (fraction as f64) > threshold {
                    axes |= 1 << (index * 2 + 1);
                }
            }
            // SDL hat bits are up/right/down/left; cardinal POV only.
            if self.hat == 1 {
                axes |= 1 << 12;
            } else if self.hat == 4 {
                axes |= 1 << 13;
            } else if self.hat == 2 {
                axes |= 1 << 14;
            } else if self.hat == 8 {
                axes |= 1 << 15;
            }
        }
        self.publish_axes(axes, queue_key);
        if threshold.is_some() && axis_count >= 6 {
            let dx = (self.axes[4] as f32 * (ball_scale as f32)).trunc() as i32;
            let dy = (self.axes[5] as f32 * (ball_scale as f32)).trunc() as i32;
            if dx != 0 || dy != 0 {
                queue_mouse(dx, dy, 0);
            }
        }
    }

    fn publish_axes(&mut self, axes: i32, queue_key: &mut dyn FnMut(u32, bool, i32)) {
        for (bit, key) in JOYSTICK_KEYS.iter().enumerate() {
            let mask = 1 << bit;
            if (axes & mask) != (self.old_axes & mask) {
                queue_key(*key, (axes & mask) != 0, 0);
            }
        }
        self.old_axes = axes;
    }

    pub fn remove_device(&mut self, queue_key: &mut dyn FnMut(u32, bool, i32)) {
        let mut held: Vec<u32> = self.held_buttons.iter().copied().collect();
        held.sort_unstable();
        for key in held {
            queue_key(key, false, 0);
        }
        self.held_buttons.clear();
        self.axes = [0; 16];
        self.hat = 0;
    }

    pub fn release(&mut self, time: i32, queue_key: &mut dyn FnMut(u32, bool, i32)) {
        let mut held = self.held_buttons.clone();
        for (bit, key) in JOYSTICK_KEYS.iter().enumerate() {
            if (self.old_axes & (1 << bit)) != 0 {
                held.insert(*key);
            }
        }
        let mut keys: Vec<u32> = held.into_iter().collect();
        keys.sort_unstable();
        for key in keys {
            queue_key(key, false, time);
        }
        self.clear();
    }

    pub fn clear(&mut self) {
        self.held_buttons.clear();
        self.axes = [0; 16];
        self.old_axes = 0;
        self.hat = 0;
    }
}

#[cfg(test)]
mod source_joystick_tests {
    use super::*;

    #[test]
    fn pov_table() {
        assert_eq!(pov_angle(1), 0);
        assert_eq!(pov_angle(3), 4500);
        assert_eq!(pov_angle(9), 31500);
        assert_eq!(pov_angle(0), 65535);
        assert_eq!(pov_angle(99), 65535);
    }

    #[test]
    fn axes_values() {
        assert_eq!(sdl_joystick_axes(&[0], 0.25), 0);
        assert_eq!(sdl_joystick_axes(&[32767], 0.25), 2);
        assert_eq!(sdl_joystick_axes(&[-32767], 0.25), 1);
        assert_eq!(sdl_joystick_axes(&[100], 0.25), 0);
        assert_eq!(sdl_joystick_axes(&[20000], 0.25), 2);
        assert_eq!(sdl_joystick_axes(&[32767, -32767], 0.25), 6);
        let mut many = vec![0i16; 17];
        many[15] = 32767;
        assert_eq!(sdl_joystick_axes(&many, 0.25), i32::MIN);
    }

    #[test]
    fn button_events() {
        let mut events = Vec::new();
        let mut state = SourceJoystickState::new();
        let mut record = |key: u32, down: bool, time: i32| {
            events.push(format!("{key},{},{time}", down as i32));
        };
        for _ in 0..2 {
            state.button(0, true, &mut record, false).unwrap();
        }
        for _ in 0..2 {
            state.button(0, false, &mut record, false).unwrap();
        }
        state.button(255, true, &mut record, false).unwrap();
        assert_eq!(events.join(";"), "185,1,0;185,1,0;185,0,0;185,0,0;440,1,0");

        let mut events = Vec::new();
        let mut state = SourceJoystickState::new();
        let mut record = |key: u32, down: bool, time: i32| {
            events.push(format!("{key},{},{time}", down as i32));
        };
        state.button(0, true, &mut record, true).unwrap();
        state.button(0, true, &mut record, true).unwrap();
        state.button(0, false, &mut record, true).unwrap();
        assert_eq!(events.join(";"), "185,1,0;185,0,0");
    }

    #[test]
    fn frame_threshold() {
        let mut state = SourceJoystickState::new();
        let mut events = Vec::new();
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.axis(1, -32767);
            state.axis(0, 32767);
            state.frame(Some(0.25), &mut record);
        }
        assert_eq!(events.join(";"), "135,1,0;132,1,0");
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.axis(1, 0);
            state.axis(0, 0);
            state.frame(Some(0.25), &mut record);
        }
        assert_eq!(events.join(";"), "135,1,0;132,1,0;135,0,0;132,0,0");
    }

    #[test]
    fn windows_frame() {
        let mut events = Vec::new();
        let mut mouse = Vec::new();
        let mut state = SourceJoystickState::new();
        state.axis(0, 32767);
        state.pov(0, 1);
        state.axis(4, 200);
        state.axis(5, -200);
        let mut record = |key: u32, down: bool, time: i32| {
            events.push(format!("{key},{},{time}", down as i32));
        };
        let mut record_mouse = |dx: i32, dy: i32, time: i32| {
            mouse.push(format!("{dx},{dy},{time}"));
        };
        state.windows_frame(Some(0.25), 6, 1.0, &mut record, &mut record_mouse);
        assert_eq!(events.join(";"), "135,1,0;208,1,0");
        assert_eq!(mouse.join(";"), "200,-200,0");
    }

    #[test]
    fn remove_device() {
        let mut events = Vec::new();
        let mut state = SourceJoystickState::new();
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.button(3, true, &mut record, false).unwrap();
            state.button(5, true, &mut record, false).unwrap();
            state.axis(0, 32767);
            state.frame(Some(0.25), &mut record);
        }
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.remove_device(&mut record);
        }
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.frame(Some(0.25), &mut record);
        }
        assert_eq!(events.join(";"), "188,1,0;190,1,0;135,1,0;188,0,0;190,0,0;135,0,0");
    }

    #[test]
    fn release_time() {
        let mut events = Vec::new();
        let mut state = SourceJoystickState::new();
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.button(7, true, &mut record, false).unwrap();
            state.axis(2, 32767);
            state.frame(Some(0.25), &mut record);
        }
        {
            let mut record = |key: u32, down: bool, time: i32| {
                events.push(format!("{key},{},{time}", down as i32));
            };
            state.release(999, &mut record);
        }
        assert_eq!(events.join(";"), "192,1,0;201,1,0;192,0,999;201,0,999");
    }

    #[test]
    fn debug_rows() {
        assert_eq!(windows_joystick_debug(&[]), "       0 65535  0.00  0.00  0.00  0.00      0      0\n");
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Button { button: 5, down: true }]),
            "      20 65535  0.00  0.00  0.00  0.00      0      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Button { button: 31, down: true }]),
            "80000000 65535  0.00  0.00  0.00  0.00      0      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Axis { axis: 0, value: 16384 }]),
            "       0 65535  0.50  0.00  0.00  0.00      0      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Axis { axis: 1, value: -16384 }]),
            "       0 65535  0.00 -0.50  0.00  0.00      0      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Axis { axis: 4, value: -12345 }]),
            "       0 65535  0.00  0.00  0.00  0.00 -12345      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Hat { hat: 0, value: 1 }]),
            "       0     0  0.00  0.00  0.00  0.00      0      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Hat { hat: 0, value: 2 }]),
            "       0  9000  0.00  0.00  0.00  0.00      0      0\n"
        );
        assert_eq!(
            windows_joystick_debug(&[JoystickEvent::Hat { hat: 0, value: 9 }]),
            "       0 31500  0.00  0.00  0.00  0.00      0      0\n"
        );
    }

    #[test]
    fn profiles() {
        assert!(valid_profile("linux"));
        assert!(valid_profile("windows"));
        assert!(!valid_profile("mac"));
    }
}
