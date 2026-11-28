// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 CL_MouseMove and Q1/Q2 IN_MouseMove filtering/scaling.
//! Port of `src/input/mouse.ts`.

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

impl Default for MouseInput {
    fn default() -> Self {
        Self::new()
    }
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
        if !frame_milliseconds.is_finite() || frame_milliseconds <= 0.0 {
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
