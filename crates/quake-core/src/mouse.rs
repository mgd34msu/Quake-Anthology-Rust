// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 CL_MouseMove and Q1/Q2 IN_MouseMove filtering/scaling.
//! Port of `src/input/mouse.ts`.

#[path = "mouse_goldens.rs"]
mod mouse_goldens;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseTuning {
    pub sensitivity: f64,
    pub acceleration: f64,
    pub filter: bool,
    pub yaw: f64,
    pub pitch: f64,
    pub side: f64,
    pub forward: f64,
    pub free_look: bool,
    pub look_spring: bool,
    pub look_strafe: bool,
    pub invert_pitch: bool,
}

pub const DEFAULT_MOUSE_TUNING: MouseTuning = MouseTuning {
    sensitivity: 3.0,
    acceleration: 0.0,
    filter: false,
    yaw: 0.022,
    pitch: 0.022,
    side: 0.8,
    forward: 1.0,
    free_look: true,
    look_spring: false,
    look_strafe: false,
    invert_pitch: false,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseMove {
    pub yaw: f64,
    pub pitch: f64,
    pub side: f64,
    pub forward: f64,
}

#[derive(Clone, Debug)]
pub struct MouseInput {
    tuning: MouseTuning,
    previous: (f64, f64),
}

impl MouseInput {
    pub fn new() -> Self {
        Self::with_tuning(DEFAULT_MOUSE_TUNING)
    }

    pub fn with_tuning(tuning: MouseTuning) -> Self {
        Self {
            tuning,
            previous: (0.0, 0.0),
        }
    }

    pub fn tuning(&self) -> MouseTuning {
        self.tuning
    }

    pub fn set_tuning(&mut self, tuning: MouseTuning) {
        self.tuning = tuning;
    }

    pub fn sample(
        &mut self,
        raw: (f64, f64),
        frame_milliseconds: f64,
        strafe: bool,
        mouse_look: bool,
        zoom_sensitivity: f64,
        binary32: bool,
    ) -> Result<MouseMove, MouseSampleError> {
        if !(frame_milliseconds > 0.0) || !frame_milliseconds.is_finite() {
            return Err(MouseSampleError);
        }
        let round = |value: f64| {
            if binary32 {
                (value as f32) as f64
            } else {
                value
            }
        };
        let tuning = self.tuning;
        let mut x = if tuning.filter {
            round((raw.0 + self.previous.0) * 0.5)
        } else {
            round(raw.0)
        };
        let mut y = if tuning.filter {
            round((raw.1 + self.previous.1) * 0.5)
        } else {
            round(raw.1)
        };
        self.previous = raw;
        let rate = round(round(x * x) + round(y * y)).sqrt() / round(frame_milliseconds);
        let gain =
            round(round(tuning.sensitivity + round(rate * tuning.acceleration)) * zoom_sensitivity);
        x = round(x * gain);
        y = round(y * gain);
        let horizontal_strafe = strafe || (tuning.look_strafe && mouse_look);
        Ok(MouseMove {
            yaw: if horizontal_strafe {
                0.0
            } else {
                round(-tuning.yaw * x)
            },
            side: if horizontal_strafe {
                round(tuning.side * x)
            } else {
                0.0
            },
            pitch: if !strafe && (mouse_look || tuning.free_look) {
                round(tuning.pitch * y * if tuning.invert_pitch { -1.0 } else { 1.0 })
            } else {
                0.0
            },
            forward: if strafe || !(mouse_look || tuning.free_look) {
                round(-tuning.forward * y)
            } else {
                0.0
            },
        })
    }

    pub fn clear(&mut self) {
        self.previous = (0.0, 0.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseSampleError;

/// Mouse overrides (`Partial<FrontendInputValues>` in
/// `src/app/bootstrap/frontend-preferences.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseTuningOverrides {
    pub sensitivity: Option<f64>,
    pub pitch: Option<f64>,
    pub yaw: Option<f64>,
    pub acceleration: Option<f64>,
    pub filter: Option<bool>,
    pub look_spring: Option<bool>,
    pub look_strafe: Option<bool>,
    pub free_look: Option<bool>,
    pub invert_mouse: Option<bool>,
}

/// `frontendMouseTuning`: override the given tuning fields.
pub fn frontend_mouse_tuning(tuning: MouseTuning, overrides: &MouseTuningOverrides) -> MouseTuning {
    MouseTuning {
        sensitivity: overrides.sensitivity.unwrap_or(tuning.sensitivity),
        pitch: overrides.pitch.unwrap_or(tuning.pitch),
        yaw: overrides.yaw.unwrap_or(tuning.yaw),
        acceleration: overrides.acceleration.unwrap_or(tuning.acceleration),
        filter: overrides.filter.unwrap_or(tuning.filter),
        look_spring: overrides.look_spring.unwrap_or(tuning.look_spring),
        look_strafe: overrides.look_strafe.unwrap_or(tuning.look_strafe),
        free_look: overrides.free_look.unwrap_or(tuning.free_look),
        invert_pitch: overrides.invert_mouse.unwrap_or(tuning.invert_pitch),
        ..tuning
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn move_pair(
        input: &mut MouseInput,
        raw: (f64, f64),
        frame: f64,
        strafe: bool,
        look: bool,
        zoom: f64,
        b32: bool,
    ) -> MouseMove {
        input.sample(raw, frame, strafe, look, zoom, b32).unwrap()
    }

    fn run_case(case: &mouse_goldens::MouseCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "mouse-basic" => {
                let mut input = MouseInput::new();
                let first = move_pair(&mut input, (10.0, 20.0), 16.0, false, true, 1.0, false);
                obs.push((
                    "plain".to_string(),
                    format!("{},{}", num(first.yaw), num(first.forward)),
                ));
                let strafe = move_pair(&mut input, (10.0, 20.0), 16.0, true, true, 1.0, false);
                let strafe2 = move_pair(&mut input, (10.0, 20.0), 16.0, true, true, 1.0, false);
                obs.push((
                    "strafe".to_string(),
                    format!("{},{}", num(strafe.side), num(strafe2.yaw)),
                ));
                let plain = move_pair(&mut input, (10.0, 5.0), 16.0, false, false, 1.0, false);
                let plain2 = move_pair(&mut input, (10.0, 5.0), 16.0, false, false, 1.0, false);
                obs.push((
                    "plain2".to_string(),
                    format!("{},{}", num(plain.yaw), num(plain2.pitch)),
                ));
            }
            "mouse-filter" => {
                let mut tuning = DEFAULT_MOUSE_TUNING;
                tuning.filter = true;
                let mut input = MouseInput::with_tuning(tuning);
                let first = move_pair(&mut input, (10.0, 0.0), 16.0, false, true, 1.0, false);
                obs.push(("first".to_string(), num(first.yaw)));
                let second = move_pair(&mut input, (30.0, 0.0), 16.0, false, true, 1.0, false);
                obs.push(("second".to_string(), num(second.yaw)));
            }
            "mouse-accel" => {
                let mut tuning = DEFAULT_MOUSE_TUNING;
                tuning.acceleration = 0.5;
                tuning.invert_pitch = true;
                tuning.look_strafe = true;
                let mut input = MouseInput::with_tuning(tuning);
                let moving = move_pair(&mut input, (100.0, 100.0), 16.666, false, true, 1.0, false);
                obs.push(("moving".to_string(), num(moving.pitch)));
                let routed = move_pair(&mut input, (100.0, 100.0), 16.666, false, true, 1.0, false);
                let routed2 =
                    move_pair(&mut input, (100.0, 100.0), 16.666, false, true, 1.0, false);
                obs.push((
                    "straferoute".to_string(),
                    format!("{},{}", num(routed.pitch), num(routed2.side)),
                ));
                let f32 = move_pair(&mut input, (100.0, 100.0), 16.666, false, true, 1.0, true);
                obs.push(("f32".to_string(), num(f32.pitch)));
                let zoom = move_pair(&mut input, (37.0, 0.0), 100.0, false, true, 2.0, false);
                obs.push(("zoom".to_string(), num(zoom.yaw)));
            }
            "mouse-store" => {
                let mut input = MouseInput::new();
                let mut tuning = DEFAULT_MOUSE_TUNING;
                tuning.sensitivity = 6.0;
                input.set_tuning(tuning);
                let before = move_pair(&mut input, (10.0, 0.0), 16.0, false, true, 1.0, false);
                obs.push(("yaw-before".to_string(), num(before.yaw)));
                input.clear();
                let after = move_pair(&mut input, (10.0, 0.0), 16.0, false, true, 1.0, false);
                obs.push(("yaw-after".to_string(), num(after.yaw)));
            }
            "mouse-errors" => {
                let mut input = MouseInput::new();
                for (key, frame) in [
                    ("zero-frame", 0.0),
                    ("negative-frame", -16.0),
                    ("nan-frame", f64::NAN),
                    ("inf-frame", f64::INFINITY),
                ] {
                    let name = match input.sample((1.0, 1.0), frame, false, false, 1.0, false) {
                        Ok(_) => "ok",
                        Err(_) => "RangeError",
                    };
                    obs.push((key.to_string(), name.to_string()));
                }
            }
            _ => {}
        }
        obs
    }

    #[test]
    #[test]
    fn frontend_overrides() {
        let base = DEFAULT_MOUSE_TUNING;
        let unchanged = frontend_mouse_tuning(base, &MouseTuningOverrides::default());
        assert_eq!(unchanged, base);
        let changed = frontend_mouse_tuning(
            base,
            &MouseTuningOverrides {
                sensitivity: Some(5.0),
                invert_mouse: Some(true),
                filter: Some(true),
                ..MouseTuningOverrides::default()
            },
        );
        assert_eq!(changed.sensitivity, 5.0);
        assert!(changed.invert_pitch);
        assert!(changed.filter);
        assert_eq!(changed.pitch, base.pitch);
    }

    #[test]
    fn mouse_goldens() {
        for &case in mouse_goldens::MOUSE_CASES {
            if !case.name.starts_with("mouse-") {
                continue;
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "mouse case {}", case.name);
        }
    }
}
